//! `vdp release ...` and `vdp jira ...`

use std::collections::BTreeSet;
use std::sync::Arc;

use anyhow::{Result, anyhow, bail};
use vdp_core::{Context, Outcome};
use vdp_git::Vcs;
use vdp_jira::{IssueTracker, JiraSettings};
use vdp_release::{
    Analyser, Analysis, AnalysisKind, AnalysisRequest, BranchRules, ChangelogCommit,
    ExistingRelease, LocalBranch, Losses, PatchFlow, Progress, PromoteOptions, Promotion,
    PromotionKind, Prompt, ReleaseFlow, ReleaseOptions, ReleaseSettings, RunMode, check_scope,
    local_name, release_branches, remote_ref,
};

use super::common::validate_project;
use super::release_present::{
    confirm, print_analysis, print_branches, print_jira_advance, print_outcome, print_promotion,
};
use crate::args::{JiraCommand, PromoteKind, ReleaseCommand};

pub(super) fn release(ctx: &Context, command: &ReleaseCommand) -> Result<Outcome> {
    let settings: ReleaseSettings = ctx.config().section(ReleaseSettings::SECTION)?;
    match command {
        ReleaseCommand::Create { .. } => create(ctx, &settings, command),
        ReleaseCommand::Analyse { .. } => analyse_command(ctx, &settings, command),
        ReleaseCommand::Patch { .. } => patch(ctx, &settings, command),
        ReleaseCommand::Promote { .. } => promote(ctx, &settings, command),
        ReleaseCommand::Branches => branches(ctx, &settings),
    }
}

/// Whether a command can run without Jira.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum JiraUse {
    /// The analysis shows Jira's reason on each ticket; the reason Jira is unavailable is warned once.
    Optional,
    /// The command decides from Jira data (or writes it into the changelog): no Jira, no run.
    Required,
}

/// What an analysis does with tickets that have no DROP fix version (`--keep-empty-fixversions`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EmptyFixVersions {
    Keep,
    Revert,
}

/// Whether the analysis' progress (steps, Jira lookups) is logged; not with `--json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProgressLog {
    Show,
    Hide,
}

/// One analysis to run, with how it treats Jira and what it logs.
#[derive(Debug, Clone, Copy)]
struct AnalysisRun<'a> {
    request: &'a AnalysisRequest,
    jira: JiraUse,
    empty: EmptyFixVersions,
    progress: ProgressLog,
}

const fn run_mode(dry_run: bool) -> RunMode {
    RunMode::from_dry_run(dry_run)
}

const fn prompt(interactive: bool) -> Prompt {
    if interactive {
        Prompt::EachStep
    } else {
        Prompt::Never
    }
}

const fn changelog(no_changelog: bool) -> ChangelogCommit {
    if no_changelog {
        ChangelogCommit::Skip
    } else {
        ChangelogCommit::Write
    }
}

/// The fix version of a new release `name`: `given`, else the branch suffix; a given one must be the suffix's.
fn release_fix_version(rules: &BranchRules, name: &str, given: Option<&str>) -> Result<String> {
    let of_branch = rules.fix_version_of(None, name).ok();
    match (given, of_branch) {
        (None, Some(version)) => Ok(version),
        (None, None) => Ok(rules.fix_version_of(None, name)?),
        (Some(given), None) => Ok(given.to_owned()),
        (Some(given), Some(version)) => {
            let same = given
                .parse::<vdp_jira::FixVersion>()
                .is_ok_and(|v| v.name() == version);
            if same {
                Ok(version)
            } else {
                bail!(
                    "--fixversion {given} does not match the release branch {name}, which is \
                     {version}; leave --fixversion out or name the branch after it"
                )
            }
        }
    }
}

