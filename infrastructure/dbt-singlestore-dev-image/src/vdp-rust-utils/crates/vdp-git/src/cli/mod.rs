//! [`Vcs`] over the system `git` binary in a work tree.

mod conflicts;
mod parse;
mod vcs;

use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, mpsc};
use std::time::{Duration, Instant};

use crate::{GitError, Identity, PushTarget, Vcs, WorkspaceState, WriteGuard};

/// How long the output of a git that has exited is still read. A process it started (an ssh master, a credential
/// daemon) may keep the pipes open for ever; what git itself wrote is in the pipe when it exits.
const OUTPUT_GRACE: Duration = Duration::from_secs(2);

/// ssh as git's transport when nobody chose another: it fails instead of asking for a password, a passphrase or a
/// host key, which nobody would answer.
const BATCH_SSH: &str = "ssh -oBatchMode=yes";

/// [`Vcs`] over the `git` binary in a work tree.
#[derive(Debug, Clone)]
pub struct GitCli {
    pub(super) work_tree: PathBuf,
    pub(super) remote: String,
    pub(super) identity: Option<Identity>,
    pub(super) guard: WriteGuard,
    timeout: Option<Duration>,
    pub(super) push_target: PushTarget,
    /// Whether git gets [`BATCH_SSH`]; decided on the first command (it reads git's config).
    batch_ssh: OnceLock<bool>,
}

/// What a commit does with a file in the work tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Access {
    Write,
    /// Removing a symbolic link removes the link itself, so the file may be one.
    Delete,
}

impl GitCli {
    /// Creates a client for the work tree at `work_tree`: remote `origin`, no identity, an empty write guard and no timeout.
    pub fn new(work_tree: &Path) -> Self {
        Self {
            work_tree: work_tree.to_owned(),
            remote: "origin".into(),
            identity: None,
            guard: WriteGuard::default(),
            timeout: None,
            push_target: PushTarget::Origin,
            batch_ssh: OnceLock::new(),
        }
    }

    /// Pushes go to this target (fetches stay on `origin`).
    #[must_use]
    pub fn with_push_target(mut self, target: PushTarget) -> Self {
        self.push_target = target;
        self
    }

    /// Stops any git command that runs longer (a hung network or an ssh prompt would otherwise block forever).
    #[must_use]
    pub fn with_timeout(mut self, timeout: Option<Duration>) -> Self {
        self.timeout = timeout;
        self
    }

    /// Runs `command`, killing it after the timeout. Output is read on threads so a full pipe cannot block it, and
    /// once git has exited a process it left behind cannot keep this call waiting for the end of its output.
    pub(super) fn output_of(&self, mut command: Command, label: &str) -> Result<Output, GitError> {
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().map_err(GitError::Spawn)?;
        let stdout = Drain::start(child.stdout.take());
        let stderr = Drain::start(child.stderr.take());
        let status = match self.timeout {
            None => child.wait().map_err(GitError::Spawn)?,
            Some(limit) => wait_at_most(&mut child, limit)?.ok_or_else(|| GitError::Timeout {
                command: label.to_owned(),
                seconds: limit.as_secs(),
            })?,
        };
        let deadline = Instant::now() + OUTPUT_GRACE;
        Ok(Output {
            status,
            stdout: stdout.finish(deadline, label),
            stderr: stderr.finish(deadline, label),
        })
    }

    /// Where a push goes: origin, or the URL a person pushes to.
    pub(super) fn push_destination(&self) -> String {
        match &self.push_target {
            PushTarget::Origin => self.remote.clone(),
            PushTarget::Url { url, .. } => url.clone(),
        }
    }

