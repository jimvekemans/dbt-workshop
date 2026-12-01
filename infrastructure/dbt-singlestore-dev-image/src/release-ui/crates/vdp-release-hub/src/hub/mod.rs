//! The hub: one clone, its analyses and the jobs that change it. The HTTP layer ([`crate::http`]) only maps
//! routes to these methods.

mod analyses;
mod announcements;
mod dag;
mod host;
mod releases;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex, MutexGuard, RwLock};

use vdp_git::{GitCli, Identity, PushTarget, Vcs};
use vdp_jira::IssueTracker;
use vdp_notify::Mailer;
use vdp_release::changes::{
    ChangesRequest, FileChanges, FileDiff, FileDiffRequest, file_changes, file_diff,
};
use vdp_release::{
    Analysis, BranchRules, Detection, ReleaseBranch, ReleaseSettings, Resolution, detect,
    release_branches, remote_ref,
};
use vdp_secrets::{ExposeSecret, SecretString};

use self::host::Host;
use crate::api::{
    CloneRequest, ConflictVersionsView, CredentialCheck, CredentialSource, Defaults,
    ExtensionSummary, GitIdentity, JiraCredentials, Readiness, RepoStatus, SmtpCredentials, Status,
};
use crate::auth::{GitLab, ServerLogin, Session, SessionUser, Sessions};
use crate::clone_manager::{CloneConfig, CloneManager};
use crate::error::{HubError, missing_revision};
use crate::extension::{ExtensionHost, HubExtension};
use crate::integrations::{
    self, Account, Integrations, JiraHandle, SavedCredentials, ServerCredentials, Verification,
};
use crate::jobs::{Job, JobLog, Jobs};

/// Runs dbt validation in the clone before a release is pushed; `Err` holds the reason.
pub type Validator = Arc<dyn Fn(&Path) -> Result<(), String> + Send + Sync>;

/// What the hub is configured with.
#[derive(Debug, Clone)]
pub struct HubConfig {
    pub repo_dir: PathBuf,
    pub repo_url: String,
    pub release: ReleaseSettings,
    pub jira_base_url: String,
    pub excluded_fix_versions: Vec<String>,
    pub default_recipients: Vec<String>,
    pub keep_jobs: usize,
    /// Stops any git command running longer (`None`: no limit).
    pub git_timeout: Option<std::time::Duration>,
    /// A conflict without a decision for this long aborts the run.
    pub conflict_timeout: std::time::Duration,
    /// Analyses and jobs are kept here across restarts (`None`: in memory only).
    pub state_dir: Option<PathBuf>,
    /// Sign-in with GitLab tokens (`None`: no sign-in; commits use the clone's identity, pushes go to origin).
    pub gitlab: Option<GitLab>,
    /// The git identity of the user who started the hub (their git config): without sign-in, commits use it while
    /// the clone has no identity of its own.
    pub user_identity: Option<Identity>,
    /// The Airflow DAG a new release may get DROP-specific steps in, relative to the repository
    /// (`airflow/dags/dbt_release.py`); `None`: the hub offers no such step.
    pub release_dag: Option<String>,
}

/// What a request needs the caller to be allowed to do ([`Hub::actor`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// Reading: with sign-in on, any signed-in person.
    Read,
    /// Changing the clone or pushing: with sign-in on, only who may release.
    Release,
}

/// Whether an integration that already has an account takes the user's email again ([`Hub::adopt_user`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rebind {
    /// The account it has stays: only an integration without one gets the email.
    Never,
    /// The user changed who they are: every integration follows.
    Always,
}

/// Who a request acts as: the commit identity and where pushes go.
#[derive(Debug, Clone, Default)]
pub struct Actor {
    pub identity: Option<Identity>,
    pub push: PushTarget,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct Stored {
    pub(super) created: i64,
    pub(super) branch: String,
    pub(super) analysis: Analysis,
    pub(super) selection: BTreeSet<String>,
    #[serde(default)]
    pub(super) version: u32,
}

/// What survives a restart (in `[release_hub].state_dir`).
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct SavedAnalyses {
    next: u64,
    analyses: BTreeMap<u64, Stored>,
}

/// Writes `value` as JSON atomically (a temporary file renamed over the old one).
pub(crate) fn save_json<T: serde::Serialize>(dir: &Path, name: &str, value: &T) {
    let write = || -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let temporary = dir.join(format!(".{name}.tmp"));
        std::fs::write(
            &temporary,
            serde_json::to_vec(value).map_err(std::io::Error::other)?,
        )?;
        std::fs::rename(&temporary, dir.join(name))
    };
    if let Err(error) = write() {
        tracing::warn!("could not save {name} in {}: {error}", dir.display());
    }
}

pub(crate) fn load_json<T: serde::de::DeserializeOwned>(dir: &Path, name: &str) -> Option<T> {
    let bytes = std::fs::read(dir.join(name)).ok()?;
    serde_json::from_slice(&bytes)
        .map_err(|e| tracing::warn!("ignoring {name}: {e}"))
        .ok()
}

/// The release hub.
pub struct Hub {
    pub(super) config: HubConfig,
    /// The source branch (dev) is never written; only release branches and main are.
    pub(super) rules: BranchRules,
    clone: CloneManager,
    /// Jira, replaceable by credentials saved in the UI (`Err`: why it is not available; tickets then carry a
    /// `jira_error`).
    pub(super) jira: Arc<JiraHandle>,
    mailer: RwLock<Arc<dyn Mailer>>,
    /// What Jira and the mailer were at start, restored when saved credentials are removed.
    startup_jira: Result<Arc<dyn IssueTracker>, String>,
    startup_mailer: Arc<dyn Mailer>,
    integrations: Option<Integrations>,
    saved: Mutex<SavedCredentials>,
    /// The accounts (the user's email) the server's own token and password are used with, once the hub knows its
    /// user ([`ServerCredentials::SecretOnly`]).
    bound: Mutex<BoundAccounts>,
    /// What Jira and the mail server said when the current credentials were last tried on them.
    checks: Mutex<Checks>,
    /// The hub's own GitLab sign-in, when the server's secrets hold a token.
    server_login: Option<ServerLogin>,
    pub(super) validator: Option<Validator>,
    pub(super) jobs: Arc<Jobs>,
    pub(super) sessions: Sessions,
    pub(super) analyses: Mutex<BTreeMap<u64, Stored>>,
    pub(super) next_analysis: AtomicU64,
    extensions: Vec<Arc<dyn HubExtension>>,
}

