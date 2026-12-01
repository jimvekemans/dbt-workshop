//! The request and response bodies of the API (`/api/v1`). Their TypeScript twins are generated with the `ts`
//! feature, so the frontend is type-checked against them.

use serde::{Deserialize, Serialize};
use vdp_notify::{Announcement, Delivery};
use vdp_release::{
    Analysis, AnalysisKind, OnConflictChoice, OriginState, PromotionKind, StrategyChoice,
};

use vdp_secrets::SecretString;

use crate::jobs::Job;

/// The clone.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct RepoStatus {
    pub dir: String,
    pub cloned: bool,
    pub origin_url: Option<String>,
    pub head: Option<String>,
    pub dirty: bool,
    /// When origin was last fetched (ms since the epoch).
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub last_fetch: Option<i64>,
    /// What blocks or endangers the next job (empty: healthy). Not checked while a job runs.
    pub health: Vec<HealthProblem>,
}

/// One thing wrong with the clone; `POST /repo/repair` fixes all of them (or re-clone when `broken`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct HealthProblem {
    /// `in_progress`, `index_lock`, `dirty`, `local_branches` or `broken`.
    pub code: String,
    pub detail: String,
}

/// The git identity commits are made with.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct GitIdentity {
    pub name: String,
    pub email: String,
}

/// Whether an integration can be used, and if not, why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Readiness {
    pub ready: bool,
    pub detail: Option<String>,
    /// Where the credentials in use come from. The UI can always save its own: they go before the server's.
    pub credentials: CredentialSource,
    /// The account, when it is the user's email: of credentials saved from the UI (the git identity's email when
    /// they were saved), or of a token or password in the server's secrets that came without an account.
    pub account: Option<String>,
    /// What the integration's server said when the credentials were last tried on it. `refused` makes `ready`
    /// false, with the reason in `detail`.
    pub check: CredentialCheck,
}

impl Readiness {
    /// A ready state for `Ok`, else a not-ready state carrying the error text as detail.
    pub fn from_result(
        result: Result<(), String>,
        credentials: CredentialSource,
        account: Option<String>,
    ) -> Self {
        let (ready, detail) = match result {
            Ok(()) => (true, None),
            Err(detail) => (false, Some(detail)),
        };
        Self {
            ready,
            detail,
            credentials,
            account,
            check: CredentialCheck::Unchecked,
        }
    }
}

/// What a server said about an integration's credentials when they were tried on it: when they are put in place (at
/// start, saved from the UI, bound to the user) and on `POST /credentials/<service>/check`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum CredentialCheck {
    /// The server accepted them.
    Accepted,
    /// The server refused them (wrong, expired or revoked).
    Refused,
    /// The server could not be asked: the credentials may still be fine.
    Unreachable,
    /// Nothing was tried: there are no credentials, or this integration cannot check them.
    Unchecked,
}

/// Where the credentials of an integration (Jira, SMTP) come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum CredentialSource {
    /// The server's secrets (Vault, the dotenv file, the environment). The UI can save credentials that go before
    /// them; removing those returns here.
    Server,
    /// Saved from the UI (`PUT /credentials/<service>`), kept on the server.
    Saved,
    /// None yet: the UI may save them.
    Missing,
}

/// `PUT /credentials/jira`: the API token of the Jira account; it goes before a token of the server's secrets. The account is
/// the email of the git identity commits are made with (the signed-in person's, else the clone's). Kept on the
/// server; never part of a response or a log line.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(deny_unknown_fields)]
pub struct JiraCredentials {
    /// The account's API token (Atlassian: Account settings, Security, API tokens).
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub token: SecretString,
}

/// `PUT /credentials/smtp`: the password of the SMTP account announcements are sent with; it goes before a password
/// of the server's secrets. The account is the git identity's email, as for Jira. Kept on the server; never part of a response or a
/// log line.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(deny_unknown_fields)]
pub struct SmtpCredentials {
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub password: SecretString,
}

