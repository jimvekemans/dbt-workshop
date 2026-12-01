use std::fmt;
use std::io::Read as _;
use std::time::Duration;

use base64::Engine as _;
use serde_json::{Value, json};
use ureq::http::Response;
use ureq::{Agent, Body};
use vdp_secrets::{ExposeSecret, SecretString};

use crate::{IssueTracker, JiraError, Ticket, Transition};

/// How much of an error response is read, and how much of Jira's reason goes into an error.
const MAX_ERROR_BODY_BYTES: u64 = 8 * 1024;
const MAX_REASON_CHARS: usize = 300;
const MAX_SHOWN_VALUE_CHARS: usize = 80;

/// How long the client waits for Jira. Without them a Jira that accepts the connection and never answers would
/// block the caller for ever (ureq has no default timeouts).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JiraTimeouts {
    /// Opening the connection.
    pub connect: Duration,
    /// The whole request: connecting, sending and reading the response.
    pub total: Duration,
}

impl JiraTimeouts {
    pub const DEFAULT_CONNECT: Duration = Duration::from_secs(10);
    pub const DEFAULT_TOTAL: Duration = Duration::from_secs(30);
}

impl Default for JiraTimeouts {
    fn default() -> Self {
        Self {
            connect: Self::DEFAULT_CONNECT,
            total: Self::DEFAULT_TOTAL,
        }
    }
}

/// Jira Cloud REST v2 with basic authentication (account + API token).
pub struct JiraClient {
    base_url: String,
    authorization: SecretString,
    agent: Agent,
    sprint_field: String,
}

fn prepare_agent(timeouts: JiraTimeouts) -> Agent {
    Agent::config_builder()
        .proxy(ureq::Proxy::try_from_env())
        .timeout_connect(Some(timeouts.connect))
        .timeout_global(Some(timeouts.total))
        // Error statuses come back as responses, so Jira's reason in the body can be read.
        .http_status_as_error(false)
        .build()
        .into()
}

impl fmt::Debug for JiraClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("JiraClient")
            .field("base_url", &self.base_url)
            .finish_non_exhaustive()
    }
}

impl JiraClient {
    /// Creates a client for `base_url` that authenticates with basic auth (`user` and API `token`).
    pub fn new(base_url: &str, user: &SecretString, token: &SecretString) -> Self {
        let credentials = format!("{}:{}", user.expose_secret(), token.expose_secret());
        let encoded = base64::engine::general_purpose::STANDARD.encode(credentials);
        Self {
            base_url: base_url.trim_end_matches('/').to_owned(),
            authorization: SecretString::from(format!("Basic {encoded}")),
            agent: prepare_agent(JiraTimeouts::default()),
            sprint_field: "customfield_11221".into(),
        }
    }

    /// The custom field holding sprints (`customfield_11221` at the organisation).
    #[must_use]
    pub fn with_sprint_field(mut self, field: &str) -> Self {
        field.clone_into(&mut self.sprint_field);
        self
    }

    /// Other timeouts than [`JiraTimeouts::default`] (10 s to connect, 30 s for a whole request).
    #[must_use]
    pub fn with_timeouts(mut self, timeouts: JiraTimeouts) -> Self {
        self.agent = prepare_agent(timeouts);
        self
    }

    /// The Jira base URL, without a trailing slash.
    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// The issue's REST URL; `key` is checked first, so it cannot point the request (and the credentials) elsewhere.
    fn issue_url(&self, key: &str) -> Result<String, JiraError> {
        if !is_issue_key(key) {
            return Err(JiraError::Invalid(format!(
                "{} is not a Jira issue key (like INTEL-123); nothing was sent to Jira",
                shown(key)
            )));
        }
        Ok(format!("{}/rest/api/2/issue/{key}", self.base_url))
    }

