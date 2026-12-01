//! [`Vcs`] trait implementation for [`GitCli`].
//!
//! Every revision, branch name and URL passes [`revision`], [`argument`] or [`GitCli::branch_name`] before it
//! becomes an argument, and stands after `--end-of-options` where the sub-command reads one (`rev-parse` learnt
//! it only in git 2.43, so there the check alone keeps a value from being an option). Paths stand after `--`.

use std::process::Output;

use super::conflicts::is_empty_result;
use super::parse::{FIELD, FORMAT, parse_commits, parse_log, parse_name_status, parse_numstat};
use super::{Access, GitCli, argument, failure, revision};
use crate::{
    Applied, ApplyOptions, Choice, Commit, ConflictVersions, DiffEntry, Existing, FileChange,
    Follow, GitError, Identity, MergeTree, Operation, PathCommit, PushMode, PushRejection,
    PushTarget, RemoteBranch, Vcs,
};

impl Vcs for GitCli {
    fn fetch(&self) -> Result<(), GitError> {
        self.run(&["fetch", "--prune", &self.remote]).map(|_| ())
    }

    fn merge_base(&self, a: &str, b: &str) -> Result<String, GitError> {
        let args = ["merge-base", "--end-of-options", revision(a)?, revision(b)?];
        Ok(self.run(&args)?.trim().to_owned())
    }

    fn log(&self, from: &str, to: &str, follow: Follow) -> Result<Vec<Commit>, GitError> {
        let range = format!("{}..{}", revision(from)?, revision(to)?);
        let mut args = vec!["log", "-z", "--reverse", FORMAT];
        if follow == Follow::FirstParent {
            args.push("--first-parent");
        }
        args.extend(["--end-of-options", &range, "--"]);
        parse_log(&format!("log {range}"), &self.run(&args)?)
    }

    fn recent(&self, rev: &str, limit: usize, follow: Follow) -> Result<Vec<Commit>, GitError> {
        let count = format!("--max-count={limit}");
        let mut args = vec!["log", "-z", FORMAT, &count];
        if follow == Follow::FirstParent {
            args.push("--first-parent");
        }
        args.extend(["--end-of-options", revision(rev)?, "--"]);
        parse_log(&format!("log {rev}"), &self.run(&args)?)
    }

    fn commit(&self, rev: &str) -> Result<Commit, GitError> {
        let args = [
            "log",
            "-z",
            "-1",
            FORMAT,
            "--end-of-options",
            revision(rev)?,
            "--",
        ];
        let command = format!("log -1 {rev}");
        parse_log(&command, &self.run(&args)?)?
            .pop()
            .ok_or_else(|| GitError::Parse {
                command,
                detail: "no commit".into(),
            })
    }

    fn is_dirty(&self) -> Result<bool, GitError> {
        Ok(!self
            .run(&["status", "--porcelain", "--untracked-files=no"])?
            .trim()
            .is_empty())
    }

    fn branch_exists(&self, name: &str) -> Result<bool, GitError> {
        let reference = format!("refs/heads/{name}");
        Ok(self
            .output(&["show-ref", "--verify", "--quiet", &reference])?
            .status
            .success())
    }

    fn create_branch(&self, name: &str, start: &str, existing: Existing) -> Result<(), GitError> {
        let name = self.branch_name(name)?;
        self.guard.check(name)?;
        let flag = match existing {
            Existing::Replace => "-B",
            Existing::Refuse => "-b",
        };
        let start = revision(start)?;
        self.run(&[
            "checkout",
            "--no-track",
            flag,
            name,
            "--end-of-options",
            start,
            "--",
        ])
        .map(|_| ())
    }

    fn checkout(&self, name: &str) -> Result<(), GitError> {
        let name = self.branch_name(name)?;
        self.guard.check(name)?;
        // `--`: the name is a branch, never a file to check out.
        self.run(&["checkout", "--end-of-options", name, "--"])
            .map(|_| ())
    }

