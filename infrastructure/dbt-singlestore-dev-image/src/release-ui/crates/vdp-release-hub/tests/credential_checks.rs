//! A token or password is tried on its server whenever it is put in place: saved from the UI, taken from the
//! server's secrets at start, or bound to the user's email. One that is present is not yet one that works: the status
//! says what the server answered, a refused one is not saved, and `POST /credentials/<service>/check` asks again.

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use vdp_git::Identity;
use vdp_jira::{IssueTracker, JiraError, Ticket, Transition};
use vdp_notify::{Announcement, Delivery, Mailer, NotifyError};
use vdp_release::ReleaseSettings;
use vdp_release_hub::http::{HttpRequest, Reply, route};
use vdp_release_hub::{
    Account, Hub, HubConfig, HubServices, Integrations, JiraHandle, ServerCredentials, Verification,
};
use vdp_secrets::ExposeSecret as _;

const EMAIL: &str = "person1@example.com";
const GOOD: &str = "good-secret";
const EXPIRED: &str = "expired-secret";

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

/// The servers behind the fakes: which secret they accept, and whether they can be reached at all.
#[derive(Debug)]
struct Servers {
    accepted: Mutex<String>,
    reachable: Mutex<bool>,
    /// The accounts the Jira check was asked about.
    asked: Mutex<Vec<String>>,
}

impl Servers {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            accepted: Mutex::new(GOOD.into()),
            reachable: Mutex::new(true),
            asked: Mutex::new(Vec::new()),
        })
    }

    fn try_secret(&self, what: &str, secret: &str) -> Verification {
        if !*self.reachable.lock().unwrap() {
            Verification::Unreachable(format!("{what} is not reachable"))
        } else if *self.accepted.lock().unwrap() == secret {
            Verification::Accepted
        } else {
            Verification::Refused(format!("{what} refused the credentials"))
        }
    }
}

/// A mailer with an account, which the mail server of [`Servers`] accepts or not.
#[derive(Debug)]
struct TestMailer {
    servers: Arc<Servers>,
    password: Option<String>,
}

impl Mailer for TestMailer {
    fn readiness(&self) -> Result<(), String> {
        self.password
            .as_ref()
            .map(|_| ())
            .ok_or_else(|| "no SMTP account".into())
    }

    fn verify(&self) -> Verification {
        match &self.password {
            Some(password) => self.servers.try_secret("the mail server", password),
            None => Verification::Unchecked,
        }
    }

    fn send(&self, _: &Announcement, _: &[String]) -> Result<Delivery, NotifyError> {
        unreachable!("tests send nothing")
    }
}

fn integrations(
    servers: &Arc<Servers>,
    jira_server: ServerCredentials,
    smtp_server: ServerCredentials,
) -> Integrations {
    let (for_check, for_smtp) = (Arc::clone(servers), Arc::clone(servers));
    Integrations {
        jira: Box::new(|_: &Account| Ok(Arc::new(NoTickets) as Arc<dyn IssueTracker>)),
        smtp: Box::new(move |account: &Account| {
            Arc::new(TestMailer {
                servers: Arc::clone(&for_smtp),
                password: Some(account.secret.expose_secret().to_owned()),
            }) as Arc<dyn Mailer>
        }),
        jira_check: Box::new(move |account: Option<&Account>| {
            // `None`: the account and token of the server's own secrets (a good one here).
            let (user, secret) = account.map_or(("service@example.com", GOOD), |a| {
                (a.user.as_str(), a.secret.expose_secret())
            });
            for_check.asked.lock().unwrap().push(user.to_owned());
            for_check.try_secret("Jira", secret)
        }),
        jira_server,
        smtp_server,
    }
}

fn new_hub(
    servers: &Arc<Servers>,
    integrations: Integrations,
    jira: Arc<JiraHandle>,
    state_dir: Option<&std::path::Path>,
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
            user_identity: Some(Identity {
                name: "Person One".into(),
                email: EMAIL.into(),
            }),
            release_dag: None,
        },
        HubServices {
            jira,
            mailer: Arc::new(TestMailer {
                servers: Arc::clone(servers),
                password: None,
            }),
            validator: None,
            extensions: Vec::new(),
            integrations: Some(integrations),
            server_token: None,
        },
    )
}

