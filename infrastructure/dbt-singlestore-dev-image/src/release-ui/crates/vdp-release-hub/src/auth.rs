//! Sign-in with a personal GitLab token. Only people who may force-push main and the release branches may
//! release; the hub checks that through the GitLab API and then pushes as them (over HTTPS, with their token),
//! so GitLab itself enforces it. Tokens live in memory only.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::io::Read;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use vdp_git::{Identity, PushTarget};
use vdp_secrets::{ExposeSecret, SecretString};

use crate::error::HubError;

/// Configuration errors when resolving [`GitLab`] settings.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GitLabConfigError {
    #[error(
        "{section} needs gitlab_url, gitlab_project and push_url (not derivable from {repo_url})"
    )]
    MissingFields { section: String, repo_url: String },
    #[error("[release_hub].auth must be \"gitlab\" or \"none\", not {0:?}")]
    InvalidAuth(String),
}

/// Settings used to resolve a [`GitLab`] connection when sign-in is enabled.
#[derive(Debug, Clone, Copy)]
pub struct GitLabSource<'a> {
    pub section: &'a str,
    pub repo_url: &'a str,
    pub gitlab_url: &'a str,
    pub fallback_gitlab_url: Option<&'a str>,
    pub gitlab_project: &'a str,
    pub push_url: &'a str,
}

/// Items per page asked of GitLab (its maximum).
const PAGE_SIZE: usize = 100;
/// Pages read at most: a server that ignores `page` would otherwise hand out the first one for ever.
const MAX_PAGES: u32 = 50;

/// Reads a list page by page (`page(1)`, `page(2)`, ...) until a page is not full, and returns all its items.
///
/// # Errors
///
/// The error of `page`; [`HubError::Internal`] when the list is longer than `MAX_PAGES` full pages.
fn read_pages(
    mut page: impl FnMut(u32) -> Result<Value, HubError>,
) -> Result<Vec<Value>, HubError> {
    let mut all = Vec::new();
    for number in 1..=MAX_PAGES {
        let Value::Array(items) = page(number)? else {
            return Ok(all);
        };
        let last = items.len() < PAGE_SIZE;
        all.extend(items);
        if last {
            return Ok(all);
        }
    }
    Err(HubError::Internal(format!(
        "GitLab returned more than {} protected branches",
        PAGE_SIZE * MAX_PAGES as usize
    )))
}

/// The trimmed string, or `None` when it is empty.
pub fn non_empty(value: &str) -> Option<String> {
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

/// The GitLab project the hub releases.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitLab {
    /// `https://git.example.com`.
    pub url: String,
    /// `vdp/dbt-vdp`.
    pub project: String,
    /// Where pushes go: `https://git.example.com/vdp/dbt-vdp.git`.
    pub push_url: String,
}

impl GitLab {
    /// Resolves a [`GitLab`] project from [`Self::from_repo_url`] and explicit overrides.
    ///
    /// # Errors
    ///
    /// [`GitLabConfigError::MissingFields`] when the URL, project or push URL is still empty after deriving them from
    /// `repo_url` and applying the overrides.
    pub fn resolve(source: GitLabSource<'_>) -> Result<Self, GitLabConfigError> {
        let mut gitlab = Self::from_repo_url(source.repo_url).unwrap_or(Self {
            url: String::new(),
            project: String::new(),
            push_url: String::new(),
        });
        if let Some(url) =
            non_empty(source.gitlab_url).or_else(|| source.fallback_gitlab_url.and_then(non_empty))
        {
            gitlab.url = url;
        }
        if let Some(project) = non_empty(source.gitlab_project) {
            gitlab.project = project;
        }
        if let Some(push) = non_empty(source.push_url) {
            gitlab.push_url = push;
        }
        if gitlab.url.is_empty() || gitlab.project.is_empty() || gitlab.push_url.is_empty() {
            return Err(GitLabConfigError::MissingFields {
                section: source.section.to_owned(),
                repo_url: source.repo_url.to_owned(),
            });
        }
        Ok(gitlab)
    }