    /// `git <args>` for a push: a person's token goes in the child's environment (`http.<url>.extraHeader`, so
    /// git sends it to the push URL only), never in its arguments or on disk.
    pub(super) fn push_command(&self, args: &[&str]) -> Command {
        let mut command = self.command();
        command.args(args);
        if let PushTarget::Url { url, token } = &self.push_target {
            use base64::Engine as _;
            use secrecy::ExposeSecret as _;
            let basic = base64::engine::general_purpose::STANDARD
                .encode(format!("oauth2:{}", token.expose_secret()));
            command
                .env("GIT_CONFIG_COUNT", "1")
                .env("GIT_CONFIG_KEY_0", format!("http.{url}.extraHeader"))
                .env(
                    "GIT_CONFIG_VALUE_0",
                    format!("Authorization: Basic {basic}"),
                );
        }
        command
    }

    /// Restricts the branches this client writes (see [`WriteGuard`]).
    #[must_use]
    pub fn with_guard(mut self, guard: WriteGuard) -> Self {
        self.guard = guard;
        self
    }

    /// What could block or endanger the next job in this work tree.
    pub fn workspace_state(&self) -> WorkspaceState {
        let operation = [
            ("MERGE_HEAD", "merge"),
            ("REVERT_HEAD", "revert"),
            ("CHERRY_PICK_HEAD", "cherry-pick"),
            ("rebase-merge", "rebase"),
            ("rebase-apply", "rebase"),
            ("sequencer", "revert or cherry-pick sequence"),
        ]
        .into_iter()
        .find(|(marker, _)| self.in_progress(marker))
        .map(|(_, name)| name.to_owned());
        let index_lock = self.in_progress("index.lock");
        let head_ok = self
            .output(&["rev-parse", "--verify", "--quiet", "HEAD"])
            .is_ok_and(|o| o.status.success());
        let dirty = self
            .run(&["status", "--porcelain", "-z", "--untracked-files=no"])
            .map(|text| parse::parse_porcelain(&text).into_iter().take(20).collect())
            .unwrap_or_default();
        let local_branches = self.local_branches().unwrap_or_default();
        WorkspaceState {
            operation,
            index_lock,
            head_ok,
            dirty,
            local_branches,
        }
    }

    /// Brings the work tree back to a clean, detached `rev`: aborts any operation in progress, removes a
    /// stale `index.lock` (only call this while no other git process runs), discards local changes and every
    /// local branch. Origin is never touched. Returns what it did.
    ///
    /// # Errors
    ///
    /// [`GitError::Io`] when the lock file cannot be removed; [`GitError::Spawn`] when git cannot be started;
    /// [`GitError::Command`] when cleaning the work tree or detaching HEAD fails; [`GitError::Timeout`] when git
    /// outlives the client's timeout; [`GitError::Guard`] when `rev` is empty or starts with `-`. Failures to
    /// abort an operation or to clear a sequence are ignored.
    pub fn repair(&self, rev: &str) -> Result<Vec<String>, GitError> {
        let mut done = Vec::new();
        let lock = self.git_path("index.lock")?;
        if lock.exists() {
            std::fs::remove_file(&lock).map_err(GitError::io(&lock))?;
            done.push(format!("removed a stale {}", lock.display()));
        }
        for (marker, op) in [
            ("MERGE_HEAD", "merge"),
            ("REVERT_HEAD", "revert"),
            ("CHERRY_PICK_HEAD", "cherry-pick"),
            ("rebase-merge", "rebase"),
            ("rebase-apply", "rebase"),
        ] {
            if self.in_progress(marker) {
                let _ = self.run(&[op, "--abort"]);
                done.push(format!("aborted the {op} in progress"));
            }
        }
        if self.in_progress("sequencer") {
            let _ = self.run(&["cherry-pick", "--quit"]);
            let _ = self.run(&["revert", "--quit"]);
            done.push("cleared the revert/cherry-pick sequence".to_owned());
        }
        self.run(&["reset", "--quiet", "--hard"])?;
        self.run(&["clean", "-fdq"])?;
        self.detach_at(rev)?;
        done.push(format!("work tree clean, HEAD detached at {rev}"));
        let deleted = self.delete_local_branches()?;
        if !deleted.is_empty() {
            done.push(format!("local branches removed: {}", deleted.join(", ")));
        }
        Ok(done)
    }

