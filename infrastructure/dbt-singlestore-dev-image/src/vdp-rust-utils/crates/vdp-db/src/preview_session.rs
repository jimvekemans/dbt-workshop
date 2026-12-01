//! [`PreviewSession`]: the adapter a preview swaps in. Reads reach the database, writes go to a `.sql` file.

use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use vdp_sql_script::{RoutineAwareSplitter, StatementSplitter, TokenKind, has_sql, tokenize};

use crate::{DbError, ResultSet, Row, SqlSession, SqlValue};

/// [`SqlSession`] for a preview: the READ methods ([`SqlSession::query`], [`SqlSession::query_table`]) pass through
/// to the wrapped session; the WRITE methods ([`SqlSession::execute`], [`SqlSession::execute_counted`],
/// [`SqlSession::execute_with`], [`SqlSession::run_script`]) never reach the database and append what would have
/// run to a `.sql` file instead.
///
/// The file holds plain statements in call order, each ending in `;` and a newline, so it can be opened and run in a
/// SQL client (a statement whose last line is a `--` or `#` comment gets its `;` on a line of its own). The
/// parameters of [`SqlSession::execute_with`] stand in a comment line above their statement, each value as its
/// [`fmt::Display`] text (`NULL` for [`SqlValue::Null`]); they are never turned into SQL literals. Text without SQL
/// (empty, only comments) is not recorded.
///
/// A READ method gets its text unchanged, so a caller that hands a writing script to [`SqlSession::query_table`]
/// writes even in a preview: scripts that may write go through [`SqlSession::run_script`].
pub struct PreviewSession {
    inner: Arc<dyn SqlSession>,
    path: PathBuf,
    recorder: Mutex<Recorder>,
}

struct Recorder {
    file: File,
    statements: usize,
}

impl PreviewSession {
    /// Wraps `inner`, recording writes in `path`. The file is created with its missing parent directories, or
    /// appended to when it exists.
    ///
    /// # Errors
    ///
    /// [`DbError`] without a code, naming `path`, when its directory cannot be created or the file cannot be opened.
    pub fn create(inner: Arc<dyn SqlSession>, path: impl Into<PathBuf>) -> Result<Self, DbError> {
        let path = path.into();
        if let Some(dir) = path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
            fs::create_dir_all(dir).map_err(|e| {
                DbError::client(format!(
                    "cannot create the directory of the preview file {}: {e}",
                    path.display()
                ))
            })?;
        }
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .map_err(|e| {
                DbError::client(format!(
                    "cannot open the preview file {}: {e}",
                    path.display()
                ))
            })?;
        Ok(Self {
            inner,
            path,
            recorder: Mutex::new(Recorder {
                file,
                statements: 0,
            }),
        })
    }

    /// The `.sql` file the writes go to.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The number of statements recorded so far.
    pub fn statement_count(&self) -> usize {
        self.recorder.lock().map_or_else(
            |poisoned| poisoned.into_inner().statements,
            |r| r.statements,
        )
    }

    /// Appends `text` (already terminated statements) as one write, counting `statements`.
    fn record(&self, text: &str, statements: usize) -> Result<(), DbError> {
        if statements == 0 {
            return Ok(());
        }
        let mut recorder = self
            .recorder
            .lock()
            .map_err(|_| DbError::client("preview file mutex poisoned"))?;
        recorder.file.write_all(text.as_bytes()).map_err(|e| {
            DbError::client(format!(
                "cannot write the preview file {}: {e}",
                self.path.display()
            ))
        })?;
        recorder.statements += statements;
        Ok(())
    }

    fn record_statement(&self, sql: &str) -> Result<(), DbError> {
        match terminated(sql) {
            Some(statement) => self.record(&statement, 1),
            None => Ok(()),
        }
    }
}

impl fmt::Debug for PreviewSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PreviewSession")
            .field("inner", &self.inner)
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

impl SqlSession for PreviewSession {
    fn execute(&self, sql: &str) -> Result<(), DbError> {
        self.record_statement(sql)
    }