    fn revert_with(&self, hash: &str, options: ApplyOptions) -> Result<Applied, GitError> {
        self.apply(Operation::Revert, hash, None, options)
    }

    fn cherry_pick_with(&self, hash: &str, options: ApplyOptions) -> Result<Applied, GitError> {
        self.apply(Operation::CherryPick, hash, None, options)
    }

    fn merge_with(
        &self,
        rev: &str,
        message: &str,
        options: ApplyOptions,
    ) -> Result<Applied, GitError> {
        self.apply(Operation::Merge, rev, Some(message), options)
    }

    fn conflict_versions(&self, path: &str, limit: usize) -> Result<ConflictVersions, GitError> {
        let mut versions = ConflictVersions::default();
        let mut read = |stage: u8| -> Result<Option<String>, GitError> {
            let output = self.output(&["show", &format!(":{stage}:{path}")])?;
            if !output.status.success() {
                return Ok(None);
            }
            let mut bytes = output.stdout;
            let cut = bytes.len() > limit;
            if cut {
                bytes.truncate(limit);
                versions.truncated = true;
            }
            match as_text(bytes, cut) {
                Some(text) if !text.contains('\0') => Ok(Some(text)),
                _ => {
                    versions.binary = true;
                    Ok(Some(String::new()))
                }
            }
        };
        let base = read(1)?;
        let branch = read(2)?;
        let change = read(3)?;
        versions.base = base;
        versions.branch = branch;
        versions.change = change;
        Ok(versions)
    }

    fn resolve_path(&self, path: &str, choice: Choice) -> Result<(), GitError> {
        self.require_writable_head("resolve")?;
        let (stage, side) = match choice {
            Choice::Change => (3, "--theirs"),
            Choice::Branch => (2, "--ours"),
            Choice::Delete => (0, ""),
        };
        if stage != 0 && self.has_stage(path, stage)? {
            self.run(&["checkout", side, "--", path])?;
            self.run(&["add", "--", path])?;
        } else {
            self.run(&["rm", "--quiet", "--force", "--ignore-unmatch", "--", path])?;
        }
        Ok(())
    }

    fn continue_op(&self, operation: Operation, commit: &str) -> Result<Applied, GitError> {
        self.require_writable_head("continue")?;
        let left = self.describe_conflict(operation, commit)?;
        if !left.paths.is_empty() {
            return Ok(Applied::Conflicted(left));
        }
        let output = self.commit_in_progress(operation)?;
        if output.status.success() {
            return Ok(Applied::Committed);
        }
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        if is_empty_result(&text) && operation != Operation::Merge {
            let _ = self.run(&[operation.command(), "--skip"]);
            return Ok(Applied::Empty);
        }
        Err(failure(&[operation.command(), "--continue"], &output))
    }

    fn skip_op(&self, operation: Operation) -> Result<(), GitError> {
        if operation == Operation::Merge {
            return self.abort_op(operation);
        }
        self.run(&[operation.command(), "--skip"]).map(|_| ())
    }

    fn abort_op(&self, operation: Operation) -> Result<(), GitError> {
        if self.in_progress(operation.marker()) || self.in_progress("sequencer") {
            self.run(&[operation.command(), "--abort"])?;
        }
        Ok(())
    }

