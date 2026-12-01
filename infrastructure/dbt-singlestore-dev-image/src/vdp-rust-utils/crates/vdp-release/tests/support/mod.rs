//! Real git repositories for the flow tests: a bare `origin`, a developer's clone that merges tickets into
//! `dev` with plain git, and the release manager's clone that the flows drive through `GitCli`.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

use tempfile::TempDir;
use vdp_git::{GitCli, Identity, Vcs};
use vdp_jira::{IssueTracker, JiraError, Ticket, Transition};
use vdp_release::{
    Analyser, Analysis, AnalysisKind, AnalysisRequest, BranchRules, Conflicts, Outcome, PatchFlow,
    PromoteOptions, Promoted, Promotion, ReleaseError, ReleaseFlow, ReleaseSettings,
};

/// Jira as a map from ticket key to fix versions.
#[derive(Debug, Default)]
pub(crate) struct FakeJira {
    fix_versions: Mutex<BTreeMap<String, Vec<String>>>,
}

impl FakeJira {
    pub(crate) fn set(&self, key: &str, fix_version: &str) {
        self.fix_versions
            .lock()
            .unwrap()
            .insert(key.to_owned(), vec![fix_version.to_owned()]);
    }
}

impl IssueTracker for FakeJira {
    fn ticket(&self, key: &str) -> Result<Ticket, JiraError> {
        let fix_versions = self
            .fix_versions
            .lock()
            .unwrap()
            .get(key)
            .cloned()
            .unwrap_or_default();
        Ok(Ticket {
            key: key.to_owned(),
            summary: format!("work of {key}"),
            status: "Done".into(),
            fix_versions,
            ..Ticket::default()
        })
    }

    fn transitions(&self, _key: &str) -> Result<Vec<Transition>, JiraError> {
        Ok(Vec::new())
    }

    fn transition(&self, _key: &str, _transition_id: &str) -> Result<(), JiraError> {
        Ok(())
    }
}

/// Runs plain git in `dir` (a test's own setup, outside the flows).
pub(crate) fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Developer")
        .env("GIT_AUTHOR_EMAIL", "person1@example.com")
        .env("GIT_COMMITTER_NAME", "Developer")
        .env("GIT_COMMITTER_EMAIL", "person1@example.com")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn configure(dir: &Path) {
    for (key, value) in [
        ("commit.gpgsign", "false"),
        ("tag.gpgsign", "false"),
        ("merge.conflictStyle", "merge"),
        ("rerere.enabled", "false"),
        ("core.autocrlf", "false"),
        ("pull.rebase", "false"),
    ] {
        git(dir, &["config", key, value]);
    }
}

/// Collects progress lines.
#[derive(Debug, Default)]
pub(crate) struct Log(RefCell<Vec<String>>);

impl Log {
    pub(crate) fn push(&self, line: &str) {
        self.0.borrow_mut().push(line.to_owned());
    }

    pub(crate) fn lines(&self) -> Vec<String> {
        self.0.borrow().clone()
    }

    pub(crate) fn contains(&self, text: &str) -> bool {
        self.0.borrow().iter().any(|line| line.contains(text))
    }
}

pub(crate) struct World {
    _dir: TempDir,
    pub(crate) origin: PathBuf,
    /// The developer's clone: tickets are merged into `dev` here.
    pub(crate) dev: PathBuf,
    /// The release manager's clone, driven by the flows.
    pub(crate) hub: PathBuf,
    pub(crate) git: GitCli,
    pub(crate) rules: BranchRules,
    pub(crate) jira: FakeJira,
}

