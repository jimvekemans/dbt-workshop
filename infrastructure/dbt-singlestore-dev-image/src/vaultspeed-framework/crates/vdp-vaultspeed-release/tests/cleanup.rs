//! Spring cleaning against a throw-away repository (no network): the reasons a branch may go, and deleting branches
//! on origin with a lease per branch.

use std::cell::RefCell;
use std::io::Write;
use std::path::Path;
use std::process::Command;

use tempfile::TempDir;
use vdp_git::{GitCli, Vcs};
use vdp_jira::{IssueTracker, JiraError, Ticket, Transition};
use vdp_release::{Conflicts, OnConflictChoice, StrategyChoice, apply_options};
use vdp_vaultspeed_release::cleanup::{BranchKind, CleanupBranch, CleanupReason, CleanupReport};
use vdp_vaultspeed_release::flows::{
    BranchDelete, CleanupOutcome, CleanupRequest, FlowContext, RunControl, delete_branches,
};
use vdp_vaultspeed_release::status::{StatusInputs, TicketCache, status};
use vdp_vaultspeed_release::zips::ZipCache;
use vdp_vaultspeed_release::{VsError, VsReleaseSettings, VsRules, cleanup};

const STAGING: &str = "vaultspeed/staging/release";
const ARCHIVE: &str = "vaultspeed/deployed/archive";

/// Jira as far as the status needs it: the fix version of each ticket.
#[derive(Debug)]
struct FixVersions;

impl IssueTracker for FixVersions {
    fn ticket(&self, key: &str) -> Result<Ticket, JiraError> {
        let fix_version = match key {
            "INTEL-1" => "2026_DROP18",
            "INTEL-2" => "2026_DROP20",
            "INTEL-3" => "2026_DROP26",
            _ => "2026_DROP19",
        };
        Ok(Ticket {
            key: key.to_owned(),
            fix_versions: vec![fix_version.to_owned()],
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

fn git_in(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.name=Seed", "-c", "user.email=seed@example.com"])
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

/// A generation zip whose comment header names `comment`.
fn zip_with_comment(comment: &str) -> Vec<u8> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut buffer);
        zip.start_file("ddl.sql", zip::write::SimpleFileOptions::default())
            .unwrap();
        writeln!(
            zip,
            "-- DV_NAME: x - Release: Release_181a(181) - Comment: {comment} - Release date: 2026/01/01"
        )
        .unwrap();
        zip.finish().unwrap();
    }
    buffer.into_inner()
}

struct Seed<'a>(&'a Path);

impl Seed<'_> {
    fn zip_branch(&self, zip: &str, comment: &str) {
        git_in(
            self.0,
            &[
                "checkout",
                "--quiet",
                "-b",
                &format!("release/{zip}"),
                "main",
            ],
        );
        let dir = self.0.join(STAGING);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{zip}.zip")), zip_with_comment(comment)).unwrap();
        git_in(self.0, &["add", "--all"]);
        git_in(self.0, &["commit", "--quiet", "-m", &format!("zip {zip}")]);
    }

    fn merge(&self, target: &str, source: &str) {
        git_in(self.0, &["checkout", "--quiet", target]);
        let message = format!("Merge branch '{source}' into '{target}'");
        git_in(
            self.0,
            &["merge", "--quiet", "--no-ff", "-m", &message, source],
        );
    }

    /// The environment's deploy: the staged zip moves to the archive.
    fn deploy(&self, env: &str, zip: &str) {
        git_in(self.0, &["checkout", "--quiet", env]);
        std::fs::create_dir_all(self.0.join(ARCHIVE)).unwrap();
        let (from, to) = (
            format!("{STAGING}/{zip}.zip"),
            format!("{ARCHIVE}/{zip}.zip"),
        );
        git_in(self.0, &["mv", &from, &to]);
        git_in(
            self.0,
            &["commit", "--quiet", "-m", &format!("deploy {zip} on {env}")],
        );
    }