/// The defaults the UI proposes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Defaults {
    pub repo_url: String,
    pub source: String,
    pub main: String,
    pub branch_prefix: String,
    pub ticket_prefix: String,
    pub recipients: Vec<String>,
    /// The Airflow DAG a new release may get DROP-specific steps in (`[release_hub].release_dag`); `null`: the hub
    /// offers no such step.
    pub release_dag: Option<String>,
}

/// `GET /status`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Status {
    pub version: String,
    /// `gitlab`: sign in with a GitLab token; `none`: no sign-in (local use).
    pub auth: String,
    /// Who the request acts as (with `auth: gitlab`): the person who signed in, else the owner of the GitLab token
    /// in the server's secrets.
    pub user: Option<crate::auth::SessionUser>,
    /// `user` is the owner of the server's GitLab token (the hub signed in by itself); nobody signed in here.
    pub server_user: bool,
    /// Why the hub's own sign-in with the server's GitLab token last failed (`null`: there is no such token, or
    /// it works): GitLab refused it, or cannot be reached.
    pub server_sign_in: Option<String>,
    pub repo: RepoStatus,
    /// Who commits without sign-in: the clone's own identity, else the one the hub took over at start.
    pub identity: Option<GitIdentity>,
    /// `identity` is the git identity of the user who started the hub (their git config), as the clone has none of
    /// its own; `PUT /identity` sets one for the clone.
    pub identity_inherited: bool,
    pub jira: Readiness,
    pub smtp: Readiness,
    pub active_job: Option<Job>,
    pub defaults: Defaults,
    /// The registered extensions' summaries by segment (`vaultspeed`: the framework repository), serialised next
    /// to the other fields.
    #[serde(flatten)]
    #[cfg_attr(feature = "ts", ts(flatten))]
    pub extensions: std::collections::BTreeMap<String, ExtensionSummary>,
}

/// One extension's summary: arbitrary JSON, which the hub only passes on.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(type = "unknown"))]
pub struct ExtensionSummary(pub serde_json::Value);

// By hand: `#[serde(transparent)]` is not understood by the TypeScript derive next to `ts(type)`.
impl Serialize for ExtensionSummary {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for ExtensionSummary {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        serde_json::Value::deserialize(deserializer).map(Self)
    }
}

/// `POST /repo/clone`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(deny_unknown_fields)]
pub struct CloneRequest {
    /// Default: `[release_hub].repo_url`.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub url: Option<String>,
}

/// `POST /analyses`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(deny_unknown_fields)]
pub struct AnalysisCreate {
    pub kind: AnalysisKind,
    /// The target DROP. For a patch it defaults to the release branch's suffix.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub fix_version: Option<String>,
    /// Default: `[release].from`.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub source: Option<String>,
    /// A release: default `[release].to`. A patch: the release branch (required).
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub compare: Option<String>,
    /// Keep tickets without a DROP fix version by default (the CLI's `--keep-empty-fixversions`).
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub keep_empty: Option<bool>,
}

/// A stored analysis.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AnalysisView {
    pub id: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub created: i64,
    /// The release branch it is for: proposed for a release, the patched branch for a patch.
    pub branch: String,
    pub analysis: Analysis,
    /// Reverted (release) or added (patch).
    pub selection: Vec<String>,
    /// The source or compare branch moved since: execute is refused.
    pub stale: bool,
    /// Bumped by every selection change: send it back so two people do not overwrite each other's board.
    pub version: u32,
}

/// One line of `GET /analyses`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AnalysisSummary {
    pub id: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub created: i64,
    pub kind: AnalysisKind,
    pub fix_version: String,
    pub branch: String,
    pub tickets: u32,
    pub selected: u32,
}

/// `PUT /analyses/{id}/selection`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(deny_unknown_fields)]
pub struct SelectionUpdate {
    pub selection: Vec<String>,
    /// The `version` the board was loaded at; a newer one on the server is a 409.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub version: Option<u32>,
}

