//! Release flows (`build_release`, `merge_into_environment`, `commit_files`, `reset_branch`)
//! against local throw-away git repositories.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::Path;
use std::process::Command;

use tempfile::TempDir;
use vdp_git::{GitCli, Vcs};
use vdp_release::{
    ConflictReport, Conflicts, FileChoice, OnConflictChoice, Resolution, ResolutionAction,
    StrategyChoice, apply_options,
};
use vdp_vaultspeed_release::flows::{
    BuildRequest, CommitRequest, FileEdit, FlowContext, MergeRequest, MergeStepOutcome, PmlChange,
    ResetRequest, RunControl, build_release, commit_files, merge_into_environment, reset_branch,
};
use vdp_vaultspeed_release::{VsError, VsReleaseSettings, VsRules};

const STAGING: &str = "vaultspeed/staging/release";

fn git_in(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

fn zip_bytes(comment: &str) -> Vec<u8> {
    let mut cursor = std::io::Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut cursor);
        zip.start_file("ddl.sql", zip::write::SimpleFileOptions::default())
            .unwrap();
        writeln!(
            zip,
            "-- DV_NAME: x - Release: Release_100(100) - Comment: {comment} - Release date: 2026/01/01"
        )
        .unwrap();
        zip.finish().unwrap();
    }
    cursor.into_inner()
}

fn seed_repo() -> (
    TempDir,
    std::path::PathBuf,
    std::path::PathBuf,
    GitCli,
    VsRules,
) {
    let root = tempfile::tempdir().unwrap();
    let seed = root.path().join("seed");
    std::fs::create_dir_all(&seed).unwrap();
    git_in(&seed, &["init", "--quiet", "--initial-branch=main"]);
    std::fs::write(seed.join("README.md"), "skeleton\n").unwrap();
    git_in(&seed, &["add", "--all"]);
    git_in(&seed, &["commit", "--quiet", "-m", "skeleton"]);
    for env in ["LDV", "ABT", "CBT", "PRD"] {
        git_in(&seed, &["branch", env]);
    }
    git_in(
        &seed,
        &["checkout", "--quiet", "-b", "release/100_DDL", "main"],
    );
    std::fs::create_dir_all(seed.join(STAGING)).unwrap();
    std::fs::write(seed.join(STAGING).join("100_DDL.zip"), zip_bytes("INTEL-1")).unwrap();
    git_in(&seed, &["add", "--all"]);
    git_in(&seed, &["commit", "--quiet", "-m", "zip 100_DDL"]);
    git_in(&seed, &["checkout", "--quiet", "main"]);

    let origin = root.path().join("origin.git");
    let work_dir = root.path().join("work");
    git_in(
        root.path(),
        &["clone", "--quiet", "--bare", "seed", "origin.git"],
    );
    git_in(root.path(), &["clone", "--quiet", "origin.git", "work"]);
    git_in(&work_dir, &["config", "user.name", "Test"]);
    git_in(&work_dir, &["config", "user.email", "test@example.com"]);
    git_in(&work_dir, &["config", "commit.gpgsign", "false"]);
    let rules = VsRules::new(VsReleaseSettings::default());
    let work = GitCli::new(&work_dir).with_guard(rules.guard());
    (root, origin, work_dir, work, rules)
}

fn control(dry_run: bool, conflicts: Conflicts<'_>) -> RunControl<'_> {
    RunControl {
        dry_run,
        conflicts,
        progress: &|_| {},
    }
}

fn default_conflicts() -> Conflicts<'static> {
    Conflicts {
        options: apply_options(OnConflictChoice::Pause, StrategyChoice::Strict),
        resolve: None,
    }
}

fn flow<'a>(
    vcs: &'a GitCli,
    rules: &'a VsRules,
    expect: Option<&'a str>,
    expect_sources: Option<&'a BTreeMap<String, String>>,
    ctrl: &'a RunControl<'a>,
) -> FlowContext<'a> {
    FlowContext {
        vcs,
        rules,
        expect,
        expect_sources,
        control: ctrl,
    }
}

