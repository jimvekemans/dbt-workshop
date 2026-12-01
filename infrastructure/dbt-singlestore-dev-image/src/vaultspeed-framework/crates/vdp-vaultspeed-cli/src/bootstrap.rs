//! Infrastructure for VaultSpeed deployments: the framework checkout, its secrets, the SingleStore session and
//! the Airflow transport. The engine itself is wired by `vdp_vaultspeed::wiring`.

use std::path::Path;
use std::sync::Arc;

use anyhow::{Context as _, Result, bail};
use vdp_core::{Context, Environment};
use vdp_db::{AdbcSession, SqlSession};
use vdp_secrets::SecretProvider;
use vdp_ssh::{OpenSshTransport, RemoteTransport, SshAccess};
use vdp_vaultspeed::VaultspeedSettings;
use vdp_vaultspeed::wiring::{self, Infrastructure, LedgerOptions, Project};
use vdp_vaultspeed_domain::RunMode;

pub use vdp_cli::bootstrap::VaultUse;
use vdp_cli::bootstrap::{ResolvedSecrets, SecretSources, adbc_driver, resolve_secrets_from};

/// Whether network services (SingleStore, Vault, Airflow) may be contacted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Connectivity {
    Online,
    Offline,
}

/// Whether Airflow SSH/SFTP secrets should be resolved for this command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AirflowNeed {
    /// Resolve Airflow SSH access if configured (used for applying deployments).
    Use,
    /// Never resolve Airflow secrets or touch SSH key material.
    Skip,
}

/// The framework checkout: `--framework-dir`, else `[vaultspeed].project_dir`, relative to the current directory.
///
/// # Errors
///
/// An error when the `[vaultspeed]` configuration section is invalid, the checkout directory does not exist,
/// or the framework checkout cannot be set up.
pub fn project(ctx: &Context, framework_dir: Option<&Path>) -> Result<Project> {
    let settings: VaultspeedSettings = ctx.config().section(VaultspeedSettings::SECTION)?;
    let raw = ctx
        .cwd()
        .join(framework_dir.unwrap_or(&settings.project_dir));
    let root = raw.canonicalize().unwrap_or(raw);
    if !root.is_dir() {
        bail!(
            "framework checkout directory `{}` does not exist (set via --framework-dir, $VDP_VAULTSPEED_DIR, or [vaultspeed].project_dir)",
            root.display()
        );
    }
    Project::with_config(&root, settings).context("[vaultspeed] settings")
}

/// The VaultSpeed secret chain: `[vaultspeed].secrets_precedence`, the framework's dotenv file and its CA
/// certificates; Vault (OpenBao: URL, AppRole, mount, and the Vault CA of `vdp_core::EnvironmentSettings::vault_ca_file`,
/// looked up in `[vaultspeed.paths].assets_dir`) as for every other module.
///
/// # Errors
///
/// An error when the secret sources cannot be resolved (an unknown source, an unreadable dotenv file, or a required Vault
/// that cannot be read; see [`vdp_cli::bootstrap::resolve_secrets_from`]).
pub fn secrets(ctx: &Context, project: &Project, vault: VaultUse) -> Result<ResolvedSecrets> {
    let sources = SecretSources {
        origin: "[vaultspeed].secrets_precedence",
        precedence: project.config.secrets_precedence.clone(),
        dotenv: Some(project.root.join(&project.config.paths.dotenv_file)),
        assets_dir: project.root.join(&project.config.paths.assets_dir),
    };
    Ok(resolve_secrets_from(ctx, vault, &sources)?)
}

/// Infrastructure resolved for a run.
#[derive(Debug)]
pub struct Resolved {
    pub infra: Infrastructure,
}

/// Options for [`infrastructure`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InfrastructureOptions {
    pub environment: Environment,
    pub connectivity: Connectivity,
    pub vault: VaultUse,
    pub mode: RunMode,
    pub airflow: AirflowNeed,
}

