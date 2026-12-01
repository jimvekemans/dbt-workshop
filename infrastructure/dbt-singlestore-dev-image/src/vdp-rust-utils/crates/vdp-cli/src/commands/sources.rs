//! `vdp sources ...`

use std::path::Path;
use std::sync::Arc;

use anyhow::{Context as _, Result, bail};
use vdp_core::{BatchOutcome, Context, Outcome};
use vdp_db::SqlSession;
use vdp_dbt::artifacts::Manifest;
use vdp_dbt::{DbtProject, missing_sources};
use vdp_sources::rewrite::{RefreshOptions, Refreshed, TrimOptions, Trimmed};
use vdp_sources::{
    AddFailure, AddOptions, AddOutcome, AddRequest, AddSuccess, DiskFiles, PreviewFiles, RunMode,
    SourceFiles, SourcesSettings, SqlCatalog,
};

use super::common::{LogFormat, parse, print_dbt_errors, relative};
use crate::args::SourcesCommand;

/// Whether `sources add` also adds the tables `dbt parse` reports as undefined sources (`--missing`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UndefinedSources {
    Add,
    Ignore,
}

/// Whether `sources rewrite` trims the regenerated files to the referenced tables (not with `--no-trim`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Trim {
    ToReferenced,
    Skip,
}

pub(super) fn run(ctx: &Context, command: &SourcesCommand) -> Result<Outcome> {
    let settings: SourcesSettings = ctx.config().section(SourcesSettings::SECTION)?;
    // The file adapter is chosen once: a dry run records the changes, a real run writes them.
    let preview = PreviewFiles::new();
    let dry_run = match command {
        SourcesCommand::Add { dry_run, .. } | SourcesCommand::Rewrite { dry_run, .. } => *dry_run,
    };
    let files: &dyn SourceFiles = if dry_run { &preview } else { &DiskFiles };
    match command {
        SourcesCommand::Add {
            tables, missing, ..
        } => {
            let undefined = if *missing {
                UndefinedSources::Add
            } else {
                UndefinedSources::Ignore
            };
            add(ctx, &settings, tables, undefined, files)
        }
        SourcesCommand::Rewrite {
            databases, no_trim, ..
        } => {
            let trim = if *no_trim {
                Trim::Skip
            } else {
                Trim::ToReferenced
            };
            rewrite(
                ctx,
                &settings,
                databases.as_deref().unwrap_or(&settings.databases),
                trim,
                files,
            )
        }
    }
}

fn catalog(ctx: &Context, settings: &SourcesSettings) -> Result<SqlCatalog> {
    let session = ctx.service::<Arc<dyn SqlSession>>()?;
    Ok(SqlCatalog::new(session, settings.column_order))
}

fn undefined(done: &vdp_dbt::Completed) -> Vec<AddRequest> {
    let text = format!(
        "{}\n{}",
        done.stdout_text(),
        String::from_utf8_lossy(&done.stderr)
    );
    missing_sources(&text)
        .into_iter()
        .map(|m| AddRequest {
            source: m.source,
            table: m.table,
        })
        .collect()
}

/// A line of a command's report: results on stdout, failures on stderr.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Line {
    Out(String),
    Err(String),
}

impl Line {
    fn print(&self) {
        match self {
            Self::Out(line) => println!("{line}"),
            Self::Err(line) => eprintln!("{line}"),
        }
    }
}

