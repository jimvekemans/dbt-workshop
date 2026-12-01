//! Executing a release: a new branch from the source, with the selected tickets reverted.

use std::collections::BTreeSet;
use std::fmt::Debug;

use serde::{Deserialize, Serialize};
use vdp_git::{Applied, Existing, PushMode, Vcs};

use crate::changelog::{self, Changelog};
use crate::conflicts::{self, Conflicts, ResolutionAction};

use crate::analysis::Analysis;
use crate::options::{ChangelogCommit, ExistingRelease, LocalBranch, Losses, Prompt, RunMode};
use crate::{BranchRules, OriginState, ReleaseError, ReleaseOnly, origin_state, release_only};

/// How to execute.
#[derive(Debug, Clone)]
pub struct ReleaseOptions {
    /// The release branch, e.g. `release/2026_DROP05`.
    pub branch: String,
    pub mode: RunMode,
    /// The branch exists on origin: refuse, or replace it (push with lease).
    pub existing: ExistingRelease,
    pub prompt: Prompt,
    /// The branch exists locally: recreate it from the analysed source head, or continue on it.
    pub local: LocalBranch,
    /// What the preview saw on origin for this branch: refused if origin moved since, and the push leases on it.
    pub expect: Option<OriginState>,
    /// Recreating drops commits only the old branch has: refuse, or they were listed and accepted.
    pub losses: Losses,
    /// Commit `changelog/<fix version>.md` as the branch's last commit.
    pub changelog: ChangelogCommit,
}

/// A changelog file as committed (or, in a dry run, as it would be).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ChangelogFile {
    pub path: String,
    pub content: String,
}

/// Who is releasing, for the changelog.
pub(crate) fn releaser(vcs: &dyn Vcs) -> String {
    vcs.identity()
        .ok()
        .flatten()
        .map_or_else(|| "unknown".to_owned(), |i| i.name)
}

/// Commits the changelog (with the other releases' changelogs from `carry_from`, so main keeps them across
/// the reset of the next new promotion).
pub(crate) fn commit_changelog(
    vcs: &dyn Vcs,
    log: &Changelog,
    carry_from: Option<&str>,
) -> Result<ChangelogFile, ReleaseError> {
    let path = changelog::path(&log.release);
    let content = log.render();
    let mut files: Vec<(String, String)> = Vec::new();
    if let Some(rev) = carry_from {
        for other in vcs.files_at(rev, "changelog/")? {
            if other != path
                && let Some(text) = vcs.show_file(rev, &other)?
            {
                files.push((other, text));
            }
        }
    }
    files.push((path.clone(), content.clone()));
    vcs.commit_files(&files, &changelog::commit_message(&log.release))?;
    Ok(ChangelogFile { path, content })
}

/// One planned git action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Step {
    /// Revert a merge of a ticket on the release branch.
    Revert {
        ticket: String,
        commit: String,
        subject: String,
    },
    /// Cherry-pick a revert that is already on the compare branch, for out-of-scope tickets.
    CherryPick {
        tickets: Vec<String>,
        commit: String,
        subject: String,
    },
    /// Revert a revert on a release branch: the ticket is back in (patch).
    ReEnable {
        ticket: String,
        commit: String,
        subject: String,
    },
    /// Cherry-pick a ticket's merge onto a release branch (patch).
    Pick {
        ticket: String,
        commit: String,
        subject: String,
    },
}

impl Step {
    /// The hash of the commit the step applies.
    pub fn commit(&self) -> &str {
        match self {
            Self::Revert { commit, .. }
            | Self::CherryPick { commit, .. }
            | Self::ReEnable { commit, .. }
            | Self::Pick { commit, .. } => commit,
        }
    }

