//! The five things the release manager does with the framework repository, each previewed first (`dry_run`) and
//! then executed with a lease on exactly what the preview saw.
//!
//! - [`build_release`]: a `feature/<DROP>` branch from `main` with the chosen zip branches merged in and PML scripts.
//! - [`merge_into_environment`]: a release branch (or, where allowed, single zip branches) into an environment,
//!   with the merge message CI deploys on.
//! - [`commit_files`]: a direct fix on an environment, `main` (skeleton only) or a release branch.
//! - [`reset_branch`]: a branch back to an earlier commit (a force push, with the commits it drops listed).
//! - [`delete_branches`]: spring cleaning: zip and release branches that are done, removed from origin.

mod build;
mod cleanup;
mod commit;
mod merge_env;
mod reset;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};
use vdp_git::{Applied, Operation, Vcs};
use vdp_release::{Conflicts, ResolutionAction, plain_report};

pub use build::{BuildOutcome, BuildRequest, PmlChange, build_release};
pub use cleanup::{
    BranchDelete, CleanupOutcome, CleanupRequest, DeleteStep, DeleteStepOutcome, delete_branches,
};
pub use commit::{CommitOutcome, CommitRequest, FileEdit, commit_files};
pub use merge_env::{LowerWarning, MergeOutcome, MergeRequest, merge_into_environment};
pub use reset::{ResetOutcome, ResetRequest, reset_branch};

use crate::zips::parse_zip_name;
use crate::{VsError, VsRules};

/// Shared collaborators and execution policy for the release flows.
#[derive(Clone, Copy)]
pub struct FlowContext<'a> {
    pub vcs: &'a dyn Vcs,
    pub rules: &'a VsRules,
    /// What the preview saw of the target branch on origin (`None`: absent), ignored when `control.dry_run`.
    pub expect: Option<&'a str>,
    /// What the preview saw of each source branch on origin (`source -> head`); checked when
    /// `Some` on non-dry-run builds and environment merges.
    pub expect_sources: Option<&'a BTreeMap<String, String>>,
    pub control: &'a RunControl<'a>,
}

impl std::fmt::Debug for FlowContext<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FlowContext")
            .field("rules", &self.rules)
            .field("expect", &self.expect)
            .field("expect_sources", &self.expect_sources)
            .field("control", &self.control)
            .finish_non_exhaustive()
    }
}

pub(super) fn origin(branch: &str) -> String {
    format!("origin/{branch}")
}

/// Refuses when the local clone working tree has uncommitted modifications or untracked files.
pub(super) fn require_clean(vcs: &dyn Vcs) -> Result<(), VsError> {
    if vcs.is_dirty()? {
        return Err(VsError::Refused(
            "repository working tree is dirty; clean or repair before running a release flow"
                .into(),
        ));
    }
    Ok(())
}

/// Captures `source -> remote_head` for each source branch present on origin.
pub(super) fn collect_source_heads(
    vcs: &dyn Vcs,
    sources: &[String],
) -> Result<BTreeMap<String, String>, VsError> {
    let mut heads = BTreeMap::new();
    for source in sources {
        if let Some(head) = vcs.remote_head(source)? {
            heads.insert(source.clone(), head);
        }
    }
    Ok(heads)
}

/// Refuses when any source branch moved on origin since preview (`expect_sources`).
pub(super) fn check_source_leases(
    vcs: &dyn Vcs,
    sources: &[String],
    expect_sources: Option<&BTreeMap<String, String>>,
) -> Result<BTreeMap<String, String>, VsError> {
    let current = collect_source_heads(vcs, sources)?;
    if let Some(expected) = expect_sources {
        for source in sources {
            let expect = expected.get(source).map(String::as_str);
            let now = current.get(source).map(String::as_str);
            if now != expect {
                let seen = |h: Option<&str>| {
                    h.map_or_else(|| "absent".to_owned(), |h| h.chars().take(8).collect())
                };
                return Err(VsError::Stale(format!(
                    "source branch {source} moved since the preview (preview: {}, origin now: {}): preview again",
                    seen(expect),
                    seen(now)
                )));
            }
        }
    }
    Ok(current)
}

/// Refuses when origin moved since the preview (`expect` = what the preview saw; `None` = absent).
pub(super) fn check_lease(
    vcs: &dyn Vcs,
    branch: &str,
    expect: Option<&str>,
) -> Result<Option<String>, VsError> {
    let now = vcs.remote_head(branch)?;
    if now.as_deref() != expect {
        let seen = |h: Option<&str>| {
            h.map_or_else(|| "absent".to_owned(), |h| h.chars().take(8).collect())
        };
        return Err(VsError::Stale(format!(
            "{branch} moved since the preview (preview: {}, origin now: {}): preview again",
            seen(expect),
            seen(now.as_deref())
        )));
    }
    Ok(now)
}

/// Outcome of one source merge step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum MergeStepOutcome {
    Merged,
    Resolved,
    Already,
    Skipped,
    Planned,
}