/// What `sources add` says about one table, worded for `mode` (`None` for a skipped request, which `add` never makes).
fn add_line(
    root: &Path,
    request: &AddRequest,
    outcome: &AddOutcome,
    mode: RunMode,
) -> Option<Line> {
    let preview = mode.is_preview();
    let line = match outcome {
        BatchOutcome::Succeeded(AddSuccess::Added { file, columns }) => Line::Out(format!(
            "{} {request} ({columns} columns) to {}",
            if preview { "would add" } else { "added" },
            relative(root, file)
        )),
        BatchOutcome::Succeeded(AddSuccess::Refreshed { file }) => Line::Out(format!(
            "{} the columns of {request} in {}",
            if preview {
                "would refresh"
            } else {
                "refreshed"
            },
            relative(root, file)
        )),
        BatchOutcome::Succeeded(AddSuccess::AlreadyDeclared { file }) => Line::Out(format!(
            "{request} is already declared in {}",
            relative(root, file)
        )),
        BatchOutcome::Failed(AddFailure::NotInDatabase {
            database,
            suggestions,
        }) => {
            let hint = if suggestions.is_empty() {
                String::new()
            } else {
                format!("; did you mean {}?", suggestions.join(", "))
            };
            Line::Err(format!(
                "error: database `{database}` has no table `{}`{hint}",
                request.table
            ))
        }
        BatchOutcome::Failed(AddFailure::Unsupported { file, reason }) => Line::Err(format!(
            "error: {request}: {} ({reason})",
            relative(root, file)
        )),
        BatchOutcome::Skipped { .. } => return None,
    };
    Some(line)
}

fn add(
    ctx: &Context,
    settings: &SourcesSettings,
    tables: &[String],
    undefined_sources: UndefinedSources,
    files: &dyn SourceFiles,
) -> Result<Outcome> {
    let project = ctx.service::<Arc<DbtProject>>()?;
    let mut requests = tables
        .iter()
        .map(|t| AddRequest::parse(t))
        .collect::<Result<Vec<_>, _>>()?;
    if undefined_sources == UndefinedSources::Add {
        let done = parse(ctx, &project, LogFormat::Json)?;
        let found = undefined(&done);
        if found.is_empty() {
            if done.success() {
                println!("dbt reports no undefined sources");
            } else {
                print_dbt_errors(&done);
                bail!("dbt parse failed, but not because of undefined sources");
            }
        }
        for request in found {
            if !requests.contains(&request) {
                println!("dbt reports undefined source {request}");
                requests.push(request);
            }
        }
    }
    if requests.is_empty() {
        if undefined_sources == UndefinedSources::Add {
            return Ok(Outcome::Success);
        }
        bail!("nothing to add: give database.table arguments or --missing");
    }

    let catalog = catalog(ctx, settings)?;
    let report = vdp_sources::add(AddOptions {
        project_root: &project.root,
        model_paths: &project.model_paths,
        settings,
        catalog: &catalog,
        requests: &requests,
        files,
    })?;
    for record in &report {
        if let Some(line) = add_line(
            &project.root,
            &record.key,
            &record.outcome,
            files.run_mode(),
        ) {
            line.print();
        }
    }
    let mut ok = !report.has_failures();
    if undefined_sources == UndefinedSources::Add
        && !files.run_mode().is_preview()
        && report
            .succeeded()
            .any(|(_, success)| matches!(success, AddSuccess::Added { .. }))
    {
        let done = parse(ctx, &project, LogFormat::Json)?;
        let still = undefined(&done);
        if still.is_empty() {
            println!("dbt parse: no undefined sources left");
        } else {
            ok = false;
            let names: Vec<String> = still.iter().map(ToString::to_string).collect();
            eprintln!("dbt still reports undefined sources: {}", names.join(", "));
        }
    }
    Ok(Outcome::from_success(ok))
}

fn format_refreshed(root: &Path, entry: &Refreshed, mode: RunMode) -> String {
    match entry {
        Refreshed::Written {
            database,
            file,
            tables,
            status,
        } if mode.is_preview() => format!(
            "{database}: would write {tables} tables into {} ({})",
            relative(root, file),
            status.as_str()
        ),
        Refreshed::Written {
            database,
            file,
            tables,
            ..
        } => format!("{database}: {tables} tables into {}", relative(root, file)),
        Refreshed::SkippedHandWritten { database, file } => format!(
            "{database}: skipped, declared by hand in {}",
            relative(root, file)
        ),
        Refreshed::Empty { database } => format!("{database}: no tables (does it exist?)"),
    }
}

