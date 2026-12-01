//! Which zip branches and release branches on origin have served their purpose, and why: the overview spring cleaning
//! starts from. Reading only; [`crate::flows::delete_branches`] removes what the release manager chooses.

use std::collections::{BTreeMap, BTreeSet};

use regex::Regex;
use serde::{Deserialize, Serialize};
use vdp_git::{RemoteBranch, Vcs};

use crate::status::{CommitRef, ReleaseState, Status, ZipRow};
use crate::zips::parse_zip_name;
use crate::{VsError, VsRules};

/// Why a branch may go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum CleanupReason {
    /// Its head is in every environment it goes to: all of them for a zip branch, all but the automatic ones (which CI
    /// feeds with zip branches) for a release branch.
    MergedEverywhere,
    /// A zip branch whose zips are in the archive of every environment.
    ArchivedEverywhere,
    /// It never got beyond the lowest environment: a zip branch that is not merged into a higher one and whose zips are
    /// neither staged nor archived there; a release branch that is merged into no environment at all.
    NeverPromoted,
    /// A zip branch whose zip is `outdated_after` or more generations behind the newest one.
    Outdated,
}

/// Whose branch it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum BranchKind {
    /// VaultSpeed's branch for one zip.
    Zip,
    /// A release branch (`feature/<DROP>`).
    Release,
}

/// A zip or release branch on origin, with what spring cleaning needs to know about it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct CleanupBranch {
    pub name: String,
    pub kind: BranchKind,
    pub head: CommitRef,
    /// The zips it stages.
    pub zips: Vec<String>,
    /// The fix versions of the tickets of its zips (a zip branch).
    pub fix_versions: Vec<String>,
    /// Environments whose branch contains its head.
    pub merged_into: Vec<String>,
    /// Environments whose archive has every zip of a zip branch.
    pub archived_in: Vec<String>,
    /// How many generations its zip is behind the newest one. `None`: not known (no newest zip, or the branch stages
    /// no zip), or its number is above the newest one's (a zip made by hand, or one for an older fix version).
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub behind: Option<u64>,
    /// Its head is in `main` or in an environment: deleting the branch loses no commit.
    pub contained: bool,
    /// Why it may go; empty: no reason found.
    pub reasons: Vec<CleanupReason>,
}

/// The newest generation: the highest zip number among the zips whose tickets carry the greatest fix version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct NewestZip {
    pub zip: String,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub number: u64,
    pub fix_version: String,
}

/// Every zip and release branch on origin, oldest head first, with the reasons it may go.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct CleanupReport {
    /// `None` when no zip has a ticket with a regular fix version (Jira could not tell): nothing is outdated then.
    pub newest: Option<NewestZip>,
    /// `[vaultspeed_release].outdated_after`.
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub outdated_after: u64,
    /// The environments on origin, lowest first.
    pub environments: Vec<String>,
    pub branches: Vec<CleanupBranch>,
}

fn origin(branch: &str) -> String {
    format!("origin/{branch}")
}

/// The newest generation in `status`: of the zips whose tickets carry the greatest regular fix version
/// (`<year>_DROP<n>`, by year and number; emergency drops do not count), the one with the highest number.
///
/// A higher zip number alone does not make a zip the newest: one made by hand has no ticket, and one generated for an
/// older fix version stays with that version.
pub fn newest_zip(status: &Status) -> Option<NewestZip> {
    let pattern = Regex::new(r"^(\d{4})_DROP(\d{1,2})$").expect("valid pattern");
    let order = |version: &str| -> Option<(u32, u32)> {
        let found = pattern.captures(version)?;
        Some((found[1].parse().ok()?, found[2].parse().ok()?))
    };
    status
        .zips
        .iter()
        .flat_map(|zip| {
            zip.tickets
                .iter()
                .flat_map(|ticket| &ticket.fix_versions)
                .filter_map(move |version| Some((order(version)?, zip.number, zip, version)))
        })
        .max_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)))
        .map(|(_, number, zip, version)| NewestZip {
            zip: zip.name.clone(),
            number,
            fix_version: version.clone(),
        })
}

/// Per branch under `prefix`: the environments (of `environments`, in that order) whose branch contains its head.
fn merged_into(
    vcs: &dyn Vcs,
    prefix: &str,
    environments: &[String],
) -> Result<BTreeMap<String, Vec<String>>, VsError> {
    let mut merged: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for env in environments {
        for branch in vcs.remote_branches_merged_into(prefix, &origin(env))? {
            merged.entry(branch).or_default().push(env.clone());
        }
    }
    Ok(merged)
}

/// What is known about the branches of one prefix.
struct Facts {
    merged: BTreeMap<String, Vec<String>>,
    in_main: BTreeSet<String>,
}

impl Facts {
    fn load(
        vcs: &dyn Vcs,
        rules: &VsRules,
        prefix: &str,
        environments: &[String],
    ) -> Result<Self, VsError> {
        Ok(Self {
            merged: merged_into(vcs, prefix, environments)?,
            in_main: vcs
                .remote_branches_merged_into(prefix, &origin(&rules.settings.main))?
                .into_iter()
                .collect(),
        })
    }

    fn merged_into(&self, branch: &str) -> Vec<String> {
        self.merged.get(branch).cloned().unwrap_or_default()
    }

    fn contained(&self, branch: &str) -> bool {
        self.merged.contains_key(branch) || self.in_main.contains(branch)
    }
}

/// What the reasons of a zip branch are measured against.
struct Scene<'a> {
    /// The environments on origin, lowest first.
    environments: &'a [String],
    /// Per environment: the zips in its archive.
    archives: BTreeMap<&'a str, BTreeSet<String>>,
    newest: Option<&'a NewestZip>,
    outdated_after: u64,
}

