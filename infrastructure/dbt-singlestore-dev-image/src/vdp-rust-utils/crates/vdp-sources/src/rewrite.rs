//! `vdp sources rewrite`: regenerate the generated files from the catalog, then keep only what the project
//! references.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use vdp_dbt::artifacts::Manifest;

use crate::catalog::Catalog;
use crate::editor::TableEntry;
use crate::files::SourceFiles;
use crate::index::SourceIndex;
use crate::{SourcesError, SourcesSettings, generated};

pub use vdp_core::FileStatus;

/// What the refresh did per database. Under a preview adapter ([`crate::RunMode::Preview`]) `Written` is what would
/// have been written; `status` compares the rendered file with the one on disk either way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refreshed {
    Written {
        database: String,
        file: PathBuf,
        tables: usize,
        status: FileStatus,
    },
    /// A hand-written file declares a source with this name; a generated file would duplicate it.
    SkippedHandWritten {
        database: String,
        file: PathBuf,
    },
    Empty {
        database: String,
    },
}

/// Inputs for [`refresh`].
#[derive(Clone, Copy)]
pub struct RefreshOptions<'a> {
    pub project_root: &'a Path,
    pub model_paths: &'a [PathBuf],
    pub settings: &'a SourcesSettings,
    pub catalog: &'a dyn Catalog,
    pub databases: &'a [String],
    /// Where the regenerated files go: [`crate::DiskFiles`], or [`crate::PreviewFiles`] to only record them.
    pub files: &'a dyn SourceFiles,
}

impl std::fmt::Debug for RefreshOptions<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RefreshOptions")
            .field("project_root", &self.project_root)
            .field("model_paths", &self.model_paths)
            .field("settings", &self.settings)
            .field("catalog", &"<catalog>")
            .field("databases", &self.databases)
            .field("run_mode", &self.files.run_mode())
            .finish()
    }
}

/// Step 1: every table of every configured database into its generated file (named after the source:
/// `sources_landing.yml` for `dev_landing` under `[sources.database_prefix]`), written through `options.files`.
///
/// # Errors
///
/// [`SourcesError::Catalog`] when the catalog cannot be read; [`SourcesError::Io`] when a file cannot be read or written;
/// [`SourcesError::Yaml`] when an existing generated file cannot be parsed or is not shaped like a source file;
/// [`SourcesError::Render`] when a file would not read back as what was rendered (it is not written).
pub fn refresh(options: RefreshOptions<'_>) -> Result<Vec<Refreshed>, SourcesError> {
    let RefreshOptions {
        project_root,
        model_paths,
        settings,
        catalog,
        databases,
        files,
    } = options;
    let generated_dir = project_root.join(&settings.generated_dir);
    let index = SourceIndex::scan(model_paths)?;
    let mut report = Vec::new();
    for database in databases {
        let target = settings.target_for(database);
        if let Some(decl) = index.find(&target.name)
            && !generated::is_generated(&generated_dir, &decl.file)
        {
            report.push(Refreshed::SkippedHandWritten {
                database: database.clone(),
                file: decl.file.clone(),
            });
            continue;
        }
        let columns = catalog.columns(database, None)?;
        if columns.is_empty() {
            report.push(Refreshed::Empty {
                database: database.clone(),
            });
            continue;
        }
        let mut tables: Vec<TableEntry> = Vec::new();
        for column in columns {
            match tables.last_mut() {
                Some(last) if last.name == column.table => last.columns.push(column.column),
                _ => tables.push(TableEntry {
                    name: column.table,
                    columns: vec![column.column],
                }),
            }
        }
        let file = generated::path(&generated_dir, &target.name);
        let doc = generated::replace_all_target(
            generated::load(&file)?,
            &target,
            generated::TablesUpdate {
                tables: &tables,
                columns: settings.columns(),
            },
        )
        .map_err(|detail| SourcesError::Yaml {
            path: file.clone(),
            detail,
        })?;
        let rendered = generated::render(&file, &doc)?;
        let status = FileStatus::diff(&file, &rendered).map_err(|source| SourcesError::Io {
            path: file.clone(),
            source,
        })?;
        files.write(&file, &rendered)?;
        report.push(Refreshed::Written {
            database: database.clone(),
            file,
            tables: tables.len(),
            status,
        });
    }
    Ok(report)
}

/// Inputs for [`trim`].
#[derive(Clone, Copy)]
pub struct TrimOptions<'a> {
    pub project_root: &'a Path,
    pub settings: &'a SourcesSettings,
    pub manifest: &'a Manifest,
    pub databases: &'a [String],
    /// Where the trimmed files are written and the empty ones removed: [`crate::DiskFiles`], or
    /// [`crate::PreviewFiles`] to only record that.
    pub files: &'a dyn SourceFiles,
}

impl std::fmt::Debug for TrimOptions<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TrimOptions")
            .field("project_root", &self.project_root)
            .field("settings", &self.settings)
            .field("manifest", &"<manifest>")
            .field("databases", &self.databases)
            .field("run_mode", &self.files.run_mode())
            .finish()
    }
}

/// What trimming did per generated file (under a preview adapter: what it would do).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trimmed {
    Kept { file: PathBuf, tables: usize },
    Deleted { file: PathBuf },
}

/// Step 3: keep only referenced tables in the generated files of `databases`; delete files left empty (both through
/// `options.files`).
///
/// # Errors
///
/// [`SourcesError::Io`] when a generated file cannot be read, written or deleted; [`SourcesError::Yaml`] when it cannot be
/// parsed or is not shaped like a source file (such a file is left alone, never deleted); [`SourcesError::Render`] when
/// it would not read back as what was rendered.
pub fn trim(options: TrimOptions<'_>) -> Result<Vec<Trimmed>, SourcesError> {
    let TrimOptions {
        project_root,
        settings,
        manifest,
        databases,
        files,
    } = options;
    let generated_dir = project_root.join(&settings.generated_dir);
    let referenced: BTreeSet<(String, String)> = crate::referenced_sources(manifest);
    let mut report = Vec::new();
    for database in databases {
        let name = settings.target_for(database).name;
        let file = generated::path(&generated_dir, &name);
        let Some(doc) = generated::load(&file)? else {
            continue;
        };
        let trimmed = generated::trim(doc, &referenced).map_err(|detail| SourcesError::Yaml {
            path: file.clone(),
            detail,
        })?;
        match trimmed {
            Some(doc) => {
                let tables = referenced.iter().filter(|(s, _)| *s == name).count();
                generated::write(files, &file, &doc)?;
                report.push(Trimmed::Kept { file, tables });
            }
            None => {
                files.remove(&file)?;
                report.push(Trimmed::Deleted { file });
            }
        }
    }
    Ok(report)
}
