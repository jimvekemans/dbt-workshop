//! DROP steps in the release DAG (`GET`/`PUT /release-branches/<branch>/dag`), against a local bare repository:
//! the file is read from the release branch, an edit is committed there and pushed, bound to the branch head the
//! editor loaded, and only while the release is new (main does not have it yet).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use vdp_git::Identity;
use vdp_notify::{Announcement, Delivery, Mailer, NotifyError};
use vdp_release::ReleaseSettings;
use vdp_release_hub::api::CloneRequest;
use vdp_release_hub::http::{HttpRequest, Reply, route};
use vdp_release_hub::jobs::{Job, JobStatus};
use vdp_release_hub::{Hub, HubConfig, HubServices, JiraHandle};

const DAG: &str = "airflow/dags/dbt_release.py";
const BRANCH: &str = "release/2026_DROP25";
const ORIGINAL: &str = "RELEASE_STATEMENTS = []\n";
const EDITED: &str = "RELEASE_STATEMENTS = [\n    {\"task_name\": \"drop25_backfill\"},\n]\n";

#[derive(Debug)]
struct SilentMailer;

impl Mailer for SilentMailer {
    fn readiness(&self) -> Result<(), String> {
        Err("no mail in tests".into())
    }

    fn send(&self, _: &Announcement, _: &[String]) -> Result<Delivery, NotifyError> {
        unreachable!("tests send nothing")
    }
}

