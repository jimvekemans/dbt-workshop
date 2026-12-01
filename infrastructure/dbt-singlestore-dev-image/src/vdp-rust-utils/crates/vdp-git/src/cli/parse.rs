//! Parsers for `git log` and `git diff` machine-readable outputs.

use crate::{ChangedPath, Commit, DiffEntry, GitError, PathCommit};

/// Separates the fields of a `for-each-ref` line (a ref name cannot contain it, and a subject is the last field).
pub(super) const FIELD: char = '\u{1f}';
/// `git log -z` with this format ends every field and every commit with a NUL, which neither an author nor a
/// commit message can contain: no message can end a record early or start a forged one.
pub(super) const FORMAT: &str = "--format=%H%x00%P%x00%an%x00%ct%x00%B";

/// The commits of `git log -z FORMAT` (`command`, for errors).
pub(super) fn parse_log(command: &str, text: &str) -> Result<Vec<Commit>, GitError> {
    Ok(parse_commits(command, text)?
        .into_iter()
        .map(|entry| entry.commit)
        .collect())
}

/// The commits of `git log -z --name-status FORMAT`, each with the files it changed (renames and copies under
/// their new path).
pub(super) fn parse_commits(command: &str, text: &str) -> Result<Vec<PathCommit>, GitError> {
    let unexpected = |detail: String| GitError::Parse {
        command: command.to_owned(),
        detail,
    };
    let mut tokens = text.split('\0');
    let mut out: Vec<PathCommit> = Vec::new();
    while let Some(token) = tokens.next() {
        // A commit's file list starts on a new line.
        let token = token.trim_start_matches('\n');
        if token.is_empty() {
            continue;
        }
        if is_commit_id(token) {
            let mut field = |name: &str| {
                tokens
                    .next()
                    .ok_or_else(|| unexpected(format!("commit {token} ends before its {name}")))
            };
            let parents = field("parents")?;
            let author = field("author")?;
            let time = field("time")?;
            let message = field("message")?;
            let timestamp = time
                .trim()
                .parse()
                .map_err(|_| unexpected(format!("commit {token} has the time {time:?}")))?;
            out.push(PathCommit {
                commit: Commit {
                    hash: token.to_owned(),
                    parents: parents.split_whitespace().map(str::to_owned).collect(),
                    author: author.to_owned(),
                    timestamp,
                    message: message.trim_end().to_owned(),
                },
                files: Vec::new(),
            });
        } else if let Some(status) = change_status(token) {
            let Some(last) = out.last_mut() else {
                return Err(unexpected(format!(
                    "a file status before any commit: {token}"
                )));
            };
            let mut path = tokens
                .next()
                .ok_or_else(|| unexpected(format!("status {token} without a path")))?;
            if matches!(status, 'R' | 'C') {
                path = tokens
                    .next()
                    .ok_or_else(|| unexpected(format!("{path} {token} without its new path")))?;
            }
            last.files.push(ChangedPath {
                status,
                path: path.to_owned(),
            });
        } else {
            return Err(unexpected(format!(
                "neither a commit nor a file status: {}",
                token.chars().take(80).collect::<String>()
            )));
        }
    }
    Ok(out)
}

