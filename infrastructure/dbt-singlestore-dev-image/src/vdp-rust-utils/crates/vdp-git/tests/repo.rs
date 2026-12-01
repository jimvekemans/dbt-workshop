//! `GitCli` against throw-away repositories: git's machine-readable output through the parsers, and conflict
//! detection for merge, cherry-pick and revert.

use std::path::{Path, PathBuf};
use std::process::Command;

use tempfile::TempDir;
use vdp_git::{
    Applied, ApplyOptions, Choice, ConflictKind, ConflictPath, DiffEntry, Existing, FileChange,
    Follow, GitCli, GitError, Identity, OnConflict, Operation, PushMode, PushTarget, Strategy, Vcs,
    WriteGuard,
};

struct Repo {
    dir: TempDir,
    git: GitCli,
}

fn git_in(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Test Author")
        .env("GIT_AUTHOR_EMAIL", "author@example.com")
        .env("GIT_COMMITTER_NAME", "Test Author")
        .env("GIT_COMMITTER_EMAIL", "author@example.com")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

impl Repo {
    /// An empty repository on branch `main`, independent of the user's git configuration.
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        git_in(dir.path(), &["init", "--quiet", "--initial-branch=main"]);
        for (key, value) in [
            ("commit.gpgsign", "false"),
            ("merge.conflictStyle", "merge"),
            ("rerere.enabled", "false"),
            ("core.autocrlf", "false"),
            ("core.quotepath", "true"),
        ] {
            git_in(dir.path(), &["config", key, value]);
        }
        let git = GitCli::new(dir.path()).with_identity(Some(Identity {
            name: "Release Bot".into(),
            email: "bot@example.com".into(),
        }));
        Self { dir, git }
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.dir.path().join(relative)
    }

    fn write(&self, relative: &str, content: &str) {
        let path = self.path(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }

    fn remove(&self, relative: &str) {
        std::fs::remove_file(self.path(relative)).unwrap();
    }

    /// Stages everything and commits; returns the new commit.
    fn commit(&self, message: &str) -> String {
        git_in(self.dir.path(), &["add", "--all"]);
        git_in(self.dir.path(), &["commit", "--quiet", "-m", message]);
        self.git.rev_parse("HEAD").unwrap()
    }

    fn checkout_new(&self, branch: &str, start: &str) {
        git_in(
            self.dir.path(),
            &["checkout", "--quiet", "-b", branch, start],
        );
    }

    fn checkout(&self, branch: &str) {
        git_in(self.dir.path(), &["checkout", "--quiet", branch]);
    }
}

const PAUSE_STRICT: ApplyOptions = ApplyOptions {
    on_conflict: OnConflict::Pause,
    strategy: Strategy::Strict,
};

fn conflicted(applied: Applied) -> vdp_git::Conflict {
    match applied {
        Applied::Conflicted(conflict) => conflict,
        other => panic!("expected a conflict, got {other:?}"),
    }
}

fn path(path: &str, kind: ConflictKind) -> ConflictPath {
    ConflictPath {
        path: path.into(),
        kind,
    }
}

/// main: a.txt = base. feature: a.txt = feature. main moves on: a.txt = main.
fn diverged() -> (Repo, String) {
    let repo = Repo::new();
    repo.write("a.txt", "base\n");
    let base = repo.commit("base");
    repo.checkout_new("feature", &base);
    repo.write("a.txt", "feature\n");
    let feature = repo.commit("feature edits a.txt");
    repo.checkout("main");
    repo.write("a.txt", "main\n");
    repo.commit("main edits a.txt");
    (repo, feature)
}

#[test]
fn a_cherry_pick_of_a_change_to_the_same_lines_reports_one_content_conflict() {
    let (repo, feature) = diverged();

    let conflict = conflicted(repo.git.cherry_pick_with(&feature, PAUSE_STRICT).unwrap());

    assert_eq!(conflict.operation, Operation::CherryPick);
    assert_eq!(conflict.commit, feature);
    assert_eq!(conflict.paths, [path("a.txt", ConflictKind::Content)]);
    assert_eq!(
        repo.git.workspace_state().operation.as_deref(),
        Some("cherry-pick"),
        "the operation is left in progress for a decision"
    );
    repo.git.abort_op(Operation::CherryPick).unwrap();
    assert_eq!(repo.git.workspace_state().operation, None);
}

#[test]
fn a_revert_of_a_commit_that_later_work_built_on_reports_a_content_conflict() {
    let repo = Repo::new();
    repo.write("a.txt", "one\n");
    repo.commit("one");
    repo.write("a.txt", "two\n");
    let two = repo.commit("two");
    repo.write("a.txt", "three\n");
    repo.commit("three");

    let conflict = conflicted(repo.git.revert_with(&two, PAUSE_STRICT).unwrap());

    assert_eq!(conflict.operation, Operation::Revert);
    assert_eq!(conflict.commit, two);
    assert_eq!(conflict.paths, [path("a.txt", ConflictKind::Content)]);
    repo.git.abort_op(Operation::Revert).unwrap();
}

#[test]
fn a_merge_lists_every_conflicting_path_with_its_kind_sorted_by_path() {
    let repo = Repo::new();
    repo.write("content.txt", "base\n");
    repo.write("branch-deletes.txt", "base\n");
    repo.write("change-deletes.txt", "base\n");
    repo.write("untouched.txt", "base\n");
    let base = repo.commit("base");

    repo.checkout_new("feature", &base);
    repo.write("content.txt", "feature\n");
    repo.write("branch-deletes.txt", "feature\n");
    repo.remove("change-deletes.txt");
    repo.write("both added/naïve file.txt", "feature\n");
    let feature = repo.commit("feature");

    repo.checkout("main");
    repo.write("content.txt", "main\n");
    repo.remove("branch-deletes.txt");
    repo.write("change-deletes.txt", "main\n");
    repo.write("both added/naïve file.txt", "main\n");
    repo.commit("main");

    let conflict = conflicted(
        repo.git
            .merge_with(&feature, "Merge feature", PAUSE_STRICT)
            .unwrap(),
    );

    assert_eq!(conflict.operation, Operation::Merge);
    assert_eq!(conflict.commit, feature);
    assert_eq!(
        conflict.paths,
        [
            path("both added/naïve file.txt", ConflictKind::BothAdded),
            path("branch-deletes.txt", ConflictKind::BranchDeleted),
            path("change-deletes.txt", ConflictKind::ChangeDeletes),
            path("content.txt", ConflictKind::Content),
        ]
    );
    assert_eq!(
        repo.git.workspace_state().operation.as_deref(),
        Some("merge")
    );
    repo.git.abort_op(Operation::Merge).unwrap();
}

#[test]
fn a_change_that_applies_cleanly_is_committed_without_a_conflict() {
    let (repo, _feature) = diverged();
    repo.checkout_new("elsewhere", "main");
    repo.write("other.txt", "x\n");
    let other = repo.commit("other");
    repo.checkout("main");

    let applied = repo.git.cherry_pick_with(&other, PAUSE_STRICT).unwrap();

    assert_eq!(applied, Applied::Committed);
    assert_eq!(repo.git.workspace_state().operation, None);
}

#[test]
fn the_default_conflict_handling_resolves_for_the_change_and_names_the_paths() {
    let (repo, feature) = diverged();

    let applied = repo
        .git
        .cherry_pick_with(
            &feature,
            ApplyOptions {
                on_conflict: OnConflict::Theirs,
                strategy: Strategy::Strict,
            },
        )
        .unwrap();

    assert_eq!(applied, Applied::Resolved(vec!["a.txt".into()]));
    assert_eq!(
        std::fs::read_to_string(repo.path("a.txt")).unwrap(),
        "feature\n"
    );
}

#[test]
fn conflict_versions_show_base_branch_and_change() {
    let (repo, feature) = diverged();
    conflicted(repo.git.cherry_pick_with(&feature, PAUSE_STRICT).unwrap());

    let versions = repo.git.conflict_versions("a.txt", 1024).unwrap();

    assert_eq!(versions.base.as_deref(), Some("base\n"));
    assert_eq!(versions.branch.as_deref(), Some("main\n"));
    assert_eq!(versions.change.as_deref(), Some("feature\n"));
    repo.git.abort_op(Operation::CherryPick).unwrap();
}

fn entry(
    status: char,
    path: &str,
    old_path: Option<&str>,
    additions: Option<u64>,
    deletions: Option<u64>,
) -> DiffEntry {
    DiffEntry {
        status,
        path: path.into(),
        old_path: old_path.map(str::to_owned),
        additions,
        deletions,
    }
}

#[test]
fn diff_files_reads_real_git_output_with_renames_binaries_spaces_and_unicode() {
    let repo = Repo::new();
    repo.write("keep.sql", "one\ntwo\nthree\n");
    repo.write("old name.sql", "select 1\nfrom t\nwhere x\nand y\nand z\n");
    repo.write("gone.sql", "bye\n");
    std::fs::write(repo.path("blob.bin"), [0u8, 1, 2, 3]).unwrap();
    let before = repo.commit("before");

    repo.write("keep.sql", "one\nTWO\nthree\nfour\n");
    std::fs::rename(repo.path("old name.sql"), repo.path("new nämé.sql")).unwrap();
    repo.remove("gone.sql");
    repo.write("dir/ünï code.sql", "a\nb\n");
    std::fs::write(repo.path("blob.bin"), [0u8, 9, 9, 9, 9]).unwrap();
    let after = repo.commit("after");

    let mut entries = repo.git.diff_files(&before, &after).unwrap();
    entries.sort_by(|a, b| a.path.cmp(&b.path));

    assert_eq!(
        entries,
        [
            entry('M', "blob.bin", None, None, None),
            entry('A', "dir/ünï code.sql", None, Some(2), Some(0)),
            entry('D', "gone.sql", None, Some(0), Some(1)),
            entry('M', "keep.sql", None, Some(2), Some(1)),
            entry('R', "new nämé.sql", Some("old name.sql"), Some(0), Some(0)),
        ]
    );
}

#[test]
fn log_and_recent_read_real_git_output_including_a_merge_commit() {
    let repo = Repo::new();
    repo.write("a.txt", "base\n");
    let base = repo.commit("base\n\nwith a body, ünïcode ✓");
    repo.checkout_new("feature", &base);
    repo.write("f.txt", "f\n");
    let feature = repo.commit("feature work");
    repo.checkout("main");
    repo.write("m.txt", "m\n");
    let main = repo.commit("main work");
    let applied = repo
        .git
        .merge_with(&feature, "Merge branch 'feature/INTEL-1'", PAUSE_STRICT)
        .unwrap();
    assert_eq!(applied, Applied::Committed);
    let merge = repo.git.rev_parse("HEAD").unwrap();

    let log = repo.git.log(&base, "HEAD", Follow::AllParents).unwrap();
    let hashes: Vec<&str> = log.iter().map(|c| c.hash.as_str()).collect();
    assert_eq!(hashes.len(), 3);
    assert_eq!(
        hashes.last(),
        Some(&merge.as_str()),
        "oldest first, merge last"
    );
    assert!(hashes.contains(&feature.as_str()) && hashes.contains(&main.as_str()));
    let merge_commit = log.last().unwrap();
    assert!(merge_commit.is_merge());
    assert_eq!(merge_commit.parents, [main.clone(), feature.clone()]);
    assert_eq!(merge_commit.subject(), "Merge branch 'feature/INTEL-1'");
    assert_eq!(merge_commit.author, "Release Bot");

    let first_parent = repo.git.log(&base, "HEAD", Follow::FirstParent).unwrap();
    assert_eq!(
        first_parent
            .iter()
            .map(|c| c.hash.clone())
            .collect::<Vec<_>>(),
        [main.clone(), merge.clone()]
    );

    let recent = repo.git.recent("HEAD", 10, Follow::FirstParent).unwrap();
    assert_eq!(recent.len(), 3, "merge, main work, base");
    assert_eq!(
        recent.last().unwrap().message,
        "base\n\nwith a body, ünïcode ✓"
    );
    assert_eq!(recent.last().unwrap().author, "Test Author");

    assert_eq!(
        repo.git
            .log(&merge, &merge, Follow::AllParents)
            .unwrap()
            .len(),
        0
    );
}

#[test]
fn commits_touching_pairs_each_commit_with_its_files_from_real_git_output() {
    let repo = Repo::new();
    repo.write("a.txt", "base\n");
    let base = repo.commit("base");
    repo.write("dir with space/one.sql", "1\n");
    repo.write("a.txt", "changed\n");
    let first = repo.commit("first");
    repo.remove("dir with space/one.sql");
    repo.write("two.sql", "2\n");
    let second = repo.commit("second");

    let touched = repo.git.commits_touching(&base, "HEAD").unwrap();

    assert_eq!(touched.len(), 2);
    assert_eq!(touched[0].commit.hash, first);
    let files = |i: usize| -> Vec<(char, &str)> {
        touched[i]
            .files
            .iter()
            .map(|f| (f.status, f.path.as_str()))
            .collect()
    };
    assert_eq!(files(0), [('M', "a.txt"), ('A', "dir with space/one.sql")]);
    assert_eq!(touched[1].commit.hash, second);
    assert_eq!(
        files(1),
        [('D', "dir with space/one.sql"), ('A', "two.sql")]
    );
}

/// A work tree cloned from a bare `origin` that has `main`, `zip/a` (merged into `main`) and `zip/b` (not merged).
fn with_origin() -> (TempDir, GitCli) {
    let root = tempfile::tempdir().unwrap();
    let origin = root.path().join("origin.git");
    let seed = root.path().join("seed");
    std::fs::create_dir_all(&seed).unwrap();
    git_in(&seed, &["init", "--quiet", "--initial-branch=main"]);
    git_in(&seed, &["config", "commit.gpgsign", "false"]);
    let commit = |file: &str, message: &str| {
        std::fs::write(seed.join(file), message).unwrap();
        git_in(&seed, &["add", "--all"]);
        git_in(&seed, &["commit", "--quiet", "-m", message]);
    };
    commit("skeleton", "skeleton");
    git_in(&seed, &["checkout", "--quiet", "-b", "zip/a"]);
    commit("a", "zip a");
    git_in(&seed, &["checkout", "--quiet", "main"]);
    git_in(
        &seed,
        &["merge", "--quiet", "--no-ff", "-m", "merge a", "zip/a"],
    );
    git_in(&seed, &["checkout", "--quiet", "-b", "zip/b"]);
    commit("b", "zip b");
    // The bare clone takes over HEAD, and a remote refuses to delete its current branch.
    git_in(&seed, &["checkout", "--quiet", "main"]);
    git_in(
        root.path(),
        &["clone", "--quiet", "--bare", "seed", "origin.git"],
    );
    let work = root.path().join("work");
    git_in(
        root.path(),
        &["clone", "--quiet", origin.to_str().unwrap(), "work"],
    );
    (root, GitCli::new(&work))
}

#[test]
fn a_remote_branch_is_deleted_only_when_the_guard_names_it_and_the_lease_holds() {
    let (_root, git) = with_origin();
    let head = git.remote_head("zip/b").unwrap().unwrap();

    // The default guard deletes nothing; a guard that names other branches does not either.
    assert!(matches!(
        git.delete_remote_branch("zip/b", &head),
        Err(vdp_git::GitError::Guard(_))
    ));
    let guarded = |deletable: &[&str], protected: &[&str]| {
        git.clone().with_guard(vdp_git::WriteGuard {
            protected: protected.iter().map(ToString::to_string).collect(),
            writable: Vec::new(),
            deletable: deletable.iter().map(ToString::to_string).collect(),
        })
    };
    assert!(matches!(
        guarded(&["feature/"], &[]).delete_remote_branch("zip/b", &head),
        Err(vdp_git::GitError::Guard(_))
    ));
    assert!(matches!(
        guarded(&["main"], &["main"]).delete_remote_branch("main", &head),
        Err(vdp_git::GitError::Guard(_))
    ));

    // The lease: origin must still have the branch where the caller saw it.
    let git = guarded(&["zip/"], &[]);
    let elsewhere = git.remote_head("main").unwrap().unwrap();
    assert!(matches!(
        git.delete_remote_branch("zip/b", &elsewhere),
        Err(vdp_git::GitError::Push {
            rejection: vdp_git::PushRejection::StaleLease,
            ..
        })
    ));
    assert_eq!(git.remote_head("zip/b").unwrap().as_deref(), Some(&*head));

    git.delete_remote_branch("zip/b", &head).unwrap();
    assert_eq!(git.remote_head("zip/b").unwrap(), None);
    git.fetch_all().unwrap();
    let left: Vec<String> = git
        .remote_branches("zip/")
        .unwrap()
        .into_iter()
        .map(|b| b.name)
        .collect();
    assert_eq!(left, ["zip/a"]);
    // The commit is still in this clone: the branch can be put back.
    assert_eq!(git.rev_parse(&head).unwrap(), head);
}

#[test]
fn merged_remote_branches_are_listed_in_one_call() {
    let (_root, git) = with_origin();
    assert_eq!(
        git.remote_branches_merged_into("zip/", "origin/main")
            .unwrap(),
        ["zip/a"]
    );
    assert_eq!(
        git.remote_branches_merged_into("zip/", "origin/zip/b")
            .unwrap(),
        ["zip/a", "zip/b"]
    );
    assert!(
        git.remote_branches_merged_into("nothing/", "origin/main")
            .unwrap()
            .is_empty()
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Values from a browser reach git: they must never be read as options, globs or quoted names.

/// A file outside the work tree that a command must leave alone.
fn victim(root: &TempDir) -> PathBuf {
    let path = root.path().join("victim.txt");
    std::fs::write(&path, "keep me\n").unwrap();
    path
}

fn is_guard<T>(result: Result<T, GitError>) -> bool {
    result.is_err_and(|error| matches!(error, GitError::Guard(_)))
}

#[test]
fn a_revision_that_looks_like_an_option_is_refused_before_git_sees_it() {
    let repo = Repo::new();
    repo.write("a.txt", "a\n");
    repo.commit("a");
    let outside = tempfile::tempdir().unwrap();
    let file = victim(&outside);
    let output = format!("--output={}", file.display());

    assert!(is_guard(repo.git.commit(&output)));
    assert!(is_guard(repo.git.diff_files(&output, "HEAD")));
    assert!(is_guard(repo.git.diff_files("HEAD", &output)));
    assert!(is_guard(repo.git.log(&output, "HEAD", Follow::AllParents)));
    assert!(is_guard(repo.git.recent(&output, 5, Follow::AllParents)));
    assert!(is_guard(repo.git.commits_touching(&output, "HEAD")));
    assert!(is_guard(repo.git.path_log(&output, "HEAD", ".")));
    assert!(is_guard(repo.git.touching(&output, "HEAD", "a.txt")));
    assert!(is_guard(repo.git.merge_tree(&output, "HEAD")));
    assert!(is_guard(repo.git.files_at(&output, ".")));
    assert!(is_guard(repo.git.cherry(&output, "HEAD")));
    assert!(is_guard(repo.git.merge_base(&output, "HEAD")));
    assert!(is_guard(repo.git.is_ancestor(&output, "HEAD")));
    assert!(is_guard(repo.git.rev_parse(&output)));
    assert!(is_guard(repo.git.show_file(&output, "a.txt")));
    assert!(is_guard(repo.git.show_bytes(&output, "a.txt")));
    assert!(is_guard(repo.git.blob_id(&output, "a.txt")));
    assert!(is_guard(repo.git.reset_hard(&output)));
    assert!(is_guard(repo.git.detach_at(&output)));
    assert!(is_guard(repo.git.rebase_onto(&output, "HEAD")));
    assert!(is_guard(repo.git.merge_no_ff(&output, "m")));
    assert!(is_guard(repo.git.cherry_pick(&output)));
    assert!(is_guard(repo.git.revert(&output)));
    assert!(is_guard(repo.git.create_branch(
        &output,
        "HEAD",
        Existing::Refuse
    )));
    assert!(is_guard(repo.git.create_branch(
        "release/x",
        &output,
        Existing::Refuse
    )));
    assert!(is_guard(repo.git.checkout(&output)));
    assert!(is_guard(repo.git.checkout_reset("release/x", &output)));
    assert!(is_guard(repo.git.push(&output, PushMode::Normal)));
    assert!(
        is_guard(repo.git.rev_parse("")),
        "an empty revision is refused too"
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "keep me\n");

    // `--no-index` would turn the diff into one of two arbitrary files and return the first in the error.
    let leaked = repo
        .git
        .diff_text("--no-index", &file.display().to_string(), "/dev/null");
    assert!(matches!(leaked, Err(GitError::Guard(_))), "{leaked:?}");

    let clone = GitCli::new(&outside.path().join("clone"));
    let marker = outside.path().join("ran");
    let upload = format!("--upload-pack=touch {}", marker.display());
    assert!(is_guard(clone.clone_from(&upload)));
    assert!(is_guard(clone.clone_from("")));
    assert!(!marker.exists());
}

#[test]
fn a_path_with_glob_characters_names_that_one_file() {
    let repo = Repo::new();
    repo.write("a.sql", "a\n");
    repo.write("models/b.sql", "b\n");
    repo.write("*", "star\n");
    repo.write("models/*", "star\n");
    let base = repo.commit("base");
    repo.write("models/b.sql", "b2\n");
    repo.commit("b changes");

    assert_eq!(
        repo.git.touching(&base, "HEAD", "models/*").unwrap(),
        Vec::<String>::new()
    );
    repo.git.resolve_path("models/*", Choice::Delete).unwrap();
    repo.git.resolve_path("*", Choice::Delete).unwrap();

    let tracked = git_in(repo.dir.path(), &["ls-files"]);
    assert_eq!(
        tracked, "a.sql\nmodels/b.sql\n",
        "only the files literally named * are gone"
    );
}

#[test]
fn commits_never_write_inside_git_or_through_a_symbolic_link() {
    let repo = Repo::new();
    repo.write("a.txt", "a\n");
    repo.commit("a");
    let config = std::fs::read_to_string(repo.path(".git/config")).unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(outside.path(), repo.path("link")).unwrap();
    std::os::unix::fs::symlink(outside.path().join("target.txt"), repo.path("file-link")).unwrap();

    for path in [
        ".git/config",
        ".GIT/config",
        "sub/.git/config",
        "link/x.txt",
        "file-link",
        "",
    ] {
        let files = [(path.to_owned(), "[core]\n\tbare = true\n".to_owned())];
        assert!(
            is_guard(repo.git.commit_files(&files, "m")),
            "commit_files {path:?}"
        );
        let changes = [FileChange {
            path: path.to_owned(),
            content: Some(b"x".to_vec()),
        }];
        assert!(
            is_guard(repo.git.commit_changes(&changes, "m")),
            "commit_changes {path:?}"
        );
    }
    let deletion = [FileChange {
        path: "link/x.txt".into(),
        content: None,
    }];
    std::fs::write(outside.path().join("x.txt"), "outside\n").unwrap();
    assert!(is_guard(repo.git.commit_changes(&deletion, "m")));

    assert_eq!(
        std::fs::read_to_string(repo.path(".git/config")).unwrap(),
        config
    );
    assert_eq!(
        std::fs::read_dir(outside.path()).unwrap().count(),
        1,
        "only x.txt, which was not deleted"
    );
}

#[test]
fn a_message_or_author_with_separator_bytes_cannot_forge_or_break_a_log() {
    let repo = Repo::new();
    repo.write("dir/a.txt", "a\n");
    let base = repo.commit("base");
    repo.write("dir/a.txt", "b\n");
    let forged_hash = "0123456789abcdef0123456789abcdef01234567";
    let message = format!(
        "real subject\u{1e}{forged_hash}\u{1f}\u{1f}Forger\u{1f}0\u{1f}forged\u{1e}\nbody \u{1f} \0"
    );
    let message = message.trim_end_matches('\0');
    git_in(repo.dir.path(), &["add", "--all"]);
    git_in(
        repo.dir.path(),
        &[
            "commit",
            "--quiet",
            "--author=Eve\u{1f}Mallory <eve@example.com>",
            "-m",
            message,
        ],
    );
    let head = repo.git.rev_parse("HEAD").unwrap();

    let log = repo.git.log(&base, "HEAD", Follow::AllParents).unwrap();
    assert_eq!(log.len(), 1, "{log:?}");
    assert_eq!(log[0].hash, head);
    assert_eq!(log[0].author, "Eve\u{1f}Mallory");
    assert_eq!(log[0].message, message.trim_end());
    assert_eq!(repo.git.commit("HEAD").unwrap(), log[0]);
    assert_eq!(
        repo.git
            .recent("HEAD", 5, Follow::FirstParent)
            .unwrap()
            .len(),
        2
    );

    let touched = repo.git.commits_touching(&base, "HEAD").unwrap();
    assert_eq!(touched.len(), 1);
    assert_eq!(touched[0].commit, log[0]);
    assert_eq!(touched[0].files[0].path, "dir/a.txt");
    let by_path = repo.git.path_log(&base, "HEAD", "dir").unwrap();
    assert_eq!(by_path.len(), 1);
    assert_eq!(by_path[0].commit, log[0]);
}

#[test]
fn paths_with_accents_spaces_and_quotes_come_back_as_they_are() {
    let repo = Repo::new();
    let name = "models/modèle é \"q\".sql";
    repo.write(name, "base\n");
    let base = repo.commit("base");
    repo.checkout_new("feature", &base);
    repo.write(name, "feature\n");
    let feature = repo.commit("feature");
    repo.checkout("main");
    repo.write(name, "main\n");
    repo.commit("main");

    assert_eq!(repo.git.files_at("HEAD", "models").unwrap(), [name]);
    assert_eq!(repo.git.files_at("HEAD", "models/").unwrap(), [name]);
    let touched = repo.git.commits_touching(&base, "HEAD").unwrap();
    assert_eq!(touched[0].files[0].path, name);
    let by_path = repo.git.path_log(&base, "HEAD", "models").unwrap();
    assert_eq!(by_path[0].files[0].path, name);
    let merged = repo.git.merge_tree("HEAD", &feature).unwrap();
    assert_eq!(merged.conflicts, [name]);
    assert_eq!(repo.git.touching(&base, "HEAD", name).unwrap().len(), 1);

    repo.write(name, "dirty\n");
    assert_eq!(repo.git.workspace_state().dirty, [name]);
}

#[test]
fn a_tag_named_like_the_branch_does_not_change_the_name_the_guard_checks() {
    let repo = Repo::new();
    repo.write("a.txt", "a\n");
    repo.commit("a");
    git_in(repo.dir.path(), &["branch", "release/x"]);
    git_in(
        repo.dir.path(),
        &["update-ref", "refs/tags/release/x", "HEAD"],
    );
    git_in(
        repo.dir.path(),
        &["checkout", "--quiet", "refs/heads/release/x"],
    );
    git_in(
        repo.dir.path(),
        &["symbolic-ref", "HEAD", "refs/heads/release/x"],
    );
    let git = repo.git.clone().with_guard(WriteGuard {
        protected: vec!["dev".into()],
        writable: vec!["release/".into()],
        deletable: Vec::new(),
    });

    assert_eq!(git.current_branch().unwrap().as_deref(), Some("release/x"));
    assert!(
        git.commit_files(&[("b.txt".into(), "b\n".into())], "b")
            .unwrap()
            .is_some()
    );
    git.repair("HEAD").unwrap();
    assert!(!git.branch_exists("release/x").unwrap());
    assert_eq!(git.workspace_state().local_branches, Vec::<String>::new());
}

#[test]
fn a_branch_written_with_a_remote_or_ref_prefix_is_refused() {
    let repo = Repo::new();
    repo.write("a.txt", "a\n");
    repo.commit("a");
    let git = repo.git.clone().with_guard(WriteGuard {
        protected: vec!["dev".into()],
        writable: vec!["release/".into()],
        deletable: Vec::new(),
    });

    for name in [
        "origin/release/y",
        "refs/heads/release/y",
        "origin/dev",
        "refs/heads/dev",
        "dev",
    ] {
        assert!(is_guard(git.checkout_reset(name, "HEAD")), "{name}");
        assert!(
            is_guard(git.create_branch(name, "HEAD", Existing::Replace)),
            "{name}"
        );
        assert!(is_guard(git.checkout(name)), "{name}");
        assert!(is_guard(git.push(name, PushMode::Expect(None))), "{name}");
    }
    let heads = git_in(
        repo.dir.path(),
        &["for-each-ref", "--format=%(refname)", "refs/heads"],
    );
    assert_eq!(heads, "refs/heads/main\n");
}

#[test]
fn a_file_operation_that_fails_names_the_path() {
    use std::os::unix::fs::PermissionsExt as _;
    let repo = Repo::new();
    repo.write("ro/keep.txt", "a\n");
    repo.commit("a");
    std::fs::set_permissions(repo.path("ro"), std::fs::Permissions::from_mode(0o555)).unwrap();
    if std::fs::write(repo.path("ro/probe"), "x").is_ok() {
        return; // root ignores permissions: nothing to test here
    }

    let error = repo
        .git
        .commit_files(&[("ro/new.sql".into(), "x\n".into())], "m")
        .unwrap_err();
    std::fs::set_permissions(repo.path("ro"), std::fs::Permissions::from_mode(0o755)).unwrap();

    assert!(error.to_string().contains("ro/new.sql"), "{error}");
}

#[test]
fn reading_a_file_tells_a_missing_file_from_a_bad_revision_and_from_binary_content() {
    let repo = Repo::new();
    repo.write("a.txt", "a\n");
    std::fs::write(repo.path("latin1.txt"), b"caf\xe9\n").unwrap();
    repo.commit("a");

    assert_eq!(
        repo.git.show_file("HEAD", "a.txt").unwrap().as_deref(),
        Some("a\n")
    );
    assert_eq!(repo.git.show_file("HEAD", "missing.txt").unwrap(), None);
    assert_eq!(repo.git.show_bytes("HEAD", "missing.txt").unwrap(), None);
    assert_eq!(repo.git.blob_id("HEAD", "missing.txt").unwrap(), None);

    let error = repo.git.show_file("HEAD", "latin1.txt").unwrap_err();
    assert!(error.to_string().contains("latin1.txt"), "{error}");
    assert_eq!(
        repo.git
            .show_bytes("HEAD", "latin1.txt")
            .unwrap()
            .as_deref(),
        Some(&b"caf\xe9\n"[..])
    );

    assert!(repo.git.show_file("no-such-revision", "a.txt").is_err());
    assert!(repo.git.show_bytes("no-such-revision", "a.txt").is_err());
    assert!(repo.git.blob_id("no-such-revision", "a.txt").is_err());
}

#[test]
fn a_conflict_version_cut_inside_a_character_stays_text() {
    let repo = Repo::new();
    repo.write("t.txt", "base\n");
    let base = repo.commit("base");
    repo.checkout_new("feature", &base);
    repo.write("t.txt", "aé feature\n");
    let feature = repo.commit("feature");
    repo.checkout("main");
    repo.write("t.txt", "main\n");
    repo.commit("main");
    conflicted(repo.git.cherry_pick_with(&feature, PAUSE_STRICT).unwrap());

    let versions = repo.git.conflict_versions("t.txt", 2).unwrap();

    assert!(!versions.binary);
    assert!(versions.truncated);
    assert_eq!(versions.change.as_deref(), Some("a"));
    assert_eq!(versions.branch.as_deref(), Some("ma"));
    repo.git.abort_op(Operation::CherryPick).unwrap();
}

#[test]
fn repair_finds_the_index_lock_of_a_linked_worktree() {
    let repo = Repo::new();
    repo.write("a.txt", "a\n");
    repo.commit("a");
    // Repair deletes every local branch: none may be checked out in the main work tree.
    git_in(repo.dir.path(), &["checkout", "--quiet", "--detach"]);
    let place = tempfile::tempdir().unwrap();
    let tree = place.path().join("tree");
    git_in(
        repo.dir.path(),
        &[
            "worktree",
            "add",
            "--quiet",
            "--detach",
            tree.to_str().unwrap(),
            "HEAD",
        ],
    );
    let lock = git_in(
        &tree,
        &[
            "rev-parse",
            "--path-format=absolute",
            "--git-path",
            "index.lock",
        ],
    );
    let lock = PathBuf::from(lock.trim());
    std::fs::write(&lock, "").unwrap();
    let git = GitCli::new(&tree);
    assert!(git.workspace_state().index_lock);

    git.repair("HEAD").unwrap();

    assert!(!lock.exists());
}

/// Accepts one HTTP request, answers `reply`, and returns the request's head.
fn one_request(reply: String) -> (u16, std::thread::JoinHandle<String>) {
    use std::io::{Read as _, Write as _};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut head = Vec::new();
        let mut byte = [0u8; 1];
        while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap() == 1 {
            head.push(byte[0]);
        }
        stream.write_all(reply.as_bytes()).unwrap();
        String::from_utf8_lossy(&head).into_owned()
    });
    (port, handle)
}

#[test]
fn a_push_token_goes_to_the_push_url_and_not_to_a_redirect_target() {
    use base64::Engine as _;
    let repo = Repo::new();
    repo.write("a.txt", "a\n");
    repo.commit("a");
    git_in(repo.dir.path(), &["branch", "release/x"]);
    let not_found = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    let (other, elsewhere) = one_request(not_found.to_owned());
    let (port, request) = one_request(format!(
        "HTTP/1.1 302 Found\r\nLocation: http://localhost:{other}/elsewhere.git/info/refs?service=git-receive-pack\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    ));
    let git = repo.git.clone().with_push_target(PushTarget::Url {
        url: format!("http://127.0.0.1:{port}/group/project.git"),
        token: "s3cret-token".into(),
    });

    let result = git.push("release/x", PushMode::Expect(None));

    assert!(matches!(result, Err(GitError::Push { .. })), "{result:?}");
    let basic = base64::engine::general_purpose::STANDARD.encode("oauth2:s3cret-token");
    let request = request.join().unwrap();
    assert!(
        request.contains(&format!("Authorization: Basic {basic}")),
        "{request}"
    );
    let elsewhere = elsewhere.join().unwrap();
    assert!(elsewhere.starts_with("GET /elsewhere.git"), "{elsewhere}");
    assert!(!elsewhere.contains("Authorization"), "{elsewhere}");
    assert!(!format!("{result:?}").contains("s3cret"));
}

#[test]
fn git_returns_when_it_exits_even_if_a_helper_it_started_keeps_its_output_open() {
    use std::os::unix::fs::PermissionsExt as _;
    let repo = Repo::new();
    let place = tempfile::tempdir().unwrap();
    let ssh = place.path().join("fake-ssh");
    let marker = place.path().join("ssh-ran");
    std::fs::write(
        &ssh,
        format!(
            "#!/bin/sh\ntouch '{}'\nsleep 15 >/dev/null &\nexit 1\n",
            marker.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&ssh, std::fs::Permissions::from_mode(0o755)).unwrap();
    git_in(
        repo.dir.path(),
        &["config", "core.sshCommand", ssh.to_str().unwrap()],
    );
    git_in(
        repo.dir.path(),
        &["remote", "add", "origin", "ssh://git.example.com/repo.git"],
    );
    let git = repo
        .git
        .clone()
        .with_timeout(Some(std::time::Duration::from_mins(1)));

    let started = std::time::Instant::now();
    let result = git.fetch();

    assert!(
        matches!(result, Err(GitError::Command { .. })),
        "{result:?}"
    );
    assert!(marker.exists(), "the configured core.sshCommand is used");
    assert!(started.elapsed().as_secs() < 10, "{:?}", started.elapsed());
}
