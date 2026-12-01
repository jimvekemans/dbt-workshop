//! `release serve`: starts the release hub.
//!
//! [`serve`] is the whole command. The hub itself knows dbt releases only; further repositories come from a factory
//! ([`ExtensionFactory`]) that builds their [`HubExtension`]s. `vdp-release-ui` passes
//! [`crate::vaultspeed::extensions`] (the VaultSpeed releases, when `[release_hub.vaultspeed]` enables them).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context as _, Result, bail};
use vdp_core::{Context, Outcome};
use vdp_dbt::DbtEngine;
use vdp_git::Identity;
use vdp_jira::{IssueTracker, JiraClient, JiraSettings};
use vdp_notify::{Mailer, NotifySettings, SmtpMailer};
use vdp_release::ReleaseSettings;
use vdp_release_hub::{
    Account, GitLab, Hub, HubConfig, HubExtension, HubServer, HubSettings, Integrations,
    JiraHandle, ServeOptions, ServerCredentials, Validator, Verification, non_empty, verify_jira,
};
use vdp_secrets::{ExposeSecret, MapProvider, SecretProvider, SecretString};

use crate::args::ServeArgs;

/// What an extension factory may use of the hub being started.
#[derive(Debug)]
pub struct ExtensionInputs<'a> {
    /// `[release_hub]`, whose `extensions` table holds the segments' settings (see [`HubSettings::extension`]).
    pub settings: &'a HubSettings,
    /// Whether sign-in is on, so the extension must know its GitLab.
    pub sign_in: bool,
    /// The hub's Jira: a client when one is configured, replaced when Jira credentials are saved in the UI.
    pub jira: Arc<JiraHandle>,
}

/// The git identity of the user who starts the hub (`git config --global user.name` and `user.email`), when both
/// are set. Without sign-in, commits use it while the clone has no identity of its own.
fn user_identity() -> Option<Identity> {
    let get = |key: &str| {
        let output = std::process::Command::new("git")
            .args(["config", "--global", "--get", key])
            .output()
            .ok()?;
        let value = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        (output.status.success() && !value.is_empty()).then_some(value)
    };
    let identity = Identity {
        name: get("user.name")?,
        email: get("user.email")?,
    };
    identity.is_complete().then_some(identity)
}

/// Without sign-in commits need an identity: the starting user's, until the clone has one of its own. With sign-in
/// they use the signed-in person's, so none is taken over.
fn startup_identity(sign_in: bool) -> Option<Identity> {
    if sign_in {
        return None;
    }
    let identity = user_identity();
    match &identity {
        Some(i) => tracing::info!(
            "commits use the git identity of {} (git config --global) until the clone has its own",
            i.name
        ),
        None => tracing::info!(
            "no git identity in git config --global: set one in the UI before releasing"
        ),
    }
    identity
}

/// A secret's value, trimmed, when it has one (blank counts as absent).
fn secret(secrets: &dyn SecretProvider, key: &str) -> Option<SecretString> {
    secrets
        .get(key)
        .map(|value| SecretString::from(value.expose_secret().trim()))
        .filter(|value| !value.expose_secret().is_empty())
}

/// What the secrets hold that is not secret itself (an account, a sender address), as text.
fn named(secrets: &dyn SecretProvider, key: &str) -> Option<String> {
    secret(secrets, key).map(|value| value.expose_secret().to_owned())
}

/// What the server's secrets hold for an integration: its account and secret, or the secret alone (the account
/// is then the user's email: Jira account, SMTP account and git identity are one person).
fn server_credentials(
    secrets: &dyn SecretProvider,
    account_key: &str,
    secret_key: &str,
    label: &str,
) -> ServerCredentials {
    let found = ServerCredentials::from_secrets(
        named(secrets, account_key).as_deref(),
        secret(secrets, secret_key),
    );
    if matches!(found, ServerCredentials::SecretOnly(_)) {
        tracing::info!(
            "{label}: {secret_key} is set without {account_key}, so the account is the user's email"
        );
    }
    found
}