impl MergeStepOutcome {
    /// Short snake_case label matching JSON serialization.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Merged => "merged",
            Self::Resolved => "resolved",
            Self::Already => "already",
            Self::Skipped => "skipped",
            Self::Planned => "planned",
        }
    }
}

impl fmt::Display for MergeStepOutcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// What happened to one source branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct MergeStep {
    pub source: String,
    pub outcome: MergeStepOutcome,
    pub message: String,
    pub files: Vec<String>,
}

/// How a run behaves: the preview flag, conflict handling and progress messages.
#[derive(Clone, Copy)]
pub struct RunControl<'a> {
    pub dry_run: bool,
    pub conflicts: Conflicts<'a>,
    pub progress: &'a dyn Fn(&str),
}

impl std::fmt::Debug for RunControl<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RunControl")
            .field("dry_run", &self.dry_run)
            .field("conflicts", &self.conflicts)
            .finish_non_exhaustive()
    }
}

/// Merges `source` (a remote-tracking ref) into the checked-out branch with `message`, pausing on conflicts.
pub(super) fn merge(
    vcs: &dyn Vcs,
    control: &RunControl<'_>,
    source: &str,
    rev: &str,
    target: &str,
) -> Result<MergeStep, VsError> {
    let message = VsRules::merge_message(source, target);
    let before = vcs.rev_parse("HEAD")?;
    if vcs.is_ancestor(rev, "HEAD")? {
        return Ok(MergeStep {
            source: source.to_owned(),
            outcome: MergeStepOutcome::Already,
            message,
            files: Vec::new(),
        });
    }
    let mut applied = vcs.merge_with(rev, &message, control.conflicts.options)?;
    let mut outcome = MergeStepOutcome::Merged;
    loop {
        match applied {
            Applied::Conflicted(conflict) => {
                let Some(resolve) = control.conflicts.resolve else {
                    vcs.abort_op(Operation::Merge)?;
                    return Err(VsError::Aborted(format!(
                        "merging {source} into {target} conflicts in {}",
                        conflict
                            .paths
                            .iter()
                            .map(|p| p.path.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    )));
                };
                let report = plain_report(&format!("merge {source} into {target}"), &conflict);
                (control.progress)(&format!(
                    "conflict merging {source}: {} file(s); waiting for a decision",
                    report.files.len()
                ));
                let resolution = resolve(&report);
                match resolution.action {
                    ResolutionAction::Continue => {
                        for (path, choice) in &resolution.choices {
                            if !conflict.paths.iter().any(|p| p.path == *path) {
                                vcs.abort_op(Operation::Merge)?;
                                return Err(VsError::Invalid(format!(
                                    "conflict resolution path `{path}` is not conflicted in this merge"
                                )));
                            }
                            vcs.resolve_path(path, (*choice).into())?;
                        }
                        applied = vcs.continue_op(Operation::Merge, rev)?;
                        outcome = MergeStepOutcome::Resolved;
                    }
                    ResolutionAction::SkipStep => {
                        vcs.abort_op(Operation::Merge)?;
                        (control.progress)(&format!("{source} left out"));
                        return Ok(MergeStep {
                            source: source.to_owned(),
                            outcome: MergeStepOutcome::Skipped,
                            message,
                            files: Vec::new(),
                        });
                    }
                    ResolutionAction::Abort => {
                        vcs.abort_op(Operation::Merge)?;
                        return Err(VsError::Aborted(format!(
                            "merge of {source} stopped; nothing was pushed"
                        )));
                    }
                }
            }
            Applied::Empty => {
                outcome = MergeStepOutcome::Already;
                break;
            }
            Applied::Committed => break,
            Applied::Resolved(_) => {
                outcome = MergeStepOutcome::Resolved;
                break;
            }
        }
    }
    let files = changed_files(vcs, &before, "HEAD")?;
    (control.progress)(&format!("merged {source} ({} file(s))", files.len()));
    Ok(MergeStep {
        source: source.to_owned(),
        outcome,
        message,
        files,
    })
}

pub(super) fn changed_files(vcs: &dyn Vcs, from: &str, to: &str) -> Result<Vec<String>, VsError> {
    let mut files = BTreeSet::new();
    for entry in vcs.path_log(from, to, ".")? {
        files.extend(entry.files.into_iter().map(|f| f.path));
    }
    Ok(files.into_iter().collect())
}

/// The zips and PML scripts staged at `rev`.
pub(super) fn staged(
    vcs: &dyn Vcs,
    rules: &VsRules,
    rev: &str,
) -> Result<(Vec<String>, Vec<String>), VsError> {
    let s = &rules.settings;
    let zips = vcs
        .files_at(rev, &s.staging_dir)?
        .iter()
        .filter_map(|p| parse_zip_name(p).map(|(n, _, _)| n))
        .collect();
    let pml = vcs
        .files_at(rev, &s.pml_dir)?
        .iter()
        .map(|p| p.rsplit('/').next().unwrap_or(p).to_owned())
        .filter(|n| !n.starts_with('.'))
        .collect();
    Ok((zips, pml))
}