impl std::fmt::Debug for Hub {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Hub")
            .field("config", &self.config)
            .field("jira", &self.jira)
            .field("mailer", &self.mailer())
            .finish_non_exhaustive()
    }
}

/// The account each integration's server-side secret is used with (`None`: the hub does not know its user yet).
#[derive(Debug, Default)]
struct BoundAccounts {
    jira: Option<String>,
    smtp: Option<String>,
}

/// What each integration's server said about its current credentials ([`Hub::verify`]).
#[derive(Debug)]
struct Checks {
    jira: Verification,
    smtp: Verification,
}

impl Default for Checks {
    fn default() -> Self {
        Self {
            jira: Verification::Unchecked,
            smtp: Verification::Unchecked,
        }
    }
}

/// Where the Jira credentials in use come from, for a check or for building the client again.
enum JiraSource {
    /// None in use.
    None,
    /// The account and token of the server's secrets: the client the hub started with.
    Server,
    /// An account saved from the UI, or the user's email with the server's token.
    Account(Account),
}

pub(super) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn write<T>(lock: &RwLock<T>) -> std::sync::RwLockWriteGuard<'_, T> {
    lock.write()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub(super) fn analysis_id(n: u64) -> String {
    format!("a{n}")
}

pub(super) fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// Collaborators wired into [`Hub::new`].
pub struct HubServices {
    /// Jira (the same handle the extensions read; `Err` inside: why it is not available).
    pub jira: Arc<JiraHandle>,
    pub mailer: Arc<dyn Mailer>,
    pub validator: Option<Validator>,
    pub extensions: Vec<Arc<dyn HubExtension>>,
    /// How credentials saved in the UI become a Jira client and a mailer (`None`: the UI cannot set them).
    pub integrations: Option<Integrations>,
    /// A personal GitLab token from the server's secrets: with sign-in on, the hub signs in with it by itself and
    /// requests without a session of their own act as its owner (`None`: everyone signs in).
    pub server_token: Option<SecretString>,
}

impl std::fmt::Debug for HubServices {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HubServices")
            .field("jira", &self.jira)
            .field("mailer", &self.mailer)
            .field("validator", &self.validator.as_ref().map(|_| "<validator>"))
            .field("extensions", &self.extensions.len())
            .field("integrations", &self.integrations)
            .field("server_token", &self.server_token)
            .finish()
    }
}

/// The integration whose credentials a request sets or removes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Service {
    Jira,
    Smtp,
}

impl Service {
    /// The service named in a path segment (`jira`, `smtp`).
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "jira" => Some(Self::Jira),
            "smtp" => Some(Self::Smtp),
            _ => None,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Jira => "Jira",
            Self::Smtp => "SMTP",
        }
    }

    /// Why the service is not ready while the server holds its token or password but no account: the account is
    /// the user's email, and nobody is known yet.
    fn waiting_for_user(self, sign_in: bool) -> String {
        format!(
            "the server has the {} but no account: the account is your email, so {} first",
            match self {
                Self::Jira => "Jira API token",
                Self::Smtp => "SMTP password",
            },
            if sign_in {
                "sign in"
            } else {
                "set the git identity"
            }
        )
    }
}

impl Hub {
    /// Creates the hub from its configuration and services. Credentials saved from the UI earlier (in
    /// `state_dir`) are applied; they go before what the server's secrets hold.
    pub fn new(config: HubConfig, services: HubServices) -> Arc<Self> {
        let HubServices {
            jira,
            mailer,
            validator,
            extensions,
            integrations,
            server_token,
        } = services;
        // A Jira token without its account: the client is built once the hub knows its user.
        if let Some(Integrations {
            jira_server: ServerCredentials::SecretOnly(_),
            ..
        }) = &integrations
        {
            jira.set(Err(Service::Jira.waiting_for_user(config.gitlab.is_some())));
        }
        let server_login = server_token
            .map(|token| SecretString::from(token.expose_secret().trim()))
            .filter(|token| !token.expose_secret().is_empty() && config.gitlab.is_some())
            .map(ServerLogin::new);
        let startup_jira = jira.get();
        let saved = match (&integrations, config.state_dir.as_deref()) {
            (Some(_), Some(dir)) => integrations::load(dir),
            _ => SavedCredentials::default(),
        };
        let saved_analyses: SavedAnalyses = config
            .state_dir
            .as_deref()
            .and_then(|dir| load_json(dir, "analyses.json"))
            .unwrap_or_default();
        let rules = BranchRules::from_settings(&config.release);
        let jobs = Arc::new(Jobs::new(config.keep_jobs, config.state_dir.clone()));
        let clone = CloneManager::new(
            CloneConfig {
                repo_dir: config.repo_dir.clone(),
                repo_url: config.repo_url.clone(),
                guard: rules.guard(),
                git_timeout: config.git_timeout,
                detach_target: remote_ref(&rules.source),
                protected_branch: rules.source.clone(),
                inject_clone_identity: true,
                fallback_identity: config.user_identity.clone(),
                not_cloned_error: format!(
                    "{} is not cloned yet: clone the repository first",
                    config.repo_dir.display()
                ),
                already_cloned_error: "the repository is already cloned: sync it instead".into(),
            },
            Arc::clone(&jobs),
        );
        let hub = Arc::new(Self {
            extensions,
            jobs,
            sessions: Sessions::default(),
            rules,
            clone,
            config,
            jira,
            startup_mailer: Arc::clone(&mailer),
            mailer: RwLock::new(mailer),
            startup_jira,
            integrations,
            saved: Mutex::new(SavedCredentials::default()),
            bound: Mutex::new(BoundAccounts::default()),
            checks: Mutex::new(Checks::default()),
            server_login,
            validator,
            next_analysis: AtomicU64::new(saved_analyses.next),
            analyses: Mutex::new(saved_analyses.analyses),
        });
        hub.apply_saved(saved);
        // Without sign-in the user is whoever the commits are made as: the clone's identity, else the starting user's.
        if hub.config.gitlab.is_none()
            && let Ok(Some(identity)) = hub.identity()
        {
            hub.adopt_user(&identity.email, Rebind::Never);
        }
        // Whatever credentials are in place now (the server's, saved ones, a secret bound to the user) are tried on
        // their server: a token that is present is not yet one that works.
        hub.verify(Service::Jira);
        hub.verify(Service::Smtp);
        hub
    }