fn create(ctx: &Context, settings: &ReleaseSettings, command: &ReleaseCommand) -> Result<Outcome> {
    let ReleaseCommand::Create {
        name,
        fixversion,
        from,
        to,
        keep_empty_fixversions,
        interactive,
        force,
        accept_losses,
        no_changelog,
        allow_old_release,
        dry_run,
    } = command
    else {
        unreachable!("dispatched by variant")
    };
    let rules = BranchRules::from_settings(settings);
    let request = AnalysisRequest {
        kind: AnalysisKind::Release,
        source: from.clone().unwrap_or_else(|| settings.from.clone()),
        compare: to.clone().unwrap_or_else(|| settings.to.clone()),
        fix_version: release_fix_version(&rules, name, fixversion.as_deref())?,
    };
    let analysis = analyse(
        ctx,
        settings,
        &AnalysisRun {
            request: &request,
            // The CLI has no board to look at: the release is decided from Jira.
            jira: JiraUse::Required,
            empty: if *keep_empty_fixversions {
                EmptyFixVersions::Keep
            } else {
                EmptyFixVersions::Revert
            },
            progress: ProgressLog::Show,
        },
    )?;
    // A ticket without Jira data stops the release.
    let errors = analysis.jira_errors();
    if !errors.is_empty() {
        let list: Vec<String> = errors.iter().map(|(id, e)| format!("{id}: {e}")).collect();
        bail!("Jira: {}", list.join("; "));
    }
    print_analysis(&analysis);
    let vcs = ctx.service::<Arc<dyn Vcs>>()?;
    let validate = || validate_project(ctx, &settings.validate);
    if !allow_old_release {
        check_scope(
            vcs.as_ref(),
            &vdp_release::ScopeCheck {
                rules: &rules,
                branch: name,
                action: vdp_release::ScopeAction::Release { recreate: true },
            },
        )?;
    }
    let flow = ReleaseFlow {
        vcs: vcs.as_ref(),
        rules: &rules,
        validate: Some(&validate),
        confirm: &confirm,
        progress: &|message| tracing::info!("{message}"),
        conflicts: vdp_release::Conflicts::default(),
    };
    let outcome = flow.run(
        &analysis,
        &analysis.default_selection(),
        &ReleaseOptions {
            branch: name.clone(),
            mode: run_mode(*dry_run),
            existing: if *force {
                ExistingRelease::Recreate
            } else {
                ExistingRelease::Refuse
            },
            prompt: prompt(*interactive),
            // Re-running after a conflict resolved by hand continues on the local branch.
            local: LocalBranch::Resume,
            expect: None,
            losses: Losses::accepted_when(*accept_losses),
            changelog: changelog(*no_changelog),
        },
    )?;
    print_outcome(&outcome);
    Ok(Outcome::Success)
}

fn analyse_command(
    ctx: &Context,
    settings: &ReleaseSettings,
    command: &ReleaseCommand,
) -> Result<Outcome> {
    let ReleaseCommand::Analyse {
        fixversion,
        from,
        to,
        patch,
        json,
    } = command
    else {
        unreachable!("dispatched by variant")
    };
    let rules = BranchRules::from_settings(settings);
    let request = match patch {
        Some(branch) => AnalysisRequest {
            kind: AnalysisKind::Patch,
            source: from.clone().unwrap_or_else(|| settings.from.clone()),
            compare: remote_ref(&local_name(branch)),
            fix_version: rules.fix_version_of(fixversion.as_deref(), branch)?,
        },
        None => AnalysisRequest {
            kind: AnalysisKind::Release,
            source: from.clone().unwrap_or_else(|| settings.from.clone()),
            compare: to.clone().unwrap_or_else(|| settings.to.clone()),
            // clap requires --fixversion without --patch; a library caller gets the same rule.
            fix_version: fixversion
                .clone()
                .ok_or_else(|| anyhow!("--fixversion is required for a release"))?,
        },
    };
    let analysis = analyse(
        ctx,
        settings,
        &AnalysisRun {
            request: &request,
            jira: JiraUse::Optional,
            empty: EmptyFixVersions::Revert,
            progress: if *json {
                ProgressLog::Hide
            } else {
                ProgressLog::Show
            },
        },
    )?;
    if *json {
        println!("{}", serde_json::to_string_pretty(&analysis)?);
    } else {
        print_analysis(&analysis);
    }
    Ok(Outcome::Success)
}

