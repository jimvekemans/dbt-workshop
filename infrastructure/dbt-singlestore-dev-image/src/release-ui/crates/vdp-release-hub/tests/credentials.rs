//! Credentials saved from the UI (`PUT`/`DELETE /credentials/<service>`) and the git identity the hub takes over
//! at start: the account is always the git identity's email, what the status says, what is kept on disk, and that no
//! credential ever comes back in a reply.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};
use vdp_git::Identity;
use vdp_jira::{IssueTracker, JiraError, Ticket, Transition};
use vdp_notify::{Announcement, Delivery, Mailer, NotifyError};
use vdp_release::ReleaseSettings;
use vdp_release_hub::http::{HttpRequest, Reply, route};
use vdp_release_hub::{
    Account, Hub, HubConfig, HubServices, Integrations, JiraHandle, ServerCredentials,
};
use vdp_secrets::ExposeSecret as _;

const EMAIL: &str = "person1@example.com";
const TOKEN: &str = "s3cret-jira-token";
const PASSWORD: &str = "s3cret-smtp-password";

#[derive(Debug)]
struct NoTickets;

impl IssueTracker for NoTickets {
    fn ticket(&self, _: &str) -> Result<Ticket, JiraError> {
        unreachable!("tests read no tickets")
    }

    fn transitions(&self, _: &str) -> Result<Vec<Transition>, JiraError> {
        unreachable!("tests read no tickets")
    }

    fn transition(&self, _: &str, _: &str) -> Result<(), JiraError> {
        unreachable!("tests read no tickets")
    }
}

/// A mailer that is ready when it has an account.
#[derive(Debug)]
struct TestMailer {
    account: bool,
}

impl Mailer for TestMailer {
    fn readiness(&self) -> Result<(), String> {
        if self.account {
            Ok(())
        } else {
            Err("no SMTP account".into())
        }
    }

    fn send(&self, _: &Announcement, _: &[String]) -> Result<Delivery, NotifyError> {
        unreachable!("tests send nothing")
    }
}

struct Built {
    jira: Arc<AtomicUsize>,
    smtp: Arc<AtomicUsize>,
}

fn missing() -> ServerCredentials {
    ServerCredentials::Missing
}

/// Factories that check they get the git identity's email and the secret that was sent.
fn fakes(jira_server: ServerCredentials, smtp_server: ServerCredentials) -> (Integrations, Built) {
    let built = Built {
        jira: Arc::new(AtomicUsize::new(0)),
        smtp: Arc::new(AtomicUsize::new(0)),
    };
    let (jira, smtp) = (Arc::clone(&built.jira), Arc::clone(&built.smtp));
    let integrations = Integrations {
        // These tests are about where credentials come from; `credential_checks.rs` tries them on a server.
        jira_check: Box::new(|_| vdp_release_hub::Verification::Unchecked),
        jira: Box::new(move |account: &Account| {
            assert_eq!(
                (account.user.as_str(), account.secret.expose_secret()),
                (EMAIL, TOKEN)
            );
            jira.fetch_add(1, Ordering::SeqCst);
            Ok(Arc::new(NoTickets) as Arc<dyn IssueTracker>)
        }),
        smtp: Box::new(move |account: &Account| {
            assert_eq!(
                (account.user.as_str(), account.secret.expose_secret()),
                (EMAIL, PASSWORD)
            );
            smtp.fetch_add(1, Ordering::SeqCst);
            Arc::new(TestMailer { account: true }) as Arc<dyn Mailer>
        }),
        jira_server,
        smtp_server,
    };
    (integrations, built)
}

fn person() -> Identity {
    Identity {
        name: "Person One".into(),
        email: EMAIL.into(),
    }
}

fn new_hub(
    state_dir: Option<&std::path::Path>,
    integrations: Option<Integrations>,
    jira: Arc<JiraHandle>,
    user_identity: Option<Identity>,
) -> Arc<Hub> {
    let dir = tempfile::tempdir().unwrap();
    Hub::new(
        HubConfig {
            repo_dir: dir.path().join("clone"),
            repo_url: "git@example.com:dbt.git".into(),
            release: ReleaseSettings::default(),
            jira_base_url: String::new(),
            excluded_fix_versions: Vec::new(),
            default_recipients: Vec::new(),
            keep_jobs: 5,
            git_timeout: None,
            conflict_timeout: std::time::Duration::from_secs(1),
            state_dir: state_dir.map(std::path::Path::to_path_buf),
            gitlab: None,
            user_identity,
            release_dag: None,
        },
        HubServices {
            jira,
            mailer: Arc::new(TestMailer { account: false }),
            validator: None,
            extensions: Vec::new(),
            integrations,
            server_token: None,
        },
    )
}

