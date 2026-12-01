//! The release DAG on [`Hub`]: DROP-specific steps for a new release.
//!
//! The Airflow DAG that runs a release (`[release_hub].release_dag`, `airflow/dags/dbt_release.py`) may need steps
//! that belong to one DROP only. After cutting a new release the release manager can edit the file as the release
//! branch has it; the hub commits it on that branch and pushes it, so the change is part of the release when it is
//! promoted to main. A patch release (main has the release already) does not get this step.

use std::sync::Arc;

use vdp_git::{GitCli, GitError, PushMode, Vcs};
use vdp_release::{
    PromotionKind, ReleaseError, ScopeAction, ScopeCheck, check_scope, detect, remote_ref,
};

use super::{Actor, Hub};
use crate::api::{DagEdit, ReleaseDag, ReleaseDagUpdate};
use crate::error::HubError;
use crate::jobs::{Job, JobKind, JobLog, JobResult};

/// The largest DAG the hub commits (as for diffs and conflict versions).
const MAX_DAG: usize = 256 * 1024;

/// The first 8 characters of a commit id. `hash` may be what a client sent: text that cannot be cut there (a
/// character of several bytes) is shown whole.
fn short(hash: &str) -> &str {
    hash.get(..8).unwrap_or(hash)
}

/// One edit of the release DAG: `content` as the file at `path` on `branch`, while origin still has `expect`.
struct DagCommit {
    branch: String,
    path: String,
    content: String,
    expect: String,
    message: String,
}

/// `content` with the line endings `original` has: an editor hands back `\n`, and a file kept with `\r\n` would
/// otherwise change on every line.
fn with_line_endings_of(original: Option<&str>, content: &str) -> String {
    let unix = content.replace("\r\n", "\n");
    if original.is_some_and(|o| o.contains("\r\n")) {
        unix.replace('\n', "\r\n")
    } else {
        unix
    }
}

/// The DAG file as `branch` has it at `head`; `None` when it has none. A file that is not UTF-8 text cannot go
/// through the editor (nor be rewritten from it without changing every other byte): a 409 that says so.
fn dag_text(
    git: &GitCli,
    head: &str,
    branch: &str,
    path: &str,
) -> Result<Option<String>, HubError> {
    git.show_file(head, path).map_err(|error| match error {
        GitError::NotText { .. } => HubError::Conflict(format!(
            "{path} on {branch} is not UTF-8 text, so it cannot be edited here: fix its encoding on the branch first"
        )),
        other => other.into(),
    })
}

impl Hub {
    fn dag_path(&self) -> Result<&str, HubError> {
        self.config.release_dag.as_deref().ok_or_else(|| {
            HubError::NotFound("this hub has no release DAG ([release_hub].release_dag)".into())
        })
    }

    /// Why the DAG of `branch` may not be changed here (`None`: it may): the branch is outside the newest two, or
    /// main already has the release (a patch).
    fn dag_locked(&self, git: &GitCli, branch: &str) -> Result<Option<String>, HubError> {
        let scope = check_scope(
            git,
            &ScopeCheck {
                rules: &self.rules,
                branch,
                action: ScopeAction::Patch,
            },
        );
        match scope {
            Ok(()) => {}
            Err(ReleaseError::Invalid(reason)) => return Ok(Some(reason)),
            Err(other) => return Err(other.into()),
        }
        let detection = detect(git, branch, &self.rules)?;
        Ok((detection.kind == PromotionKind::Patch).then(|| {
            format!(
                "{}: the DAG gets DROP steps for a new release only, before it is promoted",
                detection.reason
            )
        }))
    }

    /// The release DAG as origin has it on `branch`, and whether it may be changed.
    ///
    /// # Errors
    ///
    /// [`HubError::NotFound`] when the hub has no release DAG configured or origin does not have the branch;
    /// [`HubError::Conflict`] when there is no clone yet or the file is not UTF-8 text; [`HubError::BadRequest`] when
    /// `branch` is not a release branch; [`HubError::Internal`] when a git operation fails.
    pub fn release_dag(&self, branch: &str) -> Result<ReleaseDag, HubError> {
        let path = self.dag_path()?;
        let git = self.require_clone()?;
        let branch = self.rules.release_target(branch)?;
        let head = git
            .rev_parse(&remote_ref(&branch))
            .map_err(|_| HubError::NotFound(format!("branch {branch} on origin")))?;
        let reason = self.dag_locked(&git, &branch)?;
        Ok(ReleaseDag {
            content: dag_text(&git, &head, &branch, path)?,
            path: path.to_owned(),
            editable: reason.is_none(),
            reason,
            head,
            branch,
        })
    }