    /// A one-line description for logs and prompts, for example `revert INTEL-1 (abc1234)`.
    pub fn describe(&self) -> String {
        let short = &self.commit()[..self.commit().len().min(7)];
        match self {
            Self::Revert { ticket, .. } => format!("revert {ticket} ({short})"),
            Self::CherryPick { tickets, .. } => {
                format!("cherry-pick the revert of {} ({short})", tickets.join(", "))
            }
            Self::ReEnable { ticket, .. } => {
                format!("re-enable {ticket}: revert its revert ({short})")
            }
            Self::Pick { ticket, .. } => format!("cherry-pick {ticket} ({short})"),
        }
    }
}

/// What happened to a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum StepOutcome {
    Applied,
    /// Applied after resolving conflicts for the change (its version of a file, or its deletion); the paths are
    /// in the progress log.
    Resolved,
    /// Already in effect; nothing committed.
    Empty,
    /// Declined at the interactive prompt.
    Skipped,
    /// Dry run.
    Planned,
}

/// What a step is about.
impl Step {
    /// The tickets a step is about.
    pub fn tickets(&self) -> Vec<&str> {
        match self {
            Self::Revert { ticket, .. }
            | Self::ReEnable { ticket, .. }
            | Self::Pick { ticket, .. } => {
                vec![ticket.as_str()]
            }
            Self::CherryPick { tickets, .. } => tickets.iter().map(String::as_str).collect(),
        }
    }
}

/// The executed (or, in a dry run, planned) steps.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Outcome {
    pub branch: String,
    pub dry_run: bool,
    /// The branch on origin before this run (pass it back to execute exactly what was previewed).
    pub origin: Option<OriginState>,
    /// Commits only the old branch has, which recreating it drops (fixes made there directly).
    pub losses: Vec<ReleaseOnly>,
    /// The changelog committed last (in a dry run: as it would be).
    pub changelog: Option<ChangelogFile>,
    pub steps: Vec<(Step, StepOutcome)>,
    pub validated: bool,
    pub pushed: bool,
}

/// The git actions of a release with `revert` as the selection: reverts newest first, then the compare
/// branch's reverts of tickets that end up out of the release, oldest first and once per commit.
///
/// A compare branch revert undoes a merge from before the merge-base (an earlier release reverted it), which the
/// source still has. It is carried when a ticket it names ends up excluded, so an excluded ticket has all its
/// changes out, its merges since the merge-base and its earlier ones; it is not carried when the ticket ends up
/// included, so an included ticket has all of them in. A ticket merged since the merge-base ends up excluded
/// when `revert` has it (the release manager's selection); a ticket only reverted on the compare branch cannot
/// be selected, so the policy decides ([`crate::TicketEntry::reverted_by_policy`]).
pub fn release_steps(analysis: &Analysis, revert: &BTreeSet<String>) -> Vec<Step> {
    let mut merges: Vec<(&str, &crate::CommitInfo)> = analysis
        .tickets
        .iter()
        .filter(|t| revert.contains(&t.id))
        .flat_map(|t| t.merges.iter().map(move |m| (t.id.as_str(), m)))
        .collect();
    merges.sort_by_key(|(_, m)| std::cmp::Reverse(m.position));
    let mut steps: Vec<Step> = merges
        .into_iter()
        .map(|(ticket, merge)| Step::Revert {
            ticket: ticket.to_owned(),
            commit: merge.hash.clone(),
            subject: merge.subject.clone(),
        })
        .collect();
    let carried = analysis.compare_reverts.iter().filter(|revert_commit| {
        revert_commit
            .tickets
            .iter()
            .any(|id| ends_up_excluded(analysis, revert, id))
    });
    steps.extend(carried.map(|revert_commit| Step::CherryPick {
        tickets: revert_commit.tickets.clone(),
        commit: revert_commit.commit.hash.clone(),
        subject: revert_commit.commit.subject.clone(),
    }));
    steps
}

/// Whether ticket `id` ends up out of the release: a ticket merged since the merge-base is out when the
/// selection reverts it (the release manager decides); a ticket only reverted on the compare branch cannot be
/// selected, so the policy decides.
fn ends_up_excluded(analysis: &Analysis, revert: &BTreeSet<String>, id: &str) -> bool {
    match analysis.ticket(id) {
        Some(ticket) if !ticket.merges.is_empty() => revert.contains(id),
        Some(ticket) => ticket.reverted_by_policy(analysis.keep_empty),
        None => false,
    }
}