    /// Commits go on the checked-out branch: it must be one the guard allows (a detached HEAD never is).
    pub(super) fn require_writable_head(&self, what: &str) -> Result<(), GitError> {
        match self.current_branch()? {
            Some(branch) => self.guard.check(&branch),
            None => Err(GitError::Guard(format!(
                "HEAD is detached: refusing to {what} outside a release branch"
            ))),
        }
    }

    /// `name` as a branch to write (create, reset, check out, push or delete): a plain name below `refs/heads/`.
    /// `origin/x` or `refs/heads/x` would make git write another ref than the one the guard checked, and a `:` or
    /// a glob character would change a refspec.
    pub(super) fn branch_name<'a>(&self, name: &'a str) -> Result<&'a str, GitError> {
        argument("branch name", name)?;
        let remote = format!("{}/", self.remote);
        if name.starts_with("refs/") || name.starts_with(&remote) {
            return Err(GitError::Guard(format!(
                "{name} is not a plain branch name: name the branch without `refs/` or `{remote}`"
            )));
        }
        let forbidden = |c: char| c.is_whitespace() || c.is_control() || ":~^?*[\\".contains(c);
        if name.contains(forbidden) || name.contains("..") || name.contains("@{") {
            return Err(GitError::Guard(format!(
                "{name:?} is not a valid branch name"
            )));
        }
        Ok(name)
    }

    /// Where a commit may write or delete `path`: a relative path inside the work tree, with no `.git` component
    /// (in any case) and no symbolic link on the way, so that nothing outside the tree or in a repository's own
    /// files changes.
    pub(super) fn work_tree_file(&self, path: &str, access: Access) -> Result<PathBuf, GitError> {
        let relative = Path::new(path);
        let outside = || GitError::Guard(format!("{path} is not a path inside the repository"));
        if path.is_empty() || relative.is_absolute() {
            return Err(outside());
        }
        let mut full = self.work_tree.clone();
        let mut components = relative.components().peekable();
        while let Some(component) = components.next() {
            let Component::Normal(part) = component else {
                return Err(outside());
            };
            if part.eq_ignore_ascii_case(".git") {
                return Err(GitError::Guard(format!(
                    "{path} is inside a .git directory: commits never write there"
                )));
            }
            full.push(part);
            let last = components.peek().is_none();
            match std::fs::symlink_metadata(&full) {
                Ok(meta)
                    if meta.file_type().is_symlink() && !(last && access == Access::Delete) =>
                {
                    return Err(GitError::Guard(format!(
                        "{path} goes through the symbolic link {}: commits never follow one",
                        full.display()
                    )));
                }
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    return Err(GitError::io(&full)(error));
                }
                _ => {}
            }
        }
        Ok(full)
    }

    /// Commits (reverts, cherry-picks, merges) are authored by `identity`, without touching any git config.
    #[must_use]
    pub fn with_identity(mut self, identity: Option<Identity>) -> Self {
        self.identity = identity.filter(Identity::is_complete);
        self
    }

    /// The work tree this client runs git in.
    pub fn work_tree(&self) -> &Path {
        &self.work_tree
    }

    pub(super) fn base(&self) -> Command {
        let mut command = Command::new("git");
        // Commit hooks (pre-commit, ...) must not run on automated reverts and cherry-picks. Paths come back as
        // they are (not quoted and escaped), and a path given to git names that path, never a glob: `*` is the
        // file called `*`, not every file.
        command
            .args([
                "-c",
                "core.hooksPath=/dev/null",
                "-c",
                "core.quotePath=false",
            ])
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_LITERAL_PATHSPECS", "1")
            .env("LC_ALL", "C");
        if self.uses_batch_ssh() {
            command.env("GIT_SSH_COMMAND", BATCH_SSH);
        }
        if let Some(identity) = &self.identity {
            command
                .arg("-c")
                .arg(format!("user.name={}", identity.name))
                .arg("-c")
                .arg(format!("user.email={}", identity.email));
        }
        command
    }

    /// [`BATCH_SSH`] unless the user chose how git runs ssh: `GIT_SSH_COMMAND`, `GIT_SSH` or `core.sshCommand`.
    fn uses_batch_ssh(&self) -> bool {
        *self.batch_ssh.get_or_init(|| {
            let in_environment = ["GIT_SSH_COMMAND", "GIT_SSH"]
                .iter()
                .any(|name| std::env::var_os(name).is_some());
            !in_environment && !self.ssh_configured()
        })
    }

    /// Whether git's config (the repository's, else the user's and the system's) sets `core.sshCommand`.
    fn ssh_configured(&self) -> bool {
        let mut command = Command::new("git");
        if self.work_tree.is_dir() {
            command.arg("-C").arg(&self.work_tree);
        }
        command
            .args(["config", "--get", "core.sshCommand"])
            .env("GIT_TERMINAL_PROMPT", "0");
        self.output_of(command, "config --get core.sshCommand")
            .is_ok_and(|output| output.status.success())
    }

    pub(super) fn command(&self) -> Command {
        let mut command = self.base();
        command.arg("-C").arg(&self.work_tree);
        command
    }

    pub(super) fn output(&self, args: &[&str]) -> Result<Output, GitError> {
        let mut command = self.command();
        command.args(args);
        self.output_of(command, &args.join(" "))
    }

    pub(super) fn run(&self, args: &[&str]) -> Result<String, GitError> {
        let output = self.output(args)?;
        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).into_owned())
        } else {
            Err(failure(args, &output))
        }
    }

    /// The local branches, without `refs/heads/` (never shortened to `heads/x` when a tag has the same name).
    pub(super) fn local_branches(&self) -> Result<Vec<String>, GitError> {
        Ok(self
            .run(&[
                "for-each-ref",
                "--format=%(refname:lstrip=2)",
                "refs/heads/",
            ])?
            .lines()
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .collect())
    }

    /// Where git keeps `name` (`index.lock`, `MERGE_HEAD`, ...): in `.git`, or wherever a linked worktree's
    /// `.git` file points.
    pub(super) fn git_path(&self, name: &str) -> Result<PathBuf, GitError> {
        let path = PathBuf::from(
            self.run(&["rev-parse", "--git-path", name])?
                .trim_end_matches('\n'),
        );
        Ok(if path.is_absolute() {
            path
        } else {
            self.work_tree.join(path)
        })
    }

    pub(super) fn in_progress(&self, marker: &str) -> bool {
        self.git_path(marker).is_ok_and(|path| path.exists())
    }
}

