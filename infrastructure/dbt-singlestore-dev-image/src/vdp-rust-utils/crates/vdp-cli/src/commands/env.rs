use std::sync::Arc;

use anyhow::Result;
use vdp_core::{Context, Outcome};

use vdp_dbt::profile::ResolvedTarget;

use crate::args::EnvCommand;
use crate::bootstrap::{ResolvedSecrets, VaultStatus};

pub(super) fn run(ctx: &Context, command: &EnvCommand) -> Result<Outcome> {
    match command {
        EnvCommand::Show => show(ctx),
        EnvCommand::Doctor => Ok(doctor(ctx)),
    }
}

fn show(ctx: &Context) -> Result<Outcome> {
    let settings = ctx.config().environment(ctx.environment());
    println!("environment     {}", ctx.environment());
    match ctx.project_opt() {
        Some(project) => println!("project         {}", project.root.display()),
        None => println!("project         (none found from {})", ctx.cwd().display()),
    }
    println!("configuration   {}", ctx.config().origins().join(" + "));
    let ca = ctx.ca_certificate();
    match &ca {
        Some(ca) => println!("ca certificate  {}{}", ca.display(), missing(ca)),
        None => println!("ca certificate  none configured"),
    }
    // Only when Vault has a CA of its own (CBT): otherwise the line above is the Vault CA too.
    let vault_ca = ctx.vault_ca_certificate();
    if vault_ca != ca {
        match &vault_ca {
            Some(path) => println!("vault ca        {}{}", path.display(), missing(path)),
            None => println!("vault ca        none configured"),
        }
    }
    println!("vault           {}", settings.vault_url);

    let secrets = ctx.service::<Arc<ResolvedSecrets>>()?;
    match &secrets.vault {
        VaultStatus::Read(paths) => println!("vault status    read {}", paths.join(", ")),
        VaultStatus::Skipped(reason) => println!("vault status    skipped: {reason}"),
        VaultStatus::Unavailable(reason) => println!("vault status    unavailable: {reason}"),
    }
    println!(
        "secret sources  {}",
        secrets.chain.provider_names().join(" > ")
    );
    for key in vdp_secrets::SecretProvider::keys(secrets.as_ref()) {
        let source = secrets.chain.source_of(&key).unwrap_or_default();
        println!("  {key:<32} from {source}");
    }
    Ok(Outcome::Success)
}

struct Check {
    ok: bool,
    name: &'static str,
    detail: String,
}

fn check(ok: bool, name: &'static str, detail: impl Into<String>) -> Check {
    Check {
        ok,
        name,
        detail: detail.into(),
    }
}

/// `  (missing)` when `path` is not a file, for `env show`.
fn missing(path: &std::path::Path) -> &'static str {
    if path.is_file() { "" } else { "  (missing)" }
}

/// The environment's CA certificate exists; an empty `ca_certificate` (no TLS) needs none. It is the SingleStore CA,
/// and the Vault CA too unless `vault_ca_certificate` is set ([`vault_ca_check`]).
fn ca_check(ctx: &Context) -> Check {
    match ctx.ca_certificate() {
        Some(ca) => check(ca.is_file(), "ca certificate", ca.display().to_string()),
        None => check(
            true,
            "ca certificate",
            format!(
                "none configured ([environments.{}].ca_certificate is empty)",
                ctx.environment()
            ),
        ),
    }
}

/// The environment's own Vault CA certificate exists when `vault_ca_certificate` is set (CBT); empty means the
/// `ca certificate` above, which that check covers.
fn vault_ca_check(ctx: &Context) -> Check {
    let settings = ctx.config().environment(ctx.environment());
    match ctx.vault_ca_certificate() {
        Some(ca) if !settings.vault_ca_certificate.trim().is_empty() => check(
            ca.is_file(),
            "vault ca certificate",
            ca.display().to_string(),
        ),
        _ => check(
            true,
            "vault ca certificate",
            format!(
                "the ca certificate ([environments.{}].vault_ca_certificate is empty)",
                ctx.environment()
            ),
        ),
    }
}

/// Checks the SingleStore ADBC driver via [`crate::bootstrap::adbc_driver`].
fn driver_check(ctx: &Context) -> Check {
    match crate::bootstrap::adbc_driver(ctx) {
        vdp_db::DriverSource::File(path) => check(
            path.is_file(),
            "singlestore driver",
            path.display().to_string(),
        ),
        vdp_db::DriverSource::System => check(
            false,
            "singlestore driver",
            "lib/dbt/libadbc_driver_singlestore.so not found above the engine binary",
        ),
    }
}

/// The dbt profile the toolkit's connections use: profiles.yml found and readable, the target defined, the connection
/// settings complete. It resolves the profile ([`ResolvedTarget`], which reads the secrets) and does not connect.
fn profile_check(ctx: &Context) -> Check {
    match ctx.service::<Arc<ResolvedTarget>>() {
        Ok(target) => check(
            true,
            "dbt profile",
            format!(
                "{}, target {} ({})",
                target.profile,
                target.target,
                target.profiles_file.display()
            ),
        ),
        Err(error) => check(false, "dbt profile", vdp_core::display_chain(&error)),
    }
}

