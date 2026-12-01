//! Jira and SMTP while the hub runs: credentials can be saved from the UI (`PUT /credentials/jira`,
//! `PUT /credentials/smtp`), whether or not the server's secrets hold some: the saved ones go before them. The hub then builds a new Jira client or mailer with the
//! factories of [`Integrations`] and swaps it in; extensions read Jira through the same [`JiraHandle`].
//!
//! The Jira account, the SMTP account and the git identity are one person. So when the server's secrets hold a token
//! or password without its account ([`ServerCredentials::SecretOnly`]), the account is the email of the hub's user,
//! and the same factories build the client as soon as the hub knows who that is.
//!
//! Saved credentials are kept in `<state_dir>/credentials.json` (mode 0600 on Unix), or in memory without a state
//! directory. They never reach a response or a log line.

use std::path::Path;
use std::sync::{Arc, RwLock};

use vdp_jira::IssueTracker;
use vdp_notify::Mailer;
pub use vdp_notify::Verification;
use vdp_secrets::{ExposeSecret, SecretString};

/// A secret written out as text: only `credentials.json` gets one (reading a secret needs no helper).
fn expose_in_file<S: serde::Serializer>(
    secret: &SecretString,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(secret.expose_secret())
}

/// An account saved from the UI: `user` is the git identity's email (the person's Jira and mail account), `secret`
/// the Jira API token or the SMTP password.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Account {
    pub user: String,
    #[serde(serialize_with = "expose_in_file")]
    pub secret: SecretString,
}

/// The hub's Jira client, replaceable while the hub runs. `Err` holds why Jira is not available.
pub struct JiraHandle {
    current: RwLock<Result<Arc<dyn IssueTracker>, String>>,
}

impl std::fmt::Debug for JiraHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let state = self.get().map(|_| "<jira>");
        f.debug_struct("JiraHandle")
            .field("current", &state)
            .finish()
    }
}

impl JiraHandle {
    /// A handle on `tracker` (`Err`: why there is none).
    pub fn new(tracker: Result<Arc<dyn IssueTracker>, String>) -> Arc<Self> {
        Arc::new(Self {
            current: RwLock::new(tracker),
        })
    }

    /// The current client, or why there is none.
    ///
    /// # Errors
    ///
    /// The reason Jira is not available, as text.
    pub fn get(&self) -> Result<Arc<dyn IssueTracker>, String> {
        self.current
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// The current client, if there is one.
    pub fn current(&self) -> Option<Arc<dyn IssueTracker>> {
        self.get().ok()
    }

    pub(crate) fn set(&self, tracker: Result<Arc<dyn IssueTracker>, String>) {
        *self
            .current
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = tracker;
    }
}

/// Builds a Jira client for an account saved in the UI; `Err` says why it cannot (for example, no `[jira].base_url`).
pub type JiraFactory = Box<dyn Fn(&Account) -> Result<Arc<dyn IssueTracker>, String> + Send + Sync>;

/// Builds a mailer for an SMTP account saved in the UI.
pub type SmtpFactory = Box<dyn Fn(&Account) -> Arc<dyn Mailer> + Send + Sync>;

/// Asks Jira whether it accepts an account's API token: `Some(account)` for one saved in the UI or bound to the
/// user's email, `None` for the account and token of the server's own secrets. (The mailer checks itself:
/// [`Mailer::verify`].)
pub type JiraCheck = Box<dyn Fn(Option<&Account>) -> Verification + Send + Sync>;

/// Standard base64 with padding (the `Authorization: Basic` value).
fn base64(input: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let bytes = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let sextets = [
            bytes[0] >> 2,
            (bytes[0] & 0b11) << 4 | bytes[1] >> 4,
            (bytes[1] & 0b1111) << 2 | bytes[2] >> 6,
            bytes[2] & 0b11_1111,
        ];
        for (index, sextet) in sextets.iter().enumerate() {
            if index <= chunk.len() {
                out.push(char::from(ALPHABET[usize::from(*sextet)]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Asks Jira who `account` is (`GET <base_url>/rest/api/2/myself`, basic authentication: what the Jira client uses
/// for its lookups): 200 means the token is accepted, 401 or 403 that Jira refused it; anything else says nothing
/// about the token. Neither the token nor Jira's answer is logged or returned.
pub fn verify_jira(base_url: &str, account: &Account) -> Verification {
    let base = base_url.trim().trim_end_matches('/');
    if base.is_empty() {
        return Verification::Unreachable(
            "[jira].base_url is not set, so Jira cannot be reached".into(),
        );
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(std::time::Duration::from_secs(15)))
        .build()
        .into();
    let credentials = format!("{}:{}", account.user, account.secret.expose_secret());
    let answer = agent
        .get(format!("{base}/rest/api/2/myself"))
        .header(
            "Authorization",
            format!("Basic {}", base64(credentials.as_bytes())),
        )
        .header("Accept", "application/json")
        .call();
    match answer.map(|response| response.status().as_u16()) {
        Ok(200..=299) => Verification::Accepted,
        Ok(status @ (401 | 403)) => Verification::Refused(format!(
            "Jira refused the API token for {} ({status}): wrong, expired or revoked, a token with scopes \
             (the hub needs a classic API token), or another account than this e-mail",
            account.user
        )),
        Ok(status) => Verification::Unreachable(format!("Jira answered {status} at {base}")),
        Err(error) => Verification::Unreachable(format!("Jira is not reachable ({base}): {error}")),
    }
}

/// What the server's secrets hold for one integration (Jira, SMTP).
#[derive(Clone, Default)]
pub enum ServerCredentials {
    /// Nothing usable: the UI may save credentials.
    #[default]
    Missing,
    /// The account and its token or password: used as they are.
    Complete,
    /// Only the token or password (`JIRA_TOKEN` without `JIRA_USER`, `SMTP_PASSWORD` without `SMTP_USER`): the
    /// account is the email of the hub's user, the same person as the git identity. The hub builds the client once
    /// it knows that person.
    SecretOnly(SecretString),
}

impl ServerCredentials {
    /// From the two secrets of an integration (blank counts as absent).
    pub fn from_secrets(account: Option<&str>, secret: Option<SecretString>) -> Self {
        let account = account.map(str::trim).filter(|a| !a.is_empty());
        let secret = secret
            .map(|s| SecretString::from(s.expose_secret().trim()))
            .filter(|s| !s.expose_secret().is_empty());
        match (account, secret) {
            (Some(_), Some(_)) => Self::Complete,
            (None, Some(secret)) => Self::SecretOnly(secret),
            _ => Self::Missing,
        }
    }

    /// The server's secrets provide this integration (what the hub uses unless credentials are saved from the UI).
    pub const fn from_server(&self) -> bool {
        !matches!(self, Self::Missing)
    }
}

impl PartialEq for ServerCredentials {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Missing, Self::Missing) | (Self::Complete, Self::Complete) => true,
            (Self::SecretOnly(a), Self::SecretOnly(b)) => a.expose_secret() == b.expose_secret(),
            _ => false,
        }
    }
}

impl Eq for ServerCredentials {}

impl std::fmt::Debug for ServerCredentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Missing => "Missing",
            Self::Complete => "Complete",
            Self::SecretOnly(_) => "SecretOnly(<redacted>)",
        })
    }
}