/// Secrets, the database session, the ledger and Airflow access. Offline: no Vault, no database, no Airflow; the
/// offline ledger baseline (in preview, falling back from missing JSONL to legacy `vaultspeed/deployed/`).
///
/// # Errors
///
/// An error when the secrets cannot be resolved, the database connection settings are incomplete or the connection
/// fails, the ledger cannot be opened, or the Airflow secrets are invalid. Offline, none of the network parts is tried.
pub fn infrastructure(
    ctx: &Context,
    project: &Project,
    options: InfrastructureOptions,
) -> Result<Resolved> {
    let InfrastructureOptions {
        environment,
        connectivity,
        vault,
        mode,
        airflow,
    } = options;
    let effective_vault = match connectivity {
        Connectivity::Offline => VaultUse::Skip,
        Connectivity::Online => vault,
    };
    let secrets = secrets(ctx, project, effective_vault)?;
    let provider: &dyn SecretProvider = &secrets;
    if connectivity == Connectivity::Offline {
        let mut offline_infra = Infrastructure::offline(project, environment, mode)?;
        offline_infra.singlestore_host = wiring::placeholder_host(environment, Some(provider));
        return Ok(Resolved {
            infra: offline_infra,
        });
    }
    let settings = wiring::connection_settings(project, environment, provider)?;
    let session: Arc<dyn SqlSession> = Arc::new(
        AdbcSession::connect(&adbc_driver(ctx), &settings)
            .with_context(|| format!("connecting to {}", settings.endpoint()))?,
    );
    let airflow_transport = if !mode.is_preview() && airflow == AirflowNeed::Use {
        SshAccess::from_secrets(provider, &wiring::airflow_secret_names(project))?
            .map(|a| Arc::new(OpenSshTransport::new(a.endpoint)) as Arc<dyn RemoteTransport>)
    } else {
        None
    };
    Ok(Resolved {
        infra: Infrastructure {
            ledger: wiring::ledger(
                project,
                LedgerOptions {
                    environment,
                    session: Some(&session),
                    mode,
                },
            )?,
            session: Some(session),
            singlestore_host: settings.host.clone(),
            airflow: airflow_transport,
        },
    })
}

#[cfg(test)]
mod tests {
    use vdp_cli::bootstrap::VaultStatus;
    use vdp_core::Config;

    use super::*;

    /// CBT logs in to Vault with the production CA (its `vault_ca_certificate`) from the framework's assets directory,
    /// not with the non-production CA of its SingleStore. The CA files are not PEM, so the login fails on the file it
    /// was given, before any request.
    #[test]
    fn cbt_logs_in_to_vault_with_the_vault_ca_from_the_framework_assets() {
        let dir = tempfile::tempdir().unwrap();
        let settings = VaultspeedSettings::default();
        let assets = dir.path().join(&settings.paths.assets_dir);
        std::fs::create_dir_all(&assets).unwrap();
        for name in [
            "root_intermediate_nonprod.cert",
            "root_intermediate_prod.cert",
        ] {
            std::fs::write(assets.join(name), "not a certificate\n").unwrap();
        }
        let dotenv = dir.path().join(&settings.paths.dotenv_file);
        std::fs::create_dir_all(dotenv.parent().unwrap()).unwrap();
        std::fs::write(&dotenv, "KEYVAULT_ROLE_ID=r\nKEYVAULT_SECRET_ID=s\n").unwrap();
        let project = Project::with_config(dir.path(), settings).unwrap();
        let config = Config::from_documents(vec![(
            "test.toml".into(),
            "[environments.CBT]\nvault_url = \"http://127.0.0.1:9\"\n"
                .parse()
                .unwrap(),
        )])
        .unwrap();
        let ctx = Context::builder(config)
            .environment(Environment::CBT)
            .build();

        let resolved = secrets(&ctx, &project, VaultUse::Login).unwrap();
        let VaultStatus::Unavailable(reason) = &resolved.vault else {
            panic!("expected a failed login, got {:?}", resolved.vault);
        };
        assert!(
            reason.contains(
                &assets
                    .join("root_intermediate_prod.cert")
                    .display()
                    .to_string()
            ),
            "{reason}"
        );
        assert!(!reason.contains("nonprod"), "{reason}");
    }
}