#[test]
fn build_release_rejects_invalid_pml_upfront_and_dirty_worktree() {
    let (_root, _origin, work_dir, vcs, rules) = seed_repo();
    let ctrl = control(false, default_conflicts());

    let bad_pml = build_release(
        &flow(&vcs, &rules, None, None, &ctrl),
        &BuildRequest {
            drop: "2026_DROP25.1".into(),
            zips: vec!["release/100_DDL".into()],
            pml: vec![PmlChange {
                name: "../escape.sql".into(),
                content: Some("SELECT 1;".into()),
            }],
            recreate: false,
            accept_losses: false,
        },
    )
    .unwrap_err();
    assert!(matches!(bad_pml, VsError::Invalid(_)), "{bad_pml:?}");

    std::fs::write(work_dir.join("README.md"), "dirty modification\n").unwrap();
    let dry_ctrl = control(true, default_conflicts());
    let dirty = build_release(
        &flow(&vcs, &rules, None, None, &dry_ctrl),
        &BuildRequest {
            drop: "2026_DROP25.1".into(),
            zips: vec![],
            pml: vec![],
            recreate: false,
            accept_losses: false,
        },
    )
    .unwrap_err();
    assert!(
        matches!(dirty, VsError::Refused(ref msg) if msg.contains("dirty")),
        "{dirty:?}"
    );
}

#[test]
fn build_release_previews_checks_source_leases_and_pushes() {
    let (_root, origin, _work_dir, vcs, rules) = seed_repo();
    let req = BuildRequest {
        drop: "2026_DROP25.1".into(),
        zips: vec!["release/100_DDL".into()],
        pml: vec![PmlChange {
            name: "01_init.sql".into(),
            content: Some("CREATE TABLE edw.t (a INT);".into()),
        }],
        recreate: false,
        accept_losses: false,
    };

    let dry_ctrl = control(true, default_conflicts());
    let preview = build_release(&flow(&vcs, &rules, None, None, &dry_ctrl), &req).unwrap();
    assert!(!preview.pushed);
    assert_eq!(preview.steps[0].outcome, MergeStepOutcome::Planned);
    assert!(preview.source_heads.contains_key("release/100_DDL"));
    assert!(vcs.remote_head("feature/2026_DROP25.1").unwrap().is_none());

    let mut wrong_sources = preview.source_heads.clone();
    wrong_sources.insert("release/100_DDL".into(), "deadbeef".repeat(5));
    let ctrl = control(false, default_conflicts());
    let stale =
        build_release(&flow(&vcs, &rules, None, Some(&wrong_sources), &ctrl), &req).unwrap_err();
    assert!(matches!(stale, VsError::Stale(_)), "{stale:?}");

    let built = build_release(
        &flow(
            &vcs,
            &rules,
            preview.origin_head.as_deref(),
            Some(&preview.source_heads),
            &ctrl,
        ),
        &req,
    )
    .unwrap();
    assert!(built.pushed);
    assert_eq!(built.steps[0].outcome, MergeStepOutcome::Merged);
    assert_eq!(built.zips, ["100_DDL"]);
    assert_eq!(built.pml, ["01_init.sql"]);
    let origin_branches = git_in(&origin, &["branch", "--list", "--format=%(refname:short)"]);
    assert!(origin_branches.contains("feature/2026_DROP25.1"));
}