fn call(hub: &Arc<Hub>, method: &str, path: &str, body: &Value) -> (u16, Value) {
    let body = if body.is_null() {
        String::new()
    } else {
        body.to_string()
    };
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
        !text.contains(GOOD) && !text.contains(EXPIRED),
        "a credential came back: {text}"
    );
    (status, serde_json::from_str(&text).unwrap_or(Value::Null))
}

fn no_jira() -> Arc<JiraHandle> {
    JiraHandle::new(Err("no Jira account".into()))
}

fn missing() -> ServerCredentials {
    ServerCredentials::Missing
}

#[test]
fn a_token_the_server_refuses_is_not_saved_and_an_accepted_one_says_so() {
    let state = tempfile::tempdir().unwrap();
    let servers = Servers::new();
    let jira = no_jira();
    let hub = new_hub(
        &servers,
        integrations(&servers, missing(), missing()),
        Arc::clone(&jira),
        Some(state.path()),
    );
    // Nothing in place: nothing was tried.
    let status = call(&hub, "GET", "/status", &Value::Null).1;
    assert_eq!(status["jira"]["check"], "unchecked");
    assert_eq!(status["smtp"]["check"], "unchecked");
    assert!(servers.asked.lock().unwrap().is_empty());

    let (code, error) = call(
        &hub,
        "PUT",
        "/credentials/jira",
        &json!({ "token": EXPIRED }),
    );
    assert_eq!(code, 400, "{error}");
    assert!(
        error["error"].as_str().unwrap().contains("Jira refused"),
        "{error}"
    );
    let (code, error) = call(
        &hub,
        "PUT",
        "/credentials/smtp",
        &json!({ "password": EXPIRED }),
    );
    assert_eq!(code, 400, "{error}");
    assert!(
        error["error"]
            .as_str()
            .unwrap()
            .contains("mail server refused"),
        "{error}"
    );
    // Neither was kept: not in the hub, not on disk.
    let status = call(&hub, "GET", "/status", &Value::Null).1;
    assert_eq!(status["jira"]["credentials"], "missing");
    assert_eq!(status["smtp"]["credentials"], "missing");
    assert!(jira.current().is_none());
    assert!(!state.path().join("credentials.json").exists());

    let (code, readiness) = call(&hub, "PUT", "/credentials/jira", &json!({ "token": GOOD }));
    assert_eq!(code, 200, "{readiness}");
    assert_eq!(
        readiness,
        json!({
            "ready": true, "detail": null, "credentials": "saved", "account": EMAIL, "check": "accepted",
        })
    );
    let (code, readiness) = call(
        &hub,
        "PUT",
        "/credentials/smtp",
        &json!({ "password": GOOD }),
    );
    assert_eq!(code, 200, "{readiness}");
    assert_eq!(readiness["check"], "accepted");
    // The check was about the git identity's account.
    assert_eq!(servers.asked.lock().unwrap().as_slice(), [EMAIL, EMAIL]);

    // A restart tries the saved ones again.
    let restarted = new_hub(
        &servers,
        integrations(&servers, missing(), missing()),
        no_jira(),
        Some(state.path()),
    );
    let status = call(&restarted, "GET", "/status", &Value::Null).1;
    assert_eq!(status["jira"]["check"], "accepted");
    assert_eq!(status["smtp"]["check"], "accepted");
}