    fn push(&self, branch: &str, mode: PushMode) -> Result<(), GitError> {
        let branch = self.branch_name(branch)?;
        self.guard.check(branch)?;
        let lease = match &mode {
            PushMode::Normal => None,
            PushMode::Expect(expected) => Some(format!(
                "--force-with-lease=refs/heads/{branch}:{}",
                expected
                    .as_deref()
                    .map(revision)
                    .transpose()?
                    .unwrap_or_default()
            )),
        };
        let refspec = format!("refs/heads/{branch}:refs/heads/{branch}");
        let destination = self.push_destination();
        let mut args = vec!["push", "--porcelain"];
        if let Some(lease) = &lease {
            args.push(lease);
        }
        args.extend([
            "--end-of-options",
            argument("push URL", &destination)?,
            &refspec,
        ]);
        let command = self.push_command(&args);
        let output = self.output_of(command, &format!("push {branch}"))?;
        let follow = || {
            // A push to a URL does not move origin's tracking ref: fetch it.
            self.run(&[
                "fetch",
                "--quiet",
                self.remote.as_str(),
                &format!("+refs/heads/{branch}:refs/remotes/{}/{branch}", self.remote),
            ])
        };
        if output.status.success() {
            if matches!(self.push_target, PushTarget::Url { .. }) {
                let _ = follow();
            }
            return Ok(());
        }
        let detail = combined(&output);
        // The answer may have been lost after the remote accepted it: look before reporting a failure.
        let fetched = follow();
        if fetched.is_ok()
            && let (Ok(local), Ok(Some(remote))) = (
                self.rev_parse(&format!("refs/heads/{branch}")),
                self.remote_head(branch),
            )
            && local == remote
        {
            tracing::info!("push of {branch} reported a failure, but origin has it: {detail}");
            return Ok(());
        }
        Err(GitError::Push {
            branch: branch.to_owned(),
            rejection: PushRejection::classify(&detail),
            detail,
        })
    }

    fn delete_remote_branch(&self, branch: &str, expect: &str) -> Result<(), GitError> {
        let branch = self.branch_name(branch)?;
        self.guard.check_delete(branch)?;
        let destination = self.push_destination();
        let lease = format!(
            "--force-with-lease=refs/heads/{branch}:{}",
            revision(expect)?
        );
        let refspec = format!(":refs/heads/{branch}");
        let command = self.push_command(&[
            "push",
            "--porcelain",
            &lease,
            "--end-of-options",
            argument("push URL", &destination)?,
            &refspec,
        ]);
        let output = self.output_of(command, &format!("push --delete {branch}"))?;
        let tracking = format!("refs/remotes/{}/{branch}", self.remote);
        if output.status.success() {
            // A push to a URL does not touch origin's tracking ref, and the next fetch may be far away.
            let _ = self.run(&["update-ref", "-d", &tracking]);
            return Ok(());
        }
        let detail = combined(&output);
        // The answer may have been lost after the remote accepted it: look before reporting a failure.
        if self
            .run(&["fetch", "--quiet", "--prune", self.remote.as_str()])
            .is_ok()
            && self.remote_head(branch)?.is_none()
        {
            tracing::info!(
                "delete of {branch} reported a failure, but origin no longer has it: {detail}"
            );
            return Ok(());
        }
        Err(GitError::Push {
            branch: branch.to_owned(),
            rejection: PushRejection::classify(&detail),
            detail,
        })
    }

    fn clone_from(&self, url: &str) -> Result<(), GitError> {
        let url = argument("clone URL", url)?;
        std::fs::create_dir_all(&self.work_tree).map_err(GitError::io(&self.work_tree))?;
        let target = self.work_tree.to_string_lossy().into_owned();
        let args = ["clone", "--no-single-branch", "--", url, target.as_str()];
        let mut command = self.base();
        command.args(args);
        let output = self.output_of(command, "clone")?;
        if output.status.success() {
            Ok(())
        } else {
            Err(failure(&args, &output))
        }
    }

    fn is_repository(&self) -> bool {
        self.work_tree.join(".git").exists()
    }

    fn fetch_all(&self) -> Result<(), GitError> {
        self.run(&["fetch", "--all", "--prune", "--force", "--tags"])
            .map(|_| ())
    }

    fn rev_parse(&self, rev: &str) -> Result<String, GitError> {
        let spec = format!("{}^{{commit}}", revision(rev)?);
        Ok(self
            .run(&["rev-parse", "--verify", "--quiet", &spec])?
            .trim()
            .to_owned())
    }

