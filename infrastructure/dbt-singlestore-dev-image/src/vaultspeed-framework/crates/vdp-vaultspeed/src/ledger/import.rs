use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;
use std::sync::Arc;

use chrono::Utc;
use vdp_vaultspeed_domain::{
    ArtifactKind, Fingerprint, JobName, LedgerEntry, LedgerOutcome, RelPath, RunId,
};
use vdp_vaultspeed_sql::{ArtifactPipeline, NoRewrite, RoutineAwareSplitter};
use walkdir::WalkDir;

use crate::ledger::{Ledger, LedgerError};
use crate::sources::SourceFile;

/// Counts per artifact kind.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportStats {
    pub files: BTreeMap<ArtifactKind, usize>,
    pub statements: BTreeMap<ArtifactKind, usize>,
}

/// Seeds a ledger from the Python framework's `vaultspeed/deployed/{DDL,ETL,PML}` files.
///
/// Those files contain the *executed* (post-rewrite) SQL, appended run after run, so
/// every statement becomes an `Imported` entry with only an effective fingerprint, in
/// file order: the last version of an object in a file is its latest version.
#[derive(Debug)]
pub struct LegacyImporter {
    pipeline: ArtifactPipeline,
}

impl Default for LegacyImporter {
    fn default() -> Self {
        Self {
            pipeline: ArtifactPipeline::new(
                Arc::new(RoutineAwareSplitter),
                vec![],
                Arc::new(NoRewrite),
            ),
        }
    }
}

impl LegacyImporter {
    /// The `source` stamped on imported entries.
    pub const SOURCE: &'static str = "legacy:deployed";

    /// Qualifies unqualified object keys parsed from legacy files with `database`.
    #[must_use]
    pub fn with_default_database(mut self, database: impl Into<String>) -> Self {
        self.pipeline = self.pipeline.with_default_database(database);
        self
    }

    /// Imports every `.sql` file under `deployed_dir/{PML,DDL,ETL}` into `ledger` as `Imported` entries,
    /// skipping `(rel_path, effective_fp)` entries that are already applied/imported in `ledger` so an
    /// interrupted import can be re-run without creating duplicate rows.
    ///
    /// # Errors
    ///
    /// [`LedgerError::Io`] when a file or directory cannot be read; [`LedgerError::Legacy`] when a file
    /// cannot be split into statements; the errors of `ledger` when entries cannot be read or recorded.
    pub fn import(
        &self,
        deployed_dir: &Path,
        run_id: &RunId,
        ledger: &dyn Ledger,
    ) -> Result<ImportStats, LedgerError> {
        let mut existing: HashMap<(String, Fingerprint), usize> = HashMap::new();
        for entry in ledger.entries()? {
            if entry.outcome.counts_as_applied() {
                *existing
                    .entry((entry.rel_path, entry.effective_fp))
                    .or_default() += 1;
            }
        }
        let mut stats = ImportStats::default();
        for artifact in [ArtifactKind::Pml, ArtifactKind::Ddl, ArtifactKind::Etl] {
            let root = deployed_dir.join(artifact.as_str());
            if !root.is_dir() {
                continue;
            }
            let mut files = Vec::new();
            for entry in WalkDir::new(&root) {
                let entry = entry.map_err(|e| LedgerError::Io {
                    path: root.clone(),
                    source: e.into(),
                })?;
                if entry.file_type().is_file()
                    && entry
                        .path()
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("sql"))
                {
                    files.push(entry.into_path());
                }
            }
            files.sort();
            for path in files {
                let count =
                    self.import_file(&root, &path, artifact, run_id, ledger, &mut existing)?;
                if count > 0 {
                    *stats.files.entry(artifact).or_default() += 1;
                    *stats.statements.entry(artifact).or_default() += count;
                }
            }
        }
        Ok(stats)
    }

    fn import_file(
        &self,
        root: &Path,
        path: &Path,
        artifact: ArtifactKind,
        run_id: &RunId,
        ledger: &dyn Ledger,
        existing: &mut HashMap<(String, Fingerprint), usize>,
    ) -> Result<usize, LedgerError> {
        let bytes = fs::read(path).map_err(|source| LedgerError::Io {
            path: path.to_owned(),
            source,
        })?;
        let rel_path = RelPath::new(path.strip_prefix(root).unwrap_or(path).to_string_lossy());
        let decoded = SourceFile::decode(rel_path.clone(), &bytes);
        let job = JobName::from_file_stem(rel_path.file_stem());
        let statements = self
            .pipeline
            .statements(&decoded.content)
            .map_err(|source| LedgerError::Legacy {
                path: path.to_owned(),
                source,
            })?;
        let ledger_rel_path = format!("{artifact}/{rel_path}");
        let mut recorded = 0;
        for statement in &statements {
            if let Some(remaining) =
                existing.get_mut(&(ledger_rel_path.clone(), statement.effective_fp))
                && *remaining > 0
            {
                *remaining -= 1;
                continue;
            }
            ledger.record(LedgerEntry {
                sequence: 0,
                run_id: run_id.clone(),
                recorded_at: Utc::now(),
                source: Self::SOURCE.to_owned(),
                job: job.to_string(),
                rel_path: ledger_rel_path.clone(),
                object_key: statement.object_key().map(|k| k.to_string()),
                statement_kind: statement.kind.label(),
                raw_fp: None,
                effective_fp: statement.effective_fp,
                outcome: LedgerOutcome::Imported,
                detail: None,
                git_sha: None,
                renamed_to: None,
            })?;
            recorded += 1;
        }
        Ok(recorded)
    }
}