fn format_trimmed(root: &Path, entry: &Trimmed, mode: RunMode) -> String {
    let rel = |file: &Path| relative(root, file);
    let preview = mode.is_preview();
    match entry {
        Trimmed::Kept { file, tables } => format!(
            "{} {tables} referenced tables in {}",
            if preview { "would keep" } else { "kept" },
            rel(file)
        ),
        Trimmed::Deleted { file } => format!(
            "{} {} (nothing referenced)",
            if preview { "would delete" } else { "deleted" },
            rel(file)
        ),
    }
}

fn rewrite(
    ctx: &Context,
    settings: &SourcesSettings,
    databases: &[String],
    trim: Trim,
    files: &dyn SourceFiles,
) -> Result<Outcome> {
    let project = ctx.service::<Arc<DbtProject>>()?;
    let catalog = catalog(ctx, settings)?;
    let mode = files.run_mode();
    let report = vdp_sources::rewrite::refresh(RefreshOptions {
        project_root: &project.root,
        model_paths: &project.model_paths,
        settings,
        catalog: &catalog,
        databases,
        files,
    })?;
    for entry in &report {
        println!("{}", format_refreshed(&project.root, entry, mode));
    }
    if mode.is_preview() {
        // The trim reads the manifest of the regenerated files, which a preview did not write.
        if trim == Trim::ToReferenced {
            println!("dry-run: skipping dbt parse; trim happens on the real run");
        }
        return Ok(Outcome::Success);
    }
    if trim == Trim::Skip {
        return Ok(Outcome::Success);
    }
    let done = parse(ctx, &project, LogFormat::Text)?;
    if !done.success() {
        print_dbt_errors(&done);
        bail!("dbt parse failed; the regenerated files are kept untrimmed");
    }
    let manifest = Manifest::load(&project.manifest_path()).context("reading the manifest")?;
    for entry in vdp_sources::rewrite::trim(TrimOptions {
        project_root: &project.root,
        settings,
        manifest: &manifest,
        databases,
        files,
    })? {
        println!("{}", format_trimmed(&project.root, &entry, mode));
    }
    Ok(Outcome::Success)
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    use vdp_core::Config;
    use vdp_db::{DbError, Row, SqlSession, SqlValue};
    use vdp_dbt::{Completed, DbtEngine, DbtError, DbtProject, Invocation};

    use super::*;
    use crate::bootstrap::DbtSelection;

    #[derive(Debug, Default)]
    struct FakeCatalogSession {
        queries: Mutex<Vec<String>>,
    }

    impl SqlSession for FakeCatalogSession {
        fn execute(&self, _sql: &str) -> std::result::Result<(), DbError> {
            Ok(())
        }

        fn execute_with(
            &self,
            _sql: &str,
            _params: &[SqlValue],
        ) -> std::result::Result<(), DbError> {
            Ok(())
        }

        fn query(&self, _sql: &str, params: &[SqlValue]) -> std::result::Result<Vec<Row>, DbError> {
            let db = params.first().and_then(SqlValue::as_text).unwrap_or("");
            self.queries.lock().unwrap().push(db.to_owned());
            let rows = match db {
                "fresh_db" => vec![vec![SqlValue::from("tbl_fresh"), SqlValue::from("id")]],
                "changed_db" => vec![
                    vec![SqlValue::from("tbl_old"), SqlValue::from("id")],
                    vec![SqlValue::from("tbl_new"), SqlValue::from("id")],
                ],
                "dev_landing" => vec![
                    vec![SqlValue::from("tbl_a"), SqlValue::from("id")],
                    vec![SqlValue::from("tbl_b"), SqlValue::from("id")],
                ],
                _ => Vec::new(),
            };
            Ok(rows)
        }
    }

    #[derive(Debug)]
    struct FakeDbtEngine {
        binary: PathBuf,
        invocations: Mutex<Vec<Vec<std::ffi::OsString>>>,
    }

    impl FakeDbtEngine {
        fn new(binary: PathBuf) -> Self {
            Self {
                binary,
                invocations: Mutex::new(Vec::new()),
            }
        }

        fn calls(&self) -> Vec<Vec<std::ffi::OsString>> {
            self.invocations
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone()
        }
    }

    impl DbtEngine for FakeDbtEngine {
        fn binary(&self) -> &Path {
            &self.binary
        }

        fn invoke(&self, invocation: &Invocation) -> std::result::Result<Completed, DbtError> {
            self.invocations
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(invocation.args.clone());
            Ok(Completed {
                code: Some(0),
                signal: None,
                stdout: Vec::new(),
                stderr: Vec::new(),
            })
        }
    }

    const LANDING_SEED: &str = "version: 2\nsources:\n  - name: dev_landing\n    database: dev_landing\n    schema: dev_landing\n    tables:\n      - name: tbl_a\n        columns:\n          - name: id\n      - name: tbl_b\n        columns:\n          - name: id\n";
    const CHANGED_SEED: &str = "version: 2\nsources:\n  - name: changed_db\n    database: changed_db\n    schema: changed_db\n    tables:\n      - name: tbl_old\n        columns:\n          - name: id\n";

    fn seed_rewrite_ctx(root: &Path) -> (Context, Arc<FakeDbtEngine>, [PathBuf; 3]) {
        std::fs::write(root.join("dbt_project.yml"), "name: demo\n").unwrap();
        std::fs::create_dir_all(root.join("models/sources")).unwrap();
        std::fs::create_dir_all(root.join("target")).unwrap();

        let fresh_file = root.join("models/sources/sources_fresh_db.yml");
        let changed_file = root.join("models/sources/sources_changed_db.yml");
        let landing_file = root.join("models/sources/sources_dev_landing.yml");
        std::fs::write(&changed_file, CHANGED_SEED).unwrap();
        std::fs::write(&landing_file, LANDING_SEED).unwrap();

        std::fs::write(
            root.join("target/manifest.json"),
            r#"{
              "nodes": {
                "model.p.m": {
                  "unique_id": "model.p.m",
                  "resource_type": "model",
                  "name": "m",
                  "database": "db1",
                  "depends_on": {"nodes": ["source.p.dev_landing.tbl_a"]}
                }
              },
              "sources": {
                "source.p.dev_landing.tbl_a": {
                  "unique_id": "source.p.dev_landing.tbl_a",
                  "source_name": "dev_landing",
                  "name": "tbl_a",
                  "database": "dev_landing"
                }
              }
            }"#,
        )
        .unwrap();

        let project = Arc::new(DbtProject::load(root).unwrap());
        let fake_dbt = Arc::new(FakeDbtEngine::new(root.join("dbt")));
        let engine: Arc<dyn DbtEngine> = fake_dbt.clone();
        let session: Arc<dyn SqlSession> = Arc::new(FakeCatalogSession::default());
        let ctx = Context::builder(Config::default())
            .provide_value(project)
            .provide_value(engine)
            .provide_value(session)
            .provide_value(DbtSelection::default())
            .build();
        (ctx, fake_dbt, [fresh_file, changed_file, landing_file])
    }

    #[test]
    fn sources_rewrite_dry_run_diffs_in_memory_and_skips_dbt_parse() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let (ctx, fake_dbt, [fresh_file, changed_file, landing_file]) = seed_rewrite_ctx(root);

        let dbs = vec![
            "fresh_db".to_owned(),
            "changed_db".to_owned(),
            "dev_landing".to_owned(),
        ];
        let dry = run(
            &ctx,
            &SourcesCommand::Rewrite {
                databases: Some(dbs.clone()),
                no_trim: false,
                dry_run: true,
            },
        )
        .unwrap();
        assert_eq!(dry, Outcome::Success);
        assert!(
            fake_dbt.calls().is_empty(),
            "sources rewrite --dry-run invoked dbt: {:?}",
            fake_dbt.calls()
        );
        assert!(!fresh_file.exists(), "created file was written in dry-run");
        assert_eq!(
            std::fs::read(&changed_file).unwrap(),
            CHANGED_SEED.as_bytes()
        );
        assert_eq!(
            std::fs::read(&landing_file).unwrap(),
            LANDING_SEED.as_bytes()
        );

        let project = ctx.service::<Arc<DbtProject>>().unwrap();
        let settings: SourcesSettings = ctx.config().section(SourcesSettings::SECTION).unwrap();
        let cat = catalog(&ctx, &settings).unwrap();
        let report = vdp_sources::rewrite::refresh(RefreshOptions {
            project_root: &project.root,
            model_paths: &project.model_paths,
            settings: &settings,
            catalog: &cat,
            databases: &dbs,
            files: &PreviewFiles::new(),
        })
        .unwrap();
        let lines: Vec<String> = report
            .iter()
            .map(|e| format_refreshed(root, e, RunMode::Preview))
            .collect();
        assert_eq!(
            lines,
            vec![
                "fresh_db: would write 1 tables into models/sources/sources_fresh_db.yml (created)",
                "changed_db: would write 2 tables into models/sources/sources_changed_db.yml (changed)",
                "dev_landing: would write 2 tables into models/sources/sources_dev_landing.yml (unchanged)",
            ]
        );
        let kept = Trimmed::Kept {
            file: landing_file.clone(),
            tables: 1,
        };
        assert_eq!(
            format_trimmed(root, &kept, RunMode::Apply),
            "kept 1 referenced tables in models/sources/sources_dev_landing.yml"
        );
        assert_eq!(
            format_trimmed(root, &kept, RunMode::Preview),
            "would keep 1 referenced tables in models/sources/sources_dev_landing.yml"
        );
        assert_eq!(
            format_trimmed(
                root,
                &Trimmed::Deleted {
                    file: landing_file.clone()
                },
                RunMode::Preview
            ),
            "would delete models/sources/sources_dev_landing.yml (nothing referenced)"
        );

        let live = run(
            &ctx,
            &SourcesCommand::Rewrite {
                databases: Some(dbs),
                no_trim: false,
                dry_run: false,
            },
        )
        .unwrap();
        assert_eq!(live, Outcome::Success);
        assert_eq!(fake_dbt.calls().len(), 1);
        let updated_landing = std::fs::read_to_string(&landing_file).unwrap();
        assert!(updated_landing.contains("- name: tbl_a"));
        assert!(!updated_landing.contains("- name: tbl_b"));
        assert!(!changed_file.exists());
    }

    /// Under a dry run every line says what would happen (a refresh used to read "refreshed"), and failures are
    /// lines for stderr.
    #[test]
    fn sources_add_lines_follow_the_run_mode_and_failures_go_to_stderr() {
        let root = Path::new("/p");
        let file = root.join("models/sources/sources_db.yml");
        let request = AddRequest::parse("db.orders").unwrap();
        let refreshed = BatchOutcome::Succeeded(AddSuccess::Refreshed { file: file.clone() });
        assert_eq!(
            add_line(root, &request, &refreshed, RunMode::Preview),
            Some(Line::Out(
                "would refresh the columns of db.orders in models/sources/sources_db.yml".into()
            ))
        );
        assert_eq!(
            add_line(root, &request, &refreshed, RunMode::Apply),
            Some(Line::Out(
                "refreshed the columns of db.orders in models/sources/sources_db.yml".into()
            ))
        );
        let added = BatchOutcome::Succeeded(AddSuccess::Added {
            file: file.clone(),
            columns: 3,
        });
        assert_eq!(
            add_line(root, &request, &added, RunMode::Preview),
            Some(Line::Out(
                "would add db.orders (3 columns) to models/sources/sources_db.yml".into()
            ))
        );
        let missing = BatchOutcome::Failed(AddFailure::NotInDatabase {
            database: "db".into(),
            suggestions: vec!["order".into()],
        });
        assert_eq!(
            add_line(root, &request, &missing, RunMode::Apply),
            Some(Line::Err(
                "error: database `db` has no table `orders`; did you mean order?".into()
            ))
        );
    }
}
