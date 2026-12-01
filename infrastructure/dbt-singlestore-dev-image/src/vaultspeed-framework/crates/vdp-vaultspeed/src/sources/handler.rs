use std::collections::{BTreeSet, HashSet};
use std::fmt::Debug;
use std::sync::Arc;

use vdp_vaultspeed_domain::{GenerationKind, RelPath, SourceKind, StatementGroup};

use crate::sources::{ArtifactLoader, DiscoveredSource, LoadInput, SourceError, SourceFile};

/// Airflow files of a source.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DagFiles {
    pub dags: Vec<SourceFile>,
    pub metadata: Vec<SourceFile>,
}

impl DagFiles {
    /// Whether there are no DAG and no metadata files.
    pub fn is_empty(&self) -> bool {
        self.dags.is_empty() && self.metadata.is_empty()
    }
}

/// Everything a source asks the engine to do.
#[derive(Debug, Clone, Default)]
pub struct SourceContent {
    pub groups: Vec<StatementGroup>,
    pub dags: DagFiles,
    /// Every file path claimed and loaded cleanly by this handler (including empty or deduplicated
    /// scripts), so lifecycle management can retire processed files from staging.
    pub loaded_files: BTreeSet<RelPath>,
}

/// Interprets the files of a source.
pub trait SourceHandler: Send + Sync + Debug {
    /// Whether the handler interprets sources of `kind`.
    fn supports(&self, kind: &SourceKind) -> bool;
    /// Interprets `files` of `source`: the statement groups and the DAG files.
    ///
    /// # Errors
    ///
    /// [`SourceError::Sql`] when a file cannot be split into statements.
    fn load(
        &self,
        source: &DiscoveredSource,
        files: &[SourceFile],
    ) -> Result<SourceContent, SourceError>;
}

/// Staged PML scripts: one group per file.
#[derive(Debug, Clone)]
pub struct PmlHandler {
    loader: Arc<ArtifactLoader>,
}

impl PmlHandler {
    /// Creates the handler for PML; `loader` turns the scripts into groups.
    pub const fn new(loader: Arc<ArtifactLoader>) -> Self {
        Self { loader }
    }
}

impl SourceHandler for PmlHandler {
    fn supports(&self, kind: &SourceKind) -> bool {
        matches!(kind, SourceKind::Pml)
    }

    fn load(
        &self,
        source: &DiscoveredSource,
        files: &[SourceFile],
    ) -> Result<SourceContent, SourceError> {
        let groups = self.loader.load(LoadInput {
            source: &source.kind,
            generation: None,
            root: "",
            files,
        })?;
        let loaded_files = files
            .iter()
            .filter(|f| f.path.has_extension("sql"))
            .map(|f| f.path.clone())
            .collect();
        Ok(SourceContent {
            groups,
            dags: DagFiles::default(),
            loaded_files,
        })
    }
}

/// A SQL section of a generation zip: files below `root` loaded by `loader`.
#[derive(Debug, Clone)]
struct SqlSection {
    root: String,
    loader: Arc<ArtifactLoader>,
}

/// One generation kind, composed from SQL sections and an optional DAG section.
///
/// The composition root configures, e.g., `COMP` as `DDL/` with the DDL loader plus
/// `ETL/` with the ETL loader, and `FMC` as just a DAG section.
#[derive(Debug, Clone)]
pub struct GenerationHandler {
    kind: GenerationKind,
    sections: Vec<SqlSection>,
    dag_root: Option<String>,
}

impl GenerationHandler {
    /// Creates a handler for generations of `kind` without sections.
    pub const fn new(kind: GenerationKind) -> Self {
        Self {
            kind,
            sections: Vec::new(),
            dag_root: None,
        }
    }

    /// Adds the SQL files below `root` (`""` for the whole zip), loaded by `loader`.
    #[must_use]
    pub fn with_sql(mut self, root: &str, loader: Arc<ArtifactLoader>) -> Self {
        self.sections.push(SqlSection {
            root: root.to_owned(),
            loader,
        });
        self
    }

    /// Collects top-level `.py` (DAGs) and `.json` (metadata) files below `root`.
    #[must_use]
    pub fn with_dags(mut self, root: &str) -> Self {
        self.dag_root = Some(root.to_owned());
        self
    }

    fn collect_dags<'a>(root: &str, files: &'a [SourceFile]) -> (DagFiles, Vec<&'a RelPath>) {
        let mut dags = DagFiles::default();
        let mut claimed = Vec::new();
        for file in files {
            let Some(rel) = file.path.strip_prefix(root) else {
                continue;
            };
            if rel.components().count() != 1 {
                continue;
            }
            let renamed = SourceFile::new(rel.clone(), file.content.clone());
            if rel.has_extension("py") {
                dags.dags.push(renamed);
                claimed.push(&file.path);
            } else if rel.has_extension("json") {
                dags.metadata.push(renamed);
                claimed.push(&file.path);
            } else {
                tracing::warn!(file = %file.path, "ignoring non-Airflow file in DAG section");
            }
        }
        (dags, claimed)
    }
}