    fn get(&self, url: &str) -> Result<Value, JiraError> {
        let mut response = self
            .agent
            .get(url)
            .header("Authorization", self.authorization.expose_secret())
            .header("Accept", "application/json")
            .call()
            .map_err(|e| map_ureq_error(url, &e))?;
        self.require_success(url, &mut response)?;
        response
            .body_mut()
            .read_json()
            .map_err(|e| JiraError::Response {
                url: url.to_owned(),
                detail: e.to_string(),
            })
    }

    /// An error status as a [`JiraError`] carrying Jira's reason (bounded, with the credentials removed).
    fn require_success(&self, url: &str, response: &mut Response<Body>) -> Result<(), JiraError> {
        if response.status().is_success() {
            return Ok(());
        }
        let status = response.status().as_u16();
        let body = gather_error_body(response.body_mut());
        let reason = standardize_reason(&self.redact(&body));
        Err(status_error(url, status, &reason))
    }

    /// `text` without the encoded credentials, should a proxy or Jira echo the `Authorization` header.
    fn redact(&self, text: &str) -> String {
        let header = self.authorization.expose_secret();
        let encoded = header.strip_prefix("Basic ").unwrap_or(header);
        text.replace(encoded, "[redacted]")
    }
}

/// A project key (a letter, then letters, digits or `_`), `-`, then the issue number. Lower case is accepted as Jira
/// does; anything that could change the URL (`/`, `?`, `#`, `%`, spaces, control characters) is not.
fn is_issue_key(key: &str) -> bool {
    let Some((project, number)) = key.split_once('-') else {
        return false;
    };
    let mut project_chars = project.chars();
    project_chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic())
        && project_chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !number.is_empty()
        && number.bytes().all(|b| b.is_ascii_digit())
}