fn no_jira() -> Arc<JiraHandle> {
    JiraHandle::new(Err("no Jira account".into()))
}

fn call(hub: &Arc<Hub>, method: &str, path: &str, body: &str) -> (u16, Value) {
    let Reply { status, body, .. } = route(
        hub,
        HttpRequest {
            method,
            path,
            query: "",
            body: body.as_bytes(),
            session: None,
        },
    );
    let text = String::from_utf8(body).unwrap();
    assert!(
        !text.contains(TOKEN) && !text.contains(PASSWORD),
        "a credential came back: {text}"
    );
    (status, serde_json::from_str(&text).unwrap_or(Value::Null))
}

fn token() -> String {
    json!({ "token": TOKEN }).to_string()
}

fn password() -> String {
    json!({ "password": PASSWORD }).to_string()
}

#[test]
fn saved_credentials_use_the_git_identitys_email_and_are_kept_for_the_next_start() {
    let state = tempfile::tempdir().unwrap();
    let jira = no_jira();
    let (integrations, built) = fakes(missing(), missing());
    let hub = new_hub(
        Some(state.path()),
        Some(integrations),
        Arc::clone(&jira),
        Some(person()),
    );

    let (_, status) = call(&hub, "GET", "/status", "");
    assert_eq!(
        status["jira"],
        json!({ "ready": false, "detail": "no Jira account", "credentials": "missing", "account": null, "check": "unchecked" })
    );
    assert_eq!(status["smtp"]["credentials"], "missing");

    let (code, readiness) = call(&hub, "PUT", "/credentials/jira", &token());
    assert_eq!(code, 200, "{readiness}");
    assert_eq!(
        readiness,
        json!({ "ready": true, "detail": null, "credentials": "saved", "account": EMAIL, "check": "unchecked" })
    );
    // Extensions read Jira through the same handle: they see the new client too.
    assert!(jira.current().is_some());

    let (code, readiness) = call(&hub, "PUT", "/credentials/smtp", &password());
    assert_eq!(code, 200, "{readiness}");
    assert_eq!(readiness["credentials"], "saved");
    assert_eq!(readiness["account"], EMAIL);
    let (_, status) = call(&hub, "GET", "/status", "");
    assert_eq!(status["jira"]["ready"], true);
    assert_eq!(status["smtp"]["ready"], true);

    let file = state.path().join("credentials.json");
    let saved: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(saved["jira"]["user"], EMAIL);
    assert_eq!(saved["smtp"]["user"], EMAIL);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o777;
        assert_eq!(
            mode, 0o600,
            "credentials.json must be private to the hub's user"
        );
    }

    // A new start applies them again.
    let (integrations, rebuilt) = fakes(missing(), missing());
    let restarted = new_hub(Some(state.path()), Some(integrations), no_jira(), None);
    let (_, status) = call(&restarted, "GET", "/status", "");
    assert_eq!(status["jira"]["credentials"], "saved");
    assert_eq!(status["jira"]["account"], EMAIL);
    assert_eq!(status["smtp"]["ready"], true);
    assert_eq!(rebuilt.jira.load(Ordering::SeqCst), 1);
    assert_eq!(rebuilt.smtp.load(Ordering::SeqCst), 1);
    assert_eq!(built.jira.load(Ordering::SeqCst), 1);

    // Forgetting them returns to what the hub started with, now and at the next start.
    let (code, readiness) = call(&restarted, "DELETE", "/credentials/jira", "");
    assert_eq!(code, 200);
    assert_eq!(
        readiness,
        json!({ "ready": false, "detail": "no Jira account", "credentials": "missing", "account": null, "check": "unchecked" })
    );
    let saved: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert!(
        saved.get("jira").is_none() && saved.get("smtp").is_some(),
        "{saved}"
    );
}

