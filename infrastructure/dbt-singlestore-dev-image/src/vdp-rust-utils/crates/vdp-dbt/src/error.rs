use std::path::PathBuf;

use thiserror::Error;

/// Why dbt could not be located, run or read.
#[derive(Debug, Error)]
pub enum DbtError {
    #[error("no dbt binary found: set VDP_DBT_BIN or [dbt].binary, or put dbt v2 on PATH")]
    NotFound,

    /// `[dbt].binary` or `$VDP_DBT_BIN` names the running wrapper, which would start itself without end.
    #[error(
        "{setting} points at {}, which is this wrapper itself: set it to the dbt v2 engine",
        path.display()
    )]
    EngineIsWrapper {
        setting: &'static str,
        path: PathBuf,
    },

    #[error("cannot run {binary}")]
    Spawn {
        binary: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("dbt grammar: {0}")]
    Grammar(String),

    /// A config section of this crate (`[dbt]`) cannot be read.
    #[error("invalid [{section}] section: {detail}")]
    Settings {
        section: &'static str,
        detail: String,
    },

    /// The secrets dbt needs (dotenv file, Vault) cannot be resolved, so dbt does not run.
    #[error("cannot resolve the secrets dbt needs, so dbt does not run")]
    Secrets {
        #[source]
        source: vdp_core::ServiceError,
    },

    #[error("signal handling: {0}")]
    Signals(String),

    #[error("{path}: {detail}")]
    Project { path: PathBuf, detail: String },

    #[error("{path}: {detail}")]
    Profile { path: PathBuf, detail: String },

    #[error("{path}: {detail}")]
    Artifact { path: PathBuf, detail: String },
}