    fn release(&self, drop: &str, zip: &str) {
        let branch = format!("feature/{drop}");
        git_in(self.0, &["checkout", "--quiet", "-b", &branch, "main"]);
        self.merge(&branch, &format!("release/{zip}"));
    }
}

/// origin: `main`, the four environments, five zip branches and two release branches; a clone of it to work in.
fn repository() -> (TempDir, GitCli, VsRules) {
    let root = tempfile::tempdir().unwrap();
    let seed_dir = root.path().join("seed");
    std::fs::create_dir_all(&seed_dir).unwrap();
    git_in(&seed_dir, &["init", "--quiet", "--initial-branch=main"]);
    std::fs::write(seed_dir.join("README.md"), "skeleton\n").unwrap();
    git_in(&seed_dir, &["add", "--all"]);
    git_in(&seed_dir, &["commit", "--quiet", "-m", "skeleton"]);
    let environments = ["LDV", "ABT", "CBT", "PRD"];
    for env in environments {
        git_in(&seed_dir, &["branch", env]);
    }
    let seed = Seed(&seed_dir);

    // Released long ago: everywhere, archived everywhere, 300 generations behind.
    seed.zip_branch("100_DDL", "INTEL-1 the first");
    seed.release("2026_DROP18.1", "100_DDL");
    for env in environments {
        seed.merge(env, "release/100_DDL");
        seed.deploy(env, "100_DDL");
    }
    for env in ["ABT", "CBT", "PRD"] {
        seed.merge(env, "feature/2026_DROP18.1");
    }
    // Deployed on LDV and never taken further.
    seed.zip_branch("350_FMC", "INTEL-2 a flow");
    seed.merge("LDV", "release/350_FMC");
    seed.deploy("LDV", "350_FMC");
    // The newest generation, on its way: in a release, staged on ABT.
    seed.zip_branch("400_DDL", "INTEL-3 the newest");
    seed.merge("LDV", "release/400_DDL");
    seed.deploy("LDV", "400_DDL");
    seed.merge("ABT", "release/400_DDL");
    seed.release("2026_DROP26.1", "400_DDL");
    // A zip made by hand (no ticket) and one generated for an older fix version: higher numbers, not the newest.
    seed.zip_branch("9771_FMC", "made by hand");
    seed.zip_branch("2816_COMP", "INTEL-4 for an older drop");
    seed.merge("LDV", "release/2816_COMP");
    git_in(&seed_dir, &["checkout", "--quiet", "main"]);

    git_in(
        root.path(),
        &["clone", "--quiet", "--bare", "seed", "origin.git"],
    );
    git_in(root.path(), &["clone", "--quiet", "origin.git", "work"]);
    let rules = VsRules::new(VsReleaseSettings::default());
    let work = GitCli::new(&root.path().join("work")).with_guard(rules.guard());
    (root, work, rules)
}

fn report(vcs: &GitCli, rules: &VsRules) -> CleanupReport {
    let status = status(
        vcs,
        StatusInputs {
            rules,
            zips: &ZipCache::default(),
            tickets: &TicketCache::default(),
            tracker: Some(&FixVersions),
        },
    )
    .unwrap();
    cleanup::report(vcs, rules, &status).unwrap()
}

fn branch<'a>(report: &'a CleanupReport, name: &str) -> &'a CleanupBranch {
    report
        .branches
        .iter()
        .find(|b| b.name == name)
        .unwrap_or_else(|| panic!("{name} is not in the report"))
}

