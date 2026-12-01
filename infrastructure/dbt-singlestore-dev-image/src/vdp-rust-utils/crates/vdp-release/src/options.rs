//! The decisions a caller makes for a flow, one enum each, so a call site reads what it decides.

/// Whether a flow only shows what it would do or does it. Both modes apply the same refusals; they part ways
/// right before the first write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunMode {
    /// Reads, plans and reports; writes nothing (only fetches).
    Preview,
    /// Writes the branch and pushes it.
    Apply,
}

impl RunMode {
    /// [`RunMode::Preview`] for `true` (a request's or flag's `dry_run`).
    pub const fn from_dry_run(dry_run: bool) -> Self {
        if dry_run { Self::Preview } else { Self::Apply }
    }

    /// Whether this is a [`RunMode::Preview`] (for the results' `dry_run` field).
    pub const fn is_preview(self) -> bool {
        matches!(self, Self::Preview)
    }
}

/// What to do when the release branch already exists on origin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExistingRelease {
    /// Refuse: patch it, or recreate it explicitly.
    Refuse,
    /// Replace it (the push leases on the head that was read).
    Recreate,
}

/// Whether each step is put to [`crate::ReleaseFlow::confirm`] first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Prompt {
    EachStep,
    Never,
}

/// Where a release starts when the branch exists locally.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalBranch {
    /// Always recreated from the analysed source head.
    Recreate,
    /// Continued as it is (the CLI: re-run after resolving a conflict by hand).
    Resume,
}

/// Whether commits that only the old branch (or main) has may be dropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Losses {
    /// They were not shown: refuse.
    Refuse,
    /// They were listed and accepted.
    Accept,
}

impl Losses {
    /// [`Losses::Accept`] for `true`.
    pub const fn accepted_when(accepted: bool) -> Self {
        if accepted { Self::Accept } else { Self::Refuse }
    }
}

/// Whether promoting an older release than the one main has may roll main back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rollback {
    Refuse,
    Accept,
}

/// Whether the flow writes `changelog/<fix version>.md` as the branch's last commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangelogCommit {
    Write,
    Skip,
}
