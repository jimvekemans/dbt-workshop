//! Wiring: configuration discovery, the environment, the project and the services every module may ask for.

mod secrets;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context as _, Result};
use vdp_core::{Config, ConfigFile, Context, Environment, ProjectLayout, Runner, ServiceError};
use vdp_db::{AdbcSession, DriverSource, SqlSession};
#[cfg(feature = "sql")]
use vdp_db::{DbError, PreviewSession, ResultSet, Row, SqlValue};
use vdp_dbt::profile::{self, ResolvedTarget};
use vdp_dbt::{DbtEngine, DbtProject, DbtSettings};
use vdp_secrets::{SecretProvider, SecretString};

pub use secrets::{
    ResolvedSecrets, SecretSources, VaultStatus, VaultUse, resolve_secrets, resolve_secrets_from,
};

use crate::args::GlobalArgs;

/// System-wide configuration (the image can ship one).
pub const SYSTEM_CONFIG: &str = "/etc/vdp/vdp.toml";
/// Per-project configuration, next to `dbt_project.yml`.
pub const PROJECT_CONFIG: &str = "vdp.toml";

/// The configuration files that apply, lowest priority first: the system and project files are optional, `--config`
/// is required.
pub fn config_files(project: Option<&ProjectLayout>, explicit: Option<&Path>) -> Vec<ConfigFile> {
    let mut files = vec![ConfigFile::optional(SYSTEM_CONFIG)];
    if let Some(project) = project {
        files.push(ConfigFile::optional(project.root.join(PROJECT_CONFIG)));
    }
    if let Some(explicit) = explicit {
        files.push(ConfigFile::required(explicit));
    }
    files
}

/// The project for `--project-dir`, or the nearest one above the current directory.
pub fn locate_project(project_dir: Option<&Path>, cwd: &Path) -> Option<ProjectLayout> {
    match project_dir {
        Some(dir) => Some(ProjectLayout::at(&cwd.join(dir))),
        None => ProjectLayout::discover(cwd).ok(),
    }
}

/// `--env`, else the configured variable (`DBT_DEPLOY_TARGET`), else the configured default; it must be one of the
/// configured environments (the four built-in ones, plus any `[environments.<name>]`), spelled as configured.
///
/// # Errors
///
/// An error when the environment (`explicit`, or the one named by the configured environment variable) is not one of
/// the configured environments or is not a valid name.
pub fn select_environment(explicit: Option<Environment>, config: &Config) -> Result<Environment> {
    if let Some(env) = explicit {
        return Ok(config.known_environment(env)?);
    }
    match std::env::var(&config.core.environment_var) {
        Ok(value) if !value.trim().is_empty() => config
            .environment_named(&value)
            .with_context(|| format!("${}", config.core.environment_var)),
        _ => Ok(config.core.default_environment),
    }
}

/// The dbt target and profiles directory the toolkit's own dbt runs and connections use.
#[derive(Debug, Clone, Default)]
pub struct DbtSelection {
    pub target: Option<String>,
    pub profiles_dir: Option<PathBuf>,
}

impl DbtSelection {
    /// `args` plus `--target`/`--profiles-dir`, so dbt reads the same profile as the toolkit.
    pub fn args(&self, project_root: &Path, args: &[&str]) -> Vec<std::ffi::OsString> {
        let mut out: Vec<std::ffi::OsString> = args.iter().map(Into::into).collect();
        let profiles = profile::profiles_file(project_root, self.profiles_dir.as_deref());
        if let Some(dir) = profiles.parent() {
            out.push("--profiles-dir".into());
            out.push(dir.into());
        }
        if let Some(target) = &self.target {
            out.push("--target".into());
            out.push(target.into());
        }
        out
    }
}

fn service(name: &'static str) -> impl Fn(String) -> ServiceError {
    move |message| ServiceError::new(name, message)
}