#[test]
fn the_report_says_why_a_branch_may_go() {
    use CleanupReason::{ArchivedEverywhere, MergedEverywhere, NeverPromoted, Outdated};
    let (_root, git, rules) = repository();
    let report = report(&git, &rules);

    // Not 9771_FMC (no ticket) and not 2816_COMP (an older fix version), whatever their numbers.
    let newest = report.newest.as_ref().unwrap();
    assert_eq!(
        (
            newest.zip.as_str(),
            newest.number,
            newest.fix_version.as_str()
        ),
        ("400_DDL", 400, "2026_DROP26")
    );
    assert_eq!(report.outdated_after, 200);
    assert_eq!(report.environments, ["LDV", "ABT", "CBT", "PRD"]);
    assert_eq!(report.branches.len(), 7);

    let old = branch(&report, "release/100_DDL");
    assert_eq!(old.kind, BranchKind::Zip);
    assert_eq!(old.zips, ["100_DDL"]);
    assert_eq!(old.fix_versions, ["2026_DROP18"]);
    assert_eq!(old.merged_into, ["LDV", "ABT", "CBT", "PRD"]);
    assert_eq!(old.archived_in, ["LDV", "ABT", "CBT", "PRD"]);
    assert_eq!(old.behind, Some(300));
    assert!(old.contained);
    assert_eq!(
        old.reasons,
        [MergedEverywhere, ArchivedEverywhere, Outdated]
    );

    let stuck = branch(&report, "release/350_FMC");
    assert_eq!(stuck.merged_into, ["LDV"]);
    assert_eq!(stuck.archived_in, ["LDV"]);
    assert_eq!(stuck.behind, Some(50));
    assert!(stuck.contained);
    assert_eq!(stuck.reasons, [NeverPromoted]);

    let newest = branch(&report, "release/400_DDL");
    assert_eq!(newest.merged_into, ["LDV", "ABT"]);
    assert_eq!(newest.behind, Some(0));
    assert!(newest.reasons.is_empty(), "{:?}", newest.reasons);

    let by_hand = branch(&report, "release/9771_FMC");
    assert!(by_hand.merged_into.is_empty());
    assert_eq!(by_hand.behind, None);
    assert!(!by_hand.contained);
    assert_eq!(by_hand.reasons, [NeverPromoted]);

    let older_drop = branch(&report, "release/2816_COMP");
    assert_eq!(older_drop.fix_versions, ["2026_DROP19"]);
    assert_eq!(older_drop.behind, None);
    assert_eq!(older_drop.reasons, [NeverPromoted]);

    // A release does not go to LDV (CI feeds it with zip branches): ABT, CBT and PRD are everywhere.
    let released = branch(&report, "feature/2026_DROP18.1");
    assert_eq!(released.kind, BranchKind::Release);
    assert_eq!(released.merged_into, ["ABT", "CBT", "PRD"]);
    assert!(released.contained);
    assert_eq!(released.reasons, [MergedEverywhere]);

    let building = branch(&report, "feature/2026_DROP26.1");
    assert!(building.merged_into.is_empty());
    assert!(!building.contained);
    assert_eq!(building.reasons, [NeverPromoted]);
}

fn run(
    git: &GitCli,
    rules: &VsRules,
    request: &CleanupRequest,
    dry_run: bool,
) -> (Result<CleanupOutcome, VsError>, Vec<String>) {
    let said = RefCell::new(Vec::new());
    let progress = |message: &str| said.borrow_mut().push(message.to_owned());
    let control = RunControl {
        dry_run,
        conflicts: Conflicts {
            options: apply_options(OnConflictChoice::Pause, StrategyChoice::TheirsHunks),
            resolve: None,
        },
        progress: &progress,
    };
    let result = delete_branches(
        &FlowContext {
            vcs: git,
            rules,
            expect: None,
            expect_sources: None,
            control: &control,
        },
        request,
    );
    (result, said.into_inner())
}

fn outcomes(outcome: &CleanupOutcome) -> Vec<(&str, &str, bool)> {
    outcome
        .steps
        .iter()
        .map(|s| (s.branch.as_str(), s.outcome.as_str(), s.contained))
        .collect()
}

