//! `vdp sql ...`

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use anyhow::Result;
use vdp_core::{Context, Outcome};
use vdp_db::SqlSession;

use crate::args::SqlCommand;
use crate::bootstrap;

fn csv_path(dir: &Path, file: &Path) -> PathBuf {
    let stem = file
        .file_stem()
        .map_or_else(|| "result".into(), |s| s.to_string_lossy().into_owned());
    dir.join(format!("{stem}.csv"))
}

/// The preview file of `sql run --dry-run` when `--preview-file` is not given:
/// `logs/preview/sql-run-<UTC time>.sql` below the project root, else below the current directory.
fn default_preview_file(ctx: &Context, now: SystemTime) -> PathBuf {
    let base = ctx
        .project_opt()
        .map_or_else(|| ctx.cwd().to_owned(), |project| project.root.clone());
    base.join("logs").join("preview").join(format!(
        "sql-run-{}.sql",
        crate::runtime::utc_file_stamp(now)
    ))
}

/// `sql run`: each file through the database session.
fn run(ctx: &Context, files: &[PathBuf], csv_dir: Option<&Path>, limit: usize) -> Result<()> {
    let session = ctx.service::<Arc<dyn SqlSession>>()?;
    for file in files {
        println!("== {}", file.display());
        let result = vdp_sql::run_file(session.as_ref(), file)?;
        print!("{}", vdp_sql::render(&result, limit));
        if let Some(dir) = csv_dir {
            let path = csv_path(dir, file);
            vdp_sql::save_csv(&result, &path)?;
            println!("saved {}", path.display());
        }
    }
    Ok(())
}

/// `sql run --dry-run`: every file is read first (a missing one stops the preview before the preview file exists),
/// then its statements go to the preview file through the same WRITE method a real run uses. Nothing connects, no
/// secret is read and no CSV file is written.
fn preview(files: &[PathBuf], csv_dir: Option<&Path>, preview_file: &Path) -> Result<()> {
    let scripts = files
        .iter()
        .map(|file| Ok((file, vdp_sql::read_sql_file(file)?)))
        .collect::<Result<Vec<_>>>()?;
    let preview = bootstrap::offline_preview(preview_file)?;
    for (file, sql) in scripts {
        let before = preview.statement_count();
        preview.run_script(&sql)?;
        println!("== {}", file.display());
        println!(
            "would run {} statement(s)",
            preview.statement_count() - before
        );
        if let Some(dir) = csv_dir {
            println!("would save {}", csv_path(dir, file).display());
        }
    }
    println!(
        "DRY RUN: {} statement(s) written to {}; nothing ran",
        preview.statement_count(),
        preview.path().display()
    );
    Ok(())
}