    fn is_ancestor(&self, ancestor: &str, descendant: &str) -> Result<bool, GitError> {
        let args = [
            "merge-base",
            "--is-ancestor",
            "--end-of-options",
            revision(ancestor)?,
            revision(descendant)?,
        ];
        let output = self.output(&args)?;
        match output.status.code() {
            Some(0) => Ok(true),
            Some(1) => Ok(false),
            _ => Err(failure(&args, &output)),
        }
    }

    fn remote_branches(&self, prefix: &str) -> Result<Vec<RemoteBranch>, GitError> {
        let pattern = format!("refs/remotes/{}/{prefix}", self.remote);
        let text = self.run(&[
            "for-each-ref",
            "--format=%(refname)%1f%(objectname)%1f%(committerdate:unix)%1f%(contents:subject)",
            &pattern,
        ])?;
        let strip = format!("refs/remotes/{}/", self.remote);
        Ok(text
            .lines()
            .filter_map(|line| {
                let mut fields = line.splitn(4, FIELD);
                let name = fields.next()?.strip_prefix(&strip)?.to_owned();
                let head = fields.next()?.to_owned();
                let timestamp = fields.next()?.trim().parse().unwrap_or(0);
                let subject = fields.next().unwrap_or_default().to_owned();
                Some(RemoteBranch {
                    name,
                    head,
                    timestamp,
                    subject,
                })
            })
            .collect())
    }

    fn remote_branches_merged_into(
        &self,
        prefix: &str,
        rev: &str,
    ) -> Result<Vec<String>, GitError> {
        let pattern = format!("refs/remotes/{}/{prefix}", self.remote);
        let merged = format!("--merged={}", revision(rev)?);
        let text = self.run(&["for-each-ref", "--format=%(refname)", &merged, &pattern])?;
        let strip = format!("refs/remotes/{}/", self.remote);
        Ok(text
            .lines()
            .filter_map(|line| line.strip_prefix(&strip).map(str::to_owned))
            .collect())
    }

    fn checkout_reset(&self, name: &str, start: &str) -> Result<(), GitError> {
        let name = self.branch_name(name)?;
        self.guard.check(name)?;
        let start = revision(start)?;
        self.run(&[
            "checkout",
            "--no-track",
            "-B",
            name,
            "--end-of-options",
            start,
            "--",
        ])
        .map(|_| ())
    }

    fn reset_hard(&self, rev: &str) -> Result<(), GitError> {
        let rev = revision(rev)?;
        self.require_writable_head("reset")?;
        self.run(&["reset", "--hard", "--end-of-options", rev, "--"])
            .map(|_| ())
    }

    fn merge_no_ff(&self, rev: &str, message: &str) -> Result<(), GitError> {
        let rev = revision(rev)?;
        self.require_writable_head("merge")?;
        let args = [
            "merge",
            "--no-ff",
            "--no-edit",
            "-m",
            message,
            "--end-of-options",
            rev,
        ];
        let output = self.output(&args)?;
        if output.status.success() {
            return Ok(());
        }
        if self.in_progress("MERGE_HEAD") {
            let _ = self.run(&["merge", "--abort"]);
        }
        Err(failure(&args, &output))
    }

    fn identity(&self) -> Result<Option<Identity>, GitError> {
        if let Some(identity) = &self.identity {
            return Ok(Some(identity.clone()));
        }
        let get = |key: &str| -> Result<String, GitError> {
            let output = self.output(&["config", "--local", "--get", key])?;
            Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
        };
        let identity = Identity {
            name: get("user.name")?,
            email: get("user.email")?,
        };
        Ok(identity.is_complete().then_some(identity))
    }

    fn set_identity(&self, identity: &Identity) -> Result<(), GitError> {
        self.run(&["config", "--end-of-options", "user.name", &identity.name])?;
        self.run(&["config", "--end-of-options", "user.email", &identity.email])
            .map(|_| ())
    }

