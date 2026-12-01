//! The release, patch and promotion flows on real git: a bare origin, a developer's clone and the release
//! manager's clone driven through `GitCli`, with a hand-written Jira.

mod support;

use std::collections::{BTreeMap, BTreeSet};

use support::{Log, World, git, options};
use vdp_git::{ApplyOptions, OnConflict, Strategy, Vcs as _};
use vdp_release::{
    BranchRole, ConflictReport, Conflicts, FileChoice, PromoteOptions, PromotionKind, ReleaseError,
    Resolution, ResolutionAction, ScopeAction, ScopeCheck, check_scope, release_branches,
};

/// dev: A B (DROP1 cut here, reverting A), then C D (DROP2 cut here, reverting C).
fn two_releases(world: &World) {
    world.merge_ticket("INTEL-1", "2026_DROP02", "a.txt", "a\n");
    world.merge_ticket("INTEL-2", "2026_DROP01", "b.txt", "b\n");
    world.cut("2026_DROP01");
    world.merge_ticket("INTEL-3", "2026_DROP03", "c.txt", "c\n");
    world.merge_ticket("INTEL-4", "2026_DROP02", "d.txt", "d\n");
}

fn tickets_files(world: &World, rev: &str) -> Vec<String> {
    world
        .origin_files(rev)
        .into_iter()
        .filter(|f| ["a.txt", "b.txt", "c.txt", "d.txt"].contains(&f.as_str()))
        .collect()
}

// A: a new promotion yields exactly the release's content, also when it rolls main back.

#[test]
fn a_new_promotion_gives_main_the_release_tree() {
    let world = World::new();
    two_releases(&world);
    let first = world.promote("2026_DROP01").unwrap();
    assert_eq!(first.kind, Some(PromotionKind::New));
    assert_eq!(
        world.origin_tree("main"),
        world.origin_tree("release/2026_DROP01")
    );
    world.cut("2026_DROP02");
    let second = world.promote("2026_DROP02").unwrap();
    assert_eq!(second.kind, Some(PromotionKind::New));
    assert_eq!(
        world.origin_tree("main"),
        world.origin_tree("release/2026_DROP02")
    );
    assert_eq!(tickets_files(&world, "main"), ["a.txt", "b.txt", "d.txt"]);
}

#[test]
fn a_rollback_promotion_gives_main_the_older_release_tree() {
    let world = World::new();
    two_releases(&world);
    world.promote("2026_DROP01").unwrap();
    world.cut("2026_DROP02");
    world.promote("2026_DROP02").unwrap();

    let rollback = world.promote("2026_DROP01").unwrap();

    assert_eq!(rollback.kind, Some(PromotionKind::New));
    assert_eq!(
        rollback.rollback_from.as_deref(),
        Some("release/2026_DROP02")
    );
    assert_eq!(
        tickets_files(&world, "main"),
        ["b.txt"],
        "c was never released and d belongs to the newer release"
    );
    assert_eq!(
        world.origin_tree("main"),
        world.origin_tree("release/2026_DROP01")
    );
    // The reset target the result reports is the one main was reset to: the first parent of the merge.
    let base = rollback.merge_base.unwrap();
    assert_eq!(git(&world.origin, &["rev-parse", "main^1"]), base);
}

#[test]
fn a_dry_run_reports_the_merge_base_the_run_resets_to() {
    let world = World::new();
    two_releases(&world);
    world.promote("2026_DROP01").unwrap();
    world.cut("2026_DROP02");
    world.promote("2026_DROP02").unwrap();
    let log = Log::default();
    let preview = world
        .promotion(&log)
        .run(
            "release/2026_DROP01",
            &PromoteOptions {
                dry_run: true,
                ..PromoteOptions::default()
            },
        )
        .unwrap();
    let base = preview.merge_base.clone().unwrap();
    assert!(log.contains(&format!("would reset main to {}", &base[..12])));
    let run = world.promote("2026_DROP01").unwrap();
    assert_eq!(run.merge_base, Some(base));
}

#[test]
fn a_new_promotion_forced_against_a_patch_detection_is_refused() {
    let world = World::new();
    world.merge_ticket("INTEL-2", "2026_DROP01", "b.txt", "b\n");
    world.cut("2026_DROP01");
    world.promote("2026_DROP01").unwrap();
    world.commit_on_origin(
        "release/2026_DROP01",
        &[("fix.txt", "fix\n")],
        "INTEL-9 fix",
    );
    world.git.fetch_all().unwrap();
    let main_before = world.origin_head("main");
    let log = Log::default();
    let error = world
        .promotion(&log)
        .run(
            "release/2026_DROP01",
            &PromoteOptions {
                kind: Some(PromotionKind::New),
                accept_losses: true,
                ..PromoteOptions::default()
            },
        )
        .unwrap_err();
    assert!(matches!(error, ReleaseError::Invalid(_)), "{error}");
    assert!(error.to_string().contains("patch"), "{error}");
    assert_eq!(world.origin_head("main"), main_before);
}