/// How an account becomes a Jira client and a mailer: with the same `[jira]` and `[notify]` settings and secret
/// names as at start. The account is one saved in the UI, or the user's email with the server's own token or
/// password. Credentials the server's secrets hold cannot be replaced from the UI.
fn integrations(
    jira: &JiraSettings,
    notify: &NotifySettings,
    secrets: &dyn SecretProvider,
) -> Integrations {
    let base_url = jira.base_url.trim().to_owned();
    let sprint_field = jira.sprint_field.clone();
    let settings = notify.clone();
    // The server's sender, if it has one, stays the sender of a saved account.
    let server_from = named(secrets, &notify.from_secret);
    // The account and token of the server's own secrets, for checking them on Jira (`None`: not both there).
    let server_account = named(secrets, &jira.user_secret)
        .zip(secret(secrets, &jira.token_secret))
        .map(|(user, secret)| Account { user, secret });
    let check_url = base_url.clone();
    Integrations {
        jira_check: Box::new(move |account: Option<&Account>| {
            match account.or(server_account.as_ref()) {
                Some(account) => verify_jira(&check_url, account),
                None => Verification::Unchecked,
            }
        }),
        jira: Box::new(move |account: &Account| {
            if base_url.is_empty() {
                return Err("[jira].base_url is not set, so Jira cannot be reached".into());
            }
            let client = JiraClient::new(
                &base_url,
                &SecretString::from(account.user.clone()),
                &account.secret,
            )
            .with_sprint_field(&sprint_field);
            Ok(Arc::new(client) as Arc<dyn IssueTracker>)
        }),
        smtp: Box::new(move |account: &Account| {
            // The sender: `[notify].from`, else the server's `from_secret`, else the account itself.
            let mut secrets = MapProvider::new("the user's account")
                .with(settings.user_secret.clone(), account.user.clone())
                .with(
                    settings.password_secret.clone(),
                    account.secret.expose_secret(),
                );
            if let Some(from) = server_from.clone() {
                secrets.insert(settings.from_secret.clone(), from);
            }
            Arc::new(SmtpMailer::new(settings.clone(), &secrets)) as Arc<dyn Mailer>
        }),
        jira_server: server_credentials(secrets, &jira.user_secret, &jira.token_secret, "Jira"),
        smtp_server: server_credentials(
            secrets,
            &notify.user_secret,
            &notify.password_secret,
            "SMTP",
        ),
    }
}

/// The personal GitLab token of the server's secrets (`[release_hub].token_secret`), which the hub signs in with
/// by itself. Only with sign-in on: without it nobody signs in.
fn server_token(
    settings: &HubSettings,
    secrets: &dyn SecretProvider,
    sign_in: bool,
) -> Option<SecretString> {
    let key = non_empty(&settings.token_secret)?;
    let token = secret(secrets, &key)?;
    if sign_in {
        tracing::info!("{key} is set: the hub signs in to GitLab with it by itself");
        Some(token)
    } else {
        tracing::info!("{key} is set but sign-in is off ([release_hub].auth = \"none\"): not used");
        None
    }
}

/// The hub's Jira: the client of the server's secrets when they hold the account and its token. A token without
/// an account is not a failure: the hub builds the client once it knows its user.
fn jira_handle(ctx: &Context, integrations: &Integrations) -> Arc<JiraHandle> {
    let tracker = ctx
        .service::<Arc<dyn IssueTracker>>()
        .map_err(|e| vdp_core::display_chain(&e));
    if let Err(why) = &tracker
        && !matches!(integrations.jira_server, ServerCredentials::SecretOnly(_))
    {
        tracing::warn!("Jira is not available, analyses will lack Jira data: {why}");
    }
    JiraHandle::new(tracker)
}

/// Signs the hub in with the GitLab token of its own secrets, when it has one: now, so the first request does not
/// wait for GitLab and the log says who the hub works as.
fn sign_in_server(hub: &Hub) {
    if let Some(user) = hub.server_user() {
        tracing::warn!(
            "the hub is signed in as {} ({}) with the GitLab token of its own secrets: everyone who reaches it \
             acts as them",
            user.name,
            user.username
        );
    }
}

/// Builds the hub extensions of a binary (further repositories next to the dbt one).
pub type ExtensionFactory<'a> =
    &'a dyn Fn(&Context, &ExtensionInputs<'_>) -> Result<Vec<Arc<dyn HubExtension>>>;

/// dbt with `[release] validate` in the clone; the first error lines are the reason.
fn validator(ctx: &Context, args: Vec<String>) -> Result<Validator> {
    let engine = ctx
        .service::<Arc<dyn DbtEngine>>()
        .context("--validate needs dbt")?;
    Ok(Arc::new(move |dir: &Path| {
        vdp_cli::commands::run_dbt_validation(
            engine.as_ref(),
            dir,
            args.iter().map(Into::into).collect(),
        )
    }))
}