/// Runs steps that change the work tree.
pub(crate) struct StepRunner<'a> {
    pub vcs: &'a dyn Vcs,
    pub confirm: &'a dyn Fn(&Step, usize, usize) -> bool,
    pub progress: &'a dyn Fn(&str),
    pub prompt: Prompt,
    pub conflicts: Conflicts<'a>,
    /// For conflict reports: the analysis and the selection being executed.
    pub analysis: &'a Analysis,
    pub selection: &'a BTreeSet<String>,
}

impl StepRunner<'_> {
    pub(crate) fn run(&self, steps: Vec<Step>) -> Result<Vec<(Step, StepOutcome)>, ReleaseError> {
        let total = steps.len();
        let mut done = Vec::with_capacity(total);
        for (index, step) in steps.into_iter().enumerate() {
            if self.prompt == Prompt::EachStep && !(self.confirm)(&step, index + 1, total) {
                (self.progress)(&format!("skipped: {}", step.describe()));
                done.push((step, StepOutcome::Skipped));
                continue;
            }
            let outcome = self.apply(&step)?;
            done.push((step, outcome));
        }
        Ok(done)
    }

    fn apply(&self, step: &Step) -> Result<StepOutcome, ReleaseError> {
        let failed = |e: vdp_git::GitError| ReleaseError::Apply {
            action: step.describe(),
            detail: vdp_core::display_chain(&e),
        };
        let operation = conflicts::operation(step);
        let options = self.conflicts.options;
        let mut applied = match operation {
            vdp_git::Operation::Revert => self.vcs.revert_with(step.commit(), options),
            _ => self.vcs.cherry_pick_with(step.commit(), options),
        }
        .map_err(failed)?;
        let mut decided: Vec<String> = Vec::new();
        loop {
            let (outcome, note) = match applied {
                Applied::Committed if decided.is_empty() => {
                    (StepOutcome::Applied, "done".to_owned())
                }
                Applied::Committed => (
                    StepOutcome::Resolved,
                    format!("done; conflicts decided: {}", decided.join(", ")),
                ),
                Applied::Empty if !decided.is_empty() => (
                    StepOutcome::Resolved,
                    format!(
                        "conflicts decided ({}); nothing else to change",
                        decided.join(", ")
                    ),
                ),
                Applied::Empty => (StepOutcome::Empty, "already in effect".to_owned()),
                Applied::Resolved(paths) => (
                    StepOutcome::Resolved,
                    format!(
                        "done; conflicts resolved for the {} side in {}",
                        if operation == vdp_git::Operation::Revert {
                            "revert"
                        } else {
                            "picked"
                        },
                        paths.join(", ")
                    ),
                ),
                Applied::Conflicted(conflict) => {
                    match self.decide(step, &conflict, &mut decided)? {
                        Decided::Continued(next) => {
                            applied = next;
                            continue;
                        }
                        Decided::Skipped => return Ok(StepOutcome::Skipped),
                    }
                }
            };
            (self.progress)(&format!("{}: {note}", step.describe()));
            return Ok(outcome);
        }
    }

    /// Puts a conflict to the release manager and carries out the decision.
    fn decide(
        &self,
        step: &Step,
        conflict: &vdp_git::Conflict,
        decided: &mut Vec<String>,
    ) -> Result<Decided, ReleaseError> {
        let failed = |e: vdp_git::GitError| ReleaseError::Apply {
            action: step.describe(),
            detail: vdp_core::display_chain(&e),
        };
        let operation = conflicts::operation(step);
        let Some(resolve) = self.conflicts.resolve else {
            let _ = self.vcs.abort_op(operation);
            return Err(ReleaseError::Apply {
                action: step.describe(),
                detail: format!(
                    "conflicts in {}",
                    conflict
                        .paths
                        .iter()
                        .map(|p| p.path.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            });
        };
        let input = conflicts::ReportInput {
            vcs: self.vcs,
            analysis: self.analysis,
            selection: self.selection,
            progress: self.progress,
        };
        let report = conflicts::report(&input, step, conflict);
        (self.progress)(&format!(
            "{}: conflict in {} file(s); waiting for a decision",
            step.describe(),
            report.files.len()
        ));
        let resolution = resolve(&report);
        match resolution.action {
            ResolutionAction::Abort => {
                self.vcs.abort_op(operation).map_err(failed)?;
                Err(ReleaseError::Aborted(format!(
                    "stopped at {}; nothing was pushed",
                    step.describe()
                )))
            }
            ResolutionAction::SkipStep => {
                self.vcs.skip_op(operation).map_err(failed)?;
                (self.progress)(&format!(
                    "{}: left out (the branch keeps this ticket as it is)",
                    step.describe()
                ));
                Ok(Decided::Skipped)
            }
            ResolutionAction::Continue => {
                if let Some(path) = conflicts::outside(&resolution, conflict) {
                    self.vcs.abort_op(operation).map_err(failed)?;
                    return Err(ReleaseError::Invalid(format!(
                        "{path} is not one of the conflicting files of {}; nothing was pushed",
                        step.describe()
                    )));
                }
                for (path, choice) in &resolution.choices {
                    self.vcs
                        .resolve_path(path, (*choice).into())
                        .map_err(failed)?;
                    decided.push(format!("{path}: {choice:?}").to_lowercase());
                }
                let next = self
                    .vcs
                    .continue_op(operation, step.commit())
                    .map_err(failed)?;
                Ok(Decided::Continued(next))
            }
        }
    }
}

/// What a conflict decision left: the operation went on (with its new state), or the step was left out.
enum Decided {
    Continued(Applied),
    Skipped,
}

/// The release flow over its ports.
pub struct ReleaseFlow<'a> {
    pub vcs: &'a dyn Vcs,
    /// The branch must be a release branch (never the source).
    pub rules: &'a BranchRules,
    /// Runs before the push (dbt validation in the CLI); `Err` with the reason stops the push.
    pub validate: Option<&'a dyn Fn() -> Result<(), String>>,
    /// Asks whether to apply a step (interactive mode).
    pub confirm: &'a dyn Fn(&Step, usize, usize) -> bool,
    pub progress: &'a dyn Fn(&str),
    /// Conflict handling (default: resolve for the change being applied, as before).
    pub conflicts: Conflicts<'a>,
}