// B: a patch keeps the other releases' changelogs on the release branch.

#[test]
fn a_patch_before_the_first_promotion_keeps_the_other_changelogs() {
    let world = World::new();
    for old in ["2025_DROP01", "2025_DROP02"] {
        world.commit_on_origin(
            "main",
            &[(&format!("changelog/{old}.md"), "old\n")],
            &format!("Changelog {old}\n\nVdp-Changelog: {old}"),
        );
    }
    world.merge_ticket("INTEL-1", "2026_DROP01", "a.txt", "a\n");
    world.merge_ticket("INTEL-2", "2026_DROP02", "b.txt", "b\n");
    world.cut("2026_DROP01");
    world.jira.set("INTEL-2", "2026_DROP01");
    let analysis = world.analyse_patch("2026_DROP01");
    let log = Log::default();
    world
        .patch_flow(&log)
        .run(
            &analysis,
            &BTreeSet::from(["INTEL-2".to_owned()]),
            &options::patch(),
        )
        .unwrap();

    world.promote("2026_DROP01").unwrap();

    let changelogs: Vec<String> = world
        .origin_files("main")
        .into_iter()
        .filter(|f| f.starts_with("changelog/"))
        .collect();
    assert_eq!(
        changelogs,
        [
            "changelog/2025_DROP01.md",
            "changelog/2025_DROP02.md",
            "changelog/2026_DROP01.md"
        ]
    );
    assert!(world.origin_files("main").contains("b.txt"));
}

// C: a failed fetch stops the flows; a promotion is bound to the release head the preview showed.

/// Fetching from origin fails from now on; pushing still works.
fn break_fetch(world: &World) {
    let origin = world.origin.to_str().unwrap().to_owned();
    git(
        &world.hub,
        &["config", "remote.origin.url", "/nonexistent/origin.git"],
    );
    git(&world.hub, &["config", "remote.origin.pushurl", &origin]);
}

#[test]
fn a_promotion_stops_when_the_fetch_fails() {
    let world = World::new();
    world.merge_ticket("INTEL-2", "2026_DROP01", "b.txt", "b\n");
    world.cut("2026_DROP01");
    world.git.fetch_all().unwrap();
    // Someone fixes the release on origin; the hub's origin/release/2026_DROP01 is now stale.
    world.commit_on_origin(
        "release/2026_DROP01",
        &[("fix.txt", "fix\n")],
        "INTEL-2 fix",
    );
    break_fetch(&world);
    let main_before = world.origin_head("main");

    let error = world.promote("2026_DROP01").unwrap_err();

    assert!(matches!(error, ReleaseError::Git(_)), "{error}");
    assert_eq!(world.origin_head("main"), main_before, "nothing was pushed");
}

#[test]
fn a_release_stops_when_the_fetch_fails() {
    let world = World::new();
    world.merge_ticket("INTEL-2", "2026_DROP01", "b.txt", "b\n");
    let analysis = world.analyse_release("2026_DROP01");
    break_fetch(&world);
    let log = Log::default();
    let error = world
        .release_flow(&log, Conflicts::default())
        .run(
            &analysis,
            &analysis.default_selection(),
            &options::release("release/2026_DROP01"),
        )
        .unwrap_err();
    assert!(matches!(error, ReleaseError::Git(_)), "{error}");
    assert!(
        git(&world.origin, &["branch", "--list", "release/*"]).is_empty(),
        "nothing was pushed"
    );
}

#[test]
fn a_promotion_is_bound_to_the_previewed_release_head() {
    let world = World::new();
    world.merge_ticket("INTEL-2", "2026_DROP01", "b.txt", "b\n");
    world.cut("2026_DROP01");
    let log = Log::default();
    let preview = world
        .promotion(&log)
        .run(
            "release/2026_DROP01",
            &PromoteOptions {
                dry_run: true,
                ..PromoteOptions::default()
            },
        )
        .unwrap();
    assert_eq!(
        preview.release_head,
        world.origin_head("release/2026_DROP01")
    );
    world.commit_on_origin(
        "release/2026_DROP01",
        &[("late.txt", "late\n")],
        "INTEL-2 late",
    );
    let main_before = world.origin_head("main");

    let error = world
        .promotion(&log)
        .run(
            "release/2026_DROP01",
            &PromoteOptions {
                expect_main: Some(preview.main_before.clone()),
                expect_release: Some(preview.release_head.clone()),
                ..PromoteOptions::default()
            },
        )
        .unwrap_err();

    assert!(matches!(error, ReleaseError::Stale(_)), "{error}");
    assert!(error.to_string().contains("release/2026_DROP01"), "{error}");
    assert_eq!(world.origin_head("main"), main_before);
}