/// How the hub turns an account into a Jira client and a mailer (credentials saved in the UI, or the server's own
/// token or password with the user's email as its account), and what the server's secrets already provide (credentials
/// saved in the UI go before those; removing them returns to the server's).
pub struct Integrations {
    pub jira: JiraFactory,
    pub smtp: SmtpFactory,
    /// Whether Jira accepts an account's token: run whenever Jira credentials are put in place.
    pub jira_check: JiraCheck,
    /// What the server's secrets hold for Jira.
    pub jira_server: ServerCredentials,
    /// What the server's secrets hold for SMTP.
    pub smtp_server: ServerCredentials,
}

impl std::fmt::Debug for Integrations {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Integrations")
            .field("jira_server", &self.jira_server)
            .field("smtp_server", &self.smtp_server)
            .finish_non_exhaustive()
    }
}

/// The credentials saved from the UI.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct SavedCredentials {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) jira: Option<Account>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) smtp: Option<Account>,
}

const FILE: &str = "credentials.json";

pub(crate) fn load(dir: &Path) -> SavedCredentials {
    match std::fs::read(dir.join(FILE)) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|_| {
            // The error text could quote a value: say only that the file is unreadable.
            tracing::warn!("ignoring {}: not valid JSON", dir.join(FILE).display());
            SavedCredentials::default()
        }),
        Err(_) => SavedCredentials::default(),
    }
}

/// Writes the saved credentials, readable by the hub's user only (a temporary file renamed over the old one).
///
/// # Errors
///
/// The I/O error when the directory or the file cannot be written.
pub(crate) fn save(dir: &Path, saved: &SavedCredentials) -> std::io::Result<()> {
    use std::io::Write as _;

    std::fs::create_dir_all(dir)?;
    let temporary = dir.join(format!(".{FILE}.tmp"));
    let _ = std::fs::remove_file(&temporary);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&temporary)?;
    file.write_all(&serde_json::to_vec(saved).map_err(std::io::Error::other)?)?;
    file.sync_all()?;
    std::fs::rename(&temporary, dir.join(FILE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_as_basic_authentication_needs_it() {
        for (plain, encoded) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            (
                "person1@example.com:tok+en/1",
                "cGVyc29uMUBleGFtcGxlLmNvbTp0b2srZW4vMQ==",
            ),
        ] {
            assert_eq!(base64(plain.as_bytes()), encoded, "{plain}");
        }
    }

    #[test]
    fn jira_cannot_be_asked_without_a_base_url() {
        let account = Account {
            user: "person1@example.com".into(),
            secret: "s3cret".into(),
        };
        let checked = verify_jira(" ", &account);
        assert!(
            matches!(&checked, Verification::Unreachable(why) if why.contains("base_url")),
            "{checked:?}"
        );
    }
}