fn patch(ctx: &Context, settings: &ReleaseSettings, command: &ReleaseCommand) -> Result<Outcome> {
    let ReleaseCommand::Patch {
        branch,
        include,
        fixversion,
        from,
        interactive,
        allow_old_release,
        no_changelog,
        dry_run,
    } = command
    else {
        unreachable!("dispatched by variant")
    };
    let rules = BranchRules::from_settings(settings);
    let request = AnalysisRequest {
        kind: AnalysisKind::Patch,
        source: from.clone().unwrap_or_else(|| settings.from.clone()),
        compare: remote_ref(&local_name(branch)),
        fix_version: rules.fix_version_of(fixversion.as_deref(), branch)?,
    };
    // Jira decides the default selection, and its data goes into the rewritten changelog. Only named tickets
    // without a changelog need none of it.
    let jira = if include.is_some() && *no_changelog {
        JiraUse::Optional
    } else {
        JiraUse::Required
    };
    let analysis = analyse(
        ctx,
        settings,
        &AnalysisRun {
            request: &request,
            jira,
            empty: EmptyFixVersions::Revert,
            progress: ProgressLog::Show,
        },
    )?;
    print_analysis(&analysis);
    let selection: BTreeSet<String> = match include {
        Some(ids) => ids.iter().map(|id| id.trim().to_uppercase()).collect(),
        None => analysis.default_selection(),
    };
    let vcs = ctx.service::<Arc<dyn Vcs>>()?;
    if !allow_old_release {
        check_scope(
            vcs.as_ref(),
            &vdp_release::ScopeCheck {
                rules: &rules,
                branch,
                action: vdp_release::ScopeAction::Patch,
            },
        )?;
    }
    let flow = PatchFlow {
        vcs: vcs.as_ref(),
        rules: &rules,
        confirm: &confirm,
        progress: &|message| tracing::info!("{message}"),
        conflicts: vdp_release::Conflicts::default(),
        changelog: changelog(*no_changelog),
    };
    print_outcome(&flow.run(
        &analysis,
        &selection,
        &vdp_release::PatchOptions {
            mode: run_mode(*dry_run),
            prompt: prompt(*interactive),
        },
    )?);
    Ok(Outcome::Success)
}

fn promote(ctx: &Context, settings: &ReleaseSettings, command: &ReleaseCommand) -> Result<Outcome> {
    let ReleaseCommand::Promote {
        branch,
        kind,
        accept_rollback,
        accept_losses,
        allow_old_release,
        dry_run,
    } = command
    else {
        unreachable!("dispatched by variant")
    };
    let vcs = ctx.service::<Arc<dyn Vcs>>()?;
    let rules = BranchRules::from_settings(settings);
    let promotion = Promotion {
        vcs: vcs.as_ref(),
        rules: &rules,
        progress: &|message| tracing::info!("{message}"),
        conflicts: vdp_release::Conflicts::default(),
    };
    let kind = match kind {
        PromoteKind::Auto => None,
        PromoteKind::New => Some(PromotionKind::New),
        PromoteKind::Patch => Some(PromotionKind::Patch),
    };
    if !allow_old_release {
        check_scope(
            vcs.as_ref(),
            &vdp_release::ScopeCheck {
                rules: &rules,
                branch,
                action: vdp_release::ScopeAction::Promote,
            },
        )?;
    }
    let done = promotion.run(
        branch,
        &PromoteOptions {
            kind,
            dry_run: *dry_run,
            expect_main: None,
            // The CLI previews and promotes in separate runs; each reads origin afresh.
            expect_release: None,
            accept_rollback: *accept_rollback,
            accept_losses: *accept_losses,
        },
    )?;
    print_promotion(&done, &rules, &settings.to);
    Ok(Outcome::Success)
}

fn branches(ctx: &Context, settings: &ReleaseSettings) -> Result<Outcome> {
    let vcs = ctx.service::<Arc<dyn Vcs>>()?;
    if let Err(error) = vcs.fetch_all() {
        tracing::warn!(
            "fetch failed (showing local refs): {}",
            vdp_core::display_chain(&error)
        );
    }
    let list = release_branches(vcs.as_ref(), &settings.branch_prefix, &settings.to)?;
    print_branches(&list);
    Ok(Outcome::Success)
}