/// `release serve`, with the extensions `extensions` builds (`vdp-release-ui` passes
/// [`crate::vaultspeed::extensions`]).
///
/// # Errors
///
/// An error when a configuration section is invalid, the UI directory has no `index.html`, secrets or the validator
/// cannot be set up, the GitLab sign-in settings are invalid, `extensions` fails, or the server cannot listen on the
/// address. A missing Jira connection is not an error: analyses then lack Jira data. The call returns when the server
/// stops.
pub fn serve(ctx: &Context, args: &ServeArgs, extensions: ExtensionFactory<'_>) -> Result<Outcome> {
    let ServeArgs {
        repo_dir,
        bind,
        port,
        ui_dir,
        cors_origin,
        validate,
    } = args;
    let release: ReleaseSettings = ctx.config().section(ReleaseSettings::SECTION)?;
    let settings: HubSettings = ctx.config().section(HubSettings::SECTION)?;
    let jira: JiraSettings = ctx.config().section(JiraSettings::SECTION)?;
    let notify: NotifySettings = ctx.config().section(NotifySettings::SECTION)?;

    let repo_dir = repo_dir
        .clone()
        .unwrap_or_else(|| PathBuf::from(&settings.repo_dir));
    let repo_dir = ctx.cwd().join(repo_dir);
    let ui_dir = ui_dir
        .clone()
        .or_else(|| non_empty(&settings.ui_dir).map(PathBuf::from))
        .map(|d| ctx.cwd().join(d));
    if let Some(dir) = &ui_dir
        && !dir.join("index.html").is_file()
    {
        bail!(
            "{} has no index.html (build the frontend first)",
            dir.display()
        );
    }
    let addr = format!(
        "{}:{}",
        bind.clone().unwrap_or(settings.bind.clone()),
        port.unwrap_or(settings.port)
    );

    let secrets = ctx.service::<Arc<dyn SecretProvider>>()?;
    let integrations = integrations(&jira, &notify, secrets.as_ref());
    let jira_handle = jira_handle(ctx, &integrations);
    let validator = (*validate || settings.validate)
        .then(|| validator(ctx, release.validate.clone()))
        .transpose()?;
    let gitlab = GitLab::from_hub_settings(&settings)?;
    let user_identity = startup_identity(gitlab.is_some());
    let server_token = server_token(&settings, secrets.as_ref(), gitlab.is_some());
    let extensions = extensions(
        ctx,
        &ExtensionInputs {
            settings: &settings,
            sign_in: gitlab.is_some(),
            jira: Arc::clone(&jira_handle),
        },
    )?;
    let hub = Hub::new(
        HubConfig {
            repo_dir: repo_dir.clone(),
            repo_url: settings.repo_url.clone(),
            release,
            jira_base_url: jira.base_url,
            excluded_fix_versions: jira.excluded_fix_versions,
            default_recipients: notify.default_recipients.clone(),
            keep_jobs: settings.keep_jobs,
            git_timeout: (settings.git_timeout_secs > 0)
                .then(|| std::time::Duration::from_secs(settings.git_timeout_secs)),
            conflict_timeout: std::time::Duration::from_secs(settings.conflict_timeout_secs),
            state_dir: non_empty(&settings.state_dir).map(PathBuf::from),
            gitlab,
            user_identity,
            release_dag: non_empty(&settings.release_dag),
        },
        vdp_release_hub::HubServices {
            jira: jira_handle,
            mailer: Arc::new(SmtpMailer::new(notify, secrets.as_ref())),
            validator,
            extensions,
            integrations: Some(integrations),
            server_token,
        },
    );
    sign_in_server(&hub);
    let server = HubServer::bind(
        &addr,
        ServeOptions {
            cors_origin: cors_origin
                .clone()
                .or_else(|| non_empty(&settings.cors_origin)),
            ui_dir: ui_dir.clone(),
        },
    )?;
    let shown = server.local_addr().map_or(addr.clone(), |a| a.to_string());
    eprintln!(
        "release hub on http://{shown}{} (repository {}{})",
        vdp_release_hub::http::API,
        repo_dir.display(),
        ui_dir
            .as_ref()
            .map(|d| format!(", UI from {}", d.display()))
            .unwrap_or_default()
    );
    server.run(&hub);
    Ok(Outcome::Success)
}
