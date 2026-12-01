//! CLI `--dry-run` preview tests for `sql run`: the statements go to a preview file, nothing connects.
#![cfg(feature = "sql")]

use std::process::Command;

const VDP: &str = env!("CARGO_BIN_EXE_vdp");

/// `sql run --dry-run` writes the statements to the preview file, prints how many and where, and touches nothing
/// else: no connection (none is configured here), no secrets (`--no-vault` aside, none are read), no CSV directory.
#[test]
fn sql_run_dry_run_writes_the_statements_to_the_preview_file_and_skips_side_effects() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("check.sql");
    std::fs::write(&script, "SET x = 1;\nSELECT 42;\n").unwrap();
    let csv_dir = dir.path().join("out_csv");
    let preview = dir.path().join("preview/check.sql");

    let sql_out = Command::new(VDP)
        .args([
            "--no-vault",
            "sql",
            "run",
            script.to_str().unwrap(),
            "--csv-dir",
            csv_dir.to_str().unwrap(),
            "--dry-run",
            "--preview-file",
            preview.to_str().unwrap(),
        ])
        .current_dir(dir.path())
        .env_remove("VDP_CONFIG")
        .env_remove("VDP_PROJECT_DIR")
        .env_remove("DBT_DEPLOY_TARGET")
        .output()
        .unwrap();
    assert!(
        sql_out.status.success(),
        "sql run --dry-run failed: {}",
        String::from_utf8_lossy(&sql_out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&sql_out.stdout),
        format!(
            "== {}\nwould run 2 statement(s)\nwould save {}\nDRY RUN: 2 statement(s) written to {}; nothing ran\n",
            script.display(),
            csv_dir.join("check.csv").display(),
            preview.display()
        )
    );
    assert_eq!(
        std::fs::read_to_string(&preview).unwrap(),
        "SET x = 1;\nSELECT 42;\n"
    );
    assert!(!csv_dir.exists(), "dry-run must not create csv_dir");
}

/// Without --preview-file the preview goes to `logs/preview/sql-run-<UTC time>.sql` below the current directory
/// (no dbt project here).
#[test]
fn sql_run_dry_run_has_a_default_preview_file() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("q.sql"), "SELECT 1").unwrap();
    let out = Command::new(VDP)
        .args(["--no-vault", "sql", "run", "q.sql", "--dry-run"])
        .current_dir(dir.path())
        .env_remove("VDP_CONFIG")
        .env_remove("VDP_PROJECT_DIR")
        .env_remove("DBT_DEPLOY_TARGET")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let files: Vec<_> = std::fs::read_dir(dir.path().join("logs/preview"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(files.len(), 1, "{files:?}");
    assert_eq!(std::fs::read_to_string(&files[0]).unwrap(), "SELECT 1;\n");
    assert!(
        String::from_utf8_lossy(&out.stdout).contains(&format!(
            "DRY RUN: 1 statement(s) written to {}",
            files[0].display()
        )),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
}

#[test]
fn sql_run_missing_file_prints_path_and_cause_once() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("missing.sql");
    let os_cause = std::fs::read_to_string(&missing).unwrap_err().to_string();

    let out = Command::new(VDP)
        .args(["--no-vault", "sql", "run", "missing.sql", "--dry-run"])
        .current_dir(dir.path())
        .env_remove("VDP_CONFIG")
        .env_remove("VDP_PROJECT_DIR")
        .env_remove("DBT_DEPLOY_TARGET")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        format!("vdp: error: missing.sql: {os_cause}\n")
    );
}