#[test]
fn a_server_that_cannot_be_reached_does_not_stop_the_save_but_the_status_says_so() {
    let servers = Servers::new();
    *servers.reachable.lock().unwrap() = false;
    let hub = new_hub(
        &servers,
        integrations(&servers, missing(), missing()),
        no_jira(),
        None,
    );
    let (code, readiness) = call(&hub, "PUT", "/credentials/jira", &json!({ "token": GOOD }));
    assert_eq!(code, 200, "{readiness}");
    assert_eq!(readiness["ready"], true);
    assert_eq!(readiness["check"], "unreachable");
    assert_eq!(readiness["detail"], "not verified: Jira is not reachable");

    // Asked again once the server is back: accepted, and the note is gone.
    *servers.reachable.lock().unwrap() = true;
    let (code, readiness) = call(&hub, "POST", "/credentials/jira/check", &Value::Null);
    assert_eq!(code, 200, "{readiness}");
    assert_eq!(
        readiness,
        json!({
            "ready": true, "detail": null, "credentials": "saved", "account": EMAIL, "check": "accepted",
        })
    );
    assert_eq!(
        call(&hub, "POST", "/credentials/vault/check", &Value::Null).0,
        404
    );
}

#[test]
fn a_refused_secret_of_the_server_is_not_ready_until_a_check_accepts_it_or_the_ui_sets_another() {
    let servers = Servers::new();
    let jira = no_jira();
    // The server's secrets hold an expired Jira token and a good SMTP password, both without an account.
    let hub = new_hub(
        &servers,
        integrations(
            &servers,
            ServerCredentials::SecretOnly(EXPIRED.into()),
            ServerCredentials::SecretOnly(GOOD.into()),
        ),
        Arc::clone(&jira),
        None,
    );
    let status = call(&hub, "GET", "/status", &Value::Null).1;
    assert_eq!(
        status["jira"],
        json!({
            "ready": false, "detail": "Jira refused the credentials", "credentials": "server",
            "account": EMAIL, "check": "refused",
        })
    );
    assert_eq!(
        status["smtp"],
        json!({
            "ready": true, "detail": null, "credentials": "server", "account": EMAIL, "check": "accepted",
        })
    );
    // The refused token took the client away: analyses say why instead of failing ticket after ticket.
    assert_eq!(jira.get().unwrap_err(), "Jira refused the credentials");
    // The way out in the UI: a token of one's own, tried and saved, goes before the server's.
    let (code, readiness) = call(&hub, "PUT", "/credentials/jira", &json!({ "token": GOOD }));
    assert_eq!(code, 200, "{readiness}");
    assert_eq!(
        readiness,
        json!({
            "ready": true, "detail": null, "credentials": "saved", "account": EMAIL, "check": "accepted",
        })
    );
    assert!(jira.current().is_some());
    // Removing it returns to the server's token, which is tried again and still refused.
    let (code, readiness) = call(&hub, "DELETE", "/credentials/jira", &Value::Null);
    assert_eq!(code, 200, "{readiness}");
    assert_eq!(readiness["credentials"], "server");
    assert_eq!(readiness["check"], "refused");
    assert_eq!(readiness["ready"], false);
    assert!(jira.current().is_none());

    // The token is renewed at Jira's side (here: Jira now accepts it); a check brings the client back.
    *servers.accepted.lock().unwrap() = EXPIRED.into();
    let (code, readiness) = call(&hub, "POST", "/credentials/jira/check", &Value::Null);
    assert_eq!(code, 200, "{readiness}");
    assert_eq!(readiness["ready"], true);
    assert_eq!(readiness["check"], "accepted");
    assert!(jira.current().is_some());
    // And the SMTP password, good a moment ago, is now the refused one.
    let (_, readiness) = call(&hub, "POST", "/credentials/smtp/check", &Value::Null);
    assert_eq!(readiness["ready"], false);
    assert_eq!(readiness["check"], "refused");
    assert_eq!(
        readiness["detail"],
        "the mail server refused the credentials"
    );
}

#[test]
fn the_account_and_token_of_the_servers_secrets_are_tried_at_start() {
    let servers = Servers::new();
    let hub = new_hub(
        &servers,
        integrations(&servers, ServerCredentials::Complete, missing()),
        JiraHandle::new(Ok(Arc::new(NoTickets))),
        None,
    );
    let status = call(&hub, "GET", "/status", &Value::Null).1;
    assert_eq!(status["jira"]["credentials"], "server");
    assert_eq!(status["jira"]["check"], "accepted");
    assert_eq!(
        servers.asked.lock().unwrap().as_slice(),
        ["service@example.com"]
    );
}