#[test]
fn old_promote_options_without_expect_release_still_deserialise() {
    let options: PromoteOptions = serde_json::from_str(
        r#"{"kind":null,"dry_run":true,"expect_main":null,"accept_rollback":false,"accept_losses":false}"#,
    )
    .unwrap();
    assert_eq!(options.expect_release, None);
}

// D: a ticket that ends up excluded has all its changes out; one that ends up included has all of them in.

/// X (INTEL-5) merged (x1.txt), reverted in DROP01 and promoted; merged again (x2.txt) before DROP02.
fn ticket_merged_twice(world: &World) {
    world.merge_ticket("INTEL-5", "2026_DROP03", "x1.txt", "x1\n");
    world.merge_ticket("INTEL-2", "2026_DROP01", "b.txt", "b\n");
    world.cut("2026_DROP01");
    world.promote("2026_DROP01").unwrap();
    world.merge_ticket("INTEL-5", "2026_DROP03", "x2.txt", "x2\n");
    world.merge_ticket("INTEL-4", "2026_DROP02", "d.txt", "d\n");
}

#[test]
fn an_excluded_ticket_merged_twice_is_wholly_out() {
    let world = World::new();
    ticket_merged_twice(&world);
    let analysis = world.analyse_release("2026_DROP02");
    let selection = analysis.default_selection();
    assert!(selection.contains("INTEL-5"));
    let log = Log::default();
    world
        .release_flow(&log, Conflicts::default())
        .run(
            &analysis,
            &selection,
            &options::release("release/2026_DROP02"),
        )
        .unwrap();
    let files = world.origin_files("release/2026_DROP02");
    assert!(!files.contains("x2.txt"), "{files:?}");
    assert!(
        !files.contains("x1.txt"),
        "the first merge of the excluded ticket leaked in: {files:?}"
    );
    assert!(files.contains("d.txt") && files.contains("b.txt"));
}

#[test]
fn an_included_ticket_merged_twice_is_wholly_in() {
    let world = World::new();
    ticket_merged_twice(&world);
    let analysis = world.analyse_release("2026_DROP02");
    let mut selection = analysis.default_selection();
    selection.remove("INTEL-5");
    let log = Log::default();
    world
        .release_flow(&log, Conflicts::default())
        .run(
            &analysis,
            &selection,
            &options::release("release/2026_DROP02"),
        )
        .unwrap();
    let files = world.origin_files("release/2026_DROP02");
    assert!(files.contains("x2.txt"), "{files:?}");
    assert!(
        files.contains("x1.txt"),
        "the first merge of the included ticket was reverted: {files:?}"
    );
}

// E: a preview fails where the run fails, and writes nothing.

#[test]
fn a_release_preview_of_an_existing_branch_without_recreate_is_refused() {
    let world = World::new();
    world.merge_ticket("INTEL-2", "2026_DROP01", "b.txt", "b\n");
    world.cut("2026_DROP01");
    let analysis = world.analyse_release("2026_DROP01");
    let log = Log::default();
    let error = world
        .release_flow(&log, Conflicts::default())
        .run(
            &analysis,
            &analysis.default_selection(),
            &options::release_preview("release/2026_DROP01"),
        )
        .unwrap_err();
    assert!(matches!(error, ReleaseError::Refused(_)), "{error}");
}

#[test]
fn a_promotion_preview_with_a_dirty_work_tree_is_refused() {
    let world = World::new();
    world.merge_ticket("INTEL-2", "2026_DROP01", "b.txt", "b\n");
    world.cut("2026_DROP01");
    std::fs::write(world.hub.join("README.md"), "changed\n").unwrap();
    let log = Log::default();
    let error = world
        .promotion(&log)
        .run(
            "release/2026_DROP01",
            &PromoteOptions {
                dry_run: true,
                ..PromoteOptions::default()
            },
        )
        .unwrap_err();
    assert!(matches!(error, ReleaseError::Refused(_)), "{error}");
}