impl SourceHandler for GenerationHandler {
    fn supports(&self, kind: &SourceKind) -> bool {
        matches!(kind, SourceKind::Generation(name) if name.kind() == self.kind)
    }

    fn load(
        &self,
        source: &DiscoveredSource,
        files: &[SourceFile],
    ) -> Result<SourceContent, SourceError> {
        let SourceKind::Generation(name) = &source.kind else {
            return Err(SourceError::Unsupported(source.kind.to_string()));
        };
        let mut content = SourceContent::default();
        let mut claimed = HashSet::new();
        for section in &self.sections {
            for file in files {
                if let Some(rel) = file.path.strip_prefix(&section.root)
                    && rel.has_extension("sql")
                {
                    claimed.insert(&file.path);
                    content.loaded_files.insert(file.path.clone());
                }
            }
            content.groups.extend(section.loader.load(LoadInput {
                source: &source.kind,
                generation: Some(name.id()),
                root: &section.root,
                files,
            })?);
        }
        if let Some(root) = &self.dag_root {
            let (dags, dag_claimed) = Self::collect_dags(root, files);
            for path in dag_claimed {
                claimed.insert(path);
                content.loaded_files.insert(path.clone());
            }
            content.dags = dags;
        }
        let dag_only = self.sections.is_empty() && self.dag_root.is_some();
        for file in files {
            if claimed.contains(&file.path) {
                continue;
            }
            if file.path.has_extension("sql") || (dag_only && file.path.has_extension("py")) {
                return Err(SourceError::UnclaimedFile {
                    source_name: source.kind.label().to_owned(),
                    path: file.path.to_string(),
                });
            }
        }
        Ok(content)
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use vdp_vaultspeed_domain::{ArtifactKind, Priority};
    use vdp_vaultspeed_sql::{ArtifactPipeline, NoRewrite, RoutineAwareSplitter};

    use super::*;
    use crate::sources::{PerFileGrouping, SourceLocation};

    fn sql_loader(artifact: ArtifactKind) -> Arc<ArtifactLoader> {
        Arc::new(ArtifactLoader::new(
            artifact,
            ArtifactPipeline::new(Arc::new(RoutineAwareSplitter), vec![], Arc::new(NoRewrite)),
            Arc::new(PerFileGrouping),
        ))
    }

    #[test]
    fn unclaimed_sql_or_nested_py_in_generation_fails() {
        let comp = DiscoveredSource {
            kind: SourceKind::Generation("10_COMP".parse().unwrap()),
            priority: Priority::new(1010),
            location: SourceLocation::Zip(PathBuf::from("10_COMP.zip")),
        };
        let handler = GenerationHandler::new(GenerationKind::Comp)
            .with_sql("DDL", sql_loader(ArtifactKind::Ddl))
            .with_sql("ETL", sql_loader(ArtifactKind::Etl));
        let err = handler
            .load(
                &comp,
                &[
                    SourceFile::new(RelPath::new("DDL/a.sql"), "SELECT 1;"),
                    SourceFile::new(RelPath::new("EXTRA/b.sql"), "SELECT 2;"),
                ],
            )
            .unwrap_err();
        assert!(matches!(
            err,
            SourceError::UnclaimedFile { path, .. } if path == "EXTRA/b.sql"
        ));

        let fmc = DiscoveredSource {
            kind: SourceKind::Generation("11_FMC".parse().unwrap()),
            priority: Priority::new(1011),
            location: SourceLocation::Zip(PathBuf::from("11_FMC.zip")),
        };
        let fmc_handler = GenerationHandler::new(GenerationKind::Fmc).with_dags("");
        let err = fmc_handler
            .load(
                &fmc,
                &[SourceFile::new(RelPath::new("sub/dag.py"), "print(1)")],
            )
            .unwrap_err();
        assert!(matches!(
            err,
            SourceError::UnclaimedFile { path, .. } if path == "sub/dag.py"
        ));
    }

    #[test]
    fn pml_handler_tracks_empty_and_deduped_files_as_loaded() {
        let pml = DiscoveredSource {
            kind: SourceKind::Pml,
            priority: Priority::HIGHEST,
            location: SourceLocation::Directory(PathBuf::from("PML")),
        };
        let handler = PmlHandler::new(sql_loader(ArtifactKind::Ddl));
        let content = handler
            .load(
                &pml,
                &[
                    SourceFile::new(RelPath::new("a.sql"), "SELECT 1;"),
                    SourceFile::new(RelPath::new("b.sql"), "SELECT 1;"),
                    SourceFile::new(RelPath::new("empty.sql"), "-- comment only\n"),
                ],
            )
            .unwrap();
        assert_eq!(content.groups.len(), 2);
        assert_eq!(
            content.loaded_files,
            BTreeSet::from([
                RelPath::new("a.sql"),
                RelPath::new("b.sql"),
                RelPath::new("empty.sql"),
            ])
        );
    }
}