#[cfg(test)]
mod tests {
    use vdp_vaultspeed_domain::Fingerprint;
    use vdp_vaultspeed_sql::fingerprint;

    use super::*;
    use crate::ledger::{LedgerReader, LedgerWriter, MemoryLedger};

    #[test]
    fn imports_appended_history_with_latest_version_last() {
        let dir = tempfile::tempdir().unwrap();
        let etl = dir.path().join("ETL/INCR/FOUNDATION_LAYER");
        fs::create_dir_all(&etl).unwrap();
        fs::write(
            etl.join("HUB_X_INCR.sql"),
            "CREATE OR REPLACE PROCEDURE `edw_proc`.`hub_x_incr`() AS BEGIN SELECT 1; END;\n\
             CREATE OR REPLACE PROCEDURE `edw_proc`.`hub_x_incr`() AS BEGIN SELECT 2; END;",
        )
        .unwrap();
        fs::create_dir_all(dir.path().join("DDL")).unwrap();
        fs::write(
            dir.path().join("DDL/GENERATE_DDL_ALTER_DV_EDW_DV_RDV.sql"),
            "ALTER TABLE `edw_dv_rdv`.`ref_k`\n\tADD COLUMN `kat_3p` VARCHAR(6);",
        )
        .unwrap();

        let ledger = MemoryLedger::new();
        let stats = LegacyImporter::default()
            .import(dir.path(), &RunId::from_string("import"), &ledger)
            .unwrap();
        assert_eq!(stats.statements[&ArtifactKind::Etl], 2);
        assert_eq!(stats.statements[&ArtifactKind::Ddl], 1);

        let latest = ledger
            .latest_for_object("procedure:edw_proc.hub_x_incr")
            .unwrap()
            .unwrap();
        assert_eq!(
            latest.effective_fp,
            fingerprint(
                "CREATE OR REPLACE PROCEDURE `edw_proc`.`hub_x_incr`() AS BEGIN SELECT 2; END"
            )
        );
        let alter = fingerprint("ALTER TABLE edw_dv_rdv.ref_k ADD COLUMN kat_3p VARCHAR(6)");
        assert!(
            ledger
                .find_applied(Some(&Fingerprint::of("unknown raw")), &alter)
                .unwrap()
                .is_some()
        );
    }

    #[test]
    fn qualifies_unqualified_keys_decodes_latin1_and_skips_already_imported_on_retry() {
        let dir = tempfile::tempdir().unwrap();
        let ddl = dir.path().join("DDL");
        fs::create_dir_all(&ddl).unwrap();
        // Latin-1 encoded SQL comment + two statements (including an identical statement).
        let mut bytes =
            b"-- caf\xe9\nCREATE TABLE ref_k (a INT);\nCREATE TABLE ref_l (a INT);\n".to_vec();
        bytes.extend_from_slice(b"CREATE TABLE ref_k (a INT);\n");
        fs::write(ddl.join("GENERATE_DDL_INIT.sql"), bytes).unwrap();

        let ledger = MemoryLedger::new();
        let importer = LegacyImporter::default().with_default_database("edw_db");
        let run = RunId::from_string("import-1");

        // Pre-populate just the first statement as if a previous import halted partway.
        ledger
            .record(LedgerEntry {
                sequence: 0,
                run_id: run.clone(),
                recorded_at: Utc::now(),
                source: LegacyImporter::SOURCE.into(),
                job: "GENERATE_DDL_INIT".into(),
                rel_path: "DDL/GENERATE_DDL_INIT.sql".into(),
                object_key: Some("relation:edw_db.ref_k".into()),
                statement_kind: "CREATE TABLE".into(),
                raw_fp: None,
                effective_fp: fingerprint("CREATE TABLE ref_k (a INT)"),
                outcome: LedgerOutcome::Imported,
                detail: None,
                git_sha: None,
                renamed_to: None,
            })
            .unwrap();

        let stats = importer.import(dir.path(), &run, &ledger).unwrap();
        assert_eq!(stats.statements.get(&ArtifactKind::Ddl).copied(), Some(2));
        assert_eq!(ledger.entries().unwrap().len(), 3);
        assert!(
            ledger
                .latest_for_object("relation:edw_db.ref_l")
                .unwrap()
                .is_some()
        );

        // Re-running once complete records nothing.
        let repeat = importer.import(dir.path(), &run, &ledger).unwrap();
        assert!(repeat.statements.is_empty());
        assert_eq!(ledger.entries().unwrap().len(), 3);
    }
}