pub(super) fn sql(ctx: &Context, command: &SqlCommand) -> Result<Outcome> {
    match command {
        SqlCommand::Run {
            files,
            csv_dir,
            limit,
            dry_run,
            preview_file,
        } => {
            if *dry_run {
                let path = preview_file.as_ref().map_or_else(
                    || default_preview_file(ctx, SystemTime::now()),
                    |file| ctx.cwd().join(file),
                );
                preview(files, csv_dir.as_deref(), &path)?;
            } else {
                run(ctx, files, csv_dir.as_deref(), *limit)?;
            }
        }
        SqlCommand::Export { table, out } => {
            let session = ctx.service::<Arc<dyn SqlSession>>()?;
            let result = vdp_sql::export_table(session.as_ref(), table)?;
            let path = out.clone().unwrap_or_else(|| {
                PathBuf::from("data").join(format!("{}.csv", table.replace('.', "_")))
            });
            vdp_sql::save_csv(&result, &path)?;
            println!("saved {} rows to {}", result.rows.len(), path.display());
        }
    }
    Ok(Outcome::Success)
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use vdp_core::Config;
    use vdp_db::{DbError, ResultSet, Row, SqlValue};

    use super::*;

    #[derive(Debug, Default)]
    struct FakeSqlSession {
        calls: Mutex<Vec<String>>,
    }

    impl FakeSqlSession {
        fn calls(&self) -> Vec<String> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl SqlSession for FakeSqlSession {
        fn execute(&self, sql: &str) -> Result<(), DbError> {
            self.calls.lock().unwrap().push(sql.to_owned());
            Ok(())
        }

        fn execute_with(&self, sql: &str, _params: &[SqlValue]) -> Result<(), DbError> {
            self.calls.lock().unwrap().push(sql.to_owned());
            Ok(())
        }

        fn query(&self, sql: &str, _params: &[SqlValue]) -> Result<Vec<Row>, DbError> {
            self.calls.lock().unwrap().push(sql.to_owned());
            Ok(Vec::new())
        }

        fn query_table(&self, sql: &str, _params: &[SqlValue]) -> Result<ResultSet, DbError> {
            self.calls.lock().unwrap().push(sql.to_owned());
            Ok(ResultSet {
                columns: vec!["n".into()],
                rows: vec![vec![SqlValue::Int(1)]],
            })
        }
    }

    /// A dry run writes the statements to the preview file, opens no session (none is provided) and writes no CSV;
    /// the real run sends the file to the session.
    #[test]
    fn sql_run_dry_run_writes_the_preview_file_and_skips_session_and_csv_writes() {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("query.sql");
        std::fs::write(&script, "SET x = 1;\nSELECT 1;\n").unwrap();
        let csv_out = dir.path().join("csv_out");
        let preview_file = dir.path().join("preview").join("run.sql");

        let bare_ctx = Context::builder(Config::default())
            .cwd(dir.path().to_path_buf())
            .build();
        let outcome = super::sql(
            &bare_ctx,
            &SqlCommand::Run {
                files: vec![script.clone()],
                csv_dir: Some(csv_out.clone()),
                limit: 50,
                dry_run: true,
                preview_file: Some(preview_file.clone()),
            },
        )
        .unwrap();
        assert_eq!(outcome, Outcome::Success);
        assert!(!csv_out.exists(), "dry-run must not create csv_dir");
        assert_eq!(
            std::fs::read_to_string(&preview_file).unwrap(),
            "SET x = 1;\nSELECT 1;\n"
        );

        let session = Arc::new(FakeSqlSession::default());
        let recorded_ctx = Context::builder(Config::default())
            .cwd(dir.path().to_path_buf())
            .provide_value(session.clone() as Arc<dyn SqlSession>)
            .build();
        let dry = super::sql(
            &recorded_ctx,
            &SqlCommand::Run {
                files: vec![script.clone()],
                csv_dir: Some(csv_out.clone()),
                limit: 50,
                dry_run: true,
                preview_file: None,
            },
        )
        .unwrap();
        assert_eq!(dry, Outcome::Success);
        assert_eq!(session.calls(), Vec::<String>::new());
        assert!(!csv_out.exists());
        let previews: Vec<_> = std::fs::read_dir(dir.path().join("logs/preview"))
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(previews.len(), 1, "{previews:?}");
        assert!(
            previews[0].starts_with("sql-run-") && previews[0].ends_with("Z.sql"),
            "{previews:?}"
        );

        let live = super::sql(
            &recorded_ctx,
            &SqlCommand::Run {
                files: vec![script],
                csv_dir: Some(csv_out.clone()),
                limit: 50,
                dry_run: false,
                preview_file: None,
            },
        )
        .unwrap();
        assert_eq!(live, Outcome::Success);
        assert_eq!(session.calls(), ["SET x = 1;\nSELECT 1;\n"]);
        assert!(csv_out.join("query.csv").is_file());
    }

    #[test]
    fn the_default_preview_file_is_below_the_project_else_the_current_directory() {
        let dir = tempfile::tempdir().unwrap();
        let now = std::time::UNIX_EPOCH;
        let ctx = Context::builder(Config::default())
            .cwd(dir.path().to_path_buf())
            .build();
        assert_eq!(
            default_preview_file(&ctx, now),
            dir.path().join("logs/preview/sql-run-19700101T000000Z.sql")
        );
        let project = dir.path().join("project");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(project.join("dbt_project.yml"), "name: p\n").unwrap();
        let ctx = Context::builder(Config::default())
            .cwd(dir.path().to_path_buf())
            .project(Some(vdp_core::ProjectLayout::at(&project)))
            .build();
        assert_eq!(
            default_preview_file(&ctx, now),
            project.join("logs/preview/sql-run-19700101T000000Z.sql")
        );
    }
}