/// Where the SingleStore ADBC driver is loaded from: `$VDP_ADBC_DRIVER`, else `[core].adbc_driver`, else
/// `lib/dbt/` above the dbt executable or vdp itself (as dbt v2 finds it), else the library search path.
pub fn adbc_driver(ctx: &Context) -> DriverSource {
    let explicit = std::env::var_os("VDP_ADBC_DRIVER")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            let configured = &ctx.config().core.adbc_driver;
            (!configured.as_os_str().is_empty()).then(|| ctx.cwd().join(configured))
        });
    let dbt = ctx
        .config()
        .section::<DbtSettings>(DbtSettings::SECTION)
        .ok()
        .and_then(|settings| vdp_dbt::locate_engine(Some(&settings.binary)).ok());
    let executables: Vec<PathBuf> = dbt
        .into_iter()
        .chain(std::env::current_exe().ok())
        .collect();
    let source = DriverSource::locate(explicit.as_deref(), &executables);
    tracing::debug!(driver = %source, "SingleStore ADBC driver");
    source
}

/// A database session for a preview that has no database: every method fails, saying so. Under a
/// [`PreviewSession`] only its READ methods could be asked anything, and a command that previews offline
/// (`sql run --dry-run`) asks none.
#[cfg(feature = "sql")]
#[derive(Debug)]
struct OfflineSession;

#[cfg(feature = "sql")]
impl OfflineSession {
    fn refuse() -> DbError {
        DbError::client("the preview is offline: it has no database connection to read from")
    }
}

#[cfg(feature = "sql")]
impl SqlSession for OfflineSession {
    fn execute(&self, _sql: &str) -> Result<(), DbError> {
        Err(Self::refuse())
    }

    fn execute_with(&self, _sql: &str, _params: &[SqlValue]) -> Result<(), DbError> {
        Err(Self::refuse())
    }

    fn query(&self, _sql: &str, _params: &[SqlValue]) -> Result<Vec<Row>, DbError> {
        Err(Self::refuse())
    }

    fn query_table(&self, _sql: &str, _params: &[SqlValue]) -> Result<ResultSet, DbError> {
        Err(Self::refuse())
    }

    fn run_script(&self, _script: &str) -> Result<ResultSet, DbError> {
        Err(Self::refuse())
    }
}

/// A [`PreviewSession`] that records what would run in `path` and connects to nothing: no database, no secrets.
///
/// # Errors
///
/// An error naming `path` when its directory cannot be created or the file cannot be opened.
#[cfg(feature = "sql")]
pub(crate) fn offline_preview(path: &Path) -> Result<PreviewSession> {
    PreviewSession::create(Arc::new(OfflineSession), path)
        .map_err(|e| anyhow::anyhow!(vdp_core::display_chain(&e)))
}