fn doctor(ctx: &Context) -> Outcome {
    let mut checks = Vec::new();
    // An invalid [dbt] section is a FAIL line (through the engine check), not a stop: every other check still runs.
    let dbt_settings = ctx
        .config()
        .section::<vdp_dbt::DbtSettings>(vdp_dbt::DbtSettings::SECTION);
    match super::dbt::engine_binary(ctx.config()) {
        Ok(binary) => {
            let version = std::process::Command::new(&binary)
                .arg("--version")
                .output()
                .ok()
                .filter(|o| o.status.success())
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned());
            checks.push(check(
                version.is_some(),
                "dbt engine",
                format!(
                    "{} ({})",
                    binary.display(),
                    version.as_deref().unwrap_or("does not run")
                ),
            ));
            let embedded = vdp_dbt::Grammar::embedded();
            if let Some(version) = &version {
                checks.push(check(
                    true,
                    "argument grammar",
                    if *version == embedded.dbt_version {
                        format!("matches the embedded copy ({version})")
                    } else {
                        format!(
                            "derived from the engine; embedded copy is for {}",
                            embedded.dbt_version
                        )
                    },
                ));
            }
        }
        Err(error) => checks.push(check(
            false,
            "dbt engine",
            vdp_core::display_chain(error.as_ref()),
        )),
    }
    checks.push(driver_check(ctx));
    let experimental = std::env::var_os("DBT_ALLOW_EXPERIMENTAL_ADAPTERS").is_some()
        || dbt_settings
            .as_ref()
            .is_ok_and(|settings| settings.env.contains_key("DBT_ALLOW_EXPERIMENTAL_ADAPTERS"));
    checks.push(check(
        experimental,
        "experimental adapters",
        "DBT_ALLOW_EXPERIMENTAL_ADAPTERS (the SingleStore adapter is experimental in dbt v2)",
    ));
    checks.push(ca_check(ctx));
    checks.push(vault_ca_check(ctx));
    match ctx.project_opt() {
        Some(project) => {
            checks.push(check(
                true,
                "dbt project",
                project.root.display().to_string(),
            ));
        }
        None => checks.push(check(
            false,
            "dbt project",
            "no dbt_project.yml here or above",
        )),
    }
    checks.push(profile_check(ctx));
    match ctx.service::<Arc<ResolvedSecrets>>() {
        Ok(secrets) => {
            let (ok, detail) = match &secrets.vault {
                VaultStatus::Read(paths) => (true, format!("read {}", paths.join(", "))),
                VaultStatus::Skipped(reason) => (true, format!("skipped: {reason}")),
                VaultStatus::Unavailable(reason) => (false, reason.clone()),
            };
            checks.push(check(ok, "vault", detail));
        }
        Err(error) => checks.push(check(false, "vault", vdp_core::display_chain(&error))),
    }
    for c in &checks {
        println!(
            "{} {:<22} {}",
            if c.ok { "ok  " } else { "FAIL" },
            c.name,
            c.detail
        );
    }
    Outcome::from_success(checks.iter().all(|c| c.ok))
}

#[cfg(test)]
mod tests {
    use vdp_core::Config;

    use super::*;

    #[test]
    fn driver_check_honours_configured_adbc_driver() {
        let dir = tempfile::tempdir().unwrap();
        let driver = dir.path().join("driver.so");
        std::fs::write(&driver, b"").unwrap();
        let toml = format!("[core]\nadbc_driver = {:?}\n", driver.display().to_string());
        let config =
            Config::from_documents(vec![("test.toml".into(), toml.parse().unwrap())]).unwrap();
        let ctx = Context::builder(config)
            .cwd(dir.path().to_path_buf())
            .build();
        let result = driver_check(&ctx);
        assert!(result.ok, "{}", result.detail);
        assert_eq!(result.detail, driver.display().to_string());
    }

    /// CBT's Vault CA (the production one) is checked on its own; elsewhere the `ca certificate` check covers Vault.
    #[test]
    fn vault_ca_check_looks_for_the_vault_ca_when_one_is_configured() {
        let dir = tempfile::tempdir().unwrap();
        let toml = format!(
            "[core]\nassets_dir = {:?}\n",
            dir.path().display().to_string()
        );
        let config =
            Config::from_documents(vec![("test.toml".into(), toml.parse().unwrap())]).unwrap();
        let context = |env| {
            Context::builder(config.clone())
                .cwd(dir.path().to_path_buf())
                .environment(env)
                .build()
        };
        let prod = dir.path().join("root_intermediate_prod.cert");
        std::fs::write(dir.path().join("root_intermediate_nonprod.cert"), b"").unwrap();

        let cbt = context(vdp_core::Environment::CBT);
        assert!(ca_check(&cbt).ok, "the database CA exists");
        let result = vault_ca_check(&cbt);
        assert!(!result.ok, "the production CA is missing");
        assert_eq!(result.name, "vault ca certificate");
        assert_eq!(result.detail, prod.display().to_string());
        std::fs::write(&prod, b"").unwrap();
        let result = vault_ca_check(&cbt);
        assert!(result.ok, "{}", result.detail);
        assert_eq!(result.detail, prod.display().to_string());

        std::fs::remove_file(&prod).unwrap();
        let ldv = vault_ca_check(&context(vdp_core::Environment::LDV));
        assert!(ldv.ok, "{}", ldv.detail);
        assert_eq!(
            ldv.detail,
            "the ca certificate ([environments.LDV].vault_ca_certificate is empty)"
        );
    }
}