    /// Resolves `[release_hub]` sign-in (`None` when `auth = "none"`).
    ///
    /// # Errors
    ///
    /// [`GitLabConfigError::InvalidAuth`] when `auth` is neither `gitlab` nor `none`; [`GitLabConfigError::MissingFields`]
    /// when GitLab sign-in is on but the project cannot be resolved (see [`GitLab::resolve`]).
    pub fn from_hub_settings(
        settings: &crate::HubSettings,
    ) -> Result<Option<Self>, GitLabConfigError> {
        match settings.auth.as_str() {
            "none" => {
                tracing::warn!(
                    "sign-in is off ([release_hub].auth = \"none\"): anyone who reaches the hub can release"
                );
                Ok(None)
            }
            "gitlab" => Self::resolve(GitLabSource {
                section: "[release_hub].auth = \"gitlab\"",
                repo_url: &settings.repo_url,
                gitlab_url: &settings.gitlab_url,
                fallback_gitlab_url: None,
                gitlab_project: &settings.gitlab_project,
                push_url: &settings.push_url,
            })
            .map(Some),
            other => Err(GitLabConfigError::InvalidAuth(other.to_owned())),
        }
    }

    /// From a clone URL: `git@host:group/project.git`, `ssh://git@host[:port]/group/project.git` or
    /// `https://host/group/project(.git)`.
    pub fn from_repo_url(repo_url: &str) -> Option<Self> {
        let repo_url = repo_url.trim();
        let (host, path) = if let Some(rest) = repo_url.strip_prefix("https://") {
            rest.split_once('/')?
        } else if let Some(rest) = repo_url.strip_prefix("ssh://") {
            let rest = rest.split_once('@').map_or(rest, |(_, r)| r);
            let (host, path) = rest.split_once('/')?;
            (host.split(':').next()?, path)
        } else {
            let rest = repo_url.split_once('@').map_or(repo_url, |(_, r)| r);
            rest.split_once(':')?
        };
        let project = path
            .trim_end_matches('/')
            .trim_end_matches(".git")
            .to_owned();
        if host.is_empty() || project.is_empty() {
            return None;
        }
        Some(Self {
            url: format!("https://{host}"),
            push_url: format!("https://{host}/{project}.git"),
            project,
        })
    }