#[test]
fn without_a_git_identity_there_is_no_account_to_save() {
    let (integrations, built) = fakes(missing(), missing());
    let hub = new_hub(None, Some(integrations), no_jira(), None);
    let (code, error) = call(&hub, "PUT", "/credentials/jira", &token());
    assert_eq!(code, 409, "{error}");
    assert!(
        error["error"].as_str().unwrap().contains("git identity"),
        "{error}"
    );
    assert_eq!(call(&hub, "PUT", "/credentials/smtp", &password()).0, 409);
    assert_eq!(built.jira.load(Ordering::SeqCst), 0);
}

#[test]
fn credentials_saved_in_the_ui_go_before_the_servers_and_removing_them_returns_to_the_servers() {
    let state = tempfile::tempdir().unwrap();
    let (integrations, built) = fakes(ServerCredentials::Complete, ServerCredentials::Complete);
    let jira = JiraHandle::new(Ok(Arc::new(NoTickets)));
    let hub = new_hub(
        Some(state.path()),
        Some(integrations),
        Arc::clone(&jira),
        Some(person()),
    );
    let (_, status) = call(&hub, "GET", "/status", "");
    assert_eq!(status["jira"]["credentials"], "server");
    assert_eq!(status["jira"]["account"], Value::Null);

    // The option to set a token in the UI remains: it replaces the server's for as long as it is saved.
    let (code, readiness) = call(&hub, "PUT", "/credentials/jira", &token());
    assert_eq!(code, 200, "{readiness}");
    assert_eq!(readiness["credentials"], "saved");
    assert_eq!(readiness["account"], EMAIL);
    assert_eq!(built.jira.load(Ordering::SeqCst), 1);
    // Removing something that is not saved changes nothing.
    let (code, readiness) = call(&hub, "DELETE", "/credentials/smtp", "");
    assert_eq!(code, 200, "{readiness}");
    assert_eq!(readiness["credentials"], "server");

    // A restart keeps the saved one in front of the server's.
    let (integrations, rebuilt) = fakes(ServerCredentials::Complete, ServerCredentials::Complete);
    let restarted = new_hub(
        Some(state.path()),
        Some(integrations),
        JiraHandle::new(Ok(Arc::new(NoTickets))),
        Some(person()),
    );
    let (_, status) = call(&restarted, "GET", "/status", "");
    assert_eq!(status["jira"]["credentials"], "saved");
    assert_eq!(rebuilt.jira.load(Ordering::SeqCst), 1);

    // Removing it returns to the server's credentials.
    let (code, readiness) = call(&hub, "DELETE", "/credentials/jira", "");
    assert_eq!(code, 200, "{readiness}");
    assert_eq!(
        readiness,
        json!({ "ready": true, "detail": null, "credentials": "server", "account": null, "check": "unchecked" })
    );
    assert!(jira.current().is_some());
}

#[test]
fn blank_secrets_and_a_chosen_account_are_refused() {
    let (integrations, _) = fakes(missing(), missing());
    let hub = new_hub(None, Some(integrations), no_jira(), Some(person()));
    for body in [
        json!({ "token": " " }),
        json!({ "token": "" }),
        // The account is the git identity's email: it cannot be chosen.
        json!({ "user": "someone@example.com", "token": TOKEN }),
    ] {
        assert_eq!(
            call(&hub, "PUT", "/credentials/jira", &body.to_string()).0,
            400,
            "{body}"
        );
    }
    for body in [
        json!({ "password": "" }),
        json!({ "user": "someone@example.com", "password": PASSWORD }),
    ] {
        assert_eq!(
            call(&hub, "PUT", "/credentials/smtp", &body.to_string()).0,
            400,
            "{body}"
        );
    }
    assert_eq!(call(&hub, "DELETE", "/credentials/vault", "").0, 404);
    // Without a state directory they are kept in memory only, and still work.
    assert_eq!(call(&hub, "PUT", "/credentials/smtp", &password()).0, 200);
}

#[test]
fn a_hub_without_integrations_takes_no_credentials() {
    let hub = new_hub(None, None, no_jira(), Some(person()));
    let (_, status) = call(&hub, "GET", "/status", "");
    assert_eq!(status["jira"]["credentials"], "missing");
    assert_eq!(call(&hub, "PUT", "/credentials/jira", &token()).0, 400);
}