    /// [`Hub::adopt_user`], then a check of the credentials it put in place.
    fn adopt_and_verify(&self, email: &str, rebind: Rebind) {
        for service in self.adopt_user(email, rebind) {
            self.verify(service);
        }
    }

    /// The hub's user is `email`: the server's Jira token and SMTP password that came without an account
    /// ([`ServerCredentials::SecretOnly`]) are used with it from now on. An integration that already has an account
    /// keeps it, unless [`Rebind::Always`] (the user changed who they are). Returns the integrations that got this
    /// account.
    fn adopt_user(&self, email: &str, rebind: Rebind) -> Vec<Service> {
        let email = email.trim();
        let rebind = rebind == Rebind::Always;
        let mut adopted = Vec::new();
        let Some(integrations) = &self.integrations else {
            return adopted;
        };
        if !email.contains('@') {
            return adopted;
        }
        // Credentials saved from the UI stay in use: the account is noted for when they are removed.
        let (jira_saved, smtp_saved) = {
            let saved = lock(&self.saved);
            (saved.jira.is_some(), saved.smtp.is_some())
        };
        let mut bound = lock(&self.bound);
        if let ServerCredentials::SecretOnly(token) = &integrations.jira_server
            && (rebind || bound.jira.is_none())
            && bound.jira.as_deref() != Some(email)
        {
            let account = Account {
                user: email.to_owned(),
                secret: token.clone(),
            };
            if jira_saved {
                bound.jira = Some(email.to_owned());
            } else {
                match (integrations.jira)(&account) {
                    Ok(tracker) => {
                        self.jira.set(Ok(tracker));
                        tracing::info!("Jira: the server's token is used with the account {email}");
                    }
                    Err(why) => {
                        // Bound all the same: the reason is what the status shows, and it is not tried on every
                        // request.
                        tracing::warn!("Jira: the server's token cannot be used: {why}");
                        self.jira.set(Err(why));
                    }
                }
                bound.jira = Some(email.to_owned());
                adopted.push(Service::Jira);
            }
        }
        if let ServerCredentials::SecretOnly(password) = &integrations.smtp_server
            && (rebind || bound.smtp.is_none())
            && bound.smtp.as_deref() != Some(email)
        {
            bound.smtp = Some(email.to_owned());
            if !smtp_saved {
                let account = Account {
                    user: email.to_owned(),
                    secret: password.clone(),
                };
                *write(&self.mailer) = (integrations.smtp)(&account);
                tracing::info!("SMTP: the server's password is used with the account {email}");
                adopted.push(Service::Smtp);
            }
        }
        adopted
    }

    /// Where the Jira credentials in use come from: saved from the UI first, then the server's secrets.
    fn jira_source(&self) -> JiraSource {
        let Some(integrations) = &self.integrations else {
            return JiraSource::None;
        };
        if let Some(saved) = lock(&self.saved).jira.clone() {
            return JiraSource::Account(saved);
        }
        match &integrations.jira_server {
            ServerCredentials::Complete => JiraSource::Server,
            ServerCredentials::SecretOnly(token) => match lock(&self.bound).jira.clone() {
                Some(user) => JiraSource::Account(Account {
                    user,
                    secret: token.clone(),
                }),
                None => JiraSource::None,
            },
            ServerCredentials::Missing => JiraSource::None,
        }
    }

    /// The mailer of the SMTP credentials in use, built again: saved from the UI first, then the server's password
    /// with the user's email, else the mailer the hub started with.
    fn smtp_mailer(&self) -> Arc<dyn Mailer> {
        let Some(integrations) = &self.integrations else {
            return Arc::clone(&self.startup_mailer);
        };
        if let Some(saved) = lock(&self.saved).smtp.clone() {
            return (integrations.smtp)(&saved);
        }
        match (&integrations.smtp_server, lock(&self.bound).smtp.clone()) {
            (ServerCredentials::SecretOnly(password), Some(user)) => {
                (integrations.smtp)(&Account {
                    user,
                    secret: password.clone(),
                })
            }
            _ => Arc::clone(&self.startup_mailer),
        }
    }

    /// The Jira client of the credentials in use, built again (after a refused token took it away).
    fn jira_client(&self) -> Result<Arc<dyn IssueTracker>, String> {
        match (self.jira_source(), &self.integrations) {
            (JiraSource::Account(account), Some(integrations)) => (integrations.jira)(&account),
            _ => self.startup_jira.clone(),
        }
    }

    /// Keeps what a server said about the credentials of `service`. A Jira token that is refused takes the client
    /// away (analyses then say why, instead of failing ticket after ticket); one that is no longer refused brings
    /// it back.
    fn record(&self, service: Service, found: Verification) {
        match &found {
            Verification::Accepted => {
                tracing::info!("{}: the credentials were accepted", service.label());
            }
            Verification::Refused(why) => {
                tracing::warn!("{}: the credentials were refused: {why}", service.label());
            }
            Verification::Unreachable(why) => {
                tracing::warn!(
                    "{}: the credentials could not be checked: {why}",
                    service.label()
                );
            }
            Verification::Unchecked => {}
        }
        let refused = match &found {
            Verification::Refused(why) => Some(why.clone()),
            _ => None,
        };
        let previous = {
            let mut checks = lock(&self.checks);
            let slot = match service {
                Service::Jira => &mut checks.jira,
                Service::Smtp => &mut checks.smtp,
            };
            std::mem::replace(slot, found)
        };
        if service == Service::Jira {
            match (refused, &previous) {
                (Some(why), _) => self.jira.set(Err(why)),
                (None, Verification::Refused(_)) => self.jira.set(self.jira_client()),
                _ => {}
            }
        }
    }