    fn get(&self, token: &str, path: &str) -> Result<Value, HubError> {
        let url = format!("{}/api/v4{path}", self.url.trim_end_matches('/'));
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(20)))
            .build()
            .into();
        let mut response = agent
            .get(&url)
            .header("PRIVATE-TOKEN", token)
            .call()
            .map_err(|e| HubError::Internal(format!("GitLab is not reachable ({url}): {e}")))?;
        let status = response.status().as_u16();
        let mut body = String::new();
        response
            .body_mut()
            .as_reader()
            .take(4 * 1024 * 1024)
            .read_to_string(&mut body)
            .map_err(|e| HubError::Internal(format!("GitLab answer: {e}")))?;
        match status {
            200..=299 => serde_json::from_str(&body)
                .map_err(|e| HubError::Internal(format!("GitLab answer: {e}"))),
            401 => Err(HubError::Unauthorized(
                "GitLab refused the token (wrong, expired or revoked)".into(),
            )),
            403 | 404 => Err(HubError::Forbidden(format!(
                "the token has no access to {} (needs the read_api and write_repository scopes)",
                self.project
            ))),
            _ => Err(HubError::Internal(format!(
                "GitLab answered {status} for {path}"
            ))),
        }
    }

    /// Every item of a list endpoint (`path` without a query string), page after page.
    fn get_all(&self, token: &str, path: &str) -> Result<Vec<Value>, HubError> {
        read_pages(|number| self.get(token, &format!("{path}?per_page={PAGE_SIZE}&page={number}")))
    }

    /// Who the token belongs to.
    ///
    /// # Errors
    ///
    /// [`HubError::Unauthorized`] when GitLab refuses the token; [`HubError::Forbidden`] when the token has no access to the
    /// project; [`HubError::Internal`] when GitLab is unreachable or its answer cannot be read.
    pub fn user(&self, token: &str) -> Result<GitLabUser, HubError> {
        let user = self.get(token, "/user")?;
        let text = |v: &Value, key: &str| v[key].as_str().unwrap_or_default().to_owned();
        let email = Some(text(&user, "commit_email"))
            .filter(|e| e.contains('@'))
            .or_else(|| Some(text(&user, "email")).filter(|e| e.contains('@')))
            .or_else(|| Some(text(&user, "public_email")).filter(|e| e.contains('@')))
            .unwrap_or_default();
        Ok(GitLabUser {
            id: user["id"].as_u64().unwrap_or(0),
            username: text(&user, "username"),
            name: Some(text(&user, "name"))
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| text(&user, "username")),
            email,
        })
    }

    /// What `user` may do on each branch: `(label, a branch name the rule is tested with)`.
    ///
    /// # Errors
    ///
    /// As [`GitLab::user`]: [`HubError::Unauthorized`] when GitLab refuses the token; [`HubError::Forbidden`] when the token has no access to the
    /// project; [`HubError::Internal`] when GitLab is unreachable or its answer cannot be read.
    pub fn rights(
        &self,
        token: &str,
        user: &GitLabUser,
        branches: &[(String, String)],
    ) -> Result<Vec<BranchRight>, HubError> {
        let encoded = self.project.replace('/', "%2F");
        let project = self.get(token, &format!("/projects/{encoded}"))?;
        let access = |kind: &str| {
            project["permissions"][kind]["access_level"]
                .as_u64()
                .unwrap_or(0)
        };
        let level = access("project_access").max(access("group_access"));
        let protected = self.get_all(
            token,
            &format!("/projects/{}/protected_branches", project["id"]),
        )?;
        Ok(branches
            .iter()
            .map(|(label, sample)| branch_right(level, user.id, &protected, sample, label))
            .collect())
    }

    /// The newest pipeline GitLab ran for `sha` in this project (`None`: none yet).
    ///
    /// # Errors
    ///
    /// [`HubError::BadRequest`] when `sha` is not a commit id; otherwise as [`GitLab::user`].
    pub fn pipeline(&self, token: &str, sha: &str) -> Result<Option<Pipeline>, HubError> {
        if sha.len() < 7 || !sha.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(HubError::BadRequest(format!("`{sha}` is not a commit id")));
        }
        let encoded = self.project.replace('/', "%2F");
        let list = self.get(
            token,
            &format!("/projects/{encoded}/pipelines?sha={sha}&per_page=1"),
        )?;
        Ok(list.as_array().and_then(|l| l.first()).map(|p| Pipeline {
            id: p["id"].as_u64().unwrap_or(0),
            status: p["status"].as_str().unwrap_or_default().to_owned(),
            branch: p["ref"].as_str().unwrap_or_default().to_owned(),
            web_url: p["web_url"].as_str().unwrap_or_default().to_owned(),
        }))
    }

    /// Who the token belongs to, and whether they may release (force-push `main` and the release branches).
    ///
    /// # Errors
    ///
    /// As [`GitLab::user`]: [`HubError::Unauthorized`] when GitLab refuses the token; [`HubError::Forbidden`] when the token has no access to the
    /// project; [`HubError::Internal`] when GitLab is unreachable or its answer cannot be read. A person without release rights is not an error: it is reported
    /// in the returned [`SessionUser`].
    pub fn sign_in(
        &self,
        token: &str,
        main: &str,
        release_prefix: &str,
    ) -> Result<SessionUser, HubError> {
        let user = self.user(token)?;
        let rights = self.rights(
            token,
            &user,
            &[
                (main.to_owned(), main.to_owned()),
                (
                    format!("{release_prefix}*"),
                    format!("{release_prefix}2099_DROP99"),
                ),
            ],
        )?;
        let mut reasons: Vec<String> = rights
            .iter()
            .filter(|r| !r.force)
            .filter_map(|r| r.reason.clone())
            .collect();
        if user.email.is_empty() {
            reasons
                .push("your GitLab account has no commit email: set one, commits need it".into());
        }
        Ok(SessionUser {
            username: user.username,
            name: user.name,
            email: user.email,
            can_release: reasons.is_empty(),
            reasons,
            rights: BTreeMap::new(),
        })
    }
}