fn git(dir: &Path, args: &[&str]) -> String {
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

/// origin: `main`, `dev` (which has the DAG) and the new release branch cut from `dev` (one commit of its own).
fn seed(root: &Path) -> (PathBuf, PathBuf) {
    let origin = root.join("origin.git");
    let work = root.join("seed");
    for args in [
        vec!["init", "--bare", origin.to_str().unwrap()],
        vec!["clone", origin.to_str().unwrap(), work.to_str().unwrap()],
    ] {
        assert!(
            Command::new("git")
                .args(args)
                .output()
                .unwrap()
                .status
                .success()
        );
    }
    git(&work, &["checkout", "-b", "main"]);
    std::fs::write(work.join("README.md"), "main\n").unwrap();
    git(&work, &["add", "."]);
    git(&work, &["commit", "-m", "main"]);
    git(&work, &["push", "-u", "origin", "main"]);

    git(&work, &["checkout", "-b", "dev"]);
    std::fs::create_dir_all(work.join("airflow/dags")).unwrap();
    std::fs::write(work.join(DAG), ORIGINAL).unwrap();
    git(&work, &["add", "."]);
    git(&work, &["commit", "-m", "INTEL-1 the release DAG"]);
    git(&work, &["push", "-u", "origin", "dev"]);

    git(&work, &["checkout", "-b", BRANCH]);
    std::fs::create_dir_all(work.join("changelog")).unwrap();
    std::fs::write(work.join("changelog/2026_DROP25.md"), "# 2026_DROP25\n").unwrap();
    git(&work, &["add", "."]);
    git(&work, &["commit", "-m", "Changelog 2026_DROP25"]);
    git(&work, &["push", "-u", "origin", BRANCH]);
    (origin, work)
}

fn new_hub(root: &Path, origin: &Path, release_dag: Option<&str>) -> Arc<Hub> {
    Hub::new(
        HubConfig {
            repo_dir: root.join("clone"),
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
            user_identity: Some(Identity {
                name: "Release Manager".into(),
                email: "rm@example.com".into(),
            }),
            release_dag: release_dag.map(str::to_owned),
        },
        HubServices {
            jira: JiraHandle::new(Err("no Jira".into())),
            mailer: Arc::new(SilentMailer),
            validator: None,
            extensions: Vec::new(),
            integrations: None,
            server_token: None,
        },
    )
}

fn wait(hub: &Hub, id: &str) -> Job {
    for _ in 0..1000 {
        let job = hub.job(id, 0).unwrap();
        if job.status != JobStatus::Running {
            return job;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("job {id} timed out");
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
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

fn cloned(root: &Path, origin: &Path, release_dag: Option<&str>) -> Arc<Hub> {
    let hub = new_hub(root, origin, release_dag);
    let job = hub.clone_repo(&CloneRequest { url: None }).unwrap();
    assert_eq!(wait(&hub, &job.id).status, JobStatus::Done);
    hub
}

const ROUTE: &str = "/release-branches/release/2026_DROP25/dag";

#[test]
fn the_dag_of_a_new_release_is_edited_on_the_release_branch_and_pushed() {
    let dir = tempfile::tempdir().unwrap();
    let (origin, _) = seed(dir.path());
    let hub = cloned(dir.path(), &origin, Some(DAG));
    let status = call(&hub, "GET", "/status", &Value::Null).1;
    assert_eq!(status["defaults"]["release_dag"], DAG);

    let (code, dag) = call(&hub, "GET", ROUTE, &Value::Null);
    assert_eq!(code, 200, "{dag}");
    let head = git(&origin, &["rev-parse", BRANCH]);
    assert_eq!(
        dag,
        json!({
            "branch": BRANCH, "path": DAG, "head": head, "content": ORIGINAL,
            "editable": true, "reason": null,
        })
    );

    // Bound to what the editor loaded: another head, blank content and unknown fields are refused.
    let stale = json!({ "content": EDITED, "expect": "0".repeat(40) });
    let (code, error) = call(&hub, "PUT", ROUTE, &stale);
    assert_eq!(code, 409, "{error}");
    assert!(
        error["error"].as_str().unwrap().contains("moved"),
        "{error}"
    );
    for bad in [
        json!({ "content": " \n", "expect": head }),
        json!({ "content": EDITED, "expect": head, "path": "dbt_project.yml" }),
        json!({ "content": EDITED }),
    ] {
        assert_eq!(call(&hub, "PUT", ROUTE, &bad).0, 400, "{bad}");
    }
    assert_eq!(
        git(&origin, &["rev-parse", BRANCH]),
        head,
        "nothing was pushed"
    );

    // The edit is one commit on the release branch, made as the release manager, and pushed.
    let (code, job) = call(
        &hub,
        "PUT",
        ROUTE,
        &json!({ "content": EDITED, "expect": head }),
    );
    assert_eq!(code, 202, "{job}");
    assert_eq!(job["kind"], "dag");
    let done = wait(&hub, job["id"].as_str().unwrap());
    assert_eq!(done.status, JobStatus::Done, "{:?}", done.error);
    let result = serde_json::to_value(&done.result).unwrap();
    let commit = git(&origin, &["rev-parse", BRANCH]);
    assert_eq!(
        result,
        json!({ "type": "dag", "edit": {
            "branch": BRANCH, "path": DAG, "origin_head": head, "commit": commit, "pushed": true,
        }})
    );
    assert_eq!(git(&origin, &["rev-parse", &format!("{BRANCH}~1")]), head);
    assert_eq!(
        git(&origin, &["show", &format!("{BRANCH}:{DAG}")]),
        EDITED.trim_end()
    );
    assert_eq!(
        git(&origin, &["log", "-1", "--format=%an <%ae>|%s", BRANCH]),
        "Release Manager <rm@example.com>|Release DAG steps 2026_DROP25"
    );
    assert_eq!(git(&origin, &["diff", "--name-only", &head, BRANCH]), DAG);
    // dev and main are untouched, and the clone is tidy again (no local branches, nothing dirty).
    assert_eq!(
        git(&origin, &["show", &format!("dev:{DAG}")]),
        ORIGINAL.trim_end()
    );
    assert!(
        hub.repo_status().health.is_empty(),
        "{:?}",
        hub.repo_status()
    );

    // The same content again commits nothing; a message of one's own is used.
    let again = json!({ "content": EDITED, "expect": commit });
    let (_, job) = call(&hub, "PUT", ROUTE, &again);
    let done = wait(&hub, job["id"].as_str().unwrap());
    let result = serde_json::to_value(&done.result).unwrap();
    assert_eq!(result["edit"]["commit"], Value::Null);
    assert_eq!(result["edit"]["pushed"], false);
    let own = json!({ "content": ORIGINAL, "expect": commit, "message": "INTEL-9 no DROP steps after all" });
    let (_, job) = call(&hub, "PUT", ROUTE, &own);
    assert_eq!(
        wait(&hub, job["id"].as_str().unwrap()).status,
        JobStatus::Done
    );
    assert_eq!(
        git(&origin, &["log", "-1", "--format=%s", BRANCH]),
        "INTEL-9 no DROP steps after all"
    );
}

#[test]
fn once_main_has_the_release_the_dag_is_shown_but_no_longer_changed() {
    let dir = tempfile::tempdir().unwrap();
    let (origin, work) = seed(dir.path());
    let hub = cloned(dir.path(), &origin, Some(DAG));
    assert_eq!(call(&hub, "GET", ROUTE, &Value::Null).1["editable"], true);

    // Promoted: it is a patch release from now on.
    git(&work, &["checkout", "main"]);
    git(
        &work,
        &[
            "merge",
            "--no-ff",
            "-m",
            "Merge branch 'release/2026_DROP25' into main",
            &format!("origin/{BRANCH}"),
        ],
    );
    git(&work, &["push", "origin", "main"]);
    let sync = hub.sync().unwrap();
    assert_eq!(wait(&hub, &sync.id).status, JobStatus::Done);

    let (code, dag) = call(&hub, "GET", ROUTE, &Value::Null);
    assert_eq!(code, 200, "{dag}");
    assert_eq!(dag["editable"], false);
    assert_eq!(dag["content"], ORIGINAL);
    assert!(
        dag["reason"].as_str().unwrap().contains("new release only"),
        "{dag}"
    );
    let head = git(&origin, &["rev-parse", BRANCH]);
    let promoted = json!({ "content": EDITED, "expect": head });
    let (code, error) = call(&hub, "PUT", ROUTE, &promoted);
    assert_eq!(code, 409, "{error}");
    assert_eq!(
        git(&origin, &["rev-parse", BRANCH]),
        head,
        "nothing was pushed"
    );
}

#[test]
fn only_release_branches_have_a_dag_step_and_only_when_it_is_configured() {
    let dir = tempfile::tempdir().unwrap();
    let (origin, _) = seed(dir.path());
    let hub = cloned(dir.path(), &origin, Some("airflow/dags/missing.py"));
    // A file the branch does not have yet: saving would create it.
    let (code, dag) = call(&hub, "GET", ROUTE, &Value::Null);
    assert_eq!(code, 200, "{dag}");
    assert_eq!(dag["content"], Value::Null);
    assert_eq!(dag["editable"], true);
    // dev and main are never written, and an unknown release branch is not found.
    for (path, expected) in [
        ("/release-branches/dev/dag", 400),
        ("/release-branches/main/dag", 400),
        ("/release-branches/release/2026_DROP26/dag", 404),
    ] {
        assert_eq!(call(&hub, "GET", path, &Value::Null).0, expected, "{path}");
        let body = json!({ "content": EDITED, "expect": "0".repeat(40) });
        assert_eq!(call(&hub, "PUT", path, &body).0, expected, "{path}");
    }

    let off_dir = tempfile::tempdir().unwrap();
    let off = cloned(off_dir.path(), &origin, None);
    assert_eq!(
        call(&off, "GET", "/status", &Value::Null).1["defaults"]["release_dag"],
        Value::Null
    );
    assert_eq!(call(&off, "GET", ROUTE, &Value::Null).0, 404);
}

#[test]
fn a_dag_file_that_is_not_utf8_text_is_refused_with_a_reason() {
    let dir = tempfile::tempdir().unwrap();
    let (origin, work) = seed(dir.path());
    // Latin-1, as an editor on another system might have saved it.
    git(&work, &["checkout", BRANCH]);
    std::fs::write(work.join(DAG), b"# caf\xe9\nRELEASE_STATEMENTS = []\n").unwrap();
    git(&work, &["commit", "-am", "INTEL-2 Latin-1 DAG"]);
    git(&work, &["push", "origin", BRANCH]);
    let hub = cloned(dir.path(), &origin, Some(DAG));

    let (code, error) = call(&hub, "GET", ROUTE, &Value::Null);
    assert_eq!(code, 409, "{error}");
    assert_eq!(error["code"], "conflict");
    let reason = error["error"].as_str().unwrap();
    assert!(
        reason.contains(DAG) && reason.contains("not UTF-8 text") && reason.contains(BRANCH),
        "{reason}"
    );

    let head = git(&origin, &["rev-parse", BRANCH]);
    let (code, error) = call(
        &hub,
        "PUT",
        ROUTE,
        &json!({ "content": EDITED, "expect": head }),
    );
    assert_eq!(code, 409, "no job is started: {error}");
    assert_eq!(
        git(&origin, &["rev-parse", BRANCH]),
        head,
        "nothing was pushed"
    );
}