impl Debug for ReleaseFlow<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReleaseFlow")
            .field("vcs", &self.vcs)
            .finish_non_exhaustive()
    }
}

/// Fetches, then refuses to act on an analysis whose refs have moved since. A failed fetch is an error: a
/// flow must not write, or preview, on refs that may be stale.
pub(crate) fn check_fresh(vcs: &dyn Vcs, analysis: &Analysis) -> Result<(), ReleaseError> {
    vcs.fetch_all()?;
    let gone = |name: &str| {
        ReleaseError::Stale(format!(
            "{name} no longer exists (deleted or renamed since the analysis); analyse again"
        ))
    };
    let source = vcs
        .rev_parse(&analysis.request.source)
        .map_err(|_| gone(&analysis.request.source))?;
    let compare = vcs
        .rev_parse(&analysis.request.compare)
        .map_err(|_| gone(&analysis.request.compare))?;
    if source != analysis.source_head || compare != analysis.compare_head {
        return Err(ReleaseError::Stale(format!(
            "{} or {} moved since the analysis; analyse again",
            analysis.request.source, analysis.request.compare
        )));
    }
    Ok(())
}

/// The refusal both modes share: a work tree with uncommitted changes.
pub(crate) fn check_clean(vcs: &dyn Vcs) -> Result<(), ReleaseError> {
    if vcs.is_dirty()? {
        return Err(ReleaseError::Refused(
            "the work tree has uncommitted changes; commit or stash them first".into(),
        ));
    }
    Ok(())
}