/// A CI pipeline (`status`: created, pending, running, success, failed, canceled, skipped, manual, ...).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Pipeline {
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub id: u64,
    pub status: String,
    pub branch: String,
    pub web_url: String,
}

/// A GitLab account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitLabUser {
    pub id: u64,
    pub username: String,
    pub name: String,
    pub email: String,
}

/// What a person may do with one branch (or branch pattern).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct BranchRight {
    /// `CBT`, `main`, `feature/*`.
    pub branch: String,
    pub push: bool,
    pub force: bool,
    /// Why not (push, or force push), when not.
    pub reason: Option<String>,
}

/// `*` anywhere in a protected-branch name matches anything (GitLab's wildcards).
fn wildcard(pattern: &str, name: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    if parts.len() == 1 {
        return pattern == name;
    }
    let mut rest = name;
    for (i, part) in parts.iter().enumerate() {
        if i == 0 {
            let Some(after) = rest.strip_prefix(part) else {
                return false;
            };
            rest = after;
        } else if i == parts.len() - 1 {
            return rest.ends_with(part);
        } else {
            let Some(at) = rest.find(part) else {
                return false;
            };
            rest = &rest[at + part.len()..];
        }
    }
    true
}

/// What the user may do on `branch` under GitLab's rules: an unprotected branch takes pushes and force pushes
/// from Developers up; a protected one from its push levels (or named users), force only when allowed.
fn branch_right(
    level: u64,
    user_id: u64,
    protected: &[Value],
    branch: &str,
    label: &str,
) -> BranchRight {
    const DEVELOPER: u64 = 30;
    let right = |push: bool, force: bool, reason: Option<String>| BranchRight {
        branch: label.to_owned(),
        push,
        force,
        reason,
    };
    let rule = protected
        .iter()
        .find(|p| p["name"].as_str().is_some_and(|n| n == branch))
        .or_else(|| {
            protected
                .iter()
                .find(|p| p["name"].as_str().is_some_and(|n| wildcard(n, branch)))
        });
    let Some(rule) = rule else {
        return if level >= DEVELOPER {
            right(true, true, None)
        } else {
            right(
                false,
                false,
                Some(format!(
                    "{label}: Developer access or more is needed to push"
                )),
            )
        };
    };
    let may_push = rule["push_access_levels"].as_array().is_some_and(|levels| {
        levels.iter().any(|l| {
            let required = l["access_level"].as_u64().unwrap_or(0);
            (required > 0 && l["user_id"].is_null() && l["group_id"].is_null() && level >= required)
                || l["user_id"].as_u64() == Some(user_id)
        })
    });
    if !may_push {
        return right(
            false,
            false,
            Some(format!(
                "{label} is protected: you are not allowed to push to it"
            )),
        );
    }
    if rule["allow_force_push"].as_bool() != Some(true) {
        return right(
            true,
            false,
            Some(format!(
                "{label} is protected without \"Allowed to force push\": force push (needed to release) is refused"
            )),
        );
    }
    right(true, true, None)
}

/// `None` when the user may force-push `branch`; otherwise why not.
#[cfg(test)]
fn force_push_refused(
    level: u64,
    user_id: u64,
    protected: &[Value],
    branch: &str,
    label: &str,
) -> Option<String> {
    let right = branch_right(level, user_id, protected, branch, label);
    (!right.force).then(|| right.reason.unwrap_or_default())
}

/// Who signed in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SessionUser {
    pub username: String,
    pub name: String,
    pub email: String,
    /// May force-push main and the release branches: may release, patch and promote.
    pub can_release: bool,
    /// Why not, when not.
    pub reasons: Vec<String>,
    /// Per extension (by its URL segment, e.g. `vaultspeed`) and per branch of its repository: what this person
    /// may push. Serialised next to the other fields, so the UI reads `user.vaultspeed`.
    #[serde(flatten)]
    #[cfg_attr(feature = "ts", ts(flatten))]
    pub rights: BTreeMap<String, Vec<BranchRight>>,
}