    /// Starts a job that commits `update.content` as the release DAG on `branch` and pushes the branch.
    ///
    /// # Errors
    ///
    /// [`HubError::NotFound`] when the hub has no release DAG configured or origin does not have the branch;
    /// [`HubError::Conflict`] when there is no clone yet, `actor` has no git identity, the branch moved since
    /// `update.expect`, the DAG may not be changed (a patch release, or a branch outside the newest two) or the file
    /// on the branch is not UTF-8 text;
    /// [`HubError::BadRequest`] when `branch` is not a release branch, or the content or the message is blank or too
    /// large; [`HubError::Busy`] when another job is running; [`HubError::Internal`] when a git operation fails.
    /// Failures of the commit or the push end the job as failed.
    pub fn update_release_dag(
        self: &Arc<Self>,
        branch: &str,
        update: &ReleaseDagUpdate,
        actor: Actor,
    ) -> Result<Job, HubError> {
        let path = self.dag_path()?.to_owned();
        let git = self.require_clone()?;
        Self::require_identity(&actor)?;
        let branch = self.rules.release_target(branch)?;
        if update.content.trim().is_empty() {
            return Err(HubError::BadRequest(format!("{path} cannot be empty")));
        }
        if update.content.len() > MAX_DAG {
            return Err(HubError::BadRequest(format!(
                "{path} is larger than {} KiB",
                MAX_DAG / 1024
            )));
        }
        let message = match update.message.as_deref().map(str::trim) {
            Some(message) if !message.is_empty() => message.to_owned(),
            _ => format!(
                "Release DAG steps {}",
                branch.strip_prefix(&self.rules.prefix).unwrap_or(&branch)
            ),
        };
        if message.len() > 4096 {
            return Err(HubError::BadRequest(
                "the commit message is too long".into(),
            ));
        }
        let expect = update.expect.trim().to_owned();
        let head = git
            .rev_parse(&remote_ref(&branch))
            .map_err(|_| HubError::NotFound(format!("branch {branch} on origin")))?;
        if let Some(reason) = self.dag_locked(&git, &branch)? {
            return Err(HubError::Conflict(reason));
        }
        if head != expect {
            return Err(Self::moved(&branch, &expect, &head));
        }
        // Read now, so a file that is not text is a 409 here and not a failed job.
        dag_text(&git, &head, &branch, &path)?;
        let hub = Arc::clone(self);
        let title = format!("DAG steps on {branch}");
        let commit = DagCommit {
            branch,
            path,
            content: update.content.clone(),
            expect,
            message,
        };
        self.jobs.start(JobKind::Dag, title, move |log| {
            let git = hub.git_as(&actor);
            let edit = hub.commit_dag(&git, log, &commit);
            hub.tidy(&git, log);
            let edit = edit.map_err(|e| e.to_string())?;
            Ok(JobResult::Dag { edit })
        })
    }

    fn moved(branch: &str, expect: &str, head: &str) -> HubError {
        HubError::Conflict(format!(
            "{branch} moved since the DAG was loaded ({} is now {}): load it again",
            short(expect),
            short(head)
        ))
    }

    /// The job: fetch, check that the branch is still what the editor saw, commit the file, push with a lease.
    fn commit_dag(
        &self,
        git: &GitCli,
        log: &JobLog,
        commit: &DagCommit,
    ) -> Result<DagEdit, HubError> {
        let DagCommit {
            branch,
            path,
            content,
            expect,
            message,
        } = commit;
        log.info("fetching origin");
        git.fetch_all()?;
        let head = git
            .rev_parse(&remote_ref(branch))
            .map_err(|_| HubError::NotFound(format!("branch {branch} on origin")))?;
        if head != *expect {
            return Err(Self::moved(branch, expect, &head));
        }
        if let Some(reason) = self.dag_locked(git, branch)? {
            return Err(HubError::Conflict(reason));
        }
        git.checkout_reset(branch, &remote_ref(branch))?;
        let content = with_line_endings_of(dag_text(git, &head, branch, path)?.as_deref(), content);
        let commit = git.commit_files(&[(path.to_owned(), content)], message)?;
        let mut edit = DagEdit {
            branch: branch.to_owned(),
            path: path.to_owned(),
            origin_head: head.clone(),
            commit,
            pushed: false,
        };
        match &edit.commit {
            None => log.info(format!(
                "{path} is already like that on {branch}: nothing to commit"
            )),
            Some(commit) => {
                log.info(format!("committed {path} on {branch} ({})", short(commit)));
                git.push(branch, PushMode::Expect(Some(head)))?;
                log.info(format!("pushed {branch}"));
                edit.pushed = true;
            }
        }
        Ok(edit)
    }
}

#[cfg(test)]
mod tests {
    use super::{short, with_line_endings_of};

    #[test]
    fn a_commit_id_is_shortened_and_other_text_never_panics() {
        assert_eq!(short("0123456789abcdef"), "01234567");
        assert_eq!(short("abc"), "abc");
        // Byte 8 is inside the fifth `é`: there is no cut there, so the text stays whole.
        assert_eq!(short("aééééé"), "aééééé");
    }

    #[test]
    fn an_edit_keeps_the_line_endings_of_the_file() {
        assert_eq!(with_line_endings_of(Some("a\nb\n"), "a\nc\n"), "a\nc\n");
        assert_eq!(
            with_line_endings_of(Some("a\r\nb\r\n"), "a\nc\n"),
            "a\r\nc\r\n"
        );
        assert_eq!(
            with_line_endings_of(Some("a\r\nb\r\n"), "a\r\nc\n"),
            "a\r\nc\r\n"
        );
        // A new file, or an editor that sent `\r\n` for a `\n` file: `\n`.
        assert_eq!(with_line_endings_of(None, "a\r\nc\n"), "a\nc\n");
        assert_eq!(with_line_endings_of(Some("a\n"), "a\r\nc\n"), "a\nc\n");
    }
}
