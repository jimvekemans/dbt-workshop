//! The file work of source maintenance, as a port: [`DiskFiles`] writes, [`PreviewFiles`] only records.
//!
//! Reads stay direct (`std::fs`); only writes and removals go through [`SourceFiles`], so a preview is one swapped
//! adapter and never touches the project.

use std::fmt::Debug;
use std::fs::{self, File, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

use crate::SourcesError;

/// Whether the file work happens or is only shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunMode {
    /// Files are written and removed.
    Apply,
    /// Nothing is touched; the adapter records what would have been done.
    Preview,
}

impl RunMode {
    /// Whether this is a preview.
    pub fn is_preview(self) -> bool {
        self == Self::Preview
    }
}

/// Where source files are written to and removed from.
pub trait SourceFiles: Send + Sync + Debug {
    /// Whether this adapter changes files ([`RunMode::Apply`]) or only records ([`RunMode::Preview`]).
    fn run_mode(&self) -> RunMode;

    /// Replaces (or creates) `path` with `content`, creating its directory.
    ///
    /// # Errors
    ///
    /// [`SourcesError::Io`] naming the path when the directory or the file cannot be written.
    fn write(&self, path: &Path, content: &str) -> Result<(), SourcesError>;

    /// Removes the file `path`.
    ///
    /// # Errors
    ///
    /// [`SourcesError::Io`] naming the path when it cannot be removed.
    fn remove(&self, path: &Path) -> Result<(), SourcesError>;
}

/// [`SourceFiles`] on disk. A write goes to a temporary file in the target's directory, is flushed to disk and then
/// renamed over the target (keeping its permissions), so an interrupt or a full disk never leaves a truncated file.
#[derive(Debug, Clone, Copy, Default)]
pub struct DiskFiles;

impl SourceFiles for DiskFiles {
    fn run_mode(&self) -> RunMode {
        RunMode::Apply
    }

    fn write(&self, path: &Path, content: &str) -> Result<(), SourcesError> {
        let io = |source| SourcesError::Io {
            path: path.to_owned(),
            source,
        };
        let dir = path
            .parent()
            .filter(|d| !d.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        fs::create_dir_all(dir).map_err(io)?;
        let existing = match fs::metadata(path) {
            Ok(metadata) => Some(metadata.permissions()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(io(e)),
        };
        let (temporary, mut file) = create_temporary(dir, path).map_err(io)?;
        let written = (|| {
            file.write_all(content.as_bytes())?;
            file.sync_all()?;
            if let Some(permissions) = existing {
                fs::set_permissions(&temporary, permissions)?;
            }
            drop(file);
            fs::rename(&temporary, path)
        })();
        if let Err(source) = written {
            // Best effort: the error that matters is the one about the target.
            let _ = fs::remove_file(&temporary);
            return Err(io(source));
        }
        Ok(())
    }

    fn remove(&self, path: &Path) -> Result<(), SourcesError> {
        fs::remove_file(path).map_err(|source| SourcesError::Io {
            path: path.to_owned(),
            source,
        })
    }
}

/// A new, empty file next to `target` (`.<name>.vdp-<pid>-<n>.tmp`), opened exclusively.
fn create_temporary(dir: &Path, target: &Path) -> std::io::Result<(PathBuf, File)> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let name = target
        .file_name()
        .map_or_else(|| "sources".into(), |n| n.to_string_lossy());
    loop {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let candidate = dir.join(format!(".{name}.vdp-{}-{n}.tmp", std::process::id()));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => return Ok((candidate, file)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
}

/// One change a [`PreviewFiles`] recorded instead of making it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlannedChange {
    Write { path: PathBuf, content: String },
    Remove { path: PathBuf },
}

impl PlannedChange {
    /// The file the change is about.
    pub fn path(&self) -> &Path {
        match self {
            Self::Write { path, .. } | Self::Remove { path } => path,
        }
    }
}

/// [`SourceFiles`] that touches nothing and records every write and removal, in order.
#[derive(Debug, Default)]
pub struct PreviewFiles {
    changes: Mutex<Vec<PlannedChange>>,
}

impl PreviewFiles {
    /// An empty recorder.
    pub fn new() -> Self {
        Self::default()
    }

    /// What would have been written and removed, in the order it was asked for.
    pub fn changes(&self) -> Vec<PlannedChange> {
        self.changes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn record(&self, change: PlannedChange) {
        self.changes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(change);
    }
}

impl SourceFiles for PreviewFiles {
    fn run_mode(&self) -> RunMode {
        RunMode::Preview
    }

    fn write(&self, path: &Path, content: &str) -> Result<(), SourcesError> {
        self.record(PlannedChange::Write {
            path: path.to_owned(),
            content: content.to_owned(),
        });
        Ok(())
    }

    fn remove(&self, path: &Path) -> Result<(), SourcesError> {
        self.record(PlannedChange::Remove {
            path: path.to_owned(),
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disk_writes_replace_the_file_and_leave_no_temporary_behind() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("models/sources/sources_db.yml");
        DiskFiles.write(&file, "first\n").unwrap();
        DiskFiles.write(&file, "second\n").unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "second\n");
        let names: Vec<String> = fs::read_dir(file.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["sources_db.yml"]);
        DiskFiles.remove(&file).unwrap();
        assert!(!file.exists());
    }

    #[cfg(unix)]
    #[test]
    fn disk_writes_keep_the_permissions_of_the_target() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("sources_db.yml");
        fs::write(&file, "old\n").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o640)).unwrap();
        DiskFiles.write(&file, "new\n").unwrap();
        assert_eq!(
            fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o640
        );
    }

    #[test]
    fn disk_errors_name_the_path() {
        let dir = tempfile::tempdir().unwrap();
        // The parent "directory" is a file: neither the directory nor the temporary file can be created.
        let blocker = dir.path().join("blocker");
        fs::write(&blocker, "").unwrap();
        let file = blocker.join("sources_db.yml");
        let error = DiskFiles.write(&file, "x").unwrap_err();
        assert!(
            matches!(&error, SourcesError::Io { path, .. } if *path == file),
            "{error:?}"
        );
        let error = DiskFiles
            .remove(&dir.path().join("absent.yml"))
            .unwrap_err();
        assert!(error.to_string().contains("absent.yml"), "{error}");
    }

    #[test]
    fn preview_records_and_touches_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("sources_db.yml");
        let preview = PreviewFiles::new();
        preview.write(&file, "x\n").unwrap();
        preview.remove(&file).unwrap();
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
        assert_eq!(
            preview.changes(),
            [
                PlannedChange::Write {
                    path: file.clone(),
                    content: "x\n".into()
                },
                PlannedChange::Remove { path: file }
            ]
        );
        assert!(preview.run_mode().is_preview());
        assert!(!DiskFiles.run_mode().is_preview());
    }
}