    fn origin_url(&self) -> Result<Option<String>, GitError> {
        let output = self.output(&["remote", "get-url", self.remote.as_str()])?;
        Ok(output
            .status
            .success()
            .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned()))
    }

    fn cherry(&self, upstream: &str, head: &str) -> Result<Vec<(String, bool)>, GitError> {
        Ok(self
            .run(&[
                "cherry",
                "--end-of-options",
                revision(upstream)?,
                revision(head)?,
            ])?
            .lines()
            .filter_map(|line| {
                let (mark, hash) = line.trim().split_once(' ')?;
                Some((hash.trim().to_owned(), mark == "-"))
            })
            .collect())
    }

    fn touching(&self, from: &str, to: &str, path: &str) -> Result<Vec<String>, GitError> {
        let range = format!("{}..{}", revision(from)?, revision(to)?);
        Ok(self
            .run(&[
                "log",
                "--first-parent",
                "-m",
                "--format=%H",
                "--end-of-options",
                &range,
                "--",
                path,
            ])?
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_owned)
            .collect())
    }

    fn commit_files(
        &self,
        files: &[(String, String)],
        message: &str,
    ) -> Result<Option<String>, GitError> {
        self.require_writable_head("commit")?;
        let mut paths: Vec<&str> = Vec::new();
        for (path, content) in files {
            let full = self.work_tree_file(path, Access::Write)?;
            if let Some(parent) = full.parent() {
                std::fs::create_dir_all(parent).map_err(GitError::io(parent))?;
            }
            std::fs::write(&full, content).map_err(GitError::io(&full))?;
            paths.push(path);
        }
        let mut add = vec!["add", "--"];
        add.extend(paths.iter().copied());
        self.run(&add)?;
        let staged = self.output(&["diff", "--cached", "--quiet"])?;
        if staged.status.success() {
            return Ok(None);
        }
        self.run(&["commit", "--quiet", "-m", message])?;
        Ok(Some(self.rev_parse("HEAD")?))
    }

    fn show_file(&self, rev: &str, path: &str) -> Result<Option<String>, GitError> {
        let Some(bytes) = self.show_bytes(rev, path)? else {
            return Ok(None);
        };
        String::from_utf8(bytes)
            .map(Some)
            .map_err(|_| GitError::NotText {
                rev: rev.to_owned(),
                path: path.to_owned(),
            })
    }

    fn diff_files(&self, from: &str, to: &str) -> Result<Vec<DiffEntry>, GitError> {
        let (from, to) = (revision(from)?, revision(to)?);
        let diff = |format: &str| {
            self.run(&[
                "diff",
                "-M",
                format,
                "-z",
                "--end-of-options",
                from,
                to,
                "--",
            ])
        };
        let mut entries = parse_name_status(&diff("--name-status")?);
        for (path, additions, deletions) in parse_numstat(&diff("--numstat")?) {
            if let Some(entry) = entries.iter_mut().find(|e| e.path == path) {
                entry.additions = additions;
                entry.deletions = deletions;
            }
        }
        Ok(entries)
    }

    fn diff_text(&self, from: &str, to: &str, path: &str) -> Result<String, GitError> {
        self.run(&[
            "diff",
            "-M",
            "--no-color",
            "--no-ext-diff",
            "--end-of-options",
            revision(from)?,
            revision(to)?,
            "--",
            path,
        ])
    }

    fn commits_touching(&self, from: &str, to: &str) -> Result<Vec<PathCommit>, GitError> {
        let range = format!("{}..{}", revision(from)?, revision(to)?);
        let text = self.run(&[
            "log",
            "-z",
            "--reverse",
            "--no-merges",
            "--name-status",
            FORMAT,
            "--end-of-options",
            &range,
            "--",
        ])?;
        parse_commits(&format!("log --name-status {range}"), &text)
    }

    fn merge_tree(&self, ours: &str, theirs: &str) -> Result<MergeTree, GitError> {
        let args = [
            "merge-tree",
            "--write-tree",
            "--name-only",
            "--no-messages",
            "-z",
            "--end-of-options",
            revision(ours)?,
            revision(theirs)?,
        ];
        let output = self.output(&args)?;
        // Exit 0: clean, 1: conflicts (the tree is still written); anything else is an error.
        if !matches!(output.status.code(), Some(0 | 1)) {
            return Err(failure(&args, &output));
        }
        let text = String::from_utf8_lossy(&output.stdout);
        let mut fields = text.split('\0');
        let tree = fields
            .next()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .ok_or_else(|| GitError::Parse {
                command: format!("merge-tree {ours} {theirs}"),
                detail: "no tree".into(),
            })?
            .to_owned();
        let mut conflicts: Vec<String> = fields
            .filter(|path| !path.is_empty())
            .map(str::to_owned)
            .collect();
        conflicts.dedup();
        Ok(MergeTree { tree, conflicts })
    }

    fn blob_id(&self, rev: &str, path: &str) -> Result<Option<String>, GitError> {
        let spec = format!("{}:{path}", revision(rev)?);
        let args = ["rev-parse", "--verify", "--quiet", &spec];
        let output = self.output(&args)?;
        if output.status.success() {
            return Ok(Some(
                String::from_utf8_lossy(&output.stdout).trim().to_owned(),
            ));
        }
        self.no_such_path(rev, &args, &output)
    }

    fn show_bytes(&self, rev: &str, path: &str) -> Result<Option<Vec<u8>>, GitError> {
        let spec = format!("{}:{path}", revision(rev)?);
        let args = ["cat-file", "blob", "--end-of-options", &spec];
        let output = self.output(&args)?;
        if output.status.success() {
            return Ok(Some(output.stdout));
        }
        self.no_such_path(rev, &args, &output)
    }

    fn commit_changes(
        &self,
        changes: &[FileChange],
        message: &str,
    ) -> Result<Option<String>, GitError> {
        self.require_writable_head("commit")?;
        let mut paths: Vec<&str> = Vec::new();
        for change in changes {
            let access = match change.content {
                Some(_) => Access::Write,
                None => Access::Delete,
            };
            let full = self.work_tree_file(&change.path, access)?;
            match &change.content {
                Some(content) => {
                    if let Some(parent) = full.parent() {
                        std::fs::create_dir_all(parent).map_err(GitError::io(parent))?;
                    }
                    std::fs::write(&full, content).map_err(GitError::io(&full))?;
                }
                None if full.symlink_metadata().is_ok() => {
                    std::fs::remove_file(&full).map_err(GitError::io(&full))?;
                }
                None => {}
            }
            paths.push(&change.path);
        }
        let mut add = vec!["add", "--all", "--"];
        add.extend(paths.iter().copied());
        self.run(&add)?;
        let staged = self.output(&["diff", "--cached", "--quiet"])?;
        if staged.status.success() {
            return Ok(None);
        }
        self.run(&["commit", "--quiet", "-m", message])?;
        Ok(Some(self.rev_parse("HEAD")?))
    }

    fn path_log(&self, from: &str, to: &str, dir: &str) -> Result<Vec<PathCommit>, GitError> {
        let range = format!("{}..{}", revision(from)?, revision(to)?);
        let text = self.run(&[
            "log",
            "-z",
            "--reverse",
            "--first-parent",
            "-m",
            "--name-status",
            FORMAT,
            "--end-of-options",
            &range,
            "--",
            dir,
        ])?;
        let mut out = parse_commits(&format!("log --name-status {range} -- {dir}"), &text)?;
        out.retain(|c| !c.files.is_empty());
        Ok(out)
    }

    fn files_at(&self, rev: &str, dir: &str) -> Result<Vec<String>, GitError> {
        // After `--end-of-options` everything is the tree and its paths (a `--` would be a path).
        Ok(self
            .run(&[
                "ls-tree",
                "-r",
                "--name-only",
                "-z",
                "--end-of-options",
                revision(rev)?,
                dir,
            ])?
            .split('\0')
            .filter(|path| !path.is_empty())
            .map(str::to_owned)
            .collect())
    }

    fn rebase_onto(&self, onto: &str, upstream: &str) -> Result<(), GitError> {
        let (onto, upstream) = (revision(onto)?, revision(upstream)?);
        self.require_writable_head("rebase")?;
        let args = ["rebase", "--onto", onto, "--end-of-options", upstream];
        let output = self.output(&args)?;
        if output.status.success() {
            return Ok(());
        }
        let _ = self.run(&["rebase", "--abort"]);
        Err(failure(&args, &output))
    }

    fn remote_head(&self, branch: &str) -> Result<Option<String>, GitError> {
        let reference = format!("refs/remotes/{}/{branch}", self.remote);
        let output = self.output(&["rev-parse", "--verify", "--quiet", &reference])?;
        Ok(output
            .status
            .success()
            .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned()))
    }

    fn current_branch(&self) -> Result<Option<String>, GitError> {
        // The full ref, not `--short`: a tag of the same name would make that `heads/<name>`.
        let output = self.output(&["symbolic-ref", "--quiet", "HEAD"])?;
        if !output.status.success() {
            return Ok(None);
        }
        let reference = String::from_utf8_lossy(&output.stdout);
        Ok(reference
            .trim_end_matches('\n')
            .strip_prefix("refs/heads/")
            .map(str::to_owned))
    }

    fn detach_at(&self, rev: &str) -> Result<(), GitError> {
        let rev = revision(rev)?;
        self.run(&[
            "checkout",
            "--quiet",
            "--force",
            "--detach",
            "--end-of-options",
            rev,
            "--",
        ])
        .map(|_| ())
    }

    fn delete_local_branches(&self) -> Result<Vec<String>, GitError> {
        if self.current_branch()?.is_some() {
            return Err(GitError::Guard(
                "detach HEAD before deleting the local branches".into(),
            ));
        }
        let names = self.local_branches()?;
        for name in &names {
            self.run(&["branch", "--quiet", "-D", "--end-of-options", name])?;
        }
        Ok(names)
    }
}

