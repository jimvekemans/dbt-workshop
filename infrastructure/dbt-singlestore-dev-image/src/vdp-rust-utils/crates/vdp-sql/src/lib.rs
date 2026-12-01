//! `vdp sql run` and `vdp sql export`.
//!
//! A small domain module over the [`vdp_db::SqlSession`] port. The Python export formatted the table name into
//! `SELECT * FROM {name}`; here names are validated and quoted. `run` no longer prompts: results print, and `--csv-dir`
//! saves them.
//!
//! # Responsibilities
//!
//! - Validate and quote a table name ([`quote_table`]).
//! - Run a SQL file, one or more statements, and return the last result set ([`run_file`], [`read_sql_file`]).
//! - Export a table ([`export_table`]).
//! - Save a result set as CSV ([`save_csv`]).
//!
//! # Example
//!
//! ```
//! use vdp_sql::quote_table;
//!
//! assert_eq!(quote_table("edw_dv_rdv.hub_customer")?, "`edw_dv_rdv`.`hub_customer`");
//! // Anything that is not a plain name is refused instead of formatted into SQL.
//! assert!(quote_table("hub; DROP TABLE x").is_err());
//! # Ok::<(), vdp_sql::SqlError>(())
//! ```

use std::fmt::Write as _;
use std::io::{BufWriter, Write as _};
use std::path::{Path, PathBuf};

use thiserror::Error;
use vdp_core::present::Table;
use vdp_db::{DbError, ResultSet, SqlSession, write_csv};

/// Why a SQL command failed.
#[derive(Debug, Error)]
pub enum SqlError {
    #[error("`{0}` is not a table name (database.table, letters, digits, _ and $)")]
    InvalidName(String),
    #[error("{path}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error(transparent)]
    Db(#[from] DbError),
}

fn io(path: &Path) -> impl FnOnce(std::io::Error) -> SqlError + '_ {
    move |source| SqlError::Io {
        path: path.to_owned(),
        source,
    }
}

/// `db.table` or `table`, quoted for SingleStore: `` `db`.`table` ``.
///
/// The one place that turns a table name into SQL: other crates that format a table name into a statement (for
/// example `vdp-qa`) call this instead of stripping or escaping backticks themselves. It validates; it never
/// repairs. A name is one or two parts split by `.`, each part non-empty and made of ASCII letters, digits, `_` and
/// `$` only. So a backtick, a quote, a `;`, whitespace, a `-`, a non-ASCII letter, an empty part (a leading,
/// trailing or doubled `.`) and a third part are all refused; an already quoted name (`` `db`.`t` ``) is refused
/// too, pass it unquoted.
///
/// ```
/// use vdp_sql::quote_table;
///
/// assert_eq!(quote_table("hub_customer")?, "`hub_customer`");
/// assert_eq!(quote_table("edw_dv_rdv.hub$1")?, "`edw_dv_rdv`.`hub$1`");
/// assert!(quote_table("db.`t`").is_err());
/// # Ok::<(), vdp_sql::SqlError>(())
/// ```
///
/// # Errors
///
/// [`SqlError::InvalidName`] (holding `name` unchanged) when `name` is not `table` or `db.table` made of ASCII
/// letters, digits, `_` and `$`.
pub fn quote_table(name: &str) -> Result<String, SqlError> {
    let parts: Vec<&str> = name.split('.').collect();
    let valid = (1..=2).contains(&parts.len())
        && parts.iter().all(|p| {
            !p.is_empty()
                && p.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
        });
    if !valid {
        return Err(SqlError::InvalidName(name.to_owned()));
    }
    Ok(parts
        .iter()
        .map(|p| format!("`{p}`"))
        .collect::<Vec<_>>()
        .join("."))
}

/// Reads a SQL file from disk without connecting to the database.
///
/// # Errors
///
/// [`SqlError::Io`] when the file cannot be read.
pub fn read_sql_file(file: &Path) -> Result<String, SqlError> {
    std::fs::read_to_string(file).map_err(io(file))
}

/// Runs a SQL file (one or more statements, DDL and DML included); returns the last result set with columns.
///
/// The file may write, so it goes through the WRITE method [`SqlSession::run_script`]: under a
/// [`vdp_db::PreviewSession`] nothing runs, the statements land in the preview file and the result is empty.
///
/// # Errors
///
/// [`SqlError::Io`] when the file cannot be read; [`SqlError::Db`] when a statement fails.
pub fn run_file(session: &dyn SqlSession, file: &Path) -> Result<ResultSet, SqlError> {
    let sql = read_sql_file(file)?;
    Ok(session.run_script(&sql)?)
}

