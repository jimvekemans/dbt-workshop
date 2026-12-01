//! `vdp dbt ...` and the `dbt` link hand dbt every argument after the command exactly as typed: a stand-in engine
//! (`$VDP_DBT_BIN`) prints the arguments it received, one per line.
#![cfg(unix)]

use std::os::unix::fs::{PermissionsExt as _, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;

const VDP: &str = env!("CARGO_BIN_EXE_vdp");

/// A directory with the stand-in engine and a `vdp.toml` that uses the embedded grammar (the stand-in has none).
struct Setup {
    dir: tempfile::TempDir,
    engine: PathBuf,
    config: PathBuf,
}

impl Setup {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let engine = dir.path().join("fake-dbt");
        std::fs::write(
            &engine,
            "#!/bin/sh\nfor a in \"$@\"; do printf '%s\\n' \"$a\"; done\n",
        )
        .unwrap();
        std::fs::set_permissions(&engine, std::fs::Permissions::from_mode(0o755)).unwrap();
        let config = dir.path().join("vdp.toml");
        std::fs::write(&config, "[dbt]\ngrammar = \"embedded\"\n").unwrap();
        Self {
            dir,
            engine,
            config,
        }
    }

    /// Runs `program` with `args`: the exit code and the lines the engine printed.
    fn run(&self, program: &Path, args: &[&str]) -> (Option<i32>, Vec<String>) {
        let out = Command::new(program)
            .args(args)
            .current_dir(self.dir.path())
            .env("VDP_DBT_BIN", &self.engine)
            .env("VDP_CONFIG", &self.config)
            .env("VDP_NO_VAULT", "1")
            .env_remove("VDP_PROJECT_DIR")
            .env_remove("DBT_DEPLOY_TARGET")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let lines = String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(str::to_owned)
            .collect();
        (out.status.code(), lines)
    }
}

#[test]
fn options_after_dbt_reach_dbt_as_typed() {
    let setup = Setup::new();
    let vdp = Path::new(VDP);
    for (args, expected) in [
        (
            &["dbt", "--target", "prd", "build", "-s", "my_model"][..],
            &["--target", "prd", "build", "-s", "my_model"][..],
        ),
        (
            &["dbt", "-q", "build", "-s", "m"],
            &["-q", "build", "-s", "m"],
        ),
        (
            &["dbt", "--project-dir", ".", "build", "-s", "m"],
            &["--project-dir", ".", "build", "-s", "m"],
        ),
        (
            &["--env", "prd", "dbt", "--target", "prd", "build", "-s", "m"],
            &["--target", "prd", "build", "-s", "m"],
        ),
        (
            &["dbt", "build", "--target", "prd", "-s", "m"],
            &["build", "--target", "prd", "-s", "m"],
        ),
    ] {
        let (code, lines) = setup.run(vdp, args);
        assert_eq!(code, Some(0), "{args:?}");
        assert_eq!(lines, expected, "{args:?}");
    }
}

/// The `dbt` link (a link to `vdp` named `dbt`) gives dbt all its arguments, as before.
#[test]
fn the_dbt_link_passes_every_argument_on() {
    let setup = Setup::new();
    let link_dir = setup.dir.path().join("link");
    std::fs::create_dir_all(&link_dir).unwrap();
    let link = link_dir.join("dbt");
    symlink(VDP, &link).unwrap();
    let (code, lines) = setup.run(&link, &["--target", "prd", "build", "-s", "my_model"]);
    assert_eq!(code, Some(0));
    assert_eq!(lines, ["--target", "prd", "build", "-s", "my_model"]);
}