/// `value` as one argument git reads as a revision, a name or a URL, never as an option (`--output=<file>`,
/// `--no-index`, `--upload-pack=<command>`) and never empty.
pub(super) fn argument<'a>(what: &str, value: &'a str) -> Result<&'a str, GitError> {
    if value.trim().is_empty() {
        return Err(GitError::Guard(format!(
            "an empty {what} is not something to give git"
        )));
    }
    if value.starts_with('-') {
        return Err(GitError::Guard(format!(
            "{what} `{value}` starts with `-`: git would read it as an option"
        )));
    }
    Ok(value)
}

/// [`argument`] for a revision (a commit id, a branch, `origin/x`, `HEAD~1`, ...).
pub(super) fn revision(value: &str) -> Result<&str, GitError> {
    argument("revision", value)
}

/// Waits for `child` for at most `limit`; `None` (and the child killed) when it runs longer.
fn wait_at_most(child: &mut Child, limit: Duration) -> Result<Option<ExitStatus>, GitError> {
    let started = Instant::now();
    let mut pause = Duration::from_millis(1);
    loop {
        if let Some(status) = child.try_wait().map_err(GitError::Spawn)? {
            return Ok(Some(status));
        }
        if started.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(None);
        }
        std::thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_millis(50));
    }
}

/// A pipe read on its own thread, into a buffer the caller can take even while the pipe is still open.
struct Drain {
    buffer: Arc<Mutex<Vec<u8>>>,
    /// Disconnects when the thread has read the pipe to its end.
    closed: mpsc::Receiver<()>,
}

