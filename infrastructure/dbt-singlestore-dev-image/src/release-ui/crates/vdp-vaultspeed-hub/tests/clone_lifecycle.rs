//! End-to-end clone lifecycle tests for `VsHub` against a local bare repository (no network).

use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use vdp_git::Vcs;
use vdp_jira::{IssueTracker, JiraError, Ticket, Transition};
use vdp_release_hub::api::CloneRequest;
use vdp_release_hub::jobs::{Job, JobResult, JobStatus};
use vdp_release_hub::{Actor, HubError};
use vdp_vaultspeed::VaultspeedSettings;
use vdp_vaultspeed_hub::api::VsCleanupCreate;
use vdp_vaultspeed_hub::{ChangeFileRequest, VsConfig, VsHub};
use vdp_vaultspeed_release::VsReleaseSettings;
use vdp_vaultspeed_release::flows::{BranchDelete, CleanupRequest};

#[derive(Debug)]
struct CountingTracker(Arc<AtomicUsize>);

impl IssueTracker for CountingTracker {
    fn ticket(&self, key: &str) -> Result<Ticket, JiraError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(Ticket {
            key: key.to_owned(),
            summary: format!("Summary {key}"),
            status: "Open".into(),
            ..Ticket::default()
        })
    }

    fn transitions(&self, _: &str) -> Result<Vec<Transition>, JiraError> {
        Ok(Vec::new())
    }

    fn transition(&self, _: &str, _: &str) -> Result<(), JiraError> {
        Ok(())
    }
}