/// `SELECT *` of a table, through the READ method [`SqlSession::query_table`].
///
/// # Errors
///
/// [`SqlError::InvalidName`] when `name` is not a valid table name; [`SqlError::Db`] when the query fails.
pub fn export_table(session: &dyn SqlSession, name: &str) -> Result<ResultSet, SqlError> {
    let sql = format!("SELECT * FROM {}", quote_table(name)?);
    Ok(session.query_table(&sql, &[])?)
}

/// Writes a result set as CSV, creating the directory. The file is written through a buffer and flushed at the
/// end, so a failure of that last write is returned too.
///
/// # Errors
///
/// [`SqlError::Io`] when the directory or file cannot be created or written; it names the directory or file.
pub fn save_csv(result: &ResultSet, path: &Path) -> Result<(), SqlError> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(io(dir))?;
    }
    let mut out = BufWriter::new(std::fs::File::create(path).map_err(io(path))?);
    write_csv(result, &mut out).map_err(io(path))?;
    out.flush().map_err(io(path))
}

/// A plain-text table of at most `limit` rows.
pub fn render(result: &ResultSet, limit: usize) -> String {
    if result.columns.is_empty() {
        return "(no result set)\n".into();
    }
    let rows: Vec<Vec<String>> = result
        .rows
        .iter()
        .take(limit)
        .map(|row| row.iter().map(ToString::to_string).collect())
        .collect();
    let shown = rows.len();
    let mut out = Table::new(&result.columns)
        .rows(rows)
        .separator(" | ")
        .divider("-+-")
        .max_col_width(60)
        .render();
    let total = result.rows.len();
    if total > shown {
        let _ = writeln!(out, "... {} more rows", total - shown);
    }
    let _ = writeln!(out, "({total} rows)");
    out
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use vdp_db::{PreviewSession, Row, SqlValue};

    use super::*;

    /// The port method a call reached.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Method {
        Execute,
        ExecuteCounted,
        ExecuteWith,
        Query,
        QueryTable,
        RunScript,
    }

    /// A hand-written session that records which method each call reached, with its SQL.
    #[derive(Debug, Default)]
    struct RecordingSession {
        calls: Mutex<Vec<(Method, String)>>,
    }

    impl RecordingSession {
        fn record(&self, method: Method, sql: &str) {
            self.calls.lock().unwrap().push((method, sql.to_owned()));
        }

        fn calls(&self) -> Vec<(Method, String)> {
            self.calls.lock().unwrap().clone()
        }

        fn one_row() -> ResultSet {
            ResultSet {
                columns: vec!["n".into()],
                rows: vec![vec![SqlValue::Int(1)]],
            }
        }
    }

    impl SqlSession for RecordingSession {
        fn execute(&self, sql: &str) -> Result<(), DbError> {
            self.record(Method::Execute, sql);
            Ok(())
        }

        fn execute_counted(&self, sql: &str) -> Result<Option<i64>, DbError> {
            self.record(Method::ExecuteCounted, sql);
            Ok(Some(1))
        }

        fn execute_with(&self, sql: &str, _params: &[SqlValue]) -> Result<(), DbError> {
            self.record(Method::ExecuteWith, sql);
            Ok(())
        }

        fn query(&self, sql: &str, _params: &[SqlValue]) -> Result<Vec<Row>, DbError> {
            self.record(Method::Query, sql);
            Ok(Self::one_row().rows)
        }

        fn query_table(&self, sql: &str, _params: &[SqlValue]) -> Result<ResultSet, DbError> {
            self.record(Method::QueryTable, sql);
            Ok(Self::one_row())
        }

        fn run_script(&self, script: &str) -> Result<ResultSet, DbError> {
            self.record(Method::RunScript, script);
            Ok(Self::one_row())
        }
    }

    const SCRIPT: &str = "CREATE TABLE t (n INT);\nINSERT INTO t VALUES (1);\nSELECT n FROM t;\n";

    fn script_file(dir: &Path) -> PathBuf {
        let file = dir.join("script.sql");
        std::fs::write(&file, SCRIPT).unwrap();
        file
    }

    #[test]
    fn run_file_goes_through_the_write_method_run_script_only() {
        let dir = tempfile::tempdir().unwrap();
        let session = RecordingSession::default();
        let result = run_file(&session, &script_file(dir.path())).unwrap();
        assert_eq!(result, RecordingSession::one_row());
        assert_eq!(
            session.calls(),
            vec![(Method::RunScript, SCRIPT.to_owned())]
        );
    }

    #[test]
    fn export_table_goes_through_the_read_method_query_table_only() {
        let session = RecordingSession::default();
        let result = export_table(&session, "edw_inc.t1").unwrap();
        assert_eq!(result, RecordingSession::one_row());
        assert_eq!(
            session.calls(),
            vec![(
                Method::QueryTable,
                "SELECT * FROM `edw_inc`.`t1`".to_owned()
            )]
        );
    }

    #[test]
    fn run_file_under_a_preview_writes_the_statements_to_the_file_and_nothing_to_the_database() {
        let dir = tempfile::tempdir().unwrap();
        let database = Arc::new(RecordingSession::default());
        let preview_file = dir.path().join("preview").join("sql_run.sql");
        let preview =
            PreviewSession::create(Arc::clone(&database) as Arc<dyn SqlSession>, &preview_file)
                .unwrap();

        let result = run_file(&preview, &script_file(dir.path())).unwrap();

        assert_eq!(result, ResultSet::default());
        assert_eq!(database.calls(), Vec::new());
        assert_eq!(preview.statement_count(), 3);
        assert_eq!(
            std::fs::read_to_string(&preview_file).unwrap(),
            "CREATE TABLE t (n INT);\nINSERT INTO t VALUES (1);\nSELECT n FROM t;\n"
        );
    }

    #[test]
    fn save_csv_writes_a_large_result_in_full() {
        let dir = tempfile::tempdir().unwrap();
        let rows = 5_000_i64;
        let result = ResultSet {
            columns: vec!["id".into(), "note".into()],
            rows: (0..rows)
                .map(|i| vec![SqlValue::Int(i), SqlValue::Text(format!("row {i}, quoted"))])
                .collect(),
        };
        let path = dir.path().join("out").join("t.csv");

        save_csv(&result, &path).unwrap();

        let expected: String = std::iter::once("id,note\n".to_owned())
            .chain((0..rows).map(|i| format!("{i},\"row {i}, quoted\"\n")))
            .collect();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), expected);
    }

    #[test]
    fn save_csv_to_a_path_that_cannot_be_created_names_the_path() {
        let dir = tempfile::tempdir().unwrap();
        // A directory stands where the file should be.
        let path = dir.path().join("taken.csv");
        std::fs::create_dir(&path).unwrap();

        let err = save_csv(&ResultSet::default(), &path).unwrap_err();

        assert!(
            matches!(&err, SqlError::Io { path: p, .. } if *p == path),
            "{err:?}"
        );
        assert!(err.to_string().contains("taken.csv"), "{err}");
    }

    /// The buffered bytes reach the file only at the end: a failure there must be returned, not lost when the
    /// writer is dropped. `/dev/full` accepts the open and refuses every write.
    #[cfg(target_os = "linux")]
    #[test]
    fn save_csv_returns_a_write_error_at_the_end_naming_the_path() {
        let path = Path::new("/dev/full");
        if !path.exists() {
            return;
        }
        let result = ResultSet {
            columns: vec!["id".into()],
            rows: vec![vec![SqlValue::Int(1)]],
        };

        let err = save_csv(&result, path).unwrap_err();

        assert!(
            matches!(&err, SqlError::Io { path: p, .. } if p == path),
            "{err:?}"
        );
        assert_eq!(err.to_string(), "/dev/full");
    }

    #[test]
    fn quotes_one_and_two_part_names() {
        assert_eq!(quote_table("t1").unwrap(), "`t1`");
        assert_eq!(quote_table("edw_inc.t1").unwrap(), "`edw_inc`.`t1`");
    }

    #[test]
    fn accepts_ascii_letters_digits_underscore_and_dollar() {
        assert_eq!(quote_table("t$1").unwrap(), "`t$1`");
        assert_eq!(
            quote_table("Edw_Inc9.$Hub_Customer_2").unwrap(),
            "`Edw_Inc9`.`$Hub_Customer_2`"
        );
        assert_eq!(quote_table("_").unwrap(), "`_`");
        assert_eq!(quote_table("1.2").unwrap(), "`1`.`2`");
    }

    #[test]
    fn refuses_anything_that_is_not_a_plain_name() {
        for bad in [
            "",
            "a.b.c",
            "a`b",
            "`a`.`b`",
            "a;b",
            "a; drop table x",
            "a b",
            "a\tb",
            "a\nb",
            " a",
            "a ",
            ".t",
            "db.",
            ".",
            "db..t",
            "a-b",
            "a'b",
            "a\"b",
            "a/*x*/",
            "tabl\u{e9}",
        ] {
            assert!(
                matches!(quote_table(bad), Err(SqlError::InvalidName(ref n)) if n == bad),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn renders_a_table() {
        let result = ResultSet {
            columns: vec!["id".into(), "name".into()],
            rows: vec![
                vec![SqlValue::Int(1), SqlValue::Text("a".into())],
                vec![SqlValue::Int(22), SqlValue::Null],
            ],
        };
        assert_eq!(
            render(&result, 1),
            "id | name\n---+-----\n1  | a\n... 1 more rows\n(2 rows)\n"
        );
    }
}