impl World {
    /// `main` and `dev` at one initial commit (README.md, shared.txt).
    pub(crate) fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let origin = dir.path().join("origin.git");
        let dev = dir.path().join("dev");
        let hub = dir.path().join("hub");
        std::fs::create_dir_all(&origin).unwrap();
        git(
            &origin,
            &["init", "--quiet", "--bare", "--initial-branch=main"],
        );
        std::fs::create_dir_all(&dev).unwrap();
        git(&dev, &["init", "--quiet", "--initial-branch=main"]);
        configure(&dev);
        git(&dev, &["remote", "add", "origin", origin.to_str().unwrap()]);
        std::fs::write(dev.join("README.md"), "project\n").unwrap();
        std::fs::write(dev.join("shared.txt"), "base\n").unwrap();
        git(&dev, &["add", "--all"]);
        git(&dev, &["commit", "--quiet", "-m", "init"]);
        git(&dev, &["push", "--quiet", "origin", "main"]);
        git(&dev, &["checkout", "--quiet", "-b", "dev"]);
        git(&dev, &["push", "--quiet", "origin", "dev"]);
        git(
            dir.path(),
            &["clone", "--quiet", origin.to_str().unwrap(), "hub"],
        );
        configure(&hub);
        let rules = BranchRules::from_settings(&ReleaseSettings::default());
        let git = GitCli::new(&hub)
            .with_identity(Some(Identity {
                name: "Release Manager".into(),
                email: "person1@example.com".into(),
            }))
            .with_guard(rules.guard());
        Self {
            _dir: dir,
            origin,
            dev,
            hub,
            git,
            rules,
            jira: FakeJira::default(),
        }
    }

    /// Merges a feature branch of `ticket` into `dev` (`--no-ff`) that writes `file`, and pushes `dev`.
    pub(crate) fn merge_ticket(
        &self,
        ticket: &str,
        fix_version: &str,
        file: &str,
        content: &str,
    ) -> String {
        self.jira.set(ticket, fix_version);
        let feature = format!("feature/{ticket}-{}", file.replace(['.', '/'], "-"));
        git(&self.dev, &["checkout", "--quiet", "-B", &feature, "dev"]);
        let path = self.dev.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
        git(&self.dev, &["add", "--all"]);
        git(
            &self.dev,
            &[
                "commit",
                "--quiet",
                "-m",
                &format!("{ticket} work on {file}"),
            ],
        );
        git(&self.dev, &["checkout", "--quiet", "dev"]);
        git(
            &self.dev,
            &[
                "merge",
                "--quiet",
                "--no-ff",
                "-m",
                &format!("Merge branch '{feature}' into 'dev'"),
                &feature,
            ],
        );
        git(&self.dev, &["push", "--quiet", "origin", "dev"]);
        git(&self.dev, &["rev-parse", "HEAD"])
    }

    /// Commits `files` on `branch` of origin from the developer's clone (a change made there directly), and
    /// returns to `dev`.
    pub(crate) fn commit_on_origin(
        &self,
        branch: &str,
        files: &[(&str, &str)],
        message: &str,
    ) -> String {
        git(&self.dev, &["fetch", "--quiet", "origin"]);
        git(
            &self.dev,
            &[
                "checkout",
                "--quiet",
                "-B",
                "scratch",
                &format!("origin/{branch}"),
            ],
        );
        for (file, content) in files {
            let path = self.dev.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, content).unwrap();
        }
        git(&self.dev, &["add", "--all"]);
        git(&self.dev, &["commit", "--quiet", "-m", message]);
        git(
            &self.dev,
            &["push", "--quiet", "origin", &format!("scratch:{branch}")],
        );
        let head = git(&self.dev, &["rev-parse", "HEAD"]);
        git(&self.dev, &["checkout", "--quiet", "dev"]);
        head
    }

    /// A branch on origin at `rev` of the developer's clone.
    pub(crate) fn push_branch(&self, rev: &str, branch: &str) {
        git(
            &self.dev,
            &[
                "push",
                "--quiet",
                "--force",
                "origin",
                &format!("{rev}:refs/heads/{branch}"),
            ],
        );
    }

    pub(crate) fn analyser<'a>(
        &'a self,
        progress: &'a dyn Fn(vdp_release::Progress),
    ) -> Analyser<'a> {
        Analyser {
            vcs: &self.git,
            rules: &self.rules,
            tracker: Some(&self.jira),
            jira_base_url: "https://jira.example.com".into(),
            ticket_prefix: "INTEL".into(),
            excluded: Vec::new(),
            keep_empty: false,
            progress,
        }
    }

    /// Fetches, then analyses a release of `fix_version` against main.
    pub(crate) fn analyse_release(&self, fix_version: &str) -> Analysis {
        self.git.fetch_all().unwrap();
        self.analyser(&|_| {})
            .analyse(&AnalysisRequest {
                kind: AnalysisKind::Release,
                source: "origin/dev".into(),
                compare: "origin/main".into(),
                fix_version: fix_version.into(),
            })
            .unwrap()
    }

    /// Fetches, then analyses a patch of `release/<fix_version>`.
    pub(crate) fn analyse_patch(&self, fix_version: &str) -> Analysis {
        self.git.fetch_all().unwrap();
        self.analyser(&|_| {})
            .analyse(&AnalysisRequest {
                kind: AnalysisKind::Patch,
                source: "origin/dev".into(),
                compare: format!("origin/release/{fix_version}"),
                fix_version: fix_version.into(),
            })
            .unwrap()
    }

    pub(crate) fn release_flow<'a>(
        &'a self,
        log: &'a Log,
        conflicts: Conflicts<'a>,
    ) -> ReleaseFlow<'a> {
        ReleaseFlow {
            vcs: &self.git,
            rules: &self.rules,
            validate: None,
            confirm: &|_, _, _| true,
            progress: log_to(log),
            conflicts,
        }
    }

    pub(crate) fn patch_flow<'a>(&'a self, log: &'a Log) -> PatchFlow<'a> {
        PatchFlow {
            vcs: &self.git,
            rules: &self.rules,
            confirm: &|_, _, _| true,
            progress: log_to(log),
            conflicts: Conflicts::default(),
            changelog: options::changelog(),
        }
    }

    pub(crate) fn promotion<'a>(&'a self, log: &'a Log) -> Promotion<'a> {
        Promotion {
            vcs: &self.git,
            rules: &self.rules,
            progress: log_to(log),
            conflicts: Conflicts::default(),
        }
    }

    /// Cuts `release/<fix_version>` with the default selection and a changelog.
    pub(crate) fn cut(&self, fix_version: &str) -> Outcome {
        let analysis = self.analyse_release(fix_version);
        let log = Log::default();
        self.release_flow(&log, Conflicts::default())
            .run(
                &analysis,
                &analysis.default_selection(),
                &options::release(&format!("release/{fix_version}")),
            )
            .unwrap()
    }

    /// Promotes as detected, accepting a rollback and losses.
    pub(crate) fn promote(&self, fix_version: &str) -> Result<Promoted, ReleaseError> {
        let log = Log::default();
        let options = PromoteOptions {
            accept_rollback: true,
            accept_losses: true,
            ..PromoteOptions::default()
        };
        self.promotion(&log)
            .run(&format!("release/{fix_version}"), &options)
    }

    /// The tree of `rev` on origin.
    pub(crate) fn origin_tree(&self, rev: &str) -> String {
        git(&self.origin, &["rev-parse", &format!("{rev}^{{tree}}")])
    }

    /// The files of `rev` on origin.
    pub(crate) fn origin_files(&self, rev: &str) -> BTreeSet<String> {
        git(&self.origin, &["ls-tree", "-r", "--name-only", rev])
            .lines()
            .map(str::to_owned)
            .collect()
    }

    pub(crate) fn origin_head(&self, branch: &str) -> String {
        git(&self.origin, &["rev-parse", branch])
    }

    /// Every ref of the hub's clone with its target, HEAD, and the status: what a preview must not change.
    pub(crate) fn hub_snapshot(&self) -> String {
        format!(
            "{}\n{}\n{}",
            git(
                &self.hub,
                &["for-each-ref", "--format=%(refname) %(objectname)"]
            ),
            git(&self.hub, &["rev-parse", "HEAD"]),
            git(&self.hub, &["status", "--porcelain"])
        )
    }
}

