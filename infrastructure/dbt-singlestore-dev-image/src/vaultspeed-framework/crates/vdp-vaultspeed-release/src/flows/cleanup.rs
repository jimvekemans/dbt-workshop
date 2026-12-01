//! Spring cleaning flow: zip and release branches that are done, removed from origin.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use vdp_git::Vcs;

use super::{FlowContext, origin};
use crate::{VsError, VsRules};

/// One branch to delete, bound to the head the overview showed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(deny_unknown_fields)]
pub struct BranchDelete {
    pub branch: String,
    /// The full commit id origin had the branch at when it was chosen.
    pub expect: String,
}

/// Which branches to delete on origin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(deny_unknown_fields)]
pub struct CleanupRequest {
    pub branches: Vec<BranchDelete>,
    /// Also delete branches whose head is in neither `main` nor an environment: their commits are lost.
    #[serde(default)]
    pub accept_losses: bool,
}

/// Outcome of deleting one branch during spring cleaning.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum DeleteStepOutcome {
    Deleted,
    Planned,
    Moved,
    Gone,
    Failed,
}

impl DeleteStepOutcome {
    /// Short snake_case label matching JSON serialization.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Deleted => "deleted",
            Self::Planned => "planned",
            Self::Moved => "moved",
            Self::Gone => "gone",
            Self::Failed => "failed",
        }
    }
}

/// What happened to one branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct DeleteStep {
    pub branch: String,
    /// The commit the branch was at (to put it back: `git push origin <head>:refs/heads/<branch>`); empty when
    /// origin no longer had it.
    pub head: String,
    pub outcome: DeleteStepOutcome,
    pub detail: String,
    /// Its head is in `main` or an environment: no commit is lost.
    pub contained: bool,
}

/// What deleting branches did (or, in a dry run, would do), in the order asked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct CleanupOutcome {
    pub steps: Vec<DeleteStep>,
}

fn short(hash: &str) -> String {
    hash.chars().take(8).collect()
}

fn plan_delete_step(
    vcs: &dyn Vcs,
    rules: &VsRules,
    holders: &[String],
    delete: &BranchDelete,
) -> Result<DeleteStep, VsError> {
    let branch = delete.branch.trim();
    let step =
        |head: &str, outcome: DeleteStepOutcome, detail: String, contained: bool| DeleteStep {
            branch: branch.to_owned(),
            head: head.to_owned(),
            outcome,
            detail,
            contained,
        };
    Ok(match vcs.remote_head(branch)? {
        None => step(
            "",
            DeleteStepOutcome::Gone,
            "origin no longer has it".into(),
            true,
        ),
        Some(head) if head != delete.expect.trim() => step(
            &head,
            DeleteStepOutcome::Moved,
            format!(
                "origin has it at {}, the overview showed {}: kept",
                short(&head),
                short(&delete.expect)
            ),
            true,
        ),
        Some(head) => {
            let mut contained = false;
            for holder in holders {
                if vcs.is_ancestor(&head, holder)? {
                    contained = true;
                    break;
                }
            }
            let detail = if contained {
                String::new()
            } else {
                format!(
                    "{} is in neither {} nor an environment: its commits are lost",
                    short(&head),
                    rules.settings.main
                )
            };
            step(&head, DeleteStepOutcome::Planned, detail, contained)
        }
    })
}

/// Deletes zip branches and release branches on origin, each only if origin still has it where the overview showed
/// it. `main` and the environments never go (the guard). A branch that moved, is gone or that the remote refuses
/// to delete is reported and the others still go; `ctx.expect` is not used (every branch carries its own).
///
/// # Errors
///
/// [`VsError::Invalid`] when no branch is asked for; [`VsError::Refused`] when a branch is not a zip or release
/// branch (nothing is deleted then), or when branches would lose commits and `accept_losses` is not set (not in a
/// dry run); [`VsError::Git`] when origin cannot be fetched or a head cannot be read.
pub fn delete_branches(
    ctx: &FlowContext<'_>,
    request: &CleanupRequest,
) -> Result<CleanupOutcome, VsError> {
    let FlowContext {
        vcs,
        rules,
        control,
        ..
    } = *ctx;
    if request.branches.is_empty() {
        return Err(VsError::Invalid("no branch to delete".into()));
    }
    for delete in &request.branches {
        rules.check_deletable(&delete.branch)?;
    }
    vcs.fetch_all()?;

    let mut holders = vec![origin(&rules.settings.main)];
    for env in rules.environments() {
        if vcs.remote_head(env)?.is_some() {
            holders.push(origin(env));
        }
    }

    let mut seen = BTreeSet::new();
    let mut steps = Vec::new();
    for delete in &request.branches {
        if !seen.insert(delete.branch.trim()) {
            continue;
        }
        steps.push(plan_delete_step(vcs, rules, &holders, delete)?);
    }
    if control.dry_run {
        return Ok(CleanupOutcome { steps });
    }

    let losing: Vec<&str> = steps
        .iter()
        .filter(|s| s.outcome == DeleteStepOutcome::Planned && !s.contained)
        .map(|s| s.branch.as_str())
        .collect();
    if !losing.is_empty() && !request.accept_losses {
        return Err(VsError::Refused(format!(
            "{} branch(es) hold commits that are in neither {} nor an environment ({}): deleting them loses \
             those commits; tick to accept",
            losing.len(),
            rules.settings.main,
            losing.join(", ")
        )));
    }

    for step in steps
        .iter_mut()
        .filter(|s| s.outcome == DeleteStepOutcome::Planned)
    {
        match vcs.delete_remote_branch(&step.branch, &step.head) {
            Ok(()) => {
                step.outcome = DeleteStepOutcome::Deleted;
                (control.progress)(&format!("deleted {} (was {})", step.branch, step.head));
            }
            Err(error) => {
                step.outcome = DeleteStepOutcome::Failed;
                step.detail = vdp_vaultspeed_domain::display_chain(&error);
                (control.progress)(&format!("kept {}: {}", step.branch, step.detail));
            }
        }
    }
    Ok(CleanupOutcome { steps })
}
