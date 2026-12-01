use std::path::PathBuf;

use thiserror::Error;

/// Why a git operation failed.
#[derive(Debug, Error)]
pub enum GitError {
    /// The `git` binary could not be started (or waited for).
    #[error("cannot run git")]
    Spawn(#[source] std::io::Error),

    /// A file in the work tree (or the git directory) could not be written or removed.
    #[error("cannot write {}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("`git {command}` failed: {detail}")]
    Command { command: String, detail: String },

    /// Git answered, but not in the shape `command` should have.
    #[error("unexpected output from `git {command}`: {detail}")]
    Parse { command: String, detail: String },

    /// The file `path` at `rev` is not UTF-8 text (read it as bytes instead).
    #[error("{path} at {rev} is not UTF-8 text")]
    NotText { rev: String, path: String },

    /// A write the [`crate::WriteGuard`] forbids (e.g. anything on `dev`), or an argument the client refuses to
    /// hand to git (an empty revision, one that starts with `-`, a path outside the work tree).
    #[error("refused: {0}")]
    Guard(String),

    /// The remote refused a push; `rejection` says why in a way the UI can act on.
    #[error("push of {branch} rejected ({rejection:?}): {detail}")]
    Push {
        branch: String,
        rejection: crate::PushRejection,
        detail: String,
    },

    #[error("`git {command}` did not finish within {seconds} s and was stopped")]
    Timeout { command: String, seconds: u64 },
}

impl GitError {
    /// [`GitError::Io`] for `path`.
    pub(crate) fn io(path: impl Into<PathBuf>) -> impl FnOnce(std::io::Error) -> Self {
        let path = path.into();
        move |source| Self::Io { path, source }
    }
}
