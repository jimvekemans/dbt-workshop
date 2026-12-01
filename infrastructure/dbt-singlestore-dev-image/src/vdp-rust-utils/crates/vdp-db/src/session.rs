use std::fmt::{self, Debug};

use thiserror::Error;

/// A parameter or column value.
#[derive(Debug, Clone, PartialEq)]
pub enum SqlValue {
    Null,
    Int(i64),
    UInt(u64),
    Float(f64),
    Text(String),
}

impl SqlValue {
    /// The text of a [`SqlValue::Text`], else `None`.
    pub fn as_text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            _ => None,
        }
    }

    /// The value as an unsigned integer: a non-negative [`SqlValue::Int`], a [`SqlValue::UInt`] or text that parses as one;
    /// else `None`.
    pub fn as_u64(&self) -> Option<u64> {
        match self {
            Self::UInt(v) => Some(*v),
            Self::Int(v) => u64::try_from(*v).ok(),
            Self::Text(text) => text.parse().ok(),
            _ => None,
        }
    }
}

impl From<&str> for SqlValue {
    fn from(value: &str) -> Self {
        Self::Text(value.to_owned())
    }
}

impl From<String> for SqlValue {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}

impl From<Option<String>> for SqlValue {
    fn from(value: Option<String>) -> Self {
        value.map_or(Self::Null, Self::Text)
    }
}

impl From<u64> for SqlValue {
    fn from(value: u64) -> Self {
        Self::UInt(value)
    }
}

impl fmt::Display for SqlValue {
    /// The value as a CSV cell or console text; `NULL` is empty.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Null => Ok(()),
            Self::Int(v) => write!(f, "{v}"),
            Self::UInt(v) => write!(f, "{v}"),
            Self::Float(v) => write!(f, "{v}"),
            Self::Text(v) => f.write_str(v),
        }
    }
}

/// One result row, columns in select order.
pub type Row = Vec<SqlValue>;

/// Rows plus their column names.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ResultSet {
    pub columns: Vec<String>,
    pub rows: Vec<Row>,
}

/// A database error, with the server error code when the server produced it.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub struct DbError {
    pub code: Option<u16>,
    pub message: String,
}

impl DbError {
    /// A driver-side error without a server code.
    pub fn client(message: impl Into<String>) -> Self {
        Self {
            code: None,
            message: message.into(),
        }
    }
}

impl fmt::Display for DbError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.code {
            Some(code) => write!(f, "({code}) {}", self.message),
            None => f.write_str(&self.message),
        }
    }
}

/// A single database session. Statements run in order on one connection, so session
/// state (`SET ...`) carries over between statements of a script.
///
/// The methods come in two kinds, so that a preview can swap the adapter (see [`crate::PreviewSession`]) and still
/// read while never writing:
///
/// - READ: [`SqlSession::query`] and [`SqlSession::query_table`]. Give them statements that only read; a preview
///   passes them through to the database.
/// - WRITE: [`SqlSession::execute`], [`SqlSession::execute_counted`], [`SqlSession::execute_with`] and
///   [`SqlSession::run_script`]. Anything that may change the database goes here; a preview records it instead of
///   running it.
///
/// The port cannot check which kind a text is: choosing the method is the caller's promise.
pub trait SqlSession: Send + Sync + Debug {
    /// WRITE: executes a statement without parameters, discarding any result.
    ///
    /// # Errors
    ///
    /// [`DbError`] when the statement fails (syntax, permissions, connection lost); the server code is set when the server
    /// produced the error.
    fn execute(&self, sql: &str) -> Result<(), DbError>;

    /// WRITE: like [`SqlSession::execute`], returning the number of rows the server reported as affected. `None`
    /// when the driver reports no count (the default implementation never does).
    ///
    /// # Errors
    ///
    /// As [`SqlSession::execute`].
    fn execute_counted(&self, sql: &str) -> Result<Option<i64>, DbError> {
        self.execute(sql).map(|()| None)
    }

    /// WRITE: executes a parameterised statement (`?` placeholders), discarding any result.
    ///
    /// # Errors
    ///
    /// As [`SqlSession::execute`]; also when `params` do not match the `?` placeholders.
    fn execute_with(&self, sql: &str, params: &[SqlValue]) -> Result<(), DbError>;

    /// READ: runs a parameterised query and returns all rows.
    ///
    /// # Errors
    ///
    /// As [`SqlSession::execute_with`].
    fn query(&self, sql: &str, params: &[SqlValue]) -> Result<Vec<Row>, DbError>;

    /// READ: like [`SqlSession::query`], with column names.
    ///
    /// For compatibility, without parameters the text may still hold several statements (the last result set with
    /// columns is returned), but a script that may write belongs in [`SqlSession::run_script`]: a preview passes
    /// this method through to the database, writes included.
    ///
    /// # Errors
    ///
    /// As [`SqlSession::query`].
    fn query_table(&self, sql: &str, params: &[SqlValue]) -> Result<ResultSet, DbError> {
        Ok(ResultSet {
            columns: Vec::new(),
            rows: self.query(sql, params)?,
        })
    }

    /// WRITE: runs a script that may write (`vdp sql run` of a file): its statements run in order on the one
    /// connection and the last result set with columns is returned, as a SQL client shows the final `SELECT` of a
    /// script; empty when no statement returns columns.
    ///
    /// The default implementation hands the whole text to [`SqlSession::query_table`] without parameters, which is
    /// how scripts ran before this method existed, so implementors written earlier (test fakes above all) keep
    /// working. An adapter that talks to a database overrides it; [`crate::AdbcSession`] splits the script with
    /// `vdp_sql_script::RoutineAwareSplitter`, and [`crate::PreviewSession`] records the statements instead.
    ///
    /// # Errors
    ///
    /// As [`SqlSession::execute`], for the first statement that fails; the statements after it do not run.
    fn run_script(&self, script: &str) -> Result<ResultSet, DbError> {
        self.query_table(script, &[])
    }
}