/// Builds the context with every service this build offers.
///
/// # Errors
///
/// An error when a configuration file cannot be read or is invalid, or the selected environment is unknown. Services
/// (secrets, the dbt project and profile, the database session, ...) are created on first use, so their failures
/// surface then, not here.
pub fn context(global: &GlobalArgs, cwd: &Path) -> Result<Context> {
    let project = locate_project(global.project_dir.as_deref(), cwd);
    let config = Config::load(&config_files(project.as_ref(), global.config.as_deref()))?;
    let environment = select_environment(global.environment, &config)?;
    let unknown = config.unknown_sections(crate::commands::MODULE_SECTIONS);
    if !unknown.is_empty() {
        tracing::warn!(sections = ?unknown, "configuration sections no module reads (typo?)");
    }
    let vault = global.vault();
    let builder = Context::builder(config)
        .environment(environment)
        .project(project)
        .cwd(cwd.to_owned())
        .runner(Runner::detect())
        .provide_named("secrets", move |ctx: &Context| {
            Ok(Arc::new(resolve_secrets(ctx, vault)?))
        })
        .provide_named("secret provider", |ctx: &Context| {
            let resolved = ctx.service::<Arc<ResolvedSecrets>>()?;
            Ok(resolved as Arc<dyn SecretProvider>)
        })
        .provide_value_named(
            "dbt selection",
            DbtSelection {
                target: global.target.clone(),
                profiles_dir: global.profiles_dir.as_ref().map(|d| cwd.join(d)),
            },
        )
        .provide_named("dbt project", |ctx: &Context| {
            let root = &ctx
                .project()
                .map_err(|e| ServiceError::new("dbt project", vdp_core::display_chain(&e)))?
                .root;
            DbtProject::load(root)
                .map(Arc::new)
                .map_err(|e| ServiceError::new("dbt project", vdp_core::display_chain(&e)))
        })
        .provide_named("dbt profile", |ctx: &Context| {
            let project = ctx.service::<Arc<DbtProject>>()?;
            let selection = ctx.service::<DbtSelection>()?;
            let secrets = ctx.service::<Arc<dyn SecretProvider>>()?;
            // What dbt would see: the secrets first, then the process environment; values stay secret.
            let lookup = |name: &str| {
                secrets
                    .get(name)
                    .or_else(|| std::env::var(name).ok().map(SecretString::from))
            };
            profile::resolve(
                &project,
                profile::ResolveOptions {
                    profiles_dir: selection.profiles_dir.as_deref(),
                    target: selection.target.as_deref(),
                    lookup: &lookup,
                },
            )
            .map(Arc::new)
            .map_err(|e| ServiceError::new("dbt profile", vdp_core::display_chain(&e)))
        })
        .provide_named("database", |ctx: &Context| {
            let target = ctx.service::<Arc<ResolvedTarget>>()?;
            let session =
                AdbcSession::connect(&adbc_driver(ctx), &target.settings).map_err(|e| {
                    service("database")(format!(
                        "{}: {}",
                        target.settings.endpoint(),
                        vdp_core::display_chain(&e)
                    ))
                })?;
            Ok(Arc::new(session) as Arc<dyn SqlSession>)
        })
        .provide_named("dbt", |ctx: &Context| {
            let settings: DbtSettings = ctx
                .config()
                .section(DbtSettings::SECTION)
                .map_err(|e| ServiceError::new("dbt", vdp_core::display_chain(&e)))?;
            let binary = vdp_dbt::locate_engine(Some(&settings.binary))
                .map_err(|e| ServiceError::new("dbt", vdp_core::display_chain(&e)))?;
            let secrets = ctx.service::<Arc<dyn SecretProvider>>().ok();
            vdp_dbt::wrapper::module_engine(ctx, binary, secrets.as_deref())
                .map(|engine| Arc::new(engine) as Arc<dyn DbtEngine>)
                .map_err(|e| ServiceError::new("dbt", vdp_core::display_chain(&e)))
        });
    #[cfg(feature = "release")]
    let builder = release_services(builder);
    Ok(builder.build())
}

/// Git and Jira, for the release module.
#[cfg(feature = "release")]
fn release_services(builder: vdp_core::ContextBuilder) -> vdp_core::ContextBuilder {
    builder
        .provide_named("git", |ctx: &Context| {
            // The repository of the dbt project, else the current directory.
            let root = ctx.project_opt().map_or_else(
                || ctx.cwd().to_owned(),
                |p| p.repo_root.clone().unwrap_or_else(|| p.root.clone()),
            );
            // The source branch (dev) is never written, not even locally; only release branches and main are.
            let release: vdp_release::ReleaseSettings = ctx
                .config()
                .section(vdp_release::ReleaseSettings::SECTION)
                .map_err(|e| ServiceError::new("git", vdp_core::display_chain(&e)))?;
            let guard = vdp_release::BranchRules::from_settings(&release).guard();
            let settings: vdp_git::GitSettings = ctx
                .config()
                .section(vdp_git::GitSettings::SECTION)
                .map_err(|e| ServiceError::new("git", vdp_core::display_chain(&e)))?;
            let git = vdp_git::GitCli::new(&root)
                .with_guard(guard)
                .with_timeout(settings.timeout());
            Ok(Arc::new(git) as Arc<dyn vdp_git::Vcs>)
        })
        .provide_named("jira", |ctx: &Context| {
            let settings: vdp_jira::JiraSettings = ctx
                .config()
                .section(vdp_jira::JiraSettings::SECTION)
                .map_err(|e| ServiceError::new("jira", vdp_core::display_chain(&e)))?;
            let secrets = ctx.service::<Arc<dyn SecretProvider>>()?;
            let user = vdp_secrets::require(secrets.as_ref(), &[settings.user_secret.as_str()])
                .map_err(|e| ServiceError::new("jira", vdp_core::display_chain(&e)))?;
            let token = vdp_secrets::require(secrets.as_ref(), &[settings.token_secret.as_str()])
                .map_err(|e| ServiceError::new("jira", vdp_core::display_chain(&e)))?;
            let client = vdp_jira::JiraClient::new(&settings.base_url, &user, &token)
                .with_sprint_field(&settings.sprint_field);
            Ok(Arc::new(client) as Arc<dyn vdp_jira::IssueTracker>)
        })
}