impl SessionUser {
    /// The right of an extension for `branch` (exact names first, then patterns such as `feature/*`).
    pub fn right(&self, extension: &str, branch: &str) -> Option<&BranchRight> {
        let rights = self.rights.get(extension)?;
        rights
            .iter()
            .find(|r| r.branch == branch)
            .or_else(|| rights.iter().find(|r| wildcard(&r.branch, branch)))
    }
}

/// A signed-in person: what jobs run as.
#[derive(Debug, Clone)]
pub struct Session {
    pub user: SessionUser,
    token: SecretString,
    expires: Instant,
}

impl Session {
    /// A session of `user` that starts now and lasts [`SESSION_HOURS`].
    pub(crate) fn new(user: SessionUser, token: SecretString) -> Self {
        Self {
            user,
            token,
            expires: Instant::now() + Duration::from_secs(SESSION_HOURS * 3600),
        }
    }

    fn is_valid(&self) -> bool {
        self.expires > Instant::now()
    }

    /// The git identity commits are made in: the person's name and email.
    pub fn identity(&self) -> Identity {
        Identity {
            name: self.user.name.clone(),
            email: self.user.email.clone(),
        }
    }

    /// The person's token, for GitLab API calls made on their behalf.
    pub(crate) fn token(&self) -> &str {
        self.token.expose_secret()
    }

    /// Pushes to the project's push URL, with the person's token.
    pub fn push_target(&self, gitlab: &GitLab) -> PushTarget {
        PushTarget::Url {
            url: gitlab.push_url.clone(),
            token: self.token.clone(),
        }
    }
}

/// The sessions of this process (memory only: a restart signs everyone out).
#[derive(Debug, Default)]
pub struct Sessions {
    map: Mutex<HashMap<String, Session>>,
}

/// A session lasts this long.
pub const SESSION_HOURS: u64 = 12;

/// 24 random bytes of the system (`/dev/urandom`) as hex. A session id is a password for 12 hours, so there is no
/// weaker source to fall back on: without the system's, nobody signs in.
fn random_id() -> std::io::Result<String> {
    let mut bytes = [0u8; 24];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(bytes.iter().fold(String::with_capacity(48), |mut id, b| {
        let _ = write!(id, "{b:02x}");
        id
    }))
}

impl Sessions {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Session>> {
        self.map
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Stores a session for `user` and returns its id. Expired sessions are dropped.
    ///
    /// # Errors
    ///
    /// [`HubError::Internal`] when the system has no random source for the id (`/dev/urandom`).
    pub fn create(&self, user: SessionUser, token: SecretString) -> Result<String, HubError> {
        let id = random_id().map_err(|e| {
            HubError::Internal(format!("no session id: /dev/urandom cannot be read ({e})"))
        })?;
        let mut map = self.lock();
        map.retain(|_, s| s.expires > Instant::now());
        map.insert(id.clone(), Session::new(user, token));
        Ok(id)
    }

    /// The session with this `id`, `None` when it is unknown or has expired.
    pub fn get(&self, id: &str) -> Option<Session> {
        let map = self.lock();
        map.get(id).filter(|s| s.is_valid()).cloned()
    }

    /// Forgets the session.
    pub fn remove(&self, id: &str) {
        self.lock().remove(id);
    }
}

/// A failed sign-in of the hub itself is tried again after this long.
const SERVER_RETRY: Duration = Duration::from_mins(1);

/// The hub's own sign-in: the server's secrets hold a personal GitLab token (`[release_hub].token_secret`, default
/// `GITLAB_PAT`), so the hub signs in with it by itself and requests without a session of their own act as its
/// owner. The sign-in is checked again every [`SESSION_HOURS`]; a failed one is tried again after a minute.
pub(crate) struct ServerLogin {
    token: SecretString,
    state: Mutex<ServerState>,
    /// Held by the one thread that signs in: the others go on with what is known.
    refreshing: Mutex<()>,
}

#[derive(Default)]
struct ServerState {
    session: Option<Session>,
    /// When the last sign-in failed.
    failed: Option<Instant>,
    /// Why it failed (cleared by the next sign-in that works).
    error: Option<String>,
}

impl std::fmt::Debug for ServerLogin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServerLogin")
            .field("token", &"<redacted>")
            .finish_non_exhaustive()
    }
}

