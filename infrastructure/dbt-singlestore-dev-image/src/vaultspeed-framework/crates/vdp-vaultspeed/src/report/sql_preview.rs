use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;

use vdp_vaultspeed_domain::{Decision, RunReport, StatementOutcome};
use vdp_vaultspeed_sql::{TokenKind, tokenize};

use crate::report::error::io;
use crate::report::{ReportError, ReportSink};

/// Writes every statement that the plan executed (or would execute in preview) as a runnable SQL script.
#[derive(Debug, Clone)]
pub struct SqlPreviewSink {
    path: PathBuf,
}

impl SqlPreviewSink {
    /// Writes runnable SQL statements to `path`.
    pub const fn new(path: PathBuf) -> Self {
        Self { path }
    }
}

impl ReportSink for SqlPreviewSink {
    fn write(&self, report: &RunReport) -> Result<Vec<PathBuf>, ReportError> {
        let mut out = String::new();
        let mode = if report.mode.is_preview() {
            "preview"
        } else {
            "apply"
        };
        let _ = writeln!(
            out,
            "-- VaultSpeed Framework SQL ({mode}): run {} on {}",
            report.run_id, report.environment
        );
        for source in &report.sources {
            for group in &source.groups {
                if !matches!(group.decision, Decision::Execute(_)) {
                    continue;
                }
                let runnable: Vec<_> = group
                    .statements
                    .iter()
                    .filter(|s| !matches!(s.outcome, StatementOutcome::NotRun))
                    .collect();
                if runnable.is_empty() {
                    continue;
                }
                let _ = writeln!(
                    out,
                    "\n-- [{}] {} | {} ({})",
                    source.source, group.phase, group.job, group.rel_path
                );
                for stmt in runnable {
                    append_statement(&mut out, &stmt.effective_sql);
                }
            }
        }
        if let Some(dir) = self.path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(dir).map_err(io(dir))?;
        }
        fs::write(&self.path, out).map_err(io(&self.path))?;
        Ok(vec![self.path.clone()])
    }
}

fn append_statement(out: &mut String, sql: &str) {
    let trimmed = sql.trim();
    if trimmed.is_empty() {
        return;
    }
    if trimmed.contains(';') {
        out.push_str("DELIMITER ;;\n");
        out.push_str(trimmed);
        out.push_str("\n;;\nDELIMITER ;\n");
    } else if matches!(
        tokenize(trimmed)
            .into_iter()
            .rfind(|t| t.kind != TokenKind::Whitespace)
            .map(|t| t.kind),
        Some(TokenKind::LineComment)
    ) {
        out.push_str(trimmed);
        out.push_str("\n;\n");
    } else {
        out.push_str(trimmed);
        out.push_str(";\n");
    }
}

#[cfg(test)]
mod tests {
    use chrono::Utc;
    use vdp_vaultspeed_domain::{
        ArtifactKind, Decision, Environment, ExecuteReason, Fingerprint, GroupReport, RunId,
        RunMode, SkipReason, SourceReport, StatementOutcome, StatementReport,
    };

    use super::*;

    #[test]
    fn writes_only_executed_statements_and_terminates_comments_and_routines() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sql/preview.sql");
        let report = RunReport {
            run_id: RunId::from_string("run-1"),
            environment: Environment::LDV,
            mode: RunMode::Preview,
            started_at: Utc::now(),
            finished_at: Some(Utc::now()),
            sources: vec![SourceReport {
                source: "10_DDL".into(),
                groups: vec![
                    GroupReport {
                        group_id: "g1".into(),
                        artifact: ArtifactKind::Ddl,
                        job: "J1".into(),
                        rel_path: "a.sql".into(),
                        phase: "ddl".into(),
                        decision: Decision::Execute(ExecuteReason::New),
                        statements: vec![
                            StatementReport {
                                kind: "CREATE TABLE".into(),
                                target: None,
                                raw_fp: Fingerprint::of("1"),
                                effective_sql: "CREATE TABLE edw.t (id INT) -- tail".into(),
                                outcome: StatementOutcome::Applied,
                            },
                            StatementReport {
                                kind: "DROP TABLE".into(),
                                target: None,
                                raw_fp: Fingerprint::of("2"),
                                effective_sql: "DROP TABLE edw.skipped".into(),
                                outcome: StatementOutcome::NotRun,
                            },
                        ],
                    },
                    GroupReport {
                        group_id: "g2".into(),
                        artifact: ArtifactKind::Etl,
                        job: "J2".into(),
                        rel_path: "b.sql".into(),
                        phase: "etl".into(),
                        decision: Decision::Execute(ExecuteReason::New),
                        statements: vec![StatementReport {
                            kind: "CREATE PROCEDURE".into(),
                            target: None,
                            raw_fp: Fingerprint::of("3"),
                            effective_sql: "CREATE PROCEDURE edw.p() AS BEGIN SELECT 1; END".into(),
                            outcome: StatementOutcome::Applied,
                        }],
                    },
                    GroupReport {
                        group_id: "g3".into(),
                        artifact: ArtifactKind::Ddl,
                        job: "J3".into(),
                        rel_path: "c.sql".into(),
                        phase: "ddl".into(),
                        decision: Decision::Skip(SkipReason::AlreadyApplied { sequence: 1 }),
                        statements: vec![StatementReport {
                            kind: "CREATE TABLE".into(),
                            target: None,
                            raw_fp: Fingerprint::of("4"),
                            effective_sql: "CREATE TABLE edw.already (id INT)".into(),
                            outcome: StatementOutcome::NotRun,
                        }],
                    },
                ],
                dags: Vec::new(),
                housekeeping: Vec::new(),
                errors: Vec::new(),
                halted: None,
            }],
        };

        let written = SqlPreviewSink::new(path.clone()).write(&report).unwrap();
        assert_eq!(written, vec![path.clone()]);
        let sql = fs::read_to_string(&path).unwrap();
        assert!(sql.contains("CREATE TABLE edw.t (id INT) -- tail\n;\n"));
        assert!(!sql.contains("edw.skipped"));
        assert!(!sql.contains("edw.already"));
        assert!(sql.contains(
            "DELIMITER ;;\nCREATE PROCEDURE edw.p() AS BEGIN SELECT 1; END\n;;\nDELIMITER ;\n"
        ));
    }
}
