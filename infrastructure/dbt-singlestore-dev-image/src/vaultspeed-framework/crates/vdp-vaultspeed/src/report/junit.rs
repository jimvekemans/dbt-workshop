use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;

use vdp_vaultspeed_domain::{Decision, RunReport, StatementOutcome};

use crate::report::error::io;
use crate::report::{ReportError, ReportSink};

/// `JUnit` XML so GitLab shows every executed group as a test on the pipeline page.
#[derive(Debug, Clone)]
pub struct JunitSink {
    path: PathBuf,
}

impl JunitSink {
    /// Writes the XML to `path`.
    pub const fn new(path: PathBuf) -> Self {
        Self { path }
    }
}

impl ReportSink for JunitSink {
    fn write(&self, report: &RunReport) -> Result<Vec<PathBuf>, ReportError> {
        let mut xml = String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<testsuites name=\"vsaf\">\n",
        );
        for source in &report.sources {
            let failures = source
                .groups
                .iter()
                .filter(|g| g.failed() || matches!(g.decision, Decision::Refuse { .. }))
                .count()
                + source.dags.iter().filter(|d| d.error.is_some()).count()
                + source.errors.len();
            let skipped = source
                .groups
                .iter()
                .filter(|g| matches!(g.decision, Decision::Skip(_)))
                .count();
            let _ = writeln!(
                xml,
                "  <testsuite name=\"{}\" tests=\"{}\" failures=\"{failures}\" skipped=\"{skipped}\">",
                escape(&source.source),
                source.groups.len() + source.errors.len() + source.dags.len(),
            );
            for group in &source.groups {
                let _ = write!(
                    xml,
                    "    <testcase classname=\"{}.{}\" name=\"{}\">",
                    escape(&source.source),
                    escape(&group.phase),
                    escape(&group.group_id)
                );
                match &group.decision {
                    Decision::Skip(_) => {
                        let _ = write!(
                            xml,
                            "<skipped message=\"{}\"/>",
                            escape(&group.decision.to_string())
                        );
                    }
                    Decision::Refuse { reason } => {
                        let _ = write!(
                            xml,
                            "<failure message=\"refused\">{}</failure>",
                            escape(reason)
                        );
                    }
                    Decision::Execute(_) => {
                        for statement in &group.statements {
                            if let StatementOutcome::Failed { code, message } = &statement.outcome {
                                let _ = write!(
                                    xml,
                                    "<failure message=\"{}\">{}</failure>",
                                    escape(&format!(
                                        "{} {message}",
                                        code.map(|c| c.to_string()).unwrap_or_default()
                                    )),
                                    escape(&statement.effective_sql)
                                );
                            }
                        }
                    }
                }
                xml.push_str("</testcase>\n");
            }
            for dag in &source.dags {
                let _ = write!(
                    xml,
                    "    <testcase classname=\"{}.dags\" name=\"{}\">",
                    escape(&source.source),
                    escape(&dag.target_file)
                );
                if let Some(error) = &dag.error {
                    let _ = write!(xml, "<failure message=\"{}\"/>", escape(error));
                }
                xml.push_str("</testcase>\n");
            }
            for error in &source.errors {
                let _ = writeln!(
                    xml,
                    "    <testcase classname=\"{}\" name=\"source\"><failure message=\"{}\"/></testcase>",
                    escape(&source.source),
                    escape(error)
                );
            }
            xml.push_str("  </testsuite>\n");
        }
        xml.push_str("</testsuites>\n");
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir).map_err(io(dir))?;
        }
        fs::write(&self.path, xml).map_err(io(&self.path))?;
        Ok(vec![self.path.clone()])
    }
}

fn escape(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .fold(String::with_capacity(text.len()), |mut out, c| {
            match c {
                '&' => out.push_str("&amp;"),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                '"' => out.push_str("&quot;"),
                '\'' => out.push_str("&apos;"),
                c => out.push(c),
            }
            out
        })
}

#[cfg(test)]
mod tests {
    use chrono::Utc;
    use vdp_vaultspeed_domain::{
        ArtifactKind, DagReport, Decision, Environment, ExecuteReason, Fingerprint, GroupReport,
        RunId, RunMode, RunReport, SkipReason, SourceReport, StatementOutcome, StatementReport,
    };

