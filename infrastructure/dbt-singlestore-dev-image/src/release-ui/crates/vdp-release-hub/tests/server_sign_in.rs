//! The hub's own sign-in: with a personal GitLab token in the server's secrets (`GITLAB_PAT`) nobody types a token.
//! The hub signs in by itself against a local stand-in for GitLab, requests without a session act as the token's
//! owner, and that person's email is the account of a Jira token and an SMTP password that came without one.

use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use serde_json::{Value, json};
use tiny_http::{Header, Response, Server};
use vdp_jira::{IssueTracker, JiraError, Ticket, Transition};
use vdp_notify::{Announcement, Delivery, Mailer, NotifyError};
use vdp_release::ReleaseSettings;
use vdp_release_hub::http::{HttpRequest, Reply, route};
use vdp_release_hub::{
    Account, GitLab, Hub, HubConfig, HubServices, Integrations, JiraHandle, ServerCredentials,
    Verification,
};
use vdp_secrets::ExposeSecret as _;

const SERVER_TOKEN: &str = "glpat-server-token";
const OTHER_TOKEN: &str = "glpat-someone-else";
const JIRA_TOKEN: &str = "s3cret-jira-token";
const SMTP_PASSWORD: &str = "s3cret-smtp-password";
const EMAIL: &str = "person1@example.com";

/// GitLab with two people: the owner of the server's token (a Maintainer) and someone else.
struct FakeGitLab {
    server: Arc<Server>,
    url: String,
    /// The `PRIVATE-TOKEN` of every `/user` request.
    sign_ins: Arc<Mutex<Vec<String>>>,
    worker: Option<JoinHandle<()>>,
}

impl FakeGitLab {
    fn start() -> Self {
        let server = Arc::new(Server::http("127.0.0.1:0").unwrap());
        let url = format!("http://{}", server.server_addr().to_ip().unwrap());
        let sign_ins = Arc::new(Mutex::new(Vec::new()));
        let worker = {
            let (server, sign_ins) = (Arc::clone(&server), Arc::clone(&sign_ins));
            std::thread::spawn(move || {
                for request in server.incoming_requests() {
                    let token = request
                        .headers()
                        .iter()
                        .find(|h| h.field.equiv("PRIVATE-TOKEN"))
                        .map(|h| h.value.as_str().to_owned())
                        .unwrap_or_default();
                    let path = request.url().to_owned();
                    if path == "/api/v4/user" {
                        sign_ins.lock().unwrap().push(token.clone());
                    }
                    let (status, body) = answer(&path, &token);
                    let header = Header::from_bytes("Content-Type", "application/json").unwrap();
                    let _ = request.respond(
                        Response::from_string(body.to_string())
                            .with_status_code(status)
                            .with_header(header),
                    );
                }
            })
        };
        Self {
            server,
            url,
            sign_ins,
            worker: Some(worker),
        }
    }

    fn gitlab(&self) -> GitLab {
        GitLab {
            url: self.url.clone(),
            project: "vdp/dbt-vdp".into(),
            push_url: format!("{}/vdp/dbt-vdp.git", self.url),
        }
    }
}