#[test]
fn a_patch_preview_with_a_dirty_work_tree_is_refused() {
    let world = World::new();
    world.merge_ticket("INTEL-2", "2026_DROP01", "b.txt", "b\n");
    world.merge_ticket("INTEL-3", "2026_DROP02", "c.txt", "c\n");
    world.cut("2026_DROP01");
    world.jira.set("INTEL-3", "2026_DROP01");
    let analysis = world.analyse_patch("2026_DROP01");
    std::fs::write(world.hub.join("README.md"), "changed\n").unwrap();
    let log = Log::default();
    let error = world
        .patch_flow(&log)
        .run(
            &analysis,
            &BTreeSet::from(["INTEL-3".to_owned()]),
            &options::patch_preview(),
        )
        .unwrap_err();
    assert!(matches!(error, ReleaseError::Refused(_)), "{error}");
}

#[test]
fn a_rollback_preview_reports_the_acceptance_the_run_needs_and_writes_nothing() {
    let world = World::new();
    two_releases(&world);
    world.promote("2026_DROP01").unwrap();
    world.cut("2026_DROP02");
    world.promote("2026_DROP02").unwrap();
    world.git.fetch_all().unwrap();
    let before = world.hub_snapshot();
    let log = Log::default();
    let preview = world
        .promotion(&log)
        .run(
            "release/2026_DROP01",
            &PromoteOptions {
                dry_run: true,
                ..PromoteOptions::default()
            },
        )
        .unwrap();
    assert_eq!(
        preview.rollback_from.as_deref(),
        Some("release/2026_DROP02")
    );
    assert!(log.contains("accept_rollback"), "{:?}", log.lines());
    assert_eq!(world.hub_snapshot(), before);
    let refused = world
        .promotion(&log)
        .run("release/2026_DROP01", &PromoteOptions::default())
        .unwrap_err();
    assert!(matches!(refused, ReleaseError::Refused(_)), "{refused}");
}

#[test]
fn a_release_preview_reports_losses_and_writes_nothing() {
    let world = World::new();
    world.merge_ticket("INTEL-2", "2026_DROP01", "b.txt", "b\n");
    world.cut("2026_DROP01");
    world.commit_on_origin(
        "release/2026_DROP01",
        &[("hand.txt", "fix\n")],
        "hand-made fix",
    );
    let analysis = world.analyse_release("2026_DROP01");
    let before = world.hub_snapshot();
    let log = Log::default();
    let preview = world
        .release_flow(&log, Conflicts::default())
        .run(
            &analysis,
            &analysis.default_selection(),
            &options::recreate_preview("release/2026_DROP01"),
        )
        .unwrap();
    assert_eq!(preview.losses.len(), 1);
    assert!(log.contains("accept_losses"), "{:?}", log.lines());
    assert_eq!(world.hub_snapshot(), before);
}

// F: emergency fix versions never get a release branch of their own, and never shift the window.

#[test]
fn an_emergency_release_branch_is_refused() {
    let world = World::new();
    world.merge_ticket("INTEL-2", "2026_EDROP01", "b.txt", "b\n");
    let analysis = world.analyse_release("2026_EDROP01");
    let log = Log::default();
    let error = world
        .release_flow(&log, Conflicts::default())
        .run(
            &analysis,
            &analysis.default_selection(),
            &options::release("release/2026_EDROP01"),
        )
        .unwrap_err();
    assert!(matches!(error, ReleaseError::Invalid(_)), "{error}");
    assert!(error.to_string().contains("patch"), "{error}");
    let scope = check_scope(
        &world.git,
        &ScopeCheck {
            rules: &world.rules,
            branch: "release/2026_EDROP01",
            action: ScopeAction::Release { recreate: false },
        },
    )
    .unwrap_err();
    assert!(matches!(scope, ReleaseError::Invalid(_)), "{scope}");
}

#[test]
fn a_stray_emergency_branch_does_not_shift_the_newest_two() {
    let world = World::new();
    let head = git(&world.dev, &["rev-parse", "dev"]);
    for name in [
        "release/2026_DROP01",
        "release/2026_DROP02",
        "release/2026_EDROP01",
    ] {
        world.push_branch(&head, name);
    }
    world.git.fetch_all().unwrap();
    let roles: BTreeMap<String, BranchRole> = release_branches(&world.git, "release/", "main")
        .unwrap()
        .into_iter()
        .map(|b| (b.name, b.role))
        .collect();
    assert_eq!(roles["release/2026_DROP02"], BranchRole::Newest);
    assert_eq!(roles["release/2026_DROP01"], BranchRole::Previous);
    assert_eq!(roles["release/2026_EDROP01"], BranchRole::ReadOnly);
    for (branch, action) in [
        ("release/2026_DROP01", ScopeAction::Patch),
        (
            "release/2026_DROP03",
            ScopeAction::Release { recreate: false },
        ),
    ] {
        check_scope(
            &world.git,
            &ScopeCheck {
                rules: &world.rules,
                branch,
                action,
            },
        )
        .unwrap();
    }
}