/// `POST /releases`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(deny_unknown_fields)]
pub struct ReleaseCreate {
    pub analysis_id: String,
    /// Default: the analysis' branch.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub branch: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub dry_run: Option<bool>,
    /// Recreate the branch and push with a lease on what origin has. A preview of a branch origin already has is
    /// refused without it, as the run is: send it with the preview of a recreate too.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub force: Option<bool>,
    /// The `origin` of the preview's outcome: executing refuses if origin moved since.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub expect: Option<OriginState>,
    /// The preview's `losses` (commits only the old branch has) were shown and accepted.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub accept_losses: Option<bool>,
    /// Pause on a conflict (default) or resolve it for the reverted side automatically.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub on_conflict: Option<OnConflictChoice>,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub strategy: Option<StrategyChoice>,
}

/// `POST /patches`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(deny_unknown_fields)]
pub struct PatchCreate {
    pub analysis_id: String,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub dry_run: Option<bool>,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub on_conflict: Option<OnConflictChoice>,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub strategy: Option<StrategyChoice>,
}

/// `GET /release-branches/{branch}/dag`: the release DAG (`[release_hub].release_dag`) as origin has it on a
/// release branch. A new release may get DROP-specific steps in it before it is promoted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ReleaseDag {
    pub branch: String,
    /// The file, relative to the repository.
    pub path: String,
    /// The branch head the content was read at: send it back as `expect`.
    pub head: String,
    /// `None`: the branch has no such file (saving creates it).
    pub content: Option<String>,
    /// Whether it may be changed here: only on a new release, not once main has it (a patch).
    pub editable: bool,
    /// Why not, when not.
    pub reason: Option<String>,
}

/// `PUT /release-branches/{branch}/dag`: commit the edited DAG on the release branch and push it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(deny_unknown_fields)]
pub struct ReleaseDagUpdate {
    /// The whole file.
    pub content: String,
    /// The `head` the editor loaded the file at: refused if the branch moved since.
    pub expect: String,
    /// The commit message. Default: `Release DAG steps <DROP>`.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub message: Option<String>,
}

/// What a DAG edit did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct DagEdit {
    pub branch: String,
    pub path: String,
    /// The branch head before the edit.
    pub origin_head: String,
    /// The new commit; `None`: the file was already like that, nothing was committed.
    pub commit: Option<String>,
    pub pushed: bool,
}

/// `GET /jobs/{id}/conflict?path=`: the three versions of a conflicting file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ConflictVersionsView {
    pub path: String,
    /// The common ancestor.
    pub base: Option<String>,
    /// The release branch as it is.
    pub branch: Option<String>,
    /// What the step would make of it (the revert's or the pick's version).
    pub change: Option<String>,
    pub binary: bool,
    pub truncated: bool,
}

/// `auto` detects new or patch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum PromotionChoice {
    #[default]
    Auto,
    New,
    Patch,
}

impl PromotionChoice {
    /// The promotion kind the choice forces; `None` for `Auto` (detect it).
    pub const fn kind(self) -> Option<PromotionKind> {
        match self {
            Self::Auto => None,
            Self::New => Some(PromotionKind::New),
            Self::Patch => Some(PromotionKind::Patch),
        }
    }
}

/// `POST /promotions`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(deny_unknown_fields)]
pub struct PromotionCreate {
    pub branch: String,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub kind: Option<PromotionChoice>,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub dry_run: Option<bool>,
    /// The preview's `main_before`: executing refuses if main moved since.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub expect_main: Option<String>,
    /// The preview's `release_head`: executing refuses if the release branch on origin moved since.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub expect_release: Option<String>,
    /// Promoting an older release than main has (a rollback) was shown and accepted.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub accept_rollback: Option<bool>,
    /// The commits a new promotion drops from main were shown and accepted.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub accept_losses: Option<bool>,
}

/// `POST /announcements`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(deny_unknown_fields)]
pub struct AnnouncementSend {
    pub analysis_id: String,
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub branch: Option<String>,
    pub recipients: Vec<String>,
}

/// The answer to `POST /announcements`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AnnouncementSent {
    pub delivery: Delivery,
    pub announcement: Announcement,
}

/// `POST /session`.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(deny_unknown_fields)]
pub struct SignIn {
    /// A personal GitLab access token (scopes: read_api, write_repository).
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub token: SecretString,
}

/// An error body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ApiError {
    pub code: String,
    pub error: String,
}