/// The issue tracker, or why there is none: an error for [`JiraUse::Required`] (before anything is fetched or
/// written), a warning naming the reason for [`JiraUse::Optional`].
fn tracker(ctx: &Context, jira: JiraUse) -> Result<Option<Arc<dyn IssueTracker>>> {
    match ctx.service::<Arc<dyn IssueTracker>>() {
        Ok(tracker) => Ok(Some(tracker)),
        Err(error) => {
            let reason = vdp_core::display_chain(&error);
            match jira {
                JiraUse::Required => Err(anyhow!("Jira is needed and not available: {reason}")),
                JiraUse::Optional => {
                    tracing::warn!("Jira is not available, tickets have no Jira data: {reason}");
                    Ok(None)
                }
            }
        }
    }
}

/// Runs an analysis with progress on stderr.
fn analyse(ctx: &Context, settings: &ReleaseSettings, run: &AnalysisRun<'_>) -> Result<Analysis> {
    let jira_settings: JiraSettings = ctx.config().section(JiraSettings::SECTION)?;
    let tracker = tracker(ctx, run.jira)?;
    let vcs = ctx.service::<Arc<dyn Vcs>>()?;
    if let Err(error) = vcs.fetch_all() {
        tracing::warn!(
            "fetch failed (continuing with local refs): {}",
            vdp_core::display_chain(&error)
        );
    }
    let show = run.progress == ProgressLog::Show;
    let progress = |p: Progress| {
        if show {
            match p {
                Progress::Step(message) => tracing::info!("{message}"),
                Progress::Jira(done, total, key) => tracing::info!("jira {done}/{total} {key}"),
            }
        }
    };
    let rules = BranchRules::from_settings(settings);
    let analyser = Analyser {
        vcs: vcs.as_ref(),
        rules: &rules,
        tracker: tracker.as_deref(),
        jira_base_url: jira_settings.base_url.clone(),
        ticket_prefix: settings.ticket_prefix.clone(),
        excluded: jira_settings.excluded_fix_versions,
        keep_empty: run.empty == EmptyFixVersions::Keep,
        progress: &progress,
    };
    Ok(analyser.analyse(run.request)?)
}