impl Scene<'_> {
    fn in_archive(&self, env: &str, zip: &str) -> bool {
        self.archives.get(env).is_some_and(|a| a.contains(zip))
    }

    /// The zip branch `branch`, which stages `zips`.
    fn zip_branch(&self, branch: RemoteBranch, zips: &[&ZipRow], facts: &Facts) -> CleanupBranch {
        let everywhere = |count: usize| count > 0 && count == self.environments.len();
        let merged_into = facts.merged_into(&branch.name);
        let archived_in: Vec<String> = self
            .environments
            .iter()
            .filter(|env| !zips.is_empty() && zips.iter().all(|z| self.in_archive(env, &z.name)))
            .cloned()
            .collect();
        let behind = self.newest.and_then(|newest| {
            let number = zips.iter().map(|z| z.number).max()?;
            newest.number.checked_sub(number)
        });
        let reached = |env: &String| {
            merged_into.contains(env)
                || zips.iter().any(|z| {
                    self.in_archive(env, &z.name)
                        || z.environments
                            .get(env)
                            .is_some_and(|e| e.staged || e.deployed.is_some())
                })
        };
        let upper = self.environments.get(1..).unwrap_or_default();
        let mut reasons = Vec::new();
        if everywhere(merged_into.len()) {
            reasons.push(CleanupReason::MergedEverywhere);
        }
        if everywhere(archived_in.len()) {
            reasons.push(CleanupReason::ArchivedEverywhere);
        }
        if !upper.is_empty() && !upper.iter().any(reached) {
            reasons.push(CleanupReason::NeverPromoted);
        }
        if behind.is_some_and(|behind| behind >= self.outdated_after) {
            reasons.push(CleanupReason::Outdated);
        }
        CleanupBranch {
            kind: BranchKind::Zip,
            head: CommitRef::from(&branch),
            zips: zips.iter().map(|z| z.name.clone()).collect(),
            fix_versions: zips
                .iter()
                .flat_map(|z| {
                    z.tickets
                        .iter()
                        .flat_map(|t| t.fix_versions.iter().cloned())
                })
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect(),
            contained: facts.contained(&branch.name),
            merged_into,
            archived_in,
            behind,
            reasons,
            name: branch.name,
        }
    }

    /// The release branch `release`, which goes to `targets` (the environments CI does not feed itself).
    fn release_branch(
        &self,
        release: &ReleaseState,
        rules: &VsRules,
        facts: &Facts,
    ) -> CleanupBranch {
        let s = &rules.settings;
        let merged_into = facts.merged_into(&release.branch);
        let mut targets = self
            .environments
            .iter()
            .filter(|env| !s.auto_environments.contains(env))
            .peekable();
        let mut reasons = Vec::new();
        if targets.peek().is_some() && targets.all(|env| merged_into.contains(env)) {
            reasons.push(CleanupReason::MergedEverywhere);
        }
        if !self.environments.is_empty() && merged_into.is_empty() {
            reasons.push(CleanupReason::NeverPromoted);
        }
        let drop = release
            .branch
            .strip_prefix(&s.release_prefix)
            .unwrap_or_default();
        CleanupBranch {
            name: release.branch.clone(),
            kind: BranchKind::Release,
            head: release.head.clone(),
            zips: release.zips.clone(),
            fix_versions: VsRules::fix_version(drop).into_iter().collect(),
            contained: facts.contained(&release.branch),
            merged_into,
            archived_in: Vec::new(),
            behind: None,
            reasons,
        }
    }
}

/// Every zip and release branch on origin with the reasons it may go, from the remote-tracking refs (fetch first)
/// and the `status` computed from the same refs.
///
/// # Errors
///
/// [`VsError::Git`] when a remote-tracking ref, its history or an archive cannot be read.
pub fn report(vcs: &dyn Vcs, rules: &VsRules, status: &Status) -> Result<CleanupReport, VsError> {
    let s = &rules.settings;
    let environments: Vec<String> = status.environments.iter().map(|e| e.name.clone()).collect();
    let newest = newest_zip(status);
    let mut scene = Scene {
        environments: &environments,
        archives: BTreeMap::new(),
        newest: newest.as_ref(),
        outdated_after: s.outdated_after,
    };
    for env in &environments {
        scene.archives.insert(
            env,
            vcs.files_at(&origin(env), &s.archive_dir)?
                .iter()
                .filter_map(|path| parse_zip_name(path).map(|(name, _, _)| name))
                .collect(),
        );
    }

    let mut staged_by: BTreeMap<&str, Vec<&ZipRow>> = BTreeMap::new();
    for zip in &status.zips {
        if let Some(branch) = &zip.branch {
            staged_by.entry(branch).or_default().push(zip);
        }
    }

    let mut branches = Vec::new();
    let facts = Facts::load(vcs, rules, &s.zip_prefix, &environments)?;
    for branch in vcs.remote_branches(&s.zip_prefix)? {
        let zips = staged_by
            .get(branch.name.as_str())
            .map(Vec::as_slice)
            .unwrap_or_default();
        branches.push(scene.zip_branch(branch, zips, &facts));
    }
    let facts = Facts::load(vcs, rules, &s.release_prefix, &environments)?;
    for release in &status.releases {
        branches.push(scene.release_branch(release, rules, &facts));
    }
    branches.sort_by(|a, b| {
        a.head
            .timestamp
            .cmp(&b.head.timestamp)
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(CleanupReport {
        outdated_after: s.outdated_after,
        environments: environments.clone(),
        newest,
        branches,
    })
}