// H: errors are not forgiven silently.

#[test]
fn release_branches_report_a_git_error_instead_of_unpromoted() {
    let world = World::new();
    let head = git(&world.dev, &["rev-parse", "dev"]);
    world.push_branch(&head, "release/2026_DROP01");
    world.git.fetch_all().unwrap();
    assert!(release_branches(&world.git, "release/", "no-such-main").is_err());
}

#[test]
fn a_patch_warns_when_the_existing_changelog_cannot_be_read() {
    let world = World::new();
    world.merge_ticket("INTEL-2", "2026_DROP01", "b.txt", "b\n");
    world.merge_ticket("INTEL-3", "2026_DROP02", "c.txt", "c\n");
    world.cut("2026_DROP01");
    world.commit_on_origin(
        "release/2026_DROP01",
        &[("changelog/2026_DROP01.md", "not a changelog\n")],
        "Changelog 2026_DROP01\n\nVdp-Changelog: 2026_DROP01",
    );
    world.jira.set("INTEL-3", "2026_DROP01");
    let analysis = world.analyse_patch("2026_DROP01");
    let log = Log::default();
    world
        .patch_flow(&log)
        .run(
            &analysis,
            &BTreeSet::from(["INTEL-3".to_owned()]),
            &options::patch_preview(),
        )
        .unwrap();
    assert!(
        log.lines()
            .iter()
            .any(|l| l.contains("changelog/2026_DROP01.md") && l.contains("cannot be read")),
        "{:?}",
        log.lines()
    );
}

/// P (INTEL-6, reverted) and then Q (INTEL-7, kept) change the same line of shared.txt.
fn conflicting_tickets(world: &World) {
    world.merge_ticket("INTEL-6", "2026_DROP02", "shared.txt", "p\n");
    world.merge_ticket("INTEL-7", "2026_DROP01", "shared.txt", "q\n");
}

const PAUSE_STRICT: ApplyOptions = ApplyOptions {
    on_conflict: OnConflict::Pause,
    strategy: Strategy::Strict,
};

#[test]
fn a_conflict_report_says_why_it_names_no_tickets() {
    let world = World::new();
    conflicting_tickets(&world);
    let mut analysis = world.analyse_release("2026_DROP01");
    analysis.merge_base = "0".repeat(40);
    let seen: std::cell::RefCell<Vec<ConflictReport>> = std::cell::RefCell::default();
    let resolve = |report: &ConflictReport| {
        seen.borrow_mut().push(report.clone());
        Resolution::abort()
    };
    let log = Log::default();
    let error = world
        .release_flow(
            &log,
            Conflicts {
                options: PAUSE_STRICT,
                resolve: Some(&resolve),
            },
        )
        .run(
            &analysis,
            &analysis.default_selection(),
            &options::release("release/2026_DROP01"),
        )
        .unwrap_err();
    assert!(matches!(error, ReleaseError::Aborted(_)), "{error}");
    assert_eq!(seen.borrow()[0].files[0].path, "shared.txt");
    assert!(
        log.lines()
            .iter()
            .any(|l| l.contains("shared.txt") && l.contains("cannot tell which tickets")),
        "{:?}",
        log.lines()
    );
}

// I: a resolution may only decide the files of the conflict.

#[test]
fn a_resolution_for_a_file_outside_the_conflict_is_refused() {
    let world = World::new();
    conflicting_tickets(&world);
    let analysis = world.analyse_release("2026_DROP01");
    let resolve = |_: &ConflictReport| Resolution {
        choices: BTreeMap::from([("README.md".to_owned(), FileChoice::Change)]),
        action: ResolutionAction::Continue,
    };
    let log = Log::default();
    let error = world
        .release_flow(
            &log,
            Conflicts {
                options: PAUSE_STRICT,
                resolve: Some(&resolve),
            },
        )
        .run(
            &analysis,
            &analysis.default_selection(),
            &options::release("release/2026_DROP01"),
        )
        .unwrap_err();
    assert!(matches!(error, ReleaseError::Invalid(_)), "{error}");
    assert!(error.to_string().contains("README.md"), "{error}");
    assert_eq!(world.git.workspace_state().operation, None);
}