impl ReleaseFlow<'_> {
    /// Origin's branch now: refused when it moved since the preview; what recreating it would lose.
    fn origin(
        &self,
        analysis: &Analysis,
        options: &ReleaseOptions,
        outcome: &mut Outcome,
    ) -> Result<OriginState, ReleaseError> {
        let branch = outcome.branch.clone();
        let origin = origin_state(self.vcs, &branch)?;
        if let Some(expected) = &options.expect
            && expected.head != origin.head
        {
            return Err(ReleaseError::Stale(format!(
                "{branch} on origin moved since the preview; preview again"
            )));
        }
        if origin.head.is_some() {
            outcome.losses = release_only(
                self.vcs,
                &crate::ReleaseOnlyRequest {
                    source: &analysis.source_head,
                    head: &branch,
                    ticket_prefix: &self.rules.ticket_prefix,
                },
            )?;
        }
        outcome.origin = Some(origin.clone());
        Ok(origin)
    }

    /// Every refusal, for both modes. A preview fails where the run would, except for what the release manager
    /// accepts after seeing the preview (dropped commits): the preview lists those and names the acceptance
    /// the run needs.
    fn check_refusals(
        &self,
        origin: &OriginState,
        outcome: &Outcome,
        options: &ReleaseOptions,
    ) -> Result<(), ReleaseError> {
        let branch = &outcome.branch;
        if origin.head.is_some() && options.existing == ExistingRelease::Refuse {
            return Err(ReleaseError::Refused(format!(
                "{branch} exists on origin: recreate it (replaces it, with a lease) or patch it"
            )));
        }
        check_clean(self.vcs)?;
        if !outcome.losses.is_empty() && options.losses == Losses::Refuse {
            match options.mode {
                RunMode::Apply => {
                    return Err(ReleaseError::Refused(format!(
                        "recreating {branch} drops {} commit(s) only it has; accept that explicitly",
                        outcome.losses.len()
                    )));
                }
                RunMode::Preview => (self.progress)(&format!(
                    "[dry run] recreating {branch} drops {} commit(s) only it has: the run needs them accepted (accept_losses)",
                    outcome.losses.len()
                )),
            }
        }
        Ok(())
    }

    /// The preview: the steps, what would be lost, the changelog.
    fn plan(
        &self,
        analysis: &Analysis,
        steps: Vec<Step>,
        options: &ReleaseOptions,
        outcome: &mut Outcome,
    ) {
        let branch = outcome.branch.clone();
        if let Some(head) = outcome.origin.as_ref().and_then(|o| o.head.as_deref()) {
            (self.progress)(&format!(
                "[dry run] would recreate {branch} (push with a lease on {})",
                &head[..head.len().min(12)]
            ));
        }
        for lost in &outcome.losses {
            (self.progress)(&format!(
                "[dry run] recreating drops {} {} (only {branch} has it)",
                lost.commit.short, lost.commit.subject
            ));
        }
        for step in &steps {
            (self.progress)(&format!("[dry run] {}", step.describe()));
        }
        outcome.steps = steps
            .into_iter()
            .map(|s| (s, StepOutcome::Planned))
            .collect();
        if options.changelog == ChangelogCommit::Write {
            let log = changelog::for_release(&changelog::ChangelogInput {
                analysis,
                branch: &branch,
                steps: &outcome.steps,
                by: &releaser(self.vcs),
                date: &changelog::today(),
            });
            outcome.changelog = Some(ChangelogFile {
                path: changelog::path(&log.release),
                content: log.render(),
            });
        }
        (self.progress)(&format!("[dry run] would push {branch}"));
    }

    /// Cuts the release branch for `analysis`: reverts the tickets in `revert` (newest first), carries over the compare
    /// branch's reverts, optionally commits the changelog, validates and pushes. In [`RunMode::Preview`] it applies
    /// the same refusals and only plans.
    ///
    /// # Errors
    ///
    /// [`ReleaseError::Invalid`] when the branch is not a release branch, names an emergency fix version, or the selection
    /// is invalid; [`ReleaseError::Stale`] when a ref moved or disappeared since the analysis or origin's branch moved since
    /// the preview; [`ReleaseError::Refused`] when the branch exists on origin and is not to be recreated, dropped commits
    /// were not accepted (not in a preview), or the work tree is dirty; [`ReleaseError::Apply`] when a step fails;
    /// [`ReleaseError::Aborted`] when the release manager stops at a conflict; [`ReleaseError::Validation`] when the
    /// validation hook fails (nothing is pushed); [`ReleaseError::Git`] when the fetch or another git operation fails
    /// (including a rejected push).
    pub fn run(
        &self,
        analysis: &Analysis,
        revert: &BTreeSet<String>,
        options: &ReleaseOptions,
    ) -> Result<Outcome, ReleaseError> {
        let branch = self.rules.release_to_cut(&options.branch)?;
        analysis.validate_selection(revert)?;
        let steps = release_steps(analysis, revert);
        let mut outcome = Outcome {
            branch,
            dry_run: options.mode.is_preview(),
            ..Outcome::default()
        };
        check_fresh(self.vcs, analysis)?;
        let origin = self.origin(analysis, options, &mut outcome)?;
        self.check_refusals(&origin, &outcome, options)?;
        match options.mode {
            RunMode::Preview => {
                self.plan(analysis, steps, options, &mut outcome);
                Ok(outcome)
            }
            RunMode::Apply => self.apply(analysis, revert, steps, options, outcome),
        }
    }

    /// The writes: the branch, the steps, the changelog, the validation and the push.
    fn apply(
        &self,
        analysis: &Analysis,
        revert: &BTreeSet<String>,
        steps: Vec<Step>,
        options: &ReleaseOptions,
        mut outcome: Outcome,
    ) -> Result<Outcome, ReleaseError> {
        let branch = outcome.branch.clone();
        let exists = self.vcs.branch_exists(&branch)?;
        let resume =
            options.local == LocalBranch::Resume && options.existing == ExistingRelease::Refuse;
        if exists && resume {
            (self.progress)(&format!("branch {branch} exists; continuing on it"));
            self.vcs.checkout(&branch)?;
        } else {
            (self.progress)(&format!(
                "creating {} from {}",
                branch, analysis.request.source
            ));
            let existing = if exists {
                Existing::Replace
            } else {
                Existing::Refuse
            };
            self.vcs
                .create_branch(&branch, &analysis.source_head, existing)?;
        }
        let runner = StepRunner {
            vcs: self.vcs,
            confirm: self.confirm,
            progress: self.progress,
            prompt: options.prompt,
            conflicts: self.conflicts,
            analysis,
            selection: revert,
        };
        outcome.steps = runner.run(steps)?;
        if options.changelog == ChangelogCommit::Write {
            let log = changelog::for_release(&changelog::ChangelogInput {
                analysis,
                branch: &branch,
                steps: &outcome.steps,
                by: &releaser(self.vcs),
                date: &changelog::today(),
            });
            let file = commit_changelog(self.vcs, &log, Some(&analysis.request.compare))?;
            (self.progress)(&format!("changelog committed: {}", file.path));
            outcome.changelog = Some(file);
        }
        if let Some(validate) = self.validate {
            (self.progress)("validating");
            validate().map_err(ReleaseError::Validation)?;
            outcome.validated = true;
        }
        // Exactly what origin had at the start (or "must not exist"): nobody's push in between is overwritten.
        let expected = outcome.origin.as_ref().and_then(|o| o.head.clone());
        (self.progress)(&format!("pushing {branch}"));
        self.vcs.push(&branch, PushMode::Expect(expected))?;
        outcome.pushed = true;
        Ok(outcome)
    }
}
