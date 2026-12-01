use std::path::PathBuf;

use thiserror::Error;

/// Why a source file or the catalog could not be read or written.
#[derive(Debug, Error)]
pub enum SourcesError {
    #[error("{path}: {detail}")]
    Yaml { path: PathBuf, detail: String },

    #[error("{path}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    /// The rendered text would not read back as the document it was rendered from; nothing was written.
    #[error("refusing to write {path}: {detail}")]
    Render { path: PathBuf, detail: String },

    #[error("database")]
    Catalog(#[from] vdp_db::DbError),

    #[error("{0}")]
    Invalid(String),
}