    use super::*;

    #[test]
    fn escapes_xml() {
        assert_eq!(escape("a<b & \"c\"\u{1}"), "a&lt;b &amp; &quot;c&quot;");
    }

    #[test]
    fn counts_failures_refusals_and_skipped_accurately() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out/junit.xml");
        let report = RunReport {
            run_id: RunId::from_string("run-1"),
            environment: Environment::LDV,
            mode: RunMode::Apply,
            started_at: Utc::now(),
            finished_at: Some(Utc::now()),
            sources: vec![SourceReport {
                source: "100_DDL".into(),
                groups: vec![
                    GroupReport {
                        group_id: "g_ok".into(),
                        artifact: ArtifactKind::Ddl,
                        job: "J1".into(),
                        rel_path: "a.sql".into(),
                        phase: "ddl".into(),
                        decision: Decision::Execute(ExecuteReason::New),
                        statements: vec![StatementReport {
                            kind: "CREATE TABLE".into(),
                            target: Some("edw.t1".into()),
                            raw_fp: Fingerprint::of("CREATE TABLE edw.t1 (id INT)"),
                            effective_sql: "CREATE TABLE edw.t1 (id INT)".into(),
                            outcome: StatementOutcome::Applied,
                        }],
                    },
                    GroupReport {
                        group_id: "g_fail".into(),
                        artifact: ArtifactKind::Ddl,
                        job: "J2".into(),
                        rel_path: "b.sql".into(),
                        phase: "ddl".into(),
                        decision: Decision::Execute(ExecuteReason::New),
                        statements: vec![StatementReport {
                            kind: "CREATE TABLE".into(),
                            target: Some("edw.t2".into()),
                            raw_fp: Fingerprint::of("CREATE TABLE edw.t2"),
                            effective_sql: "CREATE TABLE edw.t2".into(),
                            outcome: StatementOutcome::Failed {
                                code: Some(1064),
                                message: "syntax error".into(),
                            },
                        }],
                    },
                    GroupReport {
                        group_id: "g_refuse".into(),
                        artifact: ArtifactKind::Ddl,
                        job: "J3".into(),
                        rel_path: "c.sql".into(),
                        phase: "ddl:rdv".into(),
                        decision: Decision::Refuse {
                            reason: "rebuild-guard: protected".into(),
                        },
                        statements: Vec::new(),
                    },
                    GroupReport {
                        group_id: "g_skip".into(),
                        artifact: ArtifactKind::Ddl,
                        job: "J4".into(),
                        rel_path: "d.sql".into(),
                        phase: "ddl".into(),
                        decision: Decision::Skip(SkipReason::AlreadyApplied { sequence: 1 }),
                        statements: Vec::new(),
                    },
                ],
                dags: vec![
                    DagReport {
                        source_file: "dag_bad.py".into(),
                        target_file: "dag_bad.py".into(),
                        transformations: Vec::new(),
                        published: false,
                        diff: None,
                        error: Some("syntax failure".into()),
                    },
                    DagReport {
                        source_file: "dag_ok.py".into(),
                        target_file: "dag_ok.py".into(),
                        transformations: vec!["default_args".into()],
                        published: true,
                        diff: None,
                        error: None,
                    },
                ],
                halted: None,
                errors: vec!["source error".into()],
                housekeeping: Vec::new(),
            }],
        };

        JunitSink::new(path.clone()).write(&report).unwrap();
        let xml = fs::read_to_string(&path).unwrap();
        // tests = 4 groups + 2 dags + 1 source error = 7
        // failures = 1 failed group + 1 refused group + 1 dag error + 1 source error = 4
        // skipped = 1 (only Decision::Skip, not Decision::Refuse)
        assert!(
            xml.contains("<testsuite name=\"100_DDL\" tests=\"7\" failures=\"4\" skipped=\"1\">"),
            "unexpected suite header:\n{xml}"
        );
        assert!(xml.contains("<failure message=\"refused\">rebuild-guard: protected</failure>"));
        assert!(xml.contains("<failure message=\"1064 syntax error\">"));
        assert!(xml.contains("<skipped message="));
    }
}