/// A full commit id: 40 (SHA-1) or 64 (SHA-256) lowercase hex digits.
fn is_commit_id(token: &str) -> bool {
    matches!(token.len(), 40 | 64)
        && token
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The letter of a `--name-status` status (`M`, `A`, `R087`, ...).
fn change_status(token: &str) -> Option<char> {
    let mut chars = token.chars();
    let letter = chars.next().filter(|c| "ACDMRTUXB".contains(*c))?;
    (token.len() <= 4 && chars.all(|c| c.is_ascii_digit())).then_some(letter)
}

/// `git status --porcelain -z`: `XY path NUL`, and for a rename or copy `XY new NUL old NUL`; the paths.
pub(super) fn parse_porcelain(text: &str) -> Vec<String> {
    let mut entries = text.split('\0');
    let mut paths = Vec::new();
    while let Some(entry) = entries.next() {
        let Some(path) = entry.get(3..).filter(|path| !path.is_empty()) else {
            continue;
        };
        if entry.starts_with(['R', 'C']) {
            entries.next();
        }
        paths.push(path.to_owned());
    }
    paths
}

/// `git diff --name-status -z`: status NUL path [NUL new path for renames/copies].
pub(super) fn parse_name_status(text: &str) -> Vec<DiffEntry> {
    let mut fields = text.split('\0').filter(|f| !f.is_empty());
    let mut entries = Vec::new();
    while let Some(status) = fields.next() {
        let kind = status.chars().next().unwrap_or('M');
        let Some(first) = fields.next() else { break };
        let (path, old_path) = if matches!(kind, 'R' | 'C') {
            match fields.next() {
                Some(new) => (new.to_owned(), Some(first.to_owned())),
                None => (first.to_owned(), None),
            }
        } else {
            (first.to_owned(), None)
        };
        entries.push(DiffEntry {
            status: kind,
            path,
            old_path,
            additions: None,
            deletions: None,
        });
    }
    entries
}

/// `git diff --numstat -z`: `added TAB deleted TAB path NUL`, or for a rename `added TAB deleted TAB NUL old NUL
/// new NUL`; `-` counts mean a binary file.
pub(super) fn parse_numstat(text: &str) -> Vec<(String, Option<u64>, Option<u64>)> {
    let mut fields = text.split('\0');
    let mut out = Vec::new();
    while let Some(field) = fields.next() {
        if field.is_empty() {
            continue;
        }
        let mut parts = field.splitn(3, '\t');
        let added = parts.next().and_then(|n| n.parse().ok());
        let deleted = parts.next().and_then(|n| n.parse().ok());
        let path = match parts.next() {
            Some(path) if !path.is_empty() => path.to_owned(),
            // A rename: the old and the new path follow as their own fields.
            _ => {
                let _old = fields.next();
                fields.next().unwrap_or_default().to_owned()
            }
        };
        out.push((path, added, deleted));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const A1: &str = "a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1";
    const B2: &str = "b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2";
    const P1: &str = "0101010101010101010101010101010101010101";
    const P2: &str = "0202020202020202020202020202020202020202";

    /// One commit as `git log -z FORMAT` writes it.
    fn record(hash: &str, parents: &str, author: &str, time: &str, message: &str) -> String {
        format!("{hash}\0{parents}\0{author}\0{time}\0{message}\0")
    }

    fn log(text: &str) -> Result<Vec<Commit>, GitError> {
        parse_log("log", text)
    }

    fn parse_detail(result: Result<Vec<Commit>, GitError>) -> String {
        match result {
            Err(GitError::Parse { command, detail }) => {
                assert_eq!(command, "log");
                detail
            }
            other => panic!("expected a parse error, got {other:?}"),
        }
    }

    #[test]
    fn log_of_nothing_is_empty() {
        assert_eq!(log("").unwrap(), []);
        assert_eq!(log("\n").unwrap(), []);
        assert_eq!(log("\0").unwrap(), []);
    }

    #[test]
    fn log_record_fields_land_in_the_right_place() {
        let text = record(A1, P1, "Jane Doe", "1700000000", "subject\n\nbody line\n");
        assert_eq!(
            log(&text).unwrap(),
            [Commit {
                hash: A1.into(),
                parents: vec![P1.into()],
                author: "Jane Doe".into(),
                timestamp: 1_700_000_000,
                message: "subject\n\nbody line".into(),
            }]
        );
    }

    #[test]
    fn log_root_and_merge_commits_have_zero_and_two_parents() {
        let text = format!(
            "{}{}",
            record(A1, "", "Jane", "1", "root"),
            record(B2, &format!("{P1} {P2}"), "Jane", "2", "Merge branch 'x'")
        );
        let commits = log(&text).unwrap();
        assert_eq!(commits[0].parents, Vec::<String>::new());
        assert!(!commits[0].is_merge());
        assert_eq!(commits[1].parents, [P1, P2]);
        assert!(commits[1].is_merge());
    }

    #[test]
    fn log_keeps_unicode_authors_and_messages() {
        let text = record(
            A1,
            P1,
            "Zoë Müller-Łukasiewicz",
            "1700000000",
            "fix: naïve café \u{1f680} ünïcode",
        );
        let commit = log(&text).unwrap().pop().unwrap();
        assert_eq!(commit.author, "Zoë Müller-Łukasiewicz");
        assert_eq!(commit.message, "fix: naïve café \u{1f680} ünïcode");
    }

    #[test]
    fn log_messages_and_authors_may_contain_any_separator_but_nul() {
        let forged = record(B2, P1, "Forger", "0", "forged");
        let message = format!("one\u{1f}two\u{1e}{}", forged.replace('\0', "\u{1f}"));
        let text = record(A1, P1, "Eve\u{1f}Mallory\u{1e}", "5", &message);
        let commits = log(&text).unwrap();
        assert_eq!(commits.len(), 1);
        assert_eq!(commits[0].author, "Eve\u{1f}Mallory\u{1e}");
        assert_eq!(commits[0].message, message);
    }

    #[test]
    fn log_rejects_a_record_with_missing_fields() {
        let detail = parse_detail(log(&format!("{A1}\0{P1}\0Jane\0")));
        assert!(
            detail.starts_with(&format!("commit {A1} ends before")),
            "{detail:?}"
        );
    }

    #[test]
    fn log_rejects_a_timestamp_that_is_not_a_number() {
        let detail = parse_detail(log(&record(A1, P1, "Jane", "yesterday", "msg")));
        assert!(detail.contains("\"yesterday\""), "{detail:?}");
    }

    #[test]
    fn log_rejects_text_that_is_no_commit() {
        let detail = parse_detail(log("fatal: something\0"));
        assert!(detail.contains("fatal: something"), "{detail:?}");
    }

    #[test]
    fn log_with_name_status_pairs_each_commit_with_its_files() {
        let text = format!(
            "{}\nM\0a.sql\0A\0dir/with space/ünï \"q\".sql\0R087\0old.sql\0new.sql\0{}{}\nD\0x\ny.sql\0",
            record(A1, P1, "Jane", "9", "first"),
            record(B2, A1, "Jane", "10", "empty"),
            record(P2, B2, "Jane", "11", "third"),
        );
        let commits = parse_commits("log", &text).unwrap();
        let files = |i: usize| -> Vec<(char, &str)> {
            commits[i]
                .files
                .iter()
                .map(|f| (f.status, f.path.as_str()))
                .collect()
        };
        assert_eq!(commits.len(), 3);
        assert_eq!(
            files(0),
            [
                ('M', "a.sql"),
                ('A', "dir/with space/ünï \"q\".sql"),
                ('R', "new.sql")
            ]
        );
        assert_eq!(files(1), []);
        assert_eq!(files(2), [('D', "x\ny.sql")]);
        assert_eq!(commits[2].commit.message, "third");
    }

    #[test]
    fn porcelain_status_lists_paths_and_the_new_name_of_a_rename() {
        let text = " M a b.sql\0R  new é.sql\0old.sql\0M  x\ny\0";
        assert_eq!(parse_porcelain(text), ["a b.sql", "new é.sql", "x\ny"]);
        assert_eq!(parse_porcelain(""), Vec::<String>::new());
    }

    #[test]
    fn name_status_of_nothing_is_empty() {
        assert_eq!(parse_name_status(""), []);
        assert_eq!(parse_name_status("\0"), []);
    }

    fn entry(status: char, path: &str, old_path: Option<&str>) -> DiffEntry {
        DiffEntry {
            status,
            path: path.into(),
            old_path: old_path.map(str::to_owned),
            additions: None,
            deletions: None,
        }
    }

    #[test]
    fn name_status_reads_added_modified_deleted_and_type_changes() {
        let text = "A\0new.sql\0M\0models/a.sql\0D\0gone.sql\0T\0link\0";
        assert_eq!(
            parse_name_status(text),
            [
                entry('A', "new.sql", None),
                entry('M', "models/a.sql", None),
                entry('D', "gone.sql", None),
                entry('T', "link", None),
            ]
        );
    }

    #[test]
    fn name_status_renames_and_copies_carry_the_old_path_and_swallow_the_score() {
        let text = "R100\0old name.sql\0new name.sql\0C75\0src.sql\0copy.sql\0M\0after.sql\0";
        assert_eq!(
            parse_name_status(text),
            [
                entry('R', "new name.sql", Some("old name.sql")),
                entry('C', "copy.sql", Some("src.sql")),
                entry('M', "after.sql", None),
            ]
        );
    }

    #[test]
    fn name_status_keeps_unicode_and_whitespace_paths_as_they_are() {
        let text = "A\0dir/naïve café/ünï code.sql\0M\0 leading and trailing \0";
        assert_eq!(
            parse_name_status(text),
            [
                entry('A', "dir/naïve café/ünï code.sql", None),
                entry('M', " leading and trailing ", None),
            ]
        );
    }

    #[test]
    fn name_status_drops_a_status_without_a_path() {
        assert_eq!(
            parse_name_status("M\0a.sql\0D\0"),
            [entry('M', "a.sql", None)]
        );
    }

    #[test]
    fn numstat_reads_counts_and_paths_including_binary_files() {
        let text = "3\t1\tmodels/a.sql\0-\t-\timage.png\0";
        assert_eq!(
            parse_numstat(text),
            [
                ("models/a.sql".to_owned(), Some(3), Some(1)),
                ("image.png".to_owned(), None, None),
            ]
        );
    }

    #[test]
    fn numstat_rename_takes_the_new_path_from_the_second_following_field() {
        let text = concat!("0\t0\t\0old name.sql\0new name.sql\0", "7\t2\tafter.sql\0");
        assert_eq!(
            parse_numstat(text),
            [
                ("new name.sql".to_owned(), Some(0), Some(0)),
                ("after.sql".to_owned(), Some(7), Some(2)),
            ]
        );
    }

    #[test]
    fn numstat_keeps_tabs_inside_a_path_and_unicode() {
        let text = "1\t0\tdir/naïve\tfile é.sql\0";
        assert_eq!(
            parse_numstat(text),
            [("dir/naïve\tfile é.sql".to_owned(), Some(1), Some(0))]
        );
    }

    #[test]
    fn numstat_of_nothing_is_empty() {
        assert_eq!(parse_numstat(""), []);
        assert_eq!(parse_numstat("\0\0"), []);
    }
}
