use thiserror::Error;
use vdp_git::{GitError, Vcs};
use vdp_release::ReleaseError;

/// An API error; each maps to an HTTP status.
#[derive(Debug, Error)]
pub enum HubError {
    /// 400.
    #[error("{0}")]
    BadRequest(String),
    /// 401: sign in first.
    #[error("{0}")]
    Unauthorized(String),
    /// 403: signed in, but not allowed (e.g. no force-push rights).
    #[error("{0}")]
    Forbidden(String),
    /// 404.
    #[error("not found: {0}")]
    NotFound(String),
    /// 409: the request conflicts with the state (no clone yet, a stale analysis).
    #[error("{0}")]
    Conflict(String),
    /// 409: a job is running.
    #[error("busy: {0}")]
    Busy(String),
    /// 500.
    #[error("{0}")]
    Internal(String),
}

impl HubError {
    /// The HTTP status of the error.
    pub const fn status(&self) -> u16 {
        match self {
            Self::BadRequest(_) => 400,
            Self::Unauthorized(_) => 401,
            Self::Forbidden(_) => 403,
            Self::NotFound(_) => 404,
            Self::Conflict(_) | Self::Busy(_) => 409,
            Self::Internal(_) => 500,
        }
    }

    /// A short machine-readable code for the error (`bad_request`, `conflict`, ...).
    pub const fn code(&self) -> &'static str {
        match self {
            Self::BadRequest(_) => "bad_request",
            Self::Unauthorized(_) => "unauthorized",
            Self::Forbidden(_) => "forbidden",
            Self::NotFound(_) => "not_found",
            Self::Conflict(_) => "conflict",
            Self::Busy(_) => "busy",
            Self::Internal(_) => "internal",
        }
    }
}

impl From<ReleaseError> for HubError {
    fn from(error: ReleaseError) -> Self {
        match error {
            ReleaseError::Invalid(m) => Self::BadRequest(m),
            ReleaseError::Stale(m) => Self::Conflict(format!("stale analysis: {m}")),
            // A refusal because of the state (the branch exists, the work tree is dirty, something to accept).
            ReleaseError::Refused(m) => Self::Conflict(m),
            ReleaseError::Git(git) => git.into(),
            other => Self::Internal(vdp_core::display_chain(&other)),
        }
    }
}

impl From<GitError> for HubError {
    fn from(error: GitError) -> Self {
        match error {
            // What git was not given: an empty revision, branch or URL, one that starts with `-`, a branch name a
            // write refuses (`origin/x`, `refs/x`, odd characters), a path through `.git` or a symbolic link, or a
            // write the guard forbids. The request named it, so it is the request that is wrong.
            GitError::Guard(_) => Self::BadRequest(vdp_core::display_chain(&error)),
            // The file exists, but is not text: the state of the repository, not the request, stands in the way.
            GitError::NotText { .. } => Self::Conflict(vdp_core::display_chain(&error)),
            other => Self::Internal(vdp_core::display_chain(&other)),
        }
    }
}

/// The 404 for the first of `revisions` the clone does not have (a commit made after its last fetch, or one a
/// client made up), or `None` when it has every one. Asked after reading at those revisions failed, to tell that
/// case apart from git failing: [`vdp_git::Vcs::blob_id`] answers `Ok` for every revision the clone has (with an
/// empty path, its root tree; commits and trees alike) and [`GitError::Command`] for one it has not.
pub fn missing_revision(git: &dyn Vcs, revisions: &[&str]) -> Option<HubError> {
    revisions
        .iter()
        .find(|rev| matches!(git.blob_id(rev, ""), Err(GitError::Command { .. })))
        .map(|rev| {
            HubError::NotFound(format!(
                "revision {rev} in the clone: sync with origin, then try again"
            ))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_spawn_error_preserves_os_cause() {
        let missing_git = || vdp_git::GitError::Spawn(std::io::Error::from_raw_os_error(2));
        let expected = format!("cannot run git: {}", std::io::Error::from_raw_os_error(2));
        assert_eq!(HubError::from(missing_git()).to_string(), expected);
        assert_eq!(
            HubError::from(ReleaseError::Git(missing_git())).to_string(),
            expected
        );
    }

    #[test]
    fn refused_input_is_a_bad_request_and_text_that_is_not_is_a_conflict() {
        let guard = || GitError::Guard("revision `-x` starts with `-`".into());
        for error in [
            HubError::from(guard()),
            HubError::from(ReleaseError::Git(guard())),
        ] {
            assert_eq!((error.status(), error.code()), (400, "bad_request"));
            assert_eq!(error.to_string(), "refused: revision `-x` starts with `-`");
        }
        let not_text = HubError::from(GitError::NotText {
            rev: "abc".into(),
            path: "dags/release.py".into(),
        });
        assert_eq!(not_text.status(), 409);
        assert_eq!(
            not_text.to_string(),
            "dags/release.py at abc is not UTF-8 text"
        );
        let command = HubError::from(GitError::Command {
            command: "fetch".into(),
            detail: "unable to access".into(),
        });
        assert_eq!(command.status(), 500);
        assert_eq!(
            HubError::from(ReleaseError::Refused("x exists on origin".into())).status(),
            409
        );
    }
}