impl Drain {
    fn start(pipe: Option<impl Read + Send + 'static>) -> Self {
        let buffer = Arc::new(Mutex::new(Vec::new()));
        let (sender, closed) = mpsc::channel::<()>();
        let shared = Arc::clone(&buffer);
        std::thread::spawn(move || {
            let _open = sender;
            let Some(mut pipe) = pipe else { return };
            let mut chunk = [0u8; 8192];
            loop {
                match pipe.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(read) => shared
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .extend_from_slice(&chunk[..read]),
                    Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(_) => break,
                }
            }
        });
        Self { buffer, closed }
    }

    /// Everything read once the pipe is closed; at `deadline`, what was read so far (a process git started still
    /// holds the pipe: its output is not git's answer).
    fn finish(self, deadline: Instant, label: &str) -> Vec<u8> {
        let wait = deadline.saturating_duration_since(Instant::now());
        if let Err(mpsc::RecvTimeoutError::Timeout) = self.closed.recv_timeout(wait) {
            tracing::warn!(
                "`git {label}` has exited, but a process it started still holds its output open: not waiting for it"
            );
        }
        std::mem::take(&mut *self.buffer.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

pub(super) fn failure(args: &[&str], output: &Output) -> GitError {
    GitError::Command {
        command: args.join(" "),
        detail: format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
        .trim()
        .to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;

    use super::*;

    fn env_of(command: &Command, name: &str) -> Option<String> {
        command
            .get_envs()
            .find(|(key, _)| *key == OsStr::new(name))
            .and_then(|(_, value)| value)
            .map(|value| value.to_string_lossy().into_owned())
    }

    fn client(batch_ssh: bool) -> GitCli {
        let git = GitCli::new(Path::new("/nonexistent"));
        git.batch_ssh.set(batch_ssh).unwrap();
        git
    }

    #[test]
    fn every_git_child_takes_paths_literally_unquoted_and_never_prompts() {
        let command = client(true).base();
        let args: Vec<_> = command
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert!(
            args.windows(2).any(|w| w == ["-c", "core.quotePath=false"]),
            "{args:?}"
        );
        assert!(
            args.windows(2)
                .any(|w| w == ["-c", "core.hooksPath=/dev/null"]),
            "{args:?}"
        );
        assert_eq!(
            env_of(&command, "GIT_LITERAL_PATHSPECS").as_deref(),
            Some("1")
        );
        assert_eq!(
            env_of(&command, "GIT_TERMINAL_PROMPT").as_deref(),
            Some("0")
        );
        assert_eq!(
            env_of(&command, "GIT_SSH_COMMAND").as_deref(),
            Some(BATCH_SSH)
        );
    }

    #[test]
    fn a_user_choice_of_ssh_command_is_left_alone() {
        assert_eq!(env_of(&client(false).base(), "GIT_SSH_COMMAND"), None);
    }

    #[test]
    fn a_branch_to_write_is_a_plain_name() {
        let git = client(true);
        assert_eq!(
            git.branch_name("release/2026_DROP05").unwrap(),
            "release/2026_DROP05"
        );
        for name in [
            "",
            " ",
            "-x",
            "--force",
            "origin/release/x",
            "refs/heads/release/x",
            "a:b",
            "a b",
            "a..b",
            "a@{1}",
            "a*",
            "a[",
            "a~1",
            "a^",
            "a?",
            "a\\b",
            "a\nb",
        ] {
            assert!(
                matches!(git.branch_name(name), Err(GitError::Guard(_))),
                "{name:?}"
            );
        }
    }

    #[test]
    fn a_revision_is_neither_empty_nor_an_option() {
        assert_eq!(revision("origin/dev~2").unwrap(), "origin/dev~2");
        for value in ["", "  ", "-1", "--output=/etc/passwd", "--no-index"] {
            assert!(
                matches!(revision(value), Err(GitError::Guard(_))),
                "{value:?}"
            );
        }
    }
}