    /// Tries the credentials `service` has now on its server (Jira: who am I; SMTP: a login without a mail) and
    /// reports the result with the readiness. Without credentials nothing is tried.
    pub fn verify(&self, service: Service) -> Readiness {
        let found = match service {
            Service::Jira => match (self.jira_source(), &self.integrations) {
                (JiraSource::Server, Some(integrations)) => (integrations.jira_check)(None),
                (JiraSource::Account(account), Some(integrations)) => {
                    (integrations.jira_check)(Some(&account))
                }
                _ => Verification::Unchecked,
            },
            Service::Smtp => self.mailer().verify(),
        };
        self.record(service, found);
        self.readiness(service)
    }

    /// Applies credentials saved from the UI in an earlier run. They go before what the server's secrets hold: the
    /// person set them on purpose.
    fn apply_saved(&self, saved: SavedCredentials) {
        let Some(integrations) = &self.integrations else {
            return;
        };
        let mut kept = SavedCredentials::default();
        if let Some(jira) = saved.jira {
            match (integrations.jira)(&jira) {
                Ok(tracker) => {
                    self.jira.set(Ok(tracker));
                    kept.jira = Some(jira);
                    tracing::info!("Jira: using the credentials saved from the UI");
                }
                Err(why) => tracing::warn!("Jira: the saved credentials cannot be used: {why}"),
            }
        }
        if let Some(smtp) = saved.smtp {
            *write(&self.mailer) = (integrations.smtp)(&smtp);
            kept.smtp = Some(smtp);
            tracing::info!("SMTP: using the account saved from the UI");
        }
        *lock(&self.saved) = kept;
    }

    /// The mailer announcements are sent with now.
    pub(super) fn mailer(&self) -> Arc<dyn Mailer> {
        Arc::clone(
            &self
                .mailer
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        )
    }

    /// The hub's configuration.
    pub fn config(&self) -> &HubConfig {
        &self.config
    }