    /// Records the statement; no count, since nothing ran.
    fn execute_counted(&self, sql: &str) -> Result<Option<i64>, DbError> {
        self.record_statement(sql).map(|()| None)
    }

    fn execute_with(&self, sql: &str, params: &[SqlValue]) -> Result<(), DbError> {
        match terminated(sql) {
            Some(statement) => self.record(&(parameter_comment(params) + &statement), 1),
            None => Ok(()),
        }
    }

    fn query(&self, sql: &str, params: &[SqlValue]) -> Result<Vec<Row>, DbError> {
        self.inner.query(sql, params)
    }

    fn query_table(&self, sql: &str, params: &[SqlValue]) -> Result<ResultSet, DbError> {
        self.inner.query_table(sql, params)
    }

    /// Records every statement `RoutineAwareSplitter` finds, in order; returns an empty result set (nothing ran).
    fn run_script(&self, script: &str) -> Result<ResultSet, DbError> {
        let statements: Vec<String> = RoutineAwareSplitter
            .split(script)
            .into_iter()
            .filter_map(terminated)
            .collect();
        self.record(&statements.concat(), statements.len())?;
        Ok(ResultSet::default())
    }
}

/// The statement without surrounding whitespace and trailing `;`, ended by `;` and a newline (the `;` on a line of
/// its own after a trailing line comment). `None` for text without SQL.
fn terminated(sql: &str) -> Option<String> {
    if !has_sql(sql) {
        return None;
    }
    let tokens = tokenize(sql);
    let last = tokens
        .iter()
        .rev()
        .find(|t| !matches!(t.kind, TokenKind::Whitespace | TokenKind::Semicolon))?;
    let body = sql[..last.end()].trim_start();
    Some(match last.kind {
        TokenKind::LineComment => format!("{body}\n;\n"),
        _ => format!("{body};\n"),
    })
}