/// A field id such as `customfield_11221` or `summary`: safe in the `fields=` query.
fn is_field_id(field: &str) -> bool {
    !field.is_empty() && field.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// A caller's value quoted for an error message: escaped (no line breaks reach a log) and bounded.
fn shown(value: &str) -> String {
    match value.char_indices().nth(MAX_SHOWN_VALUE_CHARS) {
        Some((end, _)) => format!("{:?}…", &value[..end]),
        None => format!("{value:?}"),
    }
}

/// At most [`MAX_ERROR_BODY_BYTES`] of an error response; a body that cannot be read counts as empty.
fn gather_error_body(body: &mut Body) -> String {
    let mut bytes = Vec::new();
    let _ = body
        .as_reader()
        .take(MAX_ERROR_BODY_BYTES)
        .read_to_end(&mut bytes);
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Jira's `errorMessages` and `errors` (`field: message`), else the body as one line; at most
/// [`MAX_REASON_CHARS`] characters.
fn standardize_reason(body: &str) -> String {
    let reason = match serde_json::from_str::<Value>(body) {
        Ok(json) => jira_messages(&json).join("; "),
        Err(_) => body.split_whitespace().collect::<Vec<_>>().join(" "),
    };
    match reason.char_indices().nth(MAX_REASON_CHARS) {
        Some((end, _)) => format!("{}…", &reason[..end]),
        None => reason,
    }
}

fn jira_messages(json: &Value) -> Vec<String> {
    let messages = json["errorMessages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| m.as_str().map(str::to_owned));
    let field_errors = json["errors"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(field, message)| match message.as_str() {
            Some(text) => format!("{field}: {text}"),
            None => format!("{field}: {message}"),
        });
    messages.chain(field_errors).collect()
}

fn status_error(url: &str, status: u16, reason: &str) -> JiraError {
    let detail = if reason.is_empty() {
        format!("HTTP {status}")
    } else {
        format!("HTTP {status}: {reason}")
    };
    let url = url.to_owned();
    match status {
        401 | 403 => JiraError::Auth {
            url,
            status,
            detail,
        },
        _ => JiraError::Request { url, detail },
    }
}

fn names(value: &Value, field: &str) -> Vec<String> {
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|v| v[field].as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// A REST v2 issue as a [`Ticket`].
pub(crate) fn parse_ticket(key: &str, body: &Value, sprint_field: &str) -> Ticket {
    let fields = &body["fields"];
    let person = |field: &str| fields[field]["displayName"].as_str().map(str::to_owned);
    let sprints = fields[sprint_field].as_array();
    let sprint = sprints.and_then(|list| {
        list.iter()
            .find(|s| {
                s["state"]
                    .as_str()
                    .is_some_and(|st| st.eq_ignore_ascii_case("active"))
            })
            .or_else(|| list.first())
            .and_then(|s| s["name"].as_str().map(str::to_owned))
    });
    Ticket {
        key: body["key"].as_str().unwrap_or(key).to_owned(),
        summary: fields["summary"].as_str().unwrap_or_default().to_owned(),
        status: fields["status"]["name"]
            .as_str()
            .unwrap_or("Unknown")
            .to_owned(),
        fix_versions: names(&fields["fixVersions"], "name"),
        assignee: person("assignee"),
        reporter: person("reporter"),
        components: names(&fields["components"], "name"),
        sprint,
    }
}

impl IssueTracker for JiraClient {
    fn ticket(&self, key: &str) -> Result<Ticket, JiraError> {
        let issue_url = self.issue_url(key)?;
        if !is_field_id(&self.sprint_field) {
            return Err(JiraError::Invalid(format!(
                "sprint field {} is not a Jira field id (like customfield_11221); nothing was sent to Jira",
                shown(&self.sprint_field)
            )));
        }
        let url = format!(
            "{issue_url}?fields=summary,status,fixVersions,assignee,reporter,components,{}",
            self.sprint_field
        );
        let body = self.get(&url)?;
        let fields = &body["fields"];
        if fields.is_null() {
            return Err(JiraError::Response {
                url,
                detail: "no fields".into(),
            });
        }
        Ok(parse_ticket(key, &body, &self.sprint_field))
    }

    fn transitions(&self, key: &str) -> Result<Vec<Transition>, JiraError> {
        let url = format!("{}/transitions", self.issue_url(key)?);
        let body = self.get(&url)?;
        Ok(body["transitions"]
            .as_array()
            .map(|list| {
                list.iter()
                    .map(|t| Transition {
                        id: t["id"].as_str().unwrap_or_default().to_owned(),
                        name: t["name"].as_str().unwrap_or_default().to_owned(),
                        to: t["to"]["name"].as_str().unwrap_or_default().to_owned(),
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    fn transition(&self, key: &str, transition_id: &str) -> Result<(), JiraError> {
        let url = format!("{}/transitions", self.issue_url(key)?);
        // The id goes into the JSON body, never into the URL.
        let mut response = self
            .agent
            .post(&url)
            .header("Authorization", self.authorization.expose_secret())
            .header("Accept", "application/json")
            .send_json(json!({ "transition": { "id": transition_id } }))
            .map_err(|e| map_ureq_error(&url, &e))?;
        self.require_success(&url, &mut response)
    }
}

fn map_ureq_error(url: &str, error: &ureq::Error) -> JiraError {
    match error {
        // Not raised with `http_status_as_error(false)`; kept so a status never counts as a transport failure.
        ureq::Error::StatusCode(status) => status_error(url, *status, ""),
        _ => JiraError::Transport {
            url: url.to_owned(),
            detail: error.to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_fields_the_board_shows() {
        let body = json!({"key": "INTEL-1", "fields": {
            "summary": "Load X", "status": {"name": "Done"},
            "fixVersions": [{"name": "2026_DROP05"}, {"name": "2026_EDROP03"}],
            "assignee": {"displayName": "Jane"}, "reporter": null,
            "components": [{"name": "DBT"}],
            "customfield_11221": [{"name": "S1", "state": "closed"}, {"name": "S2", "state": "ACTIVE"}]
        }});
        let ticket = parse_ticket("INTEL-1", &body, "customfield_11221");
        assert_eq!(ticket.summary, "Load X");
        assert_eq!(ticket.assignee.as_deref(), Some("Jane"));
        assert_eq!(ticket.reporter, None);
        assert_eq!(ticket.components, ["DBT"]);
        assert_eq!(ticket.sprint.as_deref(), Some("S2"));
        assert_eq!(ticket.release().unwrap().name(), "2026_DROP05");
        assert_eq!(ticket.emergency_drops()[0].name(), "2026_EDROP03");
    }

    #[test]
    fn ureq_errors_classify_auth_transport_and_per_issue_requests() {
        let url = "https://jira.example/rest/api/2/issue/INTEL-1";
        let auth = map_ureq_error(url, &ureq::Error::StatusCode(401));
        assert!(auth.is_fatal());
        assert!(matches!(auth, JiraError::Auth { status: 401, .. }));

        let forbidden = map_ureq_error(url, &ureq::Error::StatusCode(403));
        assert!(forbidden.is_fatal());
        assert!(matches!(forbidden, JiraError::Auth { status: 403, .. }));

        let transport = map_ureq_error(url, &ureq::Error::HostNotFound);
        assert!(transport.is_fatal());
        assert!(matches!(transport, JiraError::Transport { .. }));

        let server = map_ureq_error(url, &ureq::Error::StatusCode(500));
        assert!(!server.is_fatal());
        assert!(matches!(server, JiraError::Request { .. }));
    }

    fn client() -> JiraClient {
        JiraClient::new(
            "https://jira.example",
            &SecretString::from("jane@example.com"),
            &SecretString::from("api-token"),
        )
    }

    #[test]
    fn a_new_client_has_connect_and_total_timeouts_and_they_can_be_changed() {
        let timeouts = client().agent.config().timeouts();
        assert_eq!(timeouts.connect, Some(Duration::from_secs(10)));
        assert_eq!(timeouts.global, Some(Duration::from_secs(30)));

        let changed = client().with_timeouts(JiraTimeouts {
            connect: Duration::from_secs(1),
            total: Duration::from_secs(2),
        });
        let timeouts = changed.agent.config().timeouts();
        assert_eq!(timeouts.connect, Some(Duration::from_secs(1)));
        assert_eq!(timeouts.global, Some(Duration::from_secs(2)));
    }

    #[test]
    fn issue_keys_are_a_project_a_dash_and_a_number() {
        for good in ["INTEL-1", "intel-1", "AB_2C-0042", "X-9"] {
            assert!(is_issue_key(good), "{good}");
        }
        for bad in [
            "",
            "INTEL",
            "INTEL-",
            "-1",
            "1A-1",
            "_A-1",
            "INTEL-1-2",
            "INTEL-1/..",
            "IN TEL-1",
            "INTEL-1?x",
            "INTEL-%31",
            "INTEL-١",
        ] {
            assert!(!is_issue_key(bad), "{bad}");
        }
    }

    #[test]
    fn shown_values_are_escaped_and_bounded() {
        assert_eq!(shown("A-1\nX: y"), r#""A-1\nX: y""#);
        let long = shown(&"é".repeat(500));
        assert!(long.chars().count() < MAX_SHOWN_VALUE_CHARS + 5, "{long}");
    }

    #[test]
    fn the_reason_is_jiras_messages_or_the_text_bounded_on_a_char_boundary() {
        let jira = r#"{"errorMessages":["A","B"],"errors":{"f":"C","n":1}}"#;
        assert_eq!(standardize_reason(jira), "A; B; f: C; n: 1");
        assert_eq!(standardize_reason("{}"), "");
        assert_eq!(standardize_reason(" bad\n\tgateway "), "bad gateway");
        let long = standardize_reason(&"€".repeat(10_000));
        assert_eq!(long.chars().count(), MAX_REASON_CHARS + 1);
        assert!(long.ends_with('…'));
    }

    #[test]
    fn an_echoed_authorization_header_is_redacted() {
        let text = "you sent Basic amFuZUBleGFtcGxlLmNvbTphcGktdG9rZW4= here";
        assert_eq!(client().redact(text), "you sent Basic [redacted] here");
    }
}