#[test]
fn branches_are_deleted_on_origin_with_a_lease_each() {
    let (root, git, rules) = repository();
    let head = |name: &str| git.remote_head(name).unwrap().unwrap();
    let delete = |name: &str, expect: &str| BranchDelete {
        branch: name.to_owned(),
        expect: expect.to_owned(),
    };
    let on_origin = || {
        git_in(
            &root.path().join("origin.git"),
            &["branch", "--list", "--format=%(refname:short)"],
        )
    };
    let (old, by_hand) = (head("release/100_DDL"), head("release/9771_FMC"));
    let mut request = CleanupRequest {
        branches: vec![
            delete("release/100_DDL", &old),
            delete("release/9771_FMC", &by_hand),
            delete("release/350_FMC", &head("main")),
            delete("release/100_DDL", &old),
        ],
        accept_losses: false,
    };

    // The preview: what would go, what moved, and which branch would lose commits. Nothing is deleted.
    let (preview, _) = run(&git, &rules, &request, true);
    let preview = preview.unwrap();
    assert_eq!(
        outcomes(&preview),
        [
            ("release/100_DDL", "planned", true),
            ("release/9771_FMC", "planned", false),
            ("release/350_FMC", "moved", true),
        ]
    );
    assert_eq!(preview.steps[0].head, old);
    assert!(on_origin().contains("release/100_DDL"));

    // Commits that are nowhere else are only lost when that is accepted.
    let (refused, said) = run(&git, &rules, &request, false);
    assert!(
        matches!(&refused, Err(VsError::Refused(m)) if m.contains("release/9771_FMC")),
        "{refused:?}"
    );
    assert!(said.is_empty());
    assert!(on_origin().contains("release/100_DDL"));

    request.accept_losses = true;
    let (done, said) = run(&git, &rules, &request, false);
    assert_eq!(
        outcomes(&done.unwrap()),
        [
            ("release/100_DDL", "deleted", true),
            ("release/9771_FMC", "deleted", false),
            ("release/350_FMC", "moved", true),
        ]
    );
    // The log names the commit each branch was at, so it can be put back.
    assert_eq!(said[0], format!("deleted release/100_DDL (was {old})"));
    let left = on_origin();
    assert!(
        !left.contains("release/100_DDL") && !left.contains("release/9771_FMC"),
        "{left}"
    );
    assert!(
        left.contains("release/350_FMC") && left.contains("feature/2026_DROP18.1"),
        "{left}"
    );
    assert_eq!(git.remote_head("release/100_DDL").unwrap(), None);
    assert!(
        report(&git, &rules)
            .branches
            .iter()
            .all(|b| b.name != "release/100_DDL")
    );

    // Asked again: it is gone already, which is no failure.
    request.branches.truncate(1);
    let (again, _) = run(&git, &rules, &request, false);
    assert_eq!(
        outcomes(&again.unwrap()),
        [("release/100_DDL", "gone", true)]
    );
}

#[test]
fn main_and_the_environments_are_never_deleted() {
    let (root, git, rules) = repository();
    let head = |name: &str| git.remote_head(name).unwrap().unwrap();
    let delete = |name: &str, expect: &str| BranchDelete {
        branch: name.to_owned(),
        expect: expect.to_owned(),
    };
    let on_origin = || {
        git_in(
            &root.path().join("origin.git"),
            &["branch", "--list", "--format=%(refname:short)"],
        )
    };
    let stuck = head("release/350_FMC");
    // A release branch goes the same way; main and the environments never do, and then nothing is deleted.
    let stuck_request = |extra: &str| CleanupRequest {
        branches: vec![
            delete("release/350_FMC", &stuck),
            delete(extra, &head(extra)),
        ],
        accept_losses: true,
    };
    for kept in ["LDV", "main"] {
        let (refused, _) = run(&git, &rules, &stuck_request(kept), false);
        assert!(
            matches!(refused, Err(VsError::Refused(_))),
            "{kept}: {refused:?}"
        );
    }
    assert!(on_origin().contains("release/350_FMC"));
    let (done, _) = run(&git, &rules, &stuck_request("feature/2026_DROP18.1"), false);
    assert_eq!(
        outcomes(&done.unwrap()),
        [
            ("release/350_FMC", "deleted", true),
            ("feature/2026_DROP18.1", "deleted", true),
        ]
    );
    let (none, _) = run(
        &git,
        &rules,
        &CleanupRequest {
            branches: Vec::new(),
            accept_losses: false,
        },
        false,
    );
    assert!(matches!(none, Err(VsError::Invalid(_))));
}