fn log_to(log: &Log) -> &dyn Fn(&str) {
    // A closure that borrows the log for as long as the flow lives.
    Box::leak(Box::new(move |line: &str| log.push(line)))
}

/// Option values the tests use (one place to follow the options' shape).
pub(crate) mod options {
    use vdp_release::{
        ChangelogCommit, ExistingRelease, LocalBranch, Losses, PatchOptions, Prompt,
        ReleaseOptions, RunMode,
    };

    pub(crate) fn changelog() -> ChangelogCommit {
        ChangelogCommit::Write
    }

    pub(crate) fn release(branch: &str) -> ReleaseOptions {
        ReleaseOptions {
            branch: branch.into(),
            mode: RunMode::Apply,
            existing: ExistingRelease::Refuse,
            prompt: Prompt::Never,
            local: LocalBranch::Recreate,
            expect: None,
            losses: Losses::Refuse,
            changelog: ChangelogCommit::Write,
        }
    }

    pub(crate) fn release_preview(branch: &str) -> ReleaseOptions {
        ReleaseOptions {
            mode: RunMode::Preview,
            ..release(branch)
        }
    }

    /// A preview of recreating an existing branch.
    pub(crate) fn recreate_preview(branch: &str) -> ReleaseOptions {
        ReleaseOptions {
            existing: ExistingRelease::Recreate,
            ..release_preview(branch)
        }
    }

    pub(crate) fn patch() -> PatchOptions {
        PatchOptions {
            mode: RunMode::Apply,
            prompt: Prompt::Never,
        }
    }

    pub(crate) fn patch_preview() -> PatchOptions {
        PatchOptions {
            mode: RunMode::Preview,
            ..patch()
        }
    }
}
