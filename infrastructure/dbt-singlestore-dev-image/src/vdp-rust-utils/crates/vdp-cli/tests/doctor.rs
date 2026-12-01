//! `vdp env doctor`: driver lookup, CA checks, the dbt profile check and an invalid `[dbt]` section; `vdp env show` CA lines.

use std::process::Command;

const VDP: &str = env!("CARGO_BIN_EXE_vdp");

#[test]
fn env_doctor_honours_vdp_adbc_driver() {
    let dir = tempfile::tempdir().unwrap();
    let driver = dir.path().join("custom_adbc.so");
    std::fs::write(&driver, b"").unwrap();

    let out = Command::new(VDP)
        .args(["--no-vault", "env", "doctor"])
        .current_dir(dir.path())
        .env("VDP_ADBC_DRIVER", &driver)
        .env_remove("VDP_CONFIG")
        .env_remove("VDP_PROJECT_DIR")
        .env_remove("DBT_DEPLOY_TARGET")
        .output()
        .unwrap();

    let stdout = String::from_utf8_lossy(&out.stdout);
    let expected = format!("ok   {:<22} {}", "singlestore driver", driver.display());
    assert!(
        stdout.lines().any(|line| line.trim_end() == expected),
        "expected `{expected}` in stdout:\n{stdout}\nstderr:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// CBT has two CA files: `env doctor` checks the Vault one (production) apart from the SingleStore one
/// (non-production), and `env show` prints it because it differs.
#[test]
fn env_doctor_and_show_name_cbt_s_own_vault_ca() {
    let dir = tempfile::tempdir().unwrap();
    let assets = dir.path().join("assets");
    std::fs::create_dir(&assets).unwrap();
    std::fs::write(assets.join("root_intermediate_nonprod.cert"), b"").unwrap();
    let config = dir.path().join("vdp.toml");
    std::fs::write(
        &config,
        format!("[core]\nassets_dir = {:?}\n", assets.display().to_string()),
    )
    .unwrap();
    let run = |env: &str, command: &str| {
        let out = Command::new(VDP)
            .args(["--no-vault", "--env", env, "--config"])
            .arg(&config)
            .args(["env", command])
            .current_dir(dir.path())
            .env_remove("VDP_CONFIG")
            .env_remove("VDP_PROJECT_DIR")
            .env_remove("DBT_DEPLOY_TARGET")
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    let has = |stdout: &str, line: String| {
        assert!(
            stdout.lines().any(|l| l.trim_end() == line),
            "expected `{line}` in stdout:\n{stdout}"
        );
    };
    let nonprod = assets.join("root_intermediate_nonprod.cert");
    let prod = assets.join("root_intermediate_prod.cert");

    let doctor = run("CBT", "doctor");
    has(
        &doctor,
        format!("ok   {:<22} {}", "ca certificate", nonprod.display()),
    );
    has(
        &doctor,
        format!("FAIL {:<22} {}", "vault ca certificate", prod.display()),
    );
    let show = run("CBT", "show");
    has(&show, format!("ca certificate  {}", nonprod.display()));
    has(
        &show,
        format!("vault ca        {}  (missing)", prod.display()),
    );
    has(
        &show,
        "vault           https://openbao.example.com".to_owned(),
    );

    std::fs::write(&prod, b"").unwrap();
    let doctor = run("CBT", "doctor");
    has(
        &doctor,
        format!("ok   {:<22} {}", "vault ca certificate", prod.display()),
    );

    // LDV: one CA for both, so `env show` prints no second line.
    let show = run("dev", "show");
    has(
        &show,
        "vault           https://openbao.ops.example.com".to_owned(),
    );
    assert!(
        !show.lines().any(|l| l.starts_with("vault ca")),
        "stdout:\n{show}"
    );
}

/// `vdp env doctor` in `dir` with `args` before the command; stdout and the exit code.
fn doctor(dir: &std::path::Path, args: &[&str]) -> (String, Option<i32>) {
    let out = Command::new(VDP)
        .arg("--no-vault")
        .args(args)
        .args(["env", "doctor"])
        .current_dir(dir)
        .env("HOME", dir)
        .env_remove("DBT_PROFILES_DIR")
        .env_remove("DBT_TARGET")
        .env_remove("VDP_CONFIG")
        .env_remove("VDP_PROJECT_DIR")
        .env_remove("DBT_DEPLOY_TARGET")
        .output()
        .unwrap();
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        out.status.code(),
    )
}

fn line<'a>(stdout: &'a str, name: &str) -> &'a str {
    stdout
        .lines()
        .find(|l| l.get(5..28).map(str::trim_end) == Some(name))
        .unwrap_or_else(|| panic!("no `{name}` line:\n{stdout}"))
}

/// The help promises a dbt profile check: profiles.yml found, its target defined. It reads, never connects.
#[test]
fn env_doctor_checks_the_dbt_profile() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("dbt_project.yml"),
        "name: demo\nprofile: p\n",
    )
    .unwrap();

    let (stdout, code) = doctor(dir.path(), &[]);
    let missing = line(&stdout, "dbt profile");
    assert!(
        missing.starts_with("FAIL") && missing.contains("profiles.yml"),
        "{stdout}"
    );
    assert_eq!(code, Some(1));

    let profiles = dir.path().join("profiles.yml");
    std::fs::write(
        &profiles,
        "p:\n  target: dev\n  outputs:\n    dev:\n      type: singlestore\n      host: h\n      user: u\n      database: d\n",
    )
    .unwrap();
    let (stdout, _) = doctor(dir.path(), &[]);
    assert_eq!(
        line(&stdout, "dbt profile").trim_end(),
        format!(
            "ok   {:<22} p, target dev ({})",
            "dbt profile",
            profiles.display()
        )
    );

    let (stdout, code) = doctor(dir.path(), &["--target", "nope"]);
    let unknown = line(&stdout, "dbt profile");
    assert!(
        unknown.starts_with("FAIL") && unknown.contains("nope"),
        "{stdout}"
    );
    assert_eq!(code, Some(1));
}

/// An invalid `[dbt]` section is a FAIL line; the checks after it still run and the exit code is 1, not 2.
#[test]
fn env_doctor_reports_an_invalid_dbt_section_and_runs_every_check() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("dbt_project.yml"), "name: demo\n").unwrap();
    std::fs::write(dir.path().join("vdp.toml"), "[dbt]\ngrammar = \"bogus\"\n").unwrap();
    let (stdout, code) = doctor(dir.path(), &[]);
    assert_eq!(code, Some(1), "{stdout}");
    let engine = line(&stdout, "dbt engine");
    assert!(
        engine.starts_with("FAIL") && engine.contains("bogus"),
        "{stdout}"
    );
    for later in [
        "experimental adapters",
        "dbt project",
        "dbt profile",
        "vault",
    ] {
        line(&stdout, later);
    }
}
