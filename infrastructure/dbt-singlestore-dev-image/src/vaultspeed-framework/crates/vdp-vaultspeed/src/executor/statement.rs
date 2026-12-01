use std::fmt::Debug;
use std::sync::Arc;

use vdp_db::{DbError, SqlSession};

/// Executes one statement.
pub trait StatementExecutor: Send + Sync + Debug {
    /// Runs the statement and returns the number of rows the database reported as affected, when it
    /// reported one.
    ///
    /// # Errors
    ///
    /// [`DbError`] when the database rejects the statement.
    fn execute(&self, sql: &str) -> Result<Option<i64>, DbError>;

    /// Switches the connection's active database before running statements from another file.
    ///
    /// # Errors
    ///
    /// [`DbError`] when the database rejects the `USE` statement.
    fn use_database(&self, _database: &str) -> Result<(), DbError> {
        Ok(())
    }
}

/// Executes against a live database session.
#[derive(Debug, Clone)]
pub struct SessionExecutor {
    session: Arc<dyn SqlSession>,
}

impl SessionExecutor {
    /// Creates an executor on `session`.
    pub fn new(session: Arc<dyn SqlSession>) -> Self {
        Self { session }
    }
}

impl StatementExecutor for SessionExecutor {
    fn execute(&self, sql: &str) -> Result<Option<i64>, DbError> {
        self.session.execute_counted(sql)
    }

    fn use_database(&self, database: &str) -> Result<(), DbError> {
        let quoted = database.replace('`', "``");
        self.session
            .execute_counted(&format!("USE `{quoted}`"))
            .map(|_| ())
    }
}

/// Executes nothing and reports success; used by preview runs.
#[derive(Debug, Clone, Copy, Default)]
pub struct DryRunExecutor;

impl StatementExecutor for DryRunExecutor {
    fn execute(&self, sql: &str) -> Result<Option<i64>, DbError> {
        tracing::debug!(sql, "preview: statement not executed");
        Ok(None)
    }
}