impl ServerLogin {
    pub(crate) fn new(token: SecretString) -> Self {
        Self {
            token,
            state: Mutex::new(ServerState::default()),
            refreshing: Mutex::new(()),
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, ServerState> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The hub's session, signing in with `sign_in` (given the token) when there is none yet, the last attempt
    /// failed more than a minute ago, or the session is due for a new check. One thread signs in at a time; the
    /// others get what is known meanwhile. A session that is due stays in use until GitLab refuses the token:
    /// when GitLab cannot be reached, the hub goes on as who it was.
    pub(crate) fn session(
        &self,
        sign_in: impl FnOnce(&str) -> Result<SessionUser, HubError>,
    ) -> Option<Session> {
        let due = |state: &ServerState| match (&state.session, state.failed) {
            (_, Some(at)) if at.elapsed() < SERVER_RETRY => false,
            (Some(session), _) => !session.is_valid(),
            (None, _) => true,
        };
        if !due(&self.state()) {
            return self.state().session.clone();
        }
        let Ok(_one_at_a_time) = self.refreshing.try_lock() else {
            return self.state().session.clone();
        };
        if !due(&self.state()) {
            return self.state().session.clone();
        }
        let result = sign_in(self.token.expose_secret());
        let mut state = self.state();
        match result {
            Ok(user) => {
                tracing::info!(
                    user = %user.username,
                    can_release = user.can_release,
                    "the hub signed in with the server's GitLab token"
                );
                state.session = Some(Session::new(user, self.token.clone()));
                state.failed = None;
                state.error = None;
            }
            Err(error) => {
                tracing::warn!("the hub could not sign in with the server's GitLab token: {error}");
                if !matches!(error, HubError::Internal(_)) {
                    // GitLab answered and refused: the token no longer stands for anyone.
                    state.session = None;
                }
                state.failed = Some(Instant::now());
                state.error = Some(error.to_string());
            }
        }
        state.session.clone()
    }

    /// Why the last sign-in failed, when it did (the status of the server's token for the UI).
    pub(crate) fn failure(&self) -> Option<String> {
        self.state().error.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page_of(first: usize, count: usize) -> Value {
        Value::Array(
            (first..first + count)
                .map(|n| serde_json::json!({"name": format!("b{n}")}))
                .collect(),
        )
    }

    #[test]
    fn a_list_is_read_page_after_page_until_one_is_not_full() {
        let mut asked = Vec::new();
        let all = read_pages(|number| {
            asked.push(number);
            Ok(match number {
                1 => page_of(0, 100),
                2 => page_of(100, 100),
                _ => page_of(200, 37),
            })
        })
        .unwrap();
        assert_eq!(asked, [1, 2, 3]);
        assert_eq!(all.len(), 237);
        assert_eq!(all[236]["name"], "b236");
    }

    #[test]
    fn a_list_of_exactly_full_pages_ends_at_the_empty_one() {
        let mut asked = 0;
        let all = read_pages(|number| {
            asked += 1;
            Ok(if number == 1 {
                page_of(0, 100)
            } else {
                page_of(0, 0)
            })
        })
        .unwrap();
        assert_eq!((asked, all.len()), (2, 100));
    }

    #[test]
    fn a_short_first_page_is_the_whole_list_and_a_non_list_is_empty() {
        let mut asked = 0;
        let all = read_pages(|_| {
            asked += 1;
            Ok(page_of(0, 3))
        })
        .unwrap();
        assert_eq!((asked, all.len()), (1, 3));
        assert!(
            read_pages(|_| Ok(serde_json::json!({"message": "x"})))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn paging_stops_with_an_error_for_a_server_that_never_ends_it() {
        let mut asked = 0;
        let error = read_pages(|_| {
            asked += 1;
            Ok(page_of(0, 100))
        })
        .unwrap_err();
        assert_eq!(asked, MAX_PAGES);
        assert!(
            matches!(&error, HubError::Internal(m) if m.contains("more than 5000")),
            "{error:?}"
        );
    }

    #[test]
    fn a_page_that_fails_fails_the_list() {
        let error = read_pages(|number| {
            if number == 1 {
                Ok(page_of(0, 100))
            } else {
                Err(HubError::Unauthorized("token".into()))
            }
        })
        .unwrap_err();
        assert!(matches!(error, HubError::Unauthorized(_)));
    }
    use serde_json::json;

    fn person() -> SessionUser {
        SessionUser {
            username: "person1".into(),
            name: "Person One".into(),
            email: "person1@example.com".into(),
            can_release: true,
            reasons: Vec::new(),
            rights: BTreeMap::new(),
        }
    }

    #[test]
    fn the_server_login_signs_in_once_and_waits_before_trying_a_failed_one_again() {
        let login = ServerLogin::new("glpat-server".into());
        let mut calls = 0;
        let session = login
            .session(|token| {
                calls += 1;
                assert_eq!(token, "glpat-server");
                Ok(person())
            })
            .expect("signed in");
        assert_eq!(session.user.username, "person1");
        assert_eq!(session.token(), "glpat-server");
        // The session is kept: no second sign-in.
        assert!(login.session(|_| unreachable!("still valid")).is_some());
        assert_eq!(calls, 1);
        assert!(!format!("{login:?}").contains("glpat-server"));

        let refused = ServerLogin::new("glpat-revoked".into());
        assert!(
            refused
                .session(|_| Err(HubError::Unauthorized("revoked".into())))
                .is_none()
        );
        // Within the minute after a failure GitLab is not asked again, and the reason is kept for the status.
        assert!(refused.session(|_| unreachable!("too soon")).is_none());
        assert_eq!(refused.failure().as_deref(), Some("revoked"));
        assert_eq!(login.failure(), None);
    }

    #[test]
    fn a_due_server_session_survives_an_unreachable_gitlab_but_not_a_refused_token() {
        let login = ServerLogin::new("glpat-server".into());
        login.session(|_| Ok(person())).expect("signed in");
        let expire = |login: &ServerLogin| {
            let mut state = login.state();
            state.session.as_mut().unwrap().expires = Instant::now();
            state.failed = None;
        };

        expire(&login);
        let kept = login.session(|_| Err(HubError::Internal("GitLab is not reachable".into())));
        assert!(kept.is_some(), "an unreachable GitLab signs nobody out");

        expire(&login);
        let dropped = login.session(|_| Err(HubError::Unauthorized("revoked".into())));
        assert!(dropped.is_none(), "a refused token stands for nobody");
    }

    #[test]
    fn gitlab_from_repo_urls() {
        let expected = GitLab {
            url: "https://git.example.com".into(),
            project: "vdp/dbt-vdp".into(),
            push_url: "https://git.example.com/vdp/dbt-vdp.git".into(),
        };
        for url in [
            "git@git.example.com:vdp/dbt-vdp.git",
            "ssh://git@git.example.com:2222/vdp/dbt-vdp.git",
            "https://git.example.com/vdp/dbt-vdp",
            "https://git.example.com/vdp/dbt-vdp.git",
        ] {
            assert_eq!(
                GitLab::from_repo_url(url).as_ref(),
                Some(&expected),
                "{url}"
            );
        }
        assert!(GitLab::from_repo_url("/tmp/origin.git").is_none());
    }

    #[test]
    fn force_push_rights() {
        let protected = [
            json!({"name": "main", "allow_force_push": true,
                   "push_access_levels": [{"access_level": 40, "user_id": null, "group_id": null}]}),
            json!({"name": "release/*", "allow_force_push": false,
                   "push_access_levels": [{"access_level": 40, "user_id": null, "group_id": null}]}),
        ];
        assert_eq!(force_push_refused(40, 1, &protected, "main", "main"), None);
        assert!(force_push_refused(30, 1, &protected, "main", "main").is_some());
        let release = force_push_refused(40, 1, &protected, "release/2099_DROP99", "release/*");
        assert!(release.unwrap().contains("force push"));
        assert_eq!(
            force_push_refused(30, 1, &protected, "feature/x", "feature/*"),
            None
        );
        assert!(force_push_refused(20, 1, &protected, "feature/x", "feature/*").is_some());
        let personal = [json!({"name": "main", "allow_force_push": true,
            "push_access_levels": [{"access_level": 0, "user_id": 7, "group_id": null}]})];
        assert_eq!(force_push_refused(10, 7, &personal, "main", "main"), None);
        assert!(wildcard("release/*", "release/2026_DROP25"));
        assert!(!wildcard("release/*", "main"));
    }

    #[test]
    fn gitlab_resolve_table_matches_all_config_sources() {
        let none_settings = crate::HubSettings {
            auth: "none".into(),
            ..crate::HubSettings::default()
        };
        assert_eq!(GitLab::from_hub_settings(&none_settings).unwrap(), None);

        let derived_settings = crate::HubSettings::default();
        assert_eq!(
            GitLab::from_hub_settings(&derived_settings).unwrap(),
            Some(GitLab {
                url: "https://git.example.com".into(),
                project: "vdp/dbt-vdp".into(),
                push_url: "https://git.example.com/vdp/dbt-vdp.git".into(),
            })
        );

        let bad_auth = crate::HubSettings {
            auth: "oauth".into(),
            ..crate::HubSettings::default()
        };
        let bad_err = GitLab::from_hub_settings(&bad_auth).unwrap_err();
        assert_eq!(bad_err, GitLabConfigError::InvalidAuth("oauth".into()));
        assert_eq!(
            bad_err.to_string(),
            "[release_hub].auth must be \"gitlab\" or \"none\", not \"oauth\""
        );

        let overridden = GitLab::resolve(GitLabSource {
            section: "[release_hub.vaultspeed]",
            repo_url: "git@git.example.com:vdp/dbt-vdp.git",
            gitlab_url: " https://custom.example ",
            fallback_gitlab_url: Some("https://fallback.example"),
            gitlab_project: "custom/repo",
            push_url: "https://custom.example/custom/repo.git",
        })
        .unwrap();
        assert_eq!(
            overridden,
            GitLab {
                url: "https://custom.example".into(),
                project: "custom/repo".into(),
                push_url: "https://custom.example/custom/repo.git".into(),
            }
        );

        let fallback = GitLab::resolve(GitLabSource {
            section: "[release_hub.vaultspeed]",
            repo_url: "   ",
            gitlab_url: " ",
            fallback_gitlab_url: Some("https://fallback.example"),
            gitlab_project: "vdp/vs",
            push_url: "https://fallback.example/vdp/vs.git",
        })
        .unwrap();
        assert_eq!(
            fallback,
            GitLab {
                url: "https://fallback.example".into(),
                project: "vdp/vs".into(),
                push_url: "https://fallback.example/vdp/vs.git".into(),
            }
        );

        let missing = GitLab::resolve(GitLabSource {
            section: "[release_hub.ext]",
            repo_url: "/tmp/origin.git",
            gitlab_url: "",
            fallback_gitlab_url: None,
            gitlab_project: "",
            push_url: "",
        })
        .unwrap_err();
        assert_eq!(
            missing,
            GitLabConfigError::MissingFields {
                section: "[release_hub.ext]".into(),
                repo_url: "/tmp/origin.git".into(),
            }
        );
        assert_eq!(
            missing.to_string(),
            "[release_hub.ext] needs gitlab_url, gitlab_project and push_url (not derivable from /tmp/origin.git)"
        );
    }
}