fn git_run(dir: &Path, args: &[&str]) -> String {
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

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFF_u32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Writes a valid stored (uncompressed) single-entry zip without external deps.
fn stored_zip(entry: &str, content: &[u8]) -> Vec<u8> {
    let crc = crc32(content);
    let len = u32::try_from(content.len()).unwrap();
    let name_len = u16::try_from(entry.len()).unwrap();
    let mut out = Vec::new();
    out.extend_from_slice(&0x0403_4B50_u32.to_le_bytes());
    out.extend_from_slice(&20_u16.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(&0_u32.to_le_bytes());
    out.extend_from_slice(&crc.to_le_bytes());
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&name_len.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(entry.as_bytes());
    out.extend_from_slice(content);
    let cd_offset = u32::try_from(out.len()).unwrap();
    out.extend_from_slice(&0x0201_4B50_u32.to_le_bytes());
    out.extend_from_slice(&20_u16.to_le_bytes());
    out.extend_from_slice(&20_u16.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(&0_u32.to_le_bytes());
    out.extend_from_slice(&crc.to_le_bytes());
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&name_len.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out.extend_from_slice(&0_u32.to_le_bytes());
    out.extend_from_slice(&0_u32.to_le_bytes());
    out.extend_from_slice(entry.as_bytes());
    let cd_size = u32::try_from(out.len()).unwrap() - cd_offset;
    out.extend_from_slice(&0x0605_4B50_u32.to_le_bytes());
    out.extend_from_slice(&0_u32.to_le_bytes());
    out.extend_from_slice(&1_u16.to_le_bytes());
    out.extend_from_slice(&1_u16.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
    out
}

fn wait_done(hub: &VsHub, id: &str) -> Job {
    for _ in 0..500 {
        let job = hub.job(id, 0).unwrap();
        if job.status != JobStatus::Running {
            assert_eq!(
                job.status,
                JobStatus::Done,
                "job {id} failed: {:?}",
                job.error
            );
            return job;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("job {id} timed out");
}

fn seed_bare_remote(root: &Path) -> (std::path::PathBuf, std::path::PathBuf, String, String) {
    let origin = root.join("origin.git");
    let work = root.join("seed");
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
            .args(["clone", origin.to_str().unwrap(), work.to_str().unwrap()])
            .output()
            .unwrap()
            .status
            .success()
    );
    git_run(&work, &["checkout", "-b", "master"]);
    std::fs::write(work.join("README.md"), "master1\n").unwrap();
    git_run(&work, &["add", "README.md"]);
    git_run(&work, &["commit", "-m", "master commit 1"]);
    git_run(&work, &["push", "-u", "origin", "master"]);
    let master_sha1 = git_run(&work, &["rev-parse", "HEAD"]);

    git_run(&work, &["checkout", "-b", "main"]);
    std::fs::write(work.join("README.md"), "main-decoy\n").unwrap();
    git_run(&work, &["commit", "-am", "main decoy commit"]);
    git_run(&work, &["push", "-u", "origin", "main"]);
    let main_decoy_sha = git_run(&work, &["rev-parse", "HEAD"]);
    assert_ne!(master_sha1, main_decoy_sha);

    git_run(&work, &["checkout", "-b", "dev", "master"]);
    std::fs::write(work.join("README.md"), "dev1\n").unwrap();
    git_run(&work, &["commit", "-am", "dev commit"]);
    git_run(&work, &["push", "-u", "origin", "dev"]);
    let dev_sha = git_run(&work, &["rev-parse", "HEAD"]);

    git_run(&work, &["checkout", "-b", "release/1182_FMC", "master"]);
    let staging = work.join("vaultspeed/staging/release");
    std::fs::create_dir_all(&staging).unwrap();
    let zip_bytes = stored_zip(
        "1182_FMC_x.sql",
        b"-- Release: Release_1(1) - Comment: INTEL-100 - Release date: 2026/01/01\nSELECT 1;\n",
    );
    std::fs::write(staging.join("1182_FMC.zip"), zip_bytes).unwrap();
    git_run(&work, &["add", "-A"]);
    git_run(&work, &["commit", "-m", "stage 1182_FMC"]);
    git_run(&work, &["push", "-u", "origin", "release/1182_FMC"]);
    git_run(&work, &["checkout", "master"]);
    (origin, work, master_sha1, dev_sha)
}

#[test]
fn vs_hub_clone_lifecycle_exercises_main_detach_branch_health_sync_ticket_clear_and_reclone() {
    let dir = tempfile::tempdir().unwrap();
    let (origin, work, master_sha1, dev_sha) = seed_bare_remote(dir.path());
    assert_ne!(master_sha1, dev_sha);
    let clone_dir = dir.path().join("vs_clone");
    let calls = Arc::new(AtomicUsize::new(0));
    let tracker: Arc<dyn IssueTracker> = Arc::new(CountingTracker(Arc::clone(&calls)));
    let hub = VsHub::new(
        VsConfig {
            repo_dir: clone_dir.clone(),
            repo_url: origin.to_string_lossy().into_owned(),
            gitlab: None,
            release: VsReleaseSettings {
                main: "master".into(),
                ..VsReleaseSettings::default()
            },
            vaultspeed: VaultspeedSettings::default(),
            keep_jobs: 10,
            git_timeout: None,
            conflict_timeout: Duration::from_secs(1),
            state_dir: None,
        },
        vdp_release_hub::JiraHandle::new(Ok(tracker)),
    );

    assert!(!hub.repo_status().cloned);
    for err in [hub.sync().unwrap_err(), hub.repair().unwrap_err()] {
        assert!(
            matches!(err, HubError::Conflict(ref m) if m == "the VaultSpeed repository is not cloned yet"),
            "{err:?}"
        );
    }

    wait_done(
        &hub,
        &hub.clone_repo(&CloneRequest { url: None }).unwrap().id,
    );
    let st = hub.repo_status();
    assert!(st.cloned);
    assert_eq!(st.head.as_deref(), Some(master_sha1.as_str()));
    assert_eq!(st.health, vec![]);

    let again = hub.clone_repo(&CloneRequest { url: None }).unwrap_err();
    assert!(
        matches!(again, HubError::Conflict(ref m) if m == "the VaultSpeed repository is already cloned: sync it instead")
    );

    git_run(&clone_dir, &["checkout", "-b", "dev"]);
    let unhealthy = hub.repo_status();
    assert!(
        unhealthy
            .health
            .iter()
            .any(|p| p.code == "local_branches" && p.detail == "local branches left over: dev"),
        "unexpected health: {:?}",
        unhealthy.health
    );

    wait_done(&hub, &hub.repair().unwrap().id);
    let repaired = hub.repo_status();
    assert_eq!(repaired.health, vec![]);
    assert_eq!(repaired.head.as_deref(), Some(master_sha1.as_str()));

    let _ = hub.status(false).unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    std::fs::write(work.join("README.md"), "master2\n").unwrap();
    git_run(&work, &["commit", "-am", "master commit 2"]);
    git_run(&work, &["push", "origin", "master"]);
    let master_sha2 = git_run(&work, &["rev-parse", "HEAD"]);

    wait_done(&hub, &hub.sync().unwrap().id);
    assert_eq!(
        vdp_git::GitCli::new(&clone_dir)
            .rev_parse("origin/master")
            .unwrap(),
        master_sha2
    );
    let _ = hub.status(false).unwrap();
    assert_eq!(
        calls.load(Ordering::SeqCst),
        2,
        "sync must clear TicketCache"
    );

    std::fs::write(clone_dir.join("stale.tmp"), "leftover\n").unwrap();
    wait_done(&hub, &hub.reclone(&CloneRequest { url: None }).unwrap().id);
    assert!(!clone_dir.join("stale.tmp").exists());
    assert_eq!(
        hub.repo_status().head.as_deref(),
        Some(master_sha2.as_str())
    );
}

fn wait_ended(hub: &VsHub, id: &str) -> Job {
    for _ in 0..500 {
        let job = hub.job(id, 0).unwrap();
        if job.status != JobStatus::Running {
            return job;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("job {id} timed out");
}

/// The delete steps of a `vs_cleanup` job as (branch, outcome, contained).
fn delete_steps(job: &Job) -> Vec<(String, String, bool)> {
    let Some(JobResult::Extension(value)) = &job.result else {
        panic!("no cleanup result: {job:?}");
    };
    assert_eq!(value["type"], "vs_cleanup");
    value["outcome"]["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|step| {
            (
                step["branch"].as_str().unwrap().to_owned(),
                step["outcome"].as_str().unwrap().to_owned(),
                step["contained"].as_bool().unwrap(),
            )
        })
        .collect()
}

/// A cloned hub on a remote with an environment that took the zip, and a release branch that went nowhere.
fn cleaning_hub(dir: &Path) -> (std::path::PathBuf, Arc<VsHub>) {
    let (origin, work, ..) = seed_bare_remote(dir);
    git_run(&work, &["checkout", "-b", "LDV", "master"]);
    git_run(
        &work,
        &[
            "merge",
            "--no-ff",
            "-m",
            "Merge branch 'release/1182_FMC' into 'LDV'",
            "release/1182_FMC",
        ],
    );
    git_run(&work, &["push", "origin", "LDV"]);
    git_run(&work, &["checkout", "-b", "feature/2026_DROP1.1", "master"]);
    std::fs::write(work.join("pml.sql"), "select 1;\n").unwrap();
    git_run(&work, &["add", "-A"]);
    git_run(&work, &["commit", "-m", "a script"]);
    git_run(&work, &["push", "origin", "feature/2026_DROP1.1"]);

    let hub = VsHub::new(
        VsConfig {
            repo_dir: dir.join("vs_clone"),
            repo_url: origin.to_string_lossy().into_owned(),
            gitlab: None,
            release: VsReleaseSettings {
                main: "master".into(),
                ..VsReleaseSettings::default()
            },
            vaultspeed: VaultspeedSettings::default(),
            keep_jobs: 10,
            git_timeout: None,
            conflict_timeout: Duration::from_secs(1),
            state_dir: None,
        },
        vdp_release_hub::JiraHandle::new(Err("no Jira in tests".into())),
    );
    wait_done(
        &hub,
        &hub.clone_repo(&CloneRequest { url: None }).unwrap().id,
    );

    (origin, hub)
}

#[test]
fn spring_cleaning_lists_the_branches_and_deletes_the_chosen_ones_on_origin() {
    let dir = tempfile::tempdir().unwrap();
    let (origin, hub) = cleaning_hub(dir.path());

    let report = hub.cleanup().unwrap();
    assert_eq!(report.environments, ["LDV"]);
    assert_eq!(
        report.newest, None,
        "no Jira, no fix version, no newest zip"
    );
    let head = |name: &str| {
        let branch = report.branches.iter().find(|b| b.name == name).unwrap();
        (branch.head.hash.clone(), branch.contained)
    };
    let (zip_head, zip_contained) = head("release/1182_FMC");
    let (release_head, release_contained) = head("feature/2026_DROP1.1");
    assert!(zip_contained && !release_contained);

    let create = |accept_losses: bool, dry_run: bool| VsCleanupCreate {
        request: CleanupRequest {
            branches: vec![
                BranchDelete {
                    branch: "release/1182_FMC".into(),
                    expect: zip_head.clone(),
                },
                BranchDelete {
                    branch: "feature/2026_DROP1.1".into(),
                    expect: release_head.clone(),
                },
            ],
            accept_losses,
        },
        dry_run: Some(dry_run),
    };
    let start = |accept_losses: bool, dry_run: bool| {
        let job = hub
            .create_cleanup(&create(accept_losses, dry_run), Actor::default())
            .unwrap();
        wait_ended(&hub, &job.id)
    };
    let on_origin = || git_run(&origin, &["branch", "--list", "--format=%(refname:short)"]);

    // The preview deletes nothing; the release branch's commit is nowhere else, which must be accepted first.
    let preview = start(false, true);
    assert_eq!(preview.status, JobStatus::Done, "{:?}", preview.error);
    assert_eq!(
        delete_steps(&preview),
        [
            ("release/1182_FMC".to_owned(), "planned".to_owned(), true),
            (
                "feature/2026_DROP1.1".to_owned(),
                "planned".to_owned(),
                false
            ),
        ]
    );
    let refused = start(false, false);
    assert_eq!(refused.status, JobStatus::Failed);
    assert!(
        refused
            .error
            .as_deref()
            .unwrap()
            .contains("feature/2026_DROP1.1")
    );
    assert!(on_origin().contains("release/1182_FMC"));

    let done = start(true, false);
    assert_eq!(done.status, JobStatus::Done, "{:?}", done.error);
    assert!(
        delete_steps(&done)
            .iter()
            .all(|(_, outcome, _)| outcome == "deleted")
    );
    let left = on_origin();
    assert!(
        !left.contains("release/1182_FMC") && !left.contains("feature/"),
        "{left}"
    );
    assert!(left.contains("LDV") && left.contains("master"), "{left}");
    assert!(hub.cleanup().unwrap().branches.is_empty());
    // The clone is tidy again, and the status no longer knows the zip's branch.
    assert_eq!(hub.repo_status().health, vec![]);
    let zip = hub
        .status(false)
        .unwrap()
        .zips
        .into_iter()
        .find(|z| z.name == "1182_FMC");
    assert_eq!(zip.and_then(|z| z.branch), None);
}

#[test]
fn comparisons_and_reads_at_what_the_clone_lacks_are_not_found() {
    let dir = tempfile::tempdir().unwrap();
    let (_, hub) = cleaning_hub(dir.path());
    // A zip compared with a revision the clone has: every entry is added. With one it does not have (made after
    // the last sync, or made up), the comparison is a 404 that says to sync, not a zip compared as empty.
    let zip = "vaultspeed/staging/release/1182_FMC.zip";
    let known = ChangeFileRequest {
        from: "origin/master",
        to: "origin/release/1182_FMC",
        path: zip,
        entry: None,
    };
    assert!(hub.change_file(&known).is_ok());
    let unknown = "0".repeat(40);
    for request in [
        ChangeFileRequest {
            from: &unknown,
            ..known
        },
        ChangeFileRequest {
            to: &unknown,
            entry: Some("1182_FMC_x.sql"),
            ..known
        },
    ] {
        let error = hub.change_file(&request).unwrap_err();
        assert!(
            matches!(error, HubError::NotFound(ref m) if m.contains(&unknown) && m.contains("sync")),
            "{error:?}"
        );
    }
    let error = hub.changes(&unknown, "origin/master").unwrap_err();
    assert_eq!(error.status(), 404, "{error:?}");
    // A branch origin does not have (as last fetched) is not found either.
    for error in [
        hub.history("feature/2026_DROP99", 10).unwrap_err(),
        hub.tree("feature/2026_DROP99", "").unwrap_err(),
    ] {
        assert_eq!(error.status(), 404, "{error:?}");
    }
}