#[test]
fn merge_into_environment_checks_source_leases_and_branch_names() {
    let (_root, _origin, _work_dir, vcs, rules) = seed_repo();
    let ctrl = control(false, default_conflicts());
    let built = build_release(
        &flow(&vcs, &rules, None, None, &ctrl),
        &BuildRequest {
            drop: "2026_DROP25.1".into(),
            zips: vec!["release/100_DDL".into()],
            pml: vec![PmlChange {
                name: "shared.sql".into(),
                content: Some("-- release version\nSELECT 1;\n".into()),
            }],
            recreate: false,
            accept_losses: false,
        },
    )
    .unwrap();

    let dry_ctrl = control(true, default_conflicts());
    let preview = merge_into_environment(
        &flow(&vcs, &rules, None, None, &dry_ctrl),
        &MergeRequest {
            environment: "ABT".into(),
            sources: vec!["feature/2026_DROP25.1".into()],
        },
        &|_, _| true,
    )
    .unwrap();
    assert_eq!(preview.steps[0].outcome, MergeStepOutcome::Planned);
    assert!(preview.triggers_deploy);
    assert_eq!(preview.source_heads["feature/2026_DROP25.1"], built.head);

    let bad_branch = merge_into_environment(
        &flow(
            &vcs,
            &rules,
            Some(&preview.origin_head),
            Some(&preview.source_heads),
            &dry_ctrl,
        ),
        &MergeRequest {
            environment: "ABT".into(),
            sources: vec!["feature/X^2".into()],
        },
        &|_, _| true,
    )
    .unwrap_err();
    assert!(matches!(bad_branch, VsError::Refused(_)), "{bad_branch:?}");

    let rel_head = vcs.remote_head("feature/2026_DROP25.1").unwrap().unwrap();
    commit_files(
        &flow(&vcs, &rules, Some(&rel_head), None, &ctrl),
        &CommitRequest {
            branch: "feature/2026_DROP25.1".into(),
            edits: vec![FileEdit {
                path: "vaultspeed/staging/pre_model_input/shared.sql".into(),
                content: Some("-- updated\nSELECT 2;\n".into()),
            }],
            message: "update shared.sql".into(),
        },
    )
    .unwrap();

    let stale = merge_into_environment(
        &flow(
            &vcs,
            &rules,
            Some(&preview.origin_head),
            Some(&preview.source_heads),
            &ctrl,
        ),
        &MergeRequest {
            environment: "ABT".into(),
            sources: vec!["feature/2026_DROP25.1".into()],
        },
        &|_, _| true,
    )
    .unwrap_err();
    assert!(matches!(stale, VsError::Stale(_)), "{stale:?}");
}

#[test]
fn merge_into_environment_validates_conflict_paths_and_records_resolved() {
    let (_root, _origin, work_dir, vcs, rules) = seed_repo();
    let ctrl = control(false, default_conflicts());
    let built = build_release(
        &flow(&vcs, &rules, None, None, &ctrl),
        &BuildRequest {
            drop: "2026_DROP25.1".into(),
            zips: vec!["release/100_DDL".into()],
            pml: vec![PmlChange {
                name: "shared.sql".into(),
                content: Some("-- release version\nSELECT 1;\n".into()),
            }],
            recreate: false,
            accept_losses: false,
        },
    )
    .unwrap();
    let abt_head = vcs.remote_head("ABT").unwrap().unwrap();
    let abt_after = commit_files(
        &flow(&vcs, &rules, Some(&abt_head), None, &ctrl),
        &CommitRequest {
            branch: "ABT".into(),
            edits: vec![FileEdit {
                path: "vaultspeed/staging/pre_model_input/shared.sql".into(),
                content: Some("-- abt hotfix\nSELECT 99;\n".into()),
            }],
            message: "hotfix shared.sql".into(),
        },
    )
    .unwrap()
    .commit
    .unwrap();
    let sources = BTreeMap::from([("feature/2026_DROP25.1".into(), built.head)]);
    let req = MergeRequest {
        environment: "ABT".into(),
        sources: vec!["feature/2026_DROP25.1".into()],
    };

    let bogus = |_: &ConflictReport| Resolution {
        choices: BTreeMap::from([("not-in-conflict.txt".into(), FileChoice::Branch)]),
        action: ResolutionAction::Continue,
    };
    let bogus_ctrl = control(
        false,
        Conflicts {
            options: apply_options(OnConflictChoice::Pause, StrategyChoice::Strict),
            resolve: Some(&bogus),
        },
    );
    let err = merge_into_environment(
        &flow(&vcs, &rules, Some(&abt_after), Some(&sources), &bogus_ctrl),
        &req,
        &|_, _| true,
    )
    .unwrap_err();
    assert!(matches!(err, VsError::Invalid(_)), "{err:?}");
    assert!(!vcs.is_dirty().unwrap(), "dirty {}", work_dir.display());

    let valid = |report: &ConflictReport| Resolution {
        choices: report
            .files
            .iter()
            .map(|f| (f.path.clone(), FileChoice::Change))
            .collect(),
        action: ResolutionAction::Continue,
    };
    let valid_ctrl = control(
        false,
        Conflicts {
            options: apply_options(OnConflictChoice::Pause, StrategyChoice::Strict),
            resolve: Some(&valid),
        },
    );
    let resolved = merge_into_environment(
        &flow(&vcs, &rules, Some(&abt_after), Some(&sources), &valid_ctrl),
        &req,
        &|_, _| true,
    )
    .unwrap();
    assert!(resolved.pushed);
    assert_eq!(resolved.steps[0].outcome, MergeStepOutcome::Resolved);
}