impl GitCli {
    /// After `args` (reading `<rev>:<path>`) failed: `None` when `rev` exists, so the path is what is missing;
    /// otherwise git's own error (an unknown revision is not "no such file").
    fn no_such_path<T>(
        &self,
        rev: &str,
        args: &[&str],
        output: &Output,
    ) -> Result<Option<T>, GitError> {
        let tree = format!("{rev}^{{tree}}");
        if self
            .output(&["rev-parse", "--verify", "--quiet", &tree])?
            .status
            .success()
        {
            Ok(None)
        } else {
            Err(failure(args, output))
        }
    }
}

/// Stdout and stderr of a git command, for an error.
fn combined(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
    .trim()
    .to_owned()
}

/// `bytes` as text (`None`: not UTF-8). When they were `cut` at a size limit, a character the cut split in two
/// is dropped instead of making the whole text binary.
fn as_text(bytes: Vec<u8>, cut: bool) -> Option<String> {
    match String::from_utf8(bytes) {
        Ok(text) => Some(text),
        // `error_len() == None`: the bytes end inside a character that is otherwise valid.
        Err(error) if cut && error.utf8_error().error_len().is_none() => {
            let valid = error.utf8_error().valid_up_to();
            let mut bytes = error.into_bytes();
            bytes.truncate(valid);
            String::from_utf8(bytes).ok()
        }
        Err(_) => None,
    }
}