    pub(super) fn save_analyses(&self, analyses: &BTreeMap<u64, Stored>) {
        if let Some(dir) = &self.config.state_dir {
            #[derive(serde::Serialize)]
            struct Saving<'a> {
                next: u64,
                analyses: &'a BTreeMap<u64, Stored>,
            }
            save_json(
                dir,
                "analyses.json",
                &Saving {
                    next: self
                        .next_analysis
                        .load(std::sync::atomic::Ordering::Relaxed),
                    analyses,
                },
            );
        }
    }

    pub(super) fn git(&self) -> GitCli {
        self.clone.git()
    }

    /// A client that commits as `actor` and pushes where they may.
    pub(super) fn git_as(&self, actor: &Actor) -> GitCli {
        self.clone.git_as(actor)
    }

    /// Who a request acts as. With GitLab sign-in: the session's person ([`Access::Release`]: who may release);
    /// without: the clone's configured identity.
    ///
    /// # Errors
    ///
    /// [`HubError::Unauthorized`] when sign-in is on and `session` is missing or expired; [`HubError::Forbidden`] when
    /// `access` is [`Access::Release`] and the person may not release; [`HubError::Internal`] when, without sign-in,
    /// the clone's identity cannot be read.
    pub fn actor(&self, session: Option<&str>, access: Access) -> Result<Actor, HubError> {
        let Some(gitlab) = &self.config.gitlab else {
            return Ok(Actor {
                identity: self.identity()?.map(|i| Identity {
                    name: i.name,
                    email: i.email,
                }),
                push: PushTarget::Origin,
            });
        };
        let session = self
            .session(session)
            .ok_or_else(|| HubError::Unauthorized("sign in with your GitLab token".into()))?;
        if access == Access::Release && !session.user.can_release {
            return Err(HubError::Forbidden(format!(
                "you may not release: {}",
                session.user.reasons.join("; ")
            )));
        }
        Ok(Actor {
            identity: Some(session.identity()),
            push: session.push_target(gitlab),
        })
    }

    /// Signs in with a GitLab token; returns the session id and the person with their rights.
    ///
    /// # Errors
    ///
    /// [`HubError::BadRequest`] when sign-in is off or the token is empty; otherwise as [`GitLab::user`]: [`HubError::Unauthorized`] when GitLab refuses the token; [`HubError::Forbidden`] when the token has no access to the
    /// project; [`HubError::Internal`] when GitLab is unreachable, its answer cannot be read, or the system has no
    /// random source for the session id.
    pub fn sign_in(&self, token: &str) -> Result<(String, SessionUser), HubError> {
        let Some(gitlab) = &self.config.gitlab else {
            return Err(HubError::BadRequest("sign-in is off in this hub".into()));
        };
        let token = token.trim();
        if token.is_empty() {
            return Err(HubError::BadRequest("a token is required".into()));
        }
        let user = self.gitlab_user(gitlab, token)?;
        let id = self
            .sessions
            .create(user.clone(), SecretString::from(token))?;
        tracing::info!(user = %user.username, can_release = user.can_release, "signed in");
        // A server-side Jira token or SMTP password without an account belongs to whoever releases here.
        if user.can_release {
            self.adopt_and_verify(&user.email, Rebind::Never);
        }
        Ok((id, user))
    }

    /// Who `token` belongs to, with their rights here and in every extension's repository.
    fn gitlab_user(&self, gitlab: &GitLab, token: &str) -> Result<SessionUser, HubError> {
        let mut user = gitlab.sign_in(token, &self.rules.main, &self.rules.prefix)?;
        for extension in &self.extensions {
            user.rights.insert(
                extension.segment().to_owned(),
                extension.rights(gitlab, token),
            );
        }
        Ok(user)
    }

    /// The hub's own session: the owner of the GitLab token in the server's secrets, signed in by the hub itself
    /// (`None`: there is no such token, sign-in is off, or GitLab refused it or cannot be reached).
    fn server_session(&self) -> Option<Session> {
        let gitlab = self.config.gitlab.as_ref()?;
        let session = self
            .server_login
            .as_ref()?
            .session(|token| self.gitlab_user(gitlab, token))?;
        self.adopt_and_verify(&session.user.email, Rebind::Never);
        Some(session)
    }

    /// The owner of the GitLab token in the server's secrets, when the hub signed in with it. `release serve` calls
    /// this at start, so the first request does not wait for GitLab.
    pub fn server_user(&self) -> Option<SessionUser> {
        self.server_session().map(|s| s.user)
    }

    /// The session a request acts with: its own (the cookie of a person who signed in), else the hub's own.
    pub(super) fn session(&self, id: Option<&str>) -> Option<Session> {
        id.and_then(|id| self.sessions.get(id))
            .or_else(|| self.server_session())
    }

    /// The extension served below `/api/v1/<segment>`, if one is registered.
    pub fn extension(&self, segment: &str) -> Option<&Arc<dyn HubExtension>> {
        self.extensions.iter().find(|e| e.segment() == segment)
    }

    /// What `extension` may ask of the hub while it handles a request.
    pub(crate) fn host_of<'a>(
        &'a self,
        extension: &'a dyn HubExtension,
    ) -> impl ExtensionHost + 'a {
        Host {
            hub: self,
            segment: extension.segment(),
        }
    }

    /// The person a request with `session` acts as: who signed in with it, else the owner of the server's GitLab
    /// token; `None` when there is neither.
    pub fn session_user(&self, session: Option<&str>) -> Option<SessionUser> {
        self.session(session).map(|s| s.user)
    }

    /// Ends `session`, if there is one.
    pub fn sign_out(&self, session: Option<&str>) {
        if let Some(id) = session {
            self.sessions.remove(id);
        }
    }

    pub(super) fn require_clone(&self) -> Result<GitCli, HubError> {
        self.clone.require_clone()
    }

    /// The configured identity of the clone (`user.name`/`user.email`).
    fn identity(&self) -> Result<Option<GitIdentity>, HubError> {
        self.clone.identity()
    }

    pub(super) fn require_identity(actor: &Actor) -> Result<(), HubError> {
        match &actor.identity {
            Some(i) if i.is_complete() => Ok(()),
            _ => Err(HubError::Conflict(
                "set the git identity (name and email) first: commits are made in its name".into(),
            )),
        }
    }

    // ---- status ----

    /// The state of the clone.
    pub fn repo_status(&self) -> RepoStatus {
        self.clone.repo_status()
    }

    /// Aborts what is in progress, removes a stale lock, discards local changes and branches, detaches HEAD at
    /// the source. Never touches origin.
    ///
    /// # Errors
    ///
    /// [`HubError::Conflict`] when there is no clone yet; [`HubError::Busy`] when another job is running.
    pub fn repair(&self) -> Result<Job, HubError> {
        self.clone.repair()
    }

    /// Deletes the clone (local only) and clones again.
    ///
    /// # Errors
    ///
    /// [`HubError::Busy`] when another job is running.
    pub fn reclone(&self, request: &CloneRequest) -> Result<Job, HubError> {
        self.clone.reclone(request)
    }

    /// The hub's status for the UI; `session` is the caller's session id, if any.
    pub fn status(&self, session: Option<&str>) -> Status {
        let release = &self.config.release;
        let personal = session.and_then(|id| self.sessions.get(id));
        let server_user = personal.is_none();
        let user = personal.or_else(|| self.server_session()).map(|s| s.user);
        Status {
            version: env!("CARGO_PKG_VERSION").into(),
            auth: if self.config.gitlab.is_some() {
                "gitlab".into()
            } else {
                "none".into()
            },
            server_user: server_user && user.is_some(),
            server_sign_in: self.server_login.as_ref().and_then(ServerLogin::failure),
            user,
            repo: self.repo_status(),
            identity: self.identity().ok().flatten(),
            identity_inherited: self.clone.identity_inherited(),
            jira: self.readiness(Service::Jira),
            smtp: self.readiness(Service::Smtp),
            active_job: self.jobs.active(),
            defaults: Defaults {
                repo_url: self.config.repo_url.clone(),
                source: release.from.clone(),
                main: release.to.clone(),
                branch_prefix: release.branch_prefix.clone(),
                ticket_prefix: release.ticket_prefix.clone(),
                recipients: self.config.default_recipients.clone(),
                release_dag: self.config.release_dag.clone(),
            },
            extensions: self
                .extensions
                .iter()
                .map(|e| (e.segment().to_owned(), ExtensionSummary(e.summary())))
                .collect(),
        }
    }

    // ---- credentials ----

    /// Where the credentials of `service` come from.
    fn credential_source(&self, service: Service) -> CredentialSource {
        let saved = lock(&self.saved);
        let (from_server, is_saved, ready) = match service {
            Service::Jira => (
                self.integrations
                    .as_ref()
                    .map(|i| i.jira_server.from_server()),
                saved.jira.is_some(),
                self.jira.get().is_ok(),
            ),
            Service::Smtp => (
                self.integrations
                    .as_ref()
                    .map(|i| i.smtp_server.from_server()),
                saved.smtp.is_some(),
                self.mailer().readiness().is_ok(),
            ),
        };
        match from_server {
            // Saved from the UI goes before the server's secrets.
            _ if is_saved => CredentialSource::Saved,
            Some(true) => CredentialSource::Server,
            // Without integrations nothing can be saved: a working service has the server's credentials.
            None if ready => CredentialSource::Server,
            _ => CredentialSource::Missing,
        }
    }

    /// Whether the server holds the secret of `service` without its account ([`ServerCredentials::SecretOnly`]).
    fn secret_only(&self, service: Service) -> bool {
        self.integrations.as_ref().is_some_and(|i| {
            matches!(
                match service {
                    Service::Jira => &i.jira_server,
                    Service::Smtp => &i.smtp_server,
                },
                ServerCredentials::SecretOnly(_)
            )
        })
    }

    /// Whether `service` can be used, and where its credentials come from.
    pub fn readiness(&self, service: Service) -> Readiness {
        let source = self.credential_source(service);
        let account = match source {
            CredentialSource::Saved => {
                let saved = lock(&self.saved);
                match service {
                    Service::Jira => saved.jira.as_ref().map(|a| a.user.clone()),
                    Service::Smtp => saved.smtp.as_ref().map(|a| a.user.clone()),
                }
            }
            CredentialSource::Server if self.secret_only(service) => {
                let bound = lock(&self.bound);
                match service {
                    Service::Jira => bound.jira.clone(),
                    Service::Smtp => bound.smtp.clone(),
                }
            }
            _ => None,
        };
        let result = if self.secret_only(service) && account.is_none() {
            // The server's secret waits for its account: the email of a user the hub does not know yet.
            Err(service.waiting_for_user(self.config.gitlab.is_some()))
        } else {
            match service {
                Service::Jira => self.jira.get().map(|_| ()),
                Service::Smtp => self.mailer().readiness(),
            }
        };
        let mut readiness = Readiness::from_result(result, source, account);
        let checks = lock(&self.checks);
        let checked = match service {
            Service::Jira => &checks.jira,
            Service::Smtp => &checks.smtp,
        };
        match checked {
            Verification::Accepted => readiness.check = CredentialCheck::Accepted,
            // Present, but the server does not take them: not ready, whatever else is in place.
            Verification::Refused(why) => {
                readiness.check = CredentialCheck::Refused;
                readiness.ready = false;
                readiness.detail = Some(why.clone());
            }
            Verification::Unreachable(why) => {
                readiness.check = CredentialCheck::Unreachable;
                if readiness.ready {
                    readiness.detail = Some(format!("not verified: {why}"));
                }
            }
            Verification::Unchecked => {}
        }
        readiness
    }

    /// What saving credentials from the UI needs. It is allowed also when the server's secrets hold credentials:
    /// what a person saves goes before them, and removing it returns to the server's.
    fn ui_integrations(&self) -> Result<&Integrations, HubError> {
        self.integrations
            .as_ref()
            .ok_or_else(|| HubError::BadRequest("this hub takes no credentials from the UI".into()))
    }

    /// Keeps the saved credentials in `state_dir` (in memory only without one).
    fn persist(&self, saved: &SavedCredentials) -> Result<(), HubError> {
        if let Some(dir) = &self.config.state_dir {
            integrations::save(dir, saved).map_err(|e| {
                HubError::Internal(format!(
                    "could not keep the credentials in {}: {e}",
                    dir.display()
                ))
            })?;
        }
        Ok(())
    }

    /// The account credentials from the UI belong to: the email of the git identity `actor` commits with (the
    /// signed-in person's, else the clone's or the one taken over at start).
    fn account_of(actor: &Actor, service: Service) -> Result<String, HubError> {
        match &actor.identity {
            Some(identity) if identity.is_complete() => Ok(identity.email.trim().to_owned()),
            _ => Err(HubError::Conflict(format!(
                "set the git identity first: the {} account is its email",
                service.label()
            ))),
        }
    }

    /// Uses the Jira account of `actor` (their git identity's email) with `credentials.token` from now on, and keeps
    /// it on the server.
    ///
    /// # Errors
    ///
    /// [`HubError::BadRequest`] when this hub takes no credentials from the UI, the token is blank, no Jira client
    /// can be built (for example, no `[jira].base_url`), or Jira refuses the token (nothing is saved then; a Jira that
    /// cannot be reached does not stop the save, the readiness says it was not verified); [`HubError::Conflict`] when
    /// `actor` has no git identity; [`HubError::Internal`] when they cannot be written to `state_dir`. A token the
    /// server's secrets hold does not stop the save: the saved one goes before it.
    pub fn save_jira_credentials(
        &self,
        actor: &Actor,
        credentials: &JiraCredentials,
    ) -> Result<Readiness, HubError> {
        let integrations = self.ui_integrations()?;
        let account = Account {
            user: Self::account_of(actor, Service::Jira)?,
            secret: SecretString::from(credentials.token.expose_secret().trim()),
        };
        if account.secret.expose_secret().is_empty() {
            return Err(HubError::BadRequest("an API token is required".into()));
        }
        let tracker = (integrations.jira)(&account).map_err(HubError::BadRequest)?;
        // Tried on Jira before it is kept: a token Jira refuses is not saved.
        let checked = (integrations.jira_check)(Some(&account));
        if let Verification::Refused(why) = &checked {
            return Err(HubError::BadRequest(why.clone()));
        }
        let mut saved = lock(&self.saved).clone();
        saved.jira = Some(account);
        self.persist(&saved)?;
        *lock(&self.saved) = saved;
        self.jira.set(Ok(tracker));
        tracing::info!("Jira: credentials saved from the UI");
        self.record(Service::Jira, checked);
        Ok(self.readiness(Service::Jira))
    }

    /// Sends announcements with the SMTP account of `actor` (their git identity's email) and `credentials.password`
    /// from now on, and keeps it on the server.
    ///
    /// # Errors
    ///
    /// [`HubError::BadRequest`] when this hub takes no credentials from the UI, the password is blank, or the mail
    /// server refuses the login (nothing is saved then; a server that cannot be reached does not stop the save);
    /// [`HubError::Conflict`] when `actor` has no git identity; [`HubError::Internal`] when they cannot be written to
    /// `state_dir`. A password the server's secrets hold does not stop the save: the saved one goes before it.
    pub fn save_smtp_credentials(
        &self,
        actor: &Actor,
        credentials: &SmtpCredentials,
    ) -> Result<Readiness, HubError> {
        let integrations = self.ui_integrations()?;
        let account = Account {
            user: Self::account_of(actor, Service::Smtp)?,
            secret: credentials.password.clone(),
        };
        if account.secret.expose_secret().is_empty() {
            return Err(HubError::BadRequest("a password is required".into()));
        }
        let mailer = (integrations.smtp)(&account);
        // Tried on the mail server before it is kept: a password it refuses is not saved.
        let checked = mailer.verify();
        if let Verification::Refused(why) = &checked {
            return Err(HubError::BadRequest(why.clone()));
        }
        let mut saved = lock(&self.saved).clone();
        saved.smtp = Some(account);
        self.persist(&saved)?;
        *lock(&self.saved) = saved;
        *write(&self.mailer) = mailer;
        tracing::info!("SMTP: account saved from the UI");
        self.record(Service::Smtp, checked);
        Ok(self.readiness(Service::Smtp))
    }

    /// Forgets the credentials of `service` saved from the UI: it is back to what the server's secrets hold (tried
    /// again on their server), else to nothing.
    ///
    /// # Errors
    ///
    /// [`HubError::BadRequest`] when this hub takes no credentials from the UI; [`HubError::Internal`] when
    /// `state_dir` cannot be written.
    pub fn forget_credentials(&self, service: Service) -> Result<Readiness, HubError> {
        self.ui_integrations()?;
        let mut saved = lock(&self.saved).clone();
        match service {
            Service::Jira => saved.jira = None,
            Service::Smtp => saved.smtp = None,
        }
        self.persist(&saved)?;
        *lock(&self.saved) = saved;
        // Back to the server's secrets (with the user's email, when they hold no account), else to nothing.
        match service {
            Service::Jira => self.jira.set(self.jira_client()),
            Service::Smtp => *write(&self.mailer) = self.smtp_mailer(),
        }
        tracing::info!("{}: saved credentials removed", service.label());
        Ok(self.verify(service))
    }

    /// Stores the identity in the clone's git config (as the Python UI did).
    ///
    /// # Errors
    ///
    /// [`HubError::BadRequest`] when sign-in is on (commits then use the GitLab account) or the name or email is blank;
    /// [`HubError::Conflict`] when there is no clone yet; [`HubError::Internal`] when a git operation fails.
    pub fn set_identity(&self, identity: &GitIdentity) -> Result<GitIdentity, HubError> {
        if self.config.gitlab.is_some() {
            return Err(HubError::BadRequest(
                "commits use your GitLab account's name and email in this hub".into(),
            ));
        }
        let identity = GitIdentity {
            name: identity.name.trim().to_owned(),
            email: identity.email.trim().to_owned(),
        };
        let git_identity = Identity {
            name: identity.name.clone(),
            email: identity.email.clone(),
        };
        if !git_identity.is_complete() {
            return Err(HubError::BadRequest(
                "a name and a valid email are required".into(),
            ));
        }
        self.require_clone()?.set_identity(&git_identity)?;
        // The Jira and SMTP accounts of server-side secrets follow the identity: they are the same person.
        self.adopt_and_verify(&identity.email, Rebind::Always);
        Ok(identity)
    }

    // ---- jobs ----

    /// The job `id` with the steps after `after`.
    ///
    /// # Errors
    ///
    /// [`HubError::NotFound`] when there is no such job.
    pub fn job(&self, id: &str, after: u32) -> Result<Job, HubError> {
        self.jobs.get(id, after)
    }

    /// The release manager's decision on a waiting job's conflict.
    ///
    /// # Errors
    ///
    /// [`HubError::Conflict`] when `actor` has no complete git identity or the job is not waiting for a decision;
    /// [`HubError::NotFound`] when there is no such job; [`HubError::BadRequest`] when `resolution` names a file that is not
    /// in the conflict.
    pub fn resolve(&self, id: &str, resolution: Resolution, actor: &Actor) -> Result<(), HubError> {
        Self::require_identity(actor)?;
        self.jobs.resolve(id, resolution)
    }

    /// The three versions of a file in a waiting job's conflict.
    ///
    /// # Errors
    ///
    /// [`HubError::Conflict`] when there is no such job or it is not waiting for a decision; [`HubError::BadRequest`] when
    /// `path` is not a file of the conflict; [`HubError::Internal`] when a git operation fails.
    pub fn conflict_versions(
        &self,
        id: &str,
        path: &str,
    ) -> Result<ConflictVersionsView, HubError> {
        let pending = self.jobs.pending(id)?;
        if !pending.files.iter().any(|f| f.path == path) {
            return Err(HubError::BadRequest(format!(
                "{path} is not a conflicting file"
            )));
        }
        let versions = self.git().conflict_versions(path, 256 * 1024)?;
        Ok(ConflictVersionsView {
            path: path.to_owned(),
            base: versions.base,
            branch: versions.branch,
            change: versions.change,
            binary: versions.binary,
            truncated: versions.truncated,
        })
    }

    /// The jobs the hub knows, running and finished.
    pub fn jobs(&self) -> Vec<Job> {
        self.jobs.list()
    }

    /// Starts a job that clones the repository.
    ///
    /// # Errors
    ///
    /// As [`CloneManager::clone_repo`].
    pub fn clone_repo(&self, request: &CloneRequest) -> Result<Job, HubError> {
        self.clone.clone_repo(request)
    }

    pub(super) fn tidy(&self, git: &GitCli, log: &JobLog) {
        self.clone.tidy(git, log);
    }

    /// Starts a job that fetches origin.
    ///
    /// # Errors
    ///
    /// As [`CloneManager::sync`].
    pub fn sync(&self) -> Result<Job, HubError> {
        self.clone.sync(|| {})
    }

    // ---- branches ----

    /// The release branches on origin, newest first.
    ///
    /// # Errors
    ///
    /// [`HubError::Conflict`] when there is no clone yet; [`HubError::Internal`] when a git operation fails.
    pub fn release_branches(&self) -> Result<Vec<ReleaseBranch>, HubError> {
        let git = self.require_clone()?;
        let release = &self.config.release;
        Ok(release_branches(&git, &release.branch_prefix, &release.to)?)
    }

    /// What promoting `branch` to main would do (new release or patch, and why).
    ///
    /// # Errors
    ///
    /// [`HubError::Conflict`] when there is no clone yet; [`HubError::BadRequest`] when `branch` is not a release
    /// branch; [`HubError::NotFound`] when origin does not have it; [`HubError::Internal`] when a git operation fails.
    pub fn promotion(&self, branch: &str) -> Result<Detection, HubError> {
        let git = self.require_clone()?;
        let branch = self.rules.release_target(branch)?;
        git.rev_parse(&remote_ref(&branch))
            .map_err(|_| HubError::NotFound(format!("branch {branch} on origin")))?;
        Ok(detect(&git, &branch, &self.rules)?)
    }

    // ---- what a deploy changes ----

    fn comparable(value: &str) -> Result<&str, HubError> {
        if vdp_release::changes::is_comparable_ref(value) {
            Ok(value)
        } else {
            Err(HubError::BadRequest(format!(
                "`{value}` is not a commit id or origin/<branch>"
            )))
        }
    }

    /// The files between two commits, with the commits (and authors) that touched each.
    ///
    /// # Errors
    ///
    /// [`HubError::Conflict`] when there is no clone yet; [`HubError::BadRequest`] when `from` or `to` is not a commit id or `origin/<branch>`;
    /// [`HubError::NotFound`] when the clone does not have one of them (sync first); [`HubError::Internal`] when a git operation fails.
    pub fn changes(&self, from: &str, to: &str) -> Result<FileChanges, HubError> {
        let git = self.require_clone()?;
        let (from, to) = (Self::comparable(from)?, Self::comparable(to)?);
        file_changes(
            &git,
            &ChangesRequest {
                from,
                to,
                history: Some((from, to)),
            },
        )
        .map_err(|error| missing_revision(&git, &[from, to]).unwrap_or_else(|| error.into()))
    }

    /// What promoting `branch` changes on main: for a new release main becomes the branch; for a patch, the
    /// result of merging it (`git merge-tree`, nothing touched), with the paths that would conflict.
    ///
    /// # Errors
    ///
    /// As [`Hub::promotion`], and [`HubError::Internal`] when a git operation fails while comparing main with the branch.
    pub fn promotion_changes(&self, branch: &str) -> Result<FileChanges, HubError> {
        let detection = self.promotion(branch)?;
        let git = self.require_clone()?;
        let branch = self.rules.release_target(branch)?;
        let main = git.rev_parse(&remote_ref(&self.rules.main))?;
        let head = git.rev_parse(&remote_ref(&branch))?;
        if detection.nothing_to_promote {
            return Ok(file_changes(
                &git,
                &ChangesRequest {
                    from: &main,
                    to: &main,
                    history: None,
                },
            )?);
        }
        let (to, conflicts) = match detection.kind {
            vdp_release::PromotionKind::New => (head.clone(), Vec::new()),
            vdp_release::PromotionKind::Patch => {
                let merged = git.merge_tree(&main, &head)?;
                (merged.tree, merged.conflicts)
            }
        };
        let mut changes = file_changes(
            &git,
            &ChangesRequest {
                from: &main,
                to: &to,
                history: Some((&main, &head)),
            },
        )?;
        changes.conflicts = conflicts;
        Ok(changes)
    }

    /// One file's diff between two commits or trees.
    ///
    /// # Errors
    ///
    /// [`HubError::Conflict`] when there is no clone yet; [`HubError::BadRequest`] when `path` is empty or `from` or `to` is not a commit id or `origin/<branch>`;
    /// [`HubError::NotFound`] when the clone does not have `from` or `to` (sync first); [`HubError::Internal`] when a git operation fails.
    pub fn change_file(&self, from: &str, to: &str, path: &str) -> Result<FileDiff, HubError> {
        let git = self.require_clone()?;
        if path.is_empty() {
            return Err(HubError::BadRequest("path is required".into()));
        }
        let (from, to) = (Self::comparable(from)?, Self::comparable(to)?);
        file_diff(
            &git,
            &FileDiffRequest {
                from,
                to,
                path,
                limit: 256 * 1024,
            },
        )
        .map_err(|error| missing_revision(&git, &[from, to]).unwrap_or_else(|| error.into()))
    }
}