impl Drop for FakeGitLab {
    fn drop(&mut self) {
        self.server.unblock();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn answer(path: &str, token: &str) -> (u16, Value) {
    let user = match token {
        SERVER_TOKEN => json!({
            "id": 1, "username": "person1", "name": "Person One", "commit_email": EMAIL
        }),
        OTHER_TOKEN => json!({
            "id": 2, "username": "person2", "name": "Person Two", "commit_email": "person2@example.com"
        }),
        _ => return (401, json!({ "message": "401 Unauthorized" })),
    };
    match path {
        "/api/v4/user" => (200, user),
        "/api/v4/projects/vdp%2Fdbt-vdp" => (
            200,
            json!({ "id": 7, "permissions": { "project_access": { "access_level": 40 } } }),
        ),
        "/api/v4/projects/7/protected_branches?per_page=100&page=1" => (200, json!([])),
        other => panic!("unexpected request {other}"),
    }
}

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

/// The server holds the Jira token and the SMTP password without accounts; the factories record the account they
/// are asked to build for.
fn secrets_without_accounts(accounts: &Arc<Mutex<Vec<String>>>) -> Integrations {
    let (for_jira, for_smtp) = (Arc::clone(accounts), Arc::clone(accounts));
    Integrations {
        // Jira accepts the token for the owner of the server's GitLab token, and for nobody else.
        jira_check: Box::new(|account| match account {
            Some(account) if account.user == EMAIL => Verification::Accepted,
            Some(account) => Verification::Refused(format!("Jira refused {}", account.user)),
            None => Verification::Unchecked,
        }),
        jira: Box::new(move |account: &Account| {
            assert_eq!(account.secret.expose_secret(), JIRA_TOKEN);
            for_jira
                .lock()
                .unwrap()
                .push(format!("jira:{}", account.user));
            Ok(Arc::new(NoTickets) as Arc<dyn IssueTracker>)
        }),
        smtp: Box::new(move |account: &Account| {
            assert_eq!(account.secret.expose_secret(), SMTP_PASSWORD);
            for_smtp
                .lock()
                .unwrap()
                .push(format!("smtp:{}", account.user));
            Arc::new(TestMailer { account: true }) as Arc<dyn Mailer>
        }),
        jira_server: ServerCredentials::SecretOnly(JIRA_TOKEN.into()),
        smtp_server: ServerCredentials::SecretOnly(SMTP_PASSWORD.into()),
    }
}

fn new_hub(
    gitlab: Option<GitLab>,
    server_token: Option<&str>,
    integrations: Option<Integrations>,
) -> Arc<Hub> {
    let dir = tempfile::tempdir().unwrap();
    Hub::new(
        HubConfig {
            repo_dir: dir.path().join("clone"),
            repo_url: "git@git.example.com:vdp/dbt-vdp.git".into(),
            release: ReleaseSettings::default(),
            jira_base_url: String::new(),
            excluded_fix_versions: Vec::new(),
            default_recipients: Vec::new(),
            keep_jobs: 5,
            git_timeout: None,
            conflict_timeout: std::time::Duration::from_secs(1),
            state_dir: None,
            gitlab,
            user_identity: None,
            release_dag: None,
        },
        HubServices {
            jira: JiraHandle::new(Err("no Jira account".into())),
            mailer: Arc::new(TestMailer { account: false }),
            validator: None,
            extensions: Vec::new(),
            integrations,
            server_token: server_token.map(Into::into),
        },
    )
}

struct Answer {
    status: u16,
    body: Value,
    cookie: Option<String>,
}

fn call(hub: &Arc<Hub>, method: &str, path: &str, body: &str, session: Option<&str>) -> Answer {
    let Reply {
        status,
        body,
        set_cookie,
        ..
    } = route(
        hub,
        HttpRequest {
            method,
            path,
            query: "",
            body: body.as_bytes(),
            session,
        },
    );
    let text = String::from_utf8(body).unwrap();
    for secret in [SERVER_TOKEN, OTHER_TOKEN, JIRA_TOKEN, SMTP_PASSWORD] {
        assert!(!text.contains(secret), "a credential came back: {text}");
    }
    Answer {
        status,
        body: serde_json::from_str(&text).unwrap_or(Value::Null),
        cookie: set_cookie,
    }
}

#[test]
fn with_a_token_in_the_servers_secrets_nobody_signs_in_and_the_accounts_are_that_persons_email() {
    let fake = FakeGitLab::start();
    let accounts = Arc::new(Mutex::new(Vec::new()));
    let hub = new_hub(
        Some(fake.gitlab()),
        Some(SERVER_TOKEN),
        Some(secrets_without_accounts(&accounts)),
    );
    assert!(!format!("{hub:?}").contains(SERVER_TOKEN));

    // No cookie: the request acts as the owner of the server's token.
    let status = call(&hub, "GET", "/status", "", None).body;
    assert_eq!(status["auth"], "gitlab");
    assert_eq!(status["server_user"], true);
    assert_eq!(status["user"]["username"], "person1");
    assert_eq!(status["user"]["can_release"], true);
    // Jira and SMTP: the server's secrets, with that person's email as the account.
    // Both were tried on their server when the hub learned who its user is: Jira accepted the token; this test's
    // mailer cannot check.
    for (service, check) in [("jira", "accepted"), ("smtp", "unchecked")] {
        assert_eq!(
            status[service],
            json!({
                "ready": true, "detail": null, "credentials": "server", "account": EMAIL, "check": check,
            }),
            "{service}"
        );
    }
    assert_eq!(status["server_sign_in"], Value::Null);
    assert_eq!(
        accounts.lock().unwrap().as_slice(),
        [format!("jira:{EMAIL}"), format!("smtp:{EMAIL}")]
    );

    // Routes behind the sign-in work without one, and a writer's route gets as far as its own checks.
    assert_eq!(call(&hub, "GET", "/jobs", "", None).status, 200);
    assert_eq!(
        call(&hub, "GET", "/session", "", None).body["username"],
        "person1"
    );
    let repair = call(&hub, "POST", "/repo/repair", "", None);
    assert_eq!(
        repair.status, 409,
        "not cloned yet, but allowed: {}",
        repair.body
    );

    // The hub signed in once, however many requests came.
    assert_eq!(fake.sign_ins.lock().unwrap().as_slice(), [SERVER_TOKEN]);

    // Someone else can still sign in as themselves; signing out returns to the hub's own user.
    let body = json!({ "token": OTHER_TOKEN }).to_string();
    let signed_in = call(&hub, "POST", "/session", &body, None);
    assert_eq!(signed_in.status, 200, "{}", signed_in.body);
    let cookie = signed_in.cookie.expect("a session cookie");
    let id = cookie
        .split(';')
        .next()
        .and_then(|pair| pair.split_once('='))
        .map(|(_, id)| id.to_owned())
        .unwrap();
    let status = call(&hub, "GET", "/status", "", Some(&id)).body;
    assert_eq!(status["user"]["username"], "person2");
    assert_eq!(status["server_user"], false);
    // The accounts stay the owner's: the secrets are theirs.
    assert_eq!(status["jira"]["account"], EMAIL);
    assert_eq!(call(&hub, "DELETE", "/session", "", Some(&id)).status, 204);
    let status = call(&hub, "GET", "/status", "", Some(&id)).body;
    assert_eq!(status["user"]["username"], "person1");
    assert_eq!(status["server_user"], true);
}

#[test]
fn without_a_server_token_everyone_signs_in_and_the_first_release_manager_is_the_account() {
    let fake = FakeGitLab::start();
    let accounts = Arc::new(Mutex::new(Vec::new()));
    let hub = new_hub(
        Some(fake.gitlab()),
        None,
        Some(secrets_without_accounts(&accounts)),
    );
    let status = call(&hub, "GET", "/status", "", None).body;
    assert_eq!(status["user"], Value::Null);
    assert_eq!(status["server_user"], false);
    assert_eq!(status["jira"]["ready"], false);
    assert!(
        status["jira"]["detail"]
            .as_str()
            .unwrap()
            .contains("sign in"),
        "{status}"
    );
    assert_eq!(call(&hub, "GET", "/jobs", "", None).status, 401);
    assert!(fake.sign_ins.lock().unwrap().is_empty());

    let body = json!({ "token": SERVER_TOKEN }).to_string();
    assert_eq!(call(&hub, "POST", "/session", &body, None).status, 200);
    let status = call(&hub, "GET", "/status", "", None).body;
    assert_eq!(status["jira"]["account"], EMAIL);
    assert_eq!(status["smtp"]["ready"], true);
}

#[test]
fn a_refused_server_token_leaves_the_sign_in_form() {
    let fake = FakeGitLab::start();
    let hub = new_hub(Some(fake.gitlab()), Some("glpat-revoked"), None);
    assert!(hub.server_user().is_none());
    let status = call(&hub, "GET", "/status", "", None).body;
    assert_eq!(status["user"], Value::Null);
    // The status says what is wrong with the server's token, so the sign-in form can show it.
    assert!(
        status["server_sign_in"]
            .as_str()
            .is_some_and(|why| why.contains("GitLab refused the token")),
        "{status}"
    );
    assert_eq!(call(&hub, "GET", "/jobs", "", None).status, 401);
    // GitLab is not asked again on every request: one failed sign-in per minute.
    assert_eq!(fake.sign_ins.lock().unwrap().len(), 1);

    // Without sign-in the token is not used at all.
    let off = new_hub(None, Some(SERVER_TOKEN), None);
    assert!(off.server_user().is_none());
    assert_eq!(call(&off, "GET", "/status", "", None).body["auth"], "none");
}