/// `-- parameters: ?1 = 7, ?2 = text, ?3 = NULL` and a newline; empty without parameters. A line break inside a
/// value continues the comment on a new `-- ` line, so no value text ends up outside the comment.
fn parameter_comment(params: &[SqlValue]) -> String {
    if params.is_empty() {
        return String::new();
    }
    let listed = params
        .iter()
        .enumerate()
        .map(|(i, value)| match value {
            SqlValue::Null => format!("?{} = NULL", i + 1),
            other => format!("?{} = {other}", i + 1),
        })
        .collect::<Vec<_>>()
        .join(", ");
    format!("parameters: {listed}")
        .replace("\r\n", "\n")
        .split(['\n', '\r'])
        .flat_map(|line| ["-- ", line, "\n"])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Answers reads with one fixed row; remembers every call by kind.
    #[derive(Debug, Default)]
    struct FakeSession {
        reads: Mutex<Vec<String>>,
        writes: Mutex<Vec<String>>,
    }

    impl FakeSession {
        fn table() -> ResultSet {
            ResultSet {
                columns: vec!["n".into()],
                rows: vec![vec![SqlValue::Int(1)]],
            }
        }

        fn write(&self, sql: &str) {
            self.writes.lock().unwrap().push(sql.to_owned());
        }
    }

    impl SqlSession for FakeSession {
        fn execute(&self, sql: &str) -> Result<(), DbError> {
            self.write(sql);
            Ok(())
        }

        fn execute_counted(&self, sql: &str) -> Result<Option<i64>, DbError> {
            self.write(sql);
            Ok(Some(1))
        }

        fn execute_with(&self, sql: &str, _params: &[SqlValue]) -> Result<(), DbError> {
            self.write(sql);
            Ok(())
        }

        fn query(&self, sql: &str, _params: &[SqlValue]) -> Result<Vec<Row>, DbError> {
            self.reads.lock().unwrap().push(sql.to_owned());
            Ok(Self::table().rows)
        }

        fn query_table(&self, sql: &str, _params: &[SqlValue]) -> Result<ResultSet, DbError> {
            self.reads.lock().unwrap().push(sql.to_owned());
            Ok(Self::table())
        }

        fn run_script(&self, script: &str) -> Result<ResultSet, DbError> {
            self.write(script);
            Ok(Self::table())
        }
    }

    fn preview(dir: &Path) -> (Arc<FakeSession>, PreviewSession) {
        let fake = Arc::new(FakeSession::default());
        let session = PreviewSession::create(
            fake.clone() as Arc<dyn SqlSession>,
            dir.join("preview/run.sql"),
        )
        .unwrap();
        (fake, session)
    }

    #[test]
    fn reads_reach_the_wrapped_session() {
        let dir = tempfile::tempdir().unwrap();
        let (fake, session) = preview(dir.path());
        let as_port: &dyn SqlSession = &session;
        assert_eq!(
            as_port.query("SELECT 1", &[]).unwrap(),
            FakeSession::table().rows
        );
        assert_eq!(
            as_port
                .query_table("SELECT n FROM t WHERE x = ?", &[SqlValue::Int(3)])
                .unwrap(),
            FakeSession::table()
        );
        assert_eq!(
            *fake.reads.lock().unwrap(),
            ["SELECT 1", "SELECT n FROM t WHERE x = ?"]
        );
        assert_eq!(session.statement_count(), 0);
        assert_eq!(fs::read_to_string(session.path()).unwrap(), "");
    }

    #[test]
    fn writes_go_to_the_file_as_runnable_statements_and_never_to_the_database() {
        let dir = tempfile::tempdir().unwrap();
        let (fake, session) = preview(dir.path());
        let as_port: &dyn SqlSession = &session;

        as_port.execute("  CREATE TABLE t (x INT)\n").unwrap();
        assert_eq!(as_port.execute_counted("DELETE FROM t;  ").unwrap(), None);
        as_port
            .execute_with(
                "INSERT INTO t VALUES (?, ?, ?)",
                &[
                    SqlValue::Int(1),
                    SqlValue::Text("it's a, b\nc".into()),
                    SqlValue::Null,
                ],
            )
            .unwrap();
        as_port.execute(" -- only a comment\n").unwrap();
        let result = as_port
            .run_script(
                "SET @x = 1; -- one\nINSERT INTO t VALUES (@x);\n\
                 CREATE PROCEDURE p() AS BEGIN DELETE FROM t; END;\nSELECT x FROM t -- last\n",
            )
            .unwrap();

        assert_eq!(result, ResultSet::default());
        assert_eq!(session.statement_count(), 7);
        assert!(fake.writes.lock().unwrap().is_empty());
        assert!(fake.reads.lock().unwrap().is_empty());
        assert_eq!(
            fs::read_to_string(session.path()).unwrap(),
            "CREATE TABLE t (x INT);\n\
             DELETE FROM t;\n\
             -- parameters: ?1 = 1, ?2 = it's a, b\n\
             -- c, ?3 = NULL\n\
             INSERT INTO t VALUES (?, ?, ?);\n\
             SET @x = 1;\n\
             -- one\nINSERT INTO t VALUES (@x);\n\
             CREATE PROCEDURE p() AS BEGIN DELETE FROM t; END;\n\
             SELECT x FROM t -- last\n;\n"
        );
    }

    #[test]
    fn a_second_preview_on_the_same_file_appends() {
        let dir = tempfile::tempdir().unwrap();
        let (_, first) = preview(dir.path());
        first.execute("DROP TABLE a").unwrap();
        drop(first);
        let (_, second) = preview(dir.path());
        second.execute("DROP TABLE b").unwrap();
        assert_eq!(
            fs::read_to_string(second.path()).unwrap(),
            "DROP TABLE a;\nDROP TABLE b;\n"
        );
    }

    #[test]
    fn a_file_that_cannot_be_opened_is_an_error_naming_the_path() {
        let dir = tempfile::tempdir().unwrap();
        let blocker = dir.path().join("not-a-dir");
        fs::write(&blocker, b"").unwrap();
        let path = blocker.join("run.sql");
        let error = PreviewSession::create(Arc::new(FakeSession::default()), &path).unwrap_err();
        assert_eq!(error.code, None);
        assert!(
            error.message.contains(&path.display().to_string()),
            "{error}"
        );
    }
}