#[cfg(test)]
mod tests {
    use std::process::Command;
    use std::time::Duration;

    use vdp_notify::{Announcement, Delivery, NotifyError};

    use super::*;
    use crate::jobs::JobStatus;

    #[derive(Debug)]
    struct DummyMailer;

    impl Mailer for DummyMailer {
        fn readiness(&self) -> Result<(), String> {
            Ok(())
        }

        fn send(&self, _: &Announcement, _: &[String]) -> Result<Delivery, NotifyError> {
            unreachable!("test sends nothing")
        }
    }

    fn run_git(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["-c", "user.name=Seed", "-c", "user.email=seed@example.com"])
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }

    #[test]
    fn hub_git_injects_clone_identity_into_commits() {
        let dir = tempfile::tempdir().unwrap();
        let origin = dir.path().join("origin.git");
        let seed = dir.path().join("seed");
        let clone_dir = dir.path().join("clone");
        assert!(
            Command::new("git")
                .args(["init", "--bare"])
                .arg(&origin)
                .output()
                .unwrap()
                .status
                .success()
        );
        assert!(
            Command::new("git")
                .args(["clone", origin.to_str().unwrap(), seed.to_str().unwrap()])
                .output()
                .unwrap()
                .status
                .success()
        );
        run_git(&seed, &["checkout", "-b", "dev"]);
        std::fs::write(seed.join("README.md"), "seed\n").unwrap();
        run_git(&seed, &["add", "README.md"]);
        run_git(&seed, &["commit", "-m", "seed dev"]);
        run_git(&seed, &["push", "-u", "origin", "dev"]);

        let hub = Hub::new(
            HubConfig {
                repo_dir: clone_dir.clone(),
                repo_url: origin.to_string_lossy().into_owned(),
                release: ReleaseSettings::default(),
                jira_base_url: String::new(),
                excluded_fix_versions: Vec::new(),
                default_recipients: Vec::new(),
                keep_jobs: 10,
                git_timeout: None,
                conflict_timeout: Duration::from_secs(1),
                state_dir: None,
                gitlab: None,
                user_identity: None,
                release_dag: None,
            },
            HubServices {
                jira: JiraHandle::new(Err("jira off".into())),
                mailer: Arc::new(DummyMailer),
                validator: None,
                extensions: Vec::new(),
                integrations: None,
                server_token: None,
            },
        );

        let clone_job = hub.clone_repo(&CloneRequest { url: None }).unwrap();
        for _ in 0..500 {
            let current = hub.job(&clone_job.id, 0).unwrap();
            if current.status != JobStatus::Running {
                assert_eq!(current.status, JobStatus::Done, "{:?}", current.error);
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }

        hub.set_identity(&GitIdentity {
            name: "Release Manager".into(),
            email: "rm@example.com".into(),
        })
        .unwrap();

        let git = hub.git();
        // Overwrite .git/config after hub.git() is built so commits only get Release Manager if CloneManager injected it.
        run_git(
            &clone_dir,
            &["config", "--local", "user.name", "Fallback User"],
        );
        run_git(
            &clone_dir,
            &["config", "--local", "user.email", "fallback@example.com"],
        );

        git.checkout_reset("release/2026-Q1", "origin/dev").unwrap();
        git.commit_files(
            &[("note.txt".into(), "hello\n".into())],
            "test injected identity",
        )
        .unwrap()
        .expect("commit created");

        let who = run_git(&clone_dir, &["log", "-1", "--format=%an|%ae|%cn|%ce"]);
        assert_eq!(
            who,
            "Release Manager|rm@example.com|Release Manager|rm@example.com"
        );
    }
}