#[test]
fn the_starting_users_identity_is_used_until_the_clone_has_its_own() {
    let (_, status) = call(
        &new_hub(None, None, no_jira(), Some(person())),
        "GET",
        "/status",
        "",
    );
    assert_eq!(
        status["identity"],
        json!({ "name": "Person One", "email": EMAIL })
    );
    assert_eq!(status["identity_inherited"], true);

    let (_, status) = call(&new_hub(None, None, no_jira(), None), "GET", "/status", "");
    assert_eq!(status["identity"], Value::Null);
    assert_eq!(status["identity_inherited"], false);
}

/// The server's secrets hold the Jira token and the SMTP password, but no accounts (`JIRA_TOKEN` without
/// `JIRA_USER`, `SMTP_PASSWORD` without `SMTP_USER`).
fn secrets_only() -> (Integrations, Built) {
    fakes(
        ServerCredentials::from_secrets(None, Some(TOKEN.into())),
        ServerCredentials::from_secrets(Some("  "), Some(PASSWORD.into())),
    )
}

#[test]
fn a_server_secret_without_an_account_is_used_with_the_users_email() {
    let jira = no_jira();
    let (integrations, built) = secrets_only();
    assert!(!format!("{integrations:?}").contains(TOKEN));
    let hub = new_hub(None, Some(integrations), Arc::clone(&jira), Some(person()));

    // The starting user's git identity is the user: both clients were built with its email at start.
    let (_, status) = call(&hub, "GET", "/status", "");
    assert_eq!(
        status["jira"],
        json!({ "ready": true, "detail": null, "credentials": "server", "account": EMAIL, "check": "unchecked" })
    );
    assert_eq!(
        status["smtp"],
        json!({ "ready": true, "detail": null, "credentials": "server", "account": EMAIL, "check": "unchecked" })
    );
    assert!(jira.current().is_some());
    assert_eq!(built.jira.load(Ordering::SeqCst), 1);
    assert_eq!(built.smtp.load(Ordering::SeqCst), 1);

    // The UI can still set its own: saved ones go before the server's, removing them returns to the server's secret
    // with the user's email (built again).
    let (code, readiness) = call(&hub, "PUT", "/credentials/smtp", &password());
    assert_eq!(code, 200, "{readiness}");
    assert_eq!(readiness["credentials"], "saved");
    let (code, readiness) = call(&hub, "DELETE", "/credentials/smtp", "");
    assert_eq!(code, 200, "{readiness}");
    assert_eq!(
        readiness,
        json!({ "ready": true, "detail": null, "credentials": "server", "account": EMAIL, "check": "unchecked" })
    );
    assert_eq!(built.smtp.load(Ordering::SeqCst), 3);
}

#[test]
fn a_server_secret_without_an_account_waits_until_the_user_is_known() {
    let jira = no_jira();
    let (integrations, built) = secrets_only();
    let hub = new_hub(None, Some(integrations), Arc::clone(&jira), None);
    let (_, status) = call(&hub, "GET", "/status", "");
    for (service, what) in [("jira", "Jira API token"), ("smtp", "SMTP password")] {
        let readiness = &status[service];
        assert_eq!(readiness["ready"], false, "{readiness}");
        assert_eq!(readiness["credentials"], "server", "{readiness}");
        assert_eq!(readiness["account"], Value::Null, "{readiness}");
        let detail = readiness["detail"].as_str().unwrap();
        assert!(
            detail.contains(what) && detail.contains("set the git identity"),
            "{detail}"
        );
    }
    // Extensions read the same reason through the Jira handle.
    assert!(jira.get().unwrap_err().contains("Jira API token"));
    assert_eq!(built.jira.load(Ordering::SeqCst), 0);
    assert_eq!(built.smtp.load(Ordering::SeqCst), 0);
}

#[test]
fn what_the_servers_secrets_hold() {
    assert_eq!(
        ServerCredentials::from_secrets(Some("a@example.com"), Some("s".into())),
        ServerCredentials::Complete
    );
    assert_eq!(
        ServerCredentials::from_secrets(None, Some(" s ".into())),
        ServerCredentials::SecretOnly("s".into())
    );
    // An account without its secret is nothing: the UI may save credentials.
    for (account, secret) in [
        (Some("a@example.com"), None),
        (None, None),
        (None, Some(" ")),
    ] {
        let found = ServerCredentials::from_secrets(account, secret.map(Into::into));
        assert_eq!(found, ServerCredentials::Missing);
        assert!(!found.from_server());
    }
}