pub(super) fn jira(ctx: &Context, command: &JiraCommand) -> Result<Outcome> {
    let JiraCommand::Advance {
        tickets,
        transition,
        dry_run,
    } = command;
    let settings: JiraSettings = ctx.config().section(JiraSettings::SECTION)?;
    let wanted = transition
        .as_deref()
        .unwrap_or(&settings.advance_transition);
    let tracker = ctx.service::<Arc<dyn IssueTracker>>()?;
    let report = vdp_jira::advance_tickets_with(
        tracker.as_ref(),
        &vdp_jira::AdvanceRequest {
            tickets,
            wanted_transition: wanted,
            dry_run: *dry_run,
        },
        print_jira_advance,
    )?;
    Ok(report.outcome())
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::sync::Mutex;

    use vdp_core::{Config, ServiceError};
    use vdp_jira::{JiraError, Ticket, Transition};

    use super::*;

    #[derive(Debug, Default)]
    struct FakeTracker {
        failing_key: String,
        fail_after_read_key: String,
        fatal_error: Option<(String, JiraError)>,
        requested: Mutex<Vec<String>>,
        moved: Mutex<Vec<(String, String)>>,
        done: Mutex<HashSet<String>>,
    }

    impl FakeTracker {
        fn failing(key: &str) -> Arc<Self> {
            Arc::new(Self {
                failing_key: key.to_owned(),
                ..Self::default()
            })
        }

        fn failing_followup(key: &str) -> Arc<Self> {
            Arc::new(Self {
                fail_after_read_key: key.to_owned(),
                ..Self::default()
            })
        }

        fn fatal(key: &str, err: JiraError) -> Arc<Self> {
            Arc::new(Self {
                fatal_error: Some((key.to_owned(), err)),
                ..Self::default()
            })
        }

        fn requested(&self) -> Vec<String> {
            self.requested.lock().unwrap().clone()
        }

        fn transitioned(&self) -> Vec<(String, String)> {
            self.moved.lock().unwrap().clone()
        }
    }

    impl IssueTracker for FakeTracker {
        fn ticket(&self, key: &str) -> Result<Ticket, JiraError> {
            self.requested.lock().unwrap().push(key.to_owned());
            if let Some((target, err)) = &self.fatal_error
                && target == key
            {
                return Err(err.clone());
            }
            if key == self.failing_key {
                return Err(JiraError::Request {
                    url: format!("https://jira.example/rest/api/2/issue/{key}"),
                    detail: "HTTP 500 Internal Server Error".into(),
                });
            }
            let is_done = self.done.lock().unwrap().contains(key);
            if is_done && key == self.fail_after_read_key {
                return Err(JiraError::Request {
                    url: format!("https://jira.example/rest/api/2/issue/{key}"),
                    detail: "HTTP 500 on follow-up read".into(),
                });
            }
            let status = if is_done { "In Progress" } else { "Open" };
            Ok(Ticket {
                key: key.to_owned(),
                status: status.to_owned(),
                ..Ticket::default()
            })
        }

        fn transitions(&self, _key: &str) -> Result<Vec<Transition>, JiraError> {
            Ok(vec![Transition {
                id: "11".into(),
                name: "Start Progress".into(),
                to: "In Progress".into(),
            }])
        }

        fn transition(&self, key: &str, transition_id: &str) -> Result<(), JiraError> {
            self.moved
                .lock()
                .unwrap()
                .push((key.to_owned(), transition_id.to_owned()));
            self.done.lock().unwrap().insert(key.to_owned());
            Ok(())
        }
    }

    const JIRA_REASON: &str = "secret JIRA_TOKEN not found in dotenv (none), env";

    /// A context whose Jira cannot be set up, and that has no git at all: a command that asks git first fails with
    /// git's error, one that asks Jira first with Jira's.
    fn without_jira() -> Context {
        Context::builder(Config::default())
            .provide_named(
                "jira",
                |_: &Context| -> Result<Arc<dyn IssueTracker>, ServiceError> {
                    Err(ServiceError::new("jira", JIRA_REASON))
                },
            )
            .build()
    }

    fn create_command(fixversion: Option<&str>) -> ReleaseCommand {
        ReleaseCommand::Create {
            name: "release/2026_DROP05".into(),
            fixversion: fixversion.map(Into::into),
            from: None,
            to: None,
            keep_empty_fixversions: false,
            interactive: false,
            force: false,
            accept_losses: false,
            no_changelog: false,
            allow_old_release: false,
            dry_run: false,
        }
    }

    fn patch_command(include: Option<Vec<String>>, no_changelog: bool) -> ReleaseCommand {
        ReleaseCommand::Patch {
            branch: "release/2026_DROP05".into(),
            include,
            fixversion: None,
            from: None,
            interactive: false,
            allow_old_release: false,
            no_changelog,
            dry_run: false,
        }
    }

    #[test]
    fn create_and_patch_stop_with_the_reason_jira_is_unavailable_before_git() {
        let ctx = without_jira();
        for command in [
            create_command(None),
            patch_command(None, false),
            patch_command(Some(vec!["INTEL-1".into()]), false),
        ] {
            let error = format!("{:#}", release(&ctx, &command).unwrap_err());
            assert!(
                error.contains("Jira is needed and not available") && error.contains(JIRA_REASON),
                "{command:?}: {error}"
            );
        }
        // Named tickets without a changelog take nothing from Jira: the patch goes on (to git, absent here).
        let error = format!(
            "{:#}",
            release(&ctx, &patch_command(Some(vec!["INTEL-1".into()]), true)).unwrap_err()
        );
        assert!(!error.contains("Jira"), "{error}");
    }

    #[test]
    fn analyse_warns_once_with_the_reason_jira_is_unavailable() {
        use std::fmt::Debug;

        use tracing::field::{Field, Visit};
        use tracing_subscriber::layer::{Context as LayerContext, Layer, SubscriberExt as _};

        #[derive(Default)]
        struct Message(Option<String>);

        impl Visit for Message {
            fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
                if field.name() == "message" {
                    self.0 = Some(format!("{value:?}"));
                }
            }
        }

        struct Warnings(Arc<Mutex<Vec<String>>>);

        impl<S: tracing::Subscriber> Layer<S> for Warnings {
            fn on_event(&self, event: &tracing::Event<'_>, _ctx: LayerContext<'_, S>) {
                if *event.metadata().level() == tracing::Level::WARN {
                    let mut message = Message::default();
                    event.record(&mut message);
                    self.0.lock().unwrap().extend(message.0);
                }
            }
        }

        let warnings = Arc::new(Mutex::new(Vec::new()));
        let subscriber = tracing_subscriber::registry().with(Warnings(Arc::clone(&warnings)));
        let error = tracing::subscriber::with_default(subscriber, || {
            release(
                &without_jira(),
                &ReleaseCommand::Analyse {
                    fixversion: Some("2026_DROP05".into()),
                    from: None,
                    to: None,
                    patch: None,
                    json: true,
                },
            )
            .unwrap_err()
        });
        // It went on to git (absent here) after the warning.
        assert!(!format!("{error:#}").contains("Jira"), "{error:#}");
        let warnings = warnings.lock().unwrap();
        assert_eq!(
            *warnings,
            [format!(
                "Jira is not available, tickets have no Jira data: jira: {JIRA_REASON}"
            )]
        );
    }

    #[test]
    fn a_new_release_takes_its_fix_version_from_the_branch_and_refuses_another() {
        let rules = BranchRules::from_settings(&ReleaseSettings::default());
        let name = "release/2026_DROP05";
        assert_eq!(
            release_fix_version(&rules, name, None).unwrap(),
            "2026_DROP05"
        );
        assert_eq!(
            release_fix_version(&rules, name, Some("2026_DROP05")).unwrap(),
            "2026_DROP05"
        );
        let error = release_fix_version(&rules, name, Some("2026_DROP06"))
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("--fixversion 2026_DROP06")
                && error.contains("release/2026_DROP05")
                && error.contains("which is 2026_DROP05"),
            "{error}"
        );
        // A branch without a fix version suffix needs --fixversion, and takes it as given.
        assert!(release_fix_version(&rules, "release/hotfix", None).is_err());
        assert_eq!(
            release_fix_version(&rules, "release/hotfix", Some("2026_EDROP01")).unwrap(),
            "2026_EDROP01"
        );
        // The release is cut with the branch's fix version: a mismatch stops it before anything else.
        let error = format!(
            "{:#}",
            release(&without_jira(), &create_command(Some("2026_DROP06"))).unwrap_err()
        );
        assert!(error.contains("does not match"), "{error}");
    }

    #[test]
    fn jira_advance_isolates_per_ticket_failures_and_returns_failures_outcome() {
        let tracker = FakeTracker::failing("INTEL-2");
        let ctx = Context::builder(Config::default())
            .provide_value(tracker.clone() as Arc<dyn IssueTracker>)
            .build();
        let outcome = super::jira(
            &ctx,
            &JiraCommand::Advance {
                tickets: vec!["INTEL-1".into(), "INTEL-2".into(), "INTEL-3".into()],
                transition: None,
                dry_run: false,
            },
        )
        .expect("per-ticket Jira failures should return Outcome::Failures, not Err");
        assert_eq!(outcome, Outcome::Failures);
        assert_eq!(outcome.exit_code(), 1);
        assert_eq!(
            tracker.transitioned(),
            [
                ("INTEL-1".into(), "11".into()),
                ("INTEL-3".into(), "11".into()),
            ]
        );
    }

    #[test]
    fn jira_advance_returns_success_when_all_tickets_transition() {
        let tracker = FakeTracker::failing("NONE");
        let ctx = Context::builder(Config::default())
            .provide_value(tracker.clone() as Arc<dyn IssueTracker>)
            .build();
        let outcome = super::jira(
            &ctx,
            &JiraCommand::Advance {
                tickets: vec!["INTEL-1".into(), "INTEL-3".into()],
                transition: Some("In Progress".into()),
                dry_run: false,
            },
        )
        .unwrap();
        assert_eq!(outcome, Outcome::Success);
        assert_eq!(outcome.exit_code(), 0);
        assert_eq!(
            tracker.transitioned(),
            [
                ("INTEL-1".into(), "11".into()),
                ("INTEL-3".into(), "11".into()),
            ]
        );
    }

    #[test]
    fn jira_advance_returns_err_on_auth_or_transport_failure() {
        let tracker = FakeTracker::fatal(
            "INTEL-1",
            JiraError::Auth {
                url: "https://jira.example/rest/api/2/issue/INTEL-1".into(),
                status: 403,
                detail: "HTTP 403".into(),
            },
        );
        let ctx = Context::builder(Config::default())
            .provide_value(tracker.clone() as Arc<dyn IssueTracker>)
            .build();
        let err = super::jira(
            &ctx,
            &JiraCommand::Advance {
                tickets: vec!["INTEL-1".into(), "INTEL-2".into()],
                transition: None,
                dry_run: false,
            },
        )
        .unwrap_err();
        assert!(err.to_string().contains("403"), "{err}");
        assert_eq!(tracker.requested(), ["INTEL-1"]);
    }

    #[test]
    fn jira_advance_exits_zero_when_followup_read_fails_after_transition() {
        use std::fmt::Debug;

        use tracing::Subscriber;
        use tracing::field::{Field, Visit};
        use tracing_subscriber::layer::{Context as LayerContext, Layer, SubscriberExt as _};

        #[derive(Default)]
        struct MsgVisitor(Option<String>);

        impl Visit for MsgVisitor {
            fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
                if field.name() == "message" {
                    self.0 = Some(format!("{value:?}"));
                }
            }

            fn record_str(&mut self, field: &Field, value: &str) {
                if field.name() == "message" {
                    self.0 = Some(value.to_owned());
                }
            }
        }

        struct WarnLayer(Arc<Mutex<Vec<String>>>);

        impl<S: Subscriber> Layer<S> for WarnLayer {
            fn on_event(&self, event: &tracing::Event<'_>, _ctx: LayerContext<'_, S>) {
                if *event.metadata().level() != tracing::Level::WARN {
                    return;
                }
                let mut visitor = MsgVisitor::default();
                event.record(&mut visitor);
                if let Some(msg) = visitor.0 {
                    self.0.lock().unwrap().push(msg);
                }
            }
        }

        let tracker = FakeTracker::failing_followup("INTEL-1");
        let ctx = Context::builder(Config::default())
            .provide_value(tracker.clone() as Arc<dyn IssueTracker>)
            .build();
        let warnings = Arc::new(Mutex::new(Vec::new()));
        let subscriber = tracing_subscriber::registry().with(WarnLayer(Arc::clone(&warnings)));

        let outcome = tracing::subscriber::with_default(subscriber, || {
            super::jira(
                &ctx,
                &JiraCommand::Advance {
                    tickets: vec!["INTEL-1".into()],
                    transition: None,
                    dry_run: false,
                },
            )
            .unwrap()
        });
        assert_eq!(outcome, Outcome::Success);
        assert_eq!(outcome.exit_code(), 0);
        assert_eq!(tracker.transitioned(), [("INTEL-1".into(), "11".into())]);

        let warnings = warnings.lock().unwrap();
        assert_eq!(warnings.len(), 1, "expected 1 warning, got: {warnings:?}");
        assert!(
            warnings[0].starts_with(
                "INTEL-1: transitioned via 'Start Progress', could not re-read status:"
            ),
            "unexpected warning format: {:?}",
            warnings[0]
        );
        assert!(
            !warnings[0].contains("warning:"),
            "duplicate 'warning:' prefix in {:?}",
            warnings[0]
        );
    }

    #[test]
    fn jira_advance_dry_run_resolves_without_mutating_tracker() {
        let tracker = FakeTracker::failing("NONE");
        let ctx = Context::builder(Config::default())
            .provide_value(tracker.clone() as Arc<dyn IssueTracker>)
            .build();
        let outcome = super::jira(
            &ctx,
            &JiraCommand::Advance {
                tickets: vec!["INTEL-1".into(), "INTEL-3".into()],
                transition: Some("In Progress".into()),
                dry_run: true,
            },
        )
        .unwrap();
        assert_eq!(outcome, Outcome::Success);
        assert_eq!(tracker.transitioned(), []);
        assert_eq!(tracker.requested(), ["INTEL-1", "INTEL-3"]);
    }
}