#[test]
fn commit_files_normalizes_paths_and_blocks_main_skeleton_bypasses() {
    let (_root, _origin, _work_dir, vcs, rules) = seed_repo();
    let main_head = vcs.remote_head("main").unwrap().unwrap();

    for bypass in [
        " vaultspeed/deployed/x.sql",
        "vaultspeed//deployed/x.sql",
        "vaultspeed/manual/../deployed/x.sql",
        "/vaultspeed/deployed/x.sql",
        "vaultspeed\\deployed\\x.sql",
    ] {
        let err = commit_files(
            &FlowContext {
                vcs: &vcs,
                rules: &rules,
                expect: Some(&main_head),
                expect_sources: None,
                control: &control(false, default_conflicts()),
            },
            &CommitRequest {
                branch: "main".into(),
                edits: vec![FileEdit {
                    path: bypass.into(),
                    content: Some("SELECT 1;\n".into()),
                }],
                message: "attempt skeleton bypass".into(),
            },
        )
        .unwrap_err();
        assert!(
            matches!(err, VsError::Invalid(_) | VsError::Refused(_)),
            "bypass `{bypass}` should fail cleanly, got {err:?}"
        );
    }

    // Legitimate normalized skeleton edit succeeds.
    let committed = commit_files(
        &FlowContext {
            vcs: &vcs,
            rules: &rules,
            expect: Some(&main_head),
            expect_sources: None,
            control: &control(false, default_conflicts()),
        },
        &CommitRequest {
            branch: "main".into(),
            edits: vec![FileEdit {
                path: " ./README.md".into(),
                content: Some("updated skeleton\n".into()),
            }],
            message: "update readme on main".into(),
        },
    )
    .unwrap();
    assert!(committed.pushed);
    assert_eq!(committed.files, ["README.md"]);
}

#[test]
fn reset_branch_reports_triggers_deploy_only_on_environment_merge_commit() {
    let (_root, _origin, _work_dir, vcs, rules) = seed_repo();
    let ctrl = control(false, default_conflicts());
    let dry_ctrl = control(true, default_conflicts());

    let main_base = vcs.remote_head("main").unwrap().unwrap();
    let main_tip = commit_files(
        &flow(&vcs, &rules, Some(&main_base), None, &ctrl),
        &CommitRequest {
            branch: "main".into(),
            edits: vec![FileEdit {
                path: "notes.txt".into(),
                content: Some("second commit\n".into()),
            }],
            message: "second skeleton commit".into(),
        },
    )
    .unwrap()
    .commit
    .unwrap();
    let main_reset = reset_branch(
        &flow(&vcs, &rules, Some(&main_tip), None, &dry_ctrl),
        &ResetRequest {
            branch: "main".into(),
            target: main_base,
            accept_losses: true,
        },
    )
    .unwrap();
    assert!(!main_reset.triggers_deploy);

    let abt_0 = vcs.remote_head("ABT").unwrap().unwrap();
    let abt_merge_1 = merge_into_environment(
        &flow(&vcs, &rules, Some(&abt_0), None, &ctrl),
        &MergeRequest {
            environment: "ABT".into(),
            sources: vec!["release/100_DDL".into()],
        },
        &|_, _| true,
    )
    .unwrap()
    .head;
    let abt_2 = commit_files(
        &flow(&vcs, &rules, Some(&abt_merge_1), None, &ctrl),
        &CommitRequest {
            branch: "ABT".into(),
            edits: vec![FileEdit {
                path: "note.txt".into(),
                content: Some("hotfix\n".into()),
            }],
            message: "non-merge follow-up".into(),
        },
    )
    .unwrap()
    .commit
    .unwrap();

    let reset_to_merge = reset_branch(
        &flow(&vcs, &rules, Some(&abt_2), None, &dry_ctrl),
        &ResetRequest {
            branch: "ABT".into(),
            target: abt_merge_1,
            accept_losses: true,
        },
    )
    .unwrap();
    assert!(reset_to_merge.triggers_deploy);

    let reset_to_plain = reset_branch(
        &flow(&vcs, &rules, Some(&abt_2), None, &ctrl),
        &ResetRequest {
            branch: "ABT".into(),
            target: abt_0,
            accept_losses: true,
        },
    )
    .unwrap();
    assert!(!reset_to_plain.triggers_deploy);
    assert!(reset_to_plain.pushed);
}
