use std::collections::BTreeSet;
use std::fmt::Debug;
use std::fs;
use std::path::{Path, PathBuf};

use vdp_vaultspeed_domain::{RelPath, SourceKind};
use walkdir::WalkDir;

use crate::sources::{DiscoveredSource, SourceError, SourceLocation};

/// Whether lifecycle operations mutate staging or only describe what would happen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LifecycleMode {
    #[default]
    Apply,
    Preview,
}

/// What [`ZipArchiveLifecycle`] does when a generation zip fails.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ArchiveOnFailure {
    #[default]
    KeepStaged,
    Archive,
}

/// How a source fared, as far as housekeeping is concerned.
#[derive(Debug, Clone)]
pub struct SourceOutcome<'a> {
    pub source: &'a DiscoveredSource,
    /// No statement failed, nothing was halted and nothing else went wrong.
    pub succeeded: bool,
    /// Files (relative to the source root) whose groups all completed: executed without
    /// failure or legitimately skipped. Anything not listed (failed, halted, unreadable)
    /// is treated as not done.
    pub completed_files: BTreeSet<RelPath>,
}

/// What happens to a source's staged files after processing.
pub trait SourceLifecycle: Send + Sync + Debug {
    /// Whether the lifecycle handles sources of `kind`.
    fn supports(&self, kind: &SourceKind) -> bool;

    /// Returns human-readable notes for the report.
    ///
    /// # Errors
    ///
    /// [`SourceError::Io`] when a file cannot be read or written while moving or removing files, or
    /// [`SourceError::ArchiveConflict`] when the archive already contains a different zip with the
    /// same name.
    fn complete(&self, outcome: &SourceOutcome<'_>) -> Result<Vec<String>, SourceError>;
}

/// Moves each completed PML script to `deployed/PML`, overwriting the previous version.
/// Scripts that failed, were never reached (halted run) or could not be parsed stay
/// staged, so the next run retries them.
#[derive(Debug, Clone)]
pub struct PmlLifecycle {
    deployed_dir: PathBuf,
    mode: LifecycleMode,
}

impl PmlLifecycle {
    /// Creates the lifecycle that moves completed scripts into `deployed_pml_dir`.
    pub const fn new(deployed_pml_dir: PathBuf) -> Self {
        Self {
            deployed_dir: deployed_pml_dir,
            mode: LifecycleMode::Apply,
        }
    }

    /// Creates a preview-only PML lifecycle that reports planned moves without modifying files.
    pub const fn preview(deployed_pml_dir: PathBuf) -> Self {
        Self {
            deployed_dir: deployed_pml_dir,
            mode: LifecycleMode::Preview,
        }
    }
}

impl SourceLifecycle for PmlLifecycle {
    fn supports(&self, kind: &SourceKind) -> bool {
        matches!(kind, SourceKind::Pml)
    }

    fn complete(&self, outcome: &SourceOutcome<'_>) -> Result<Vec<String>, SourceError> {
        let SourceLocation::Directory(staging) = &outcome.source.location else {
            return Ok(Vec::new());
        };
        let mut notes = Vec::new();
        for entry in WalkDir::new(staging).sort_by_file_name() {
            let entry = entry.map_err(|e| SourceError::Io {
                path: staging.clone(),
                source: e.into(),
            })?;
            let path = entry.path();
            if !entry.file_type().is_file()
                || !path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("sql"))
            {
                continue;
            }
            let rel = RelPath::new(path.strip_prefix(staging).unwrap_or(path).to_string_lossy());
            if !outcome.completed_files.contains(&rel) {
                notes.push(format!(
                    "kept PML script {rel} in staging: it did not complete"
                ));
                continue;
            }
            let target = self.deployed_dir.join(rel.as_str());
            if self.mode == LifecycleMode::Preview {
                notes.push(format!(
                    "would move PML script {rel} to {}",
                    target.display()
                ));
                continue;
            }
            move_file(path, &target)?;
            notes.push(format!("moved PML script {rel} to {}", target.display()));
        }
        Ok(notes)
    }
}

/// Moves processed generation zips to `deployed/archive`.
///
/// With [`ArchiveOnFailure::KeepStaged`] a zip with failures stays in staging, so the next
/// pipeline retries it; the ledger makes the retry skip everything that already ran.
#[derive(Debug, Clone)]
pub struct ZipArchiveLifecycle {
    archive_dir: PathBuf,
    on_failure: ArchiveOnFailure,
    mode: LifecycleMode,
}

impl ZipArchiveLifecycle {
    /// Creates the lifecycle that moves processed zips into `archive_dir`.
    pub const fn new(archive_dir: PathBuf, on_failure: ArchiveOnFailure) -> Self {
        Self {
            archive_dir,
            on_failure,
            mode: LifecycleMode::Apply,
        }
    }

    /// Creates a preview-only archive lifecycle that reports planned moves without touching disk.
    pub const fn preview(archive_dir: PathBuf, on_failure: ArchiveOnFailure) -> Self {
        Self {
            archive_dir,
            on_failure,
            mode: LifecycleMode::Preview,
        }
    }
}

impl SourceLifecycle for ZipArchiveLifecycle {
    fn supports(&self, kind: &SourceKind) -> bool {
        matches!(kind, SourceKind::Generation(_))
    }

    fn complete(&self, outcome: &SourceOutcome<'_>) -> Result<Vec<String>, SourceError> {
        let SourceLocation::Zip(zip) = &outcome.source.location else {
            return Ok(Vec::new());
        };
        let name = zip.file_name().unwrap_or_default();
        if !outcome.succeeded && self.on_failure == ArchiveOnFailure::KeepStaged {
            return Ok(vec![format!(
                "kept {} in staging because of failures; the next run retries it",
                name.to_string_lossy()
            )]);
        }
        let target = self.archive_dir.join(name);
        if self.mode == LifecycleMode::Preview {
            return Ok(vec![format!(
                "would archive {} to {}",
                zip.display(),
                target.display()
            )]);
        }
        if target.exists() {
            let staged_bytes = fs::read(zip).map_err(SourceError::io(zip))?;
            let archived_bytes = fs::read(&target).map_err(SourceError::io(&target))?;
            if staged_bytes == archived_bytes {
                fs::remove_file(zip).map_err(SourceError::io(zip))?;
                return Ok(vec![format!(
                    "{} was already archived with identical contents; removed the staged duplicate",
                    name.to_string_lossy()
                )]);
            }
            return Err(SourceError::ArchiveConflict {
                staged: zip.clone(),
                archived: target,
            });
        }
        move_file(zip, &target)?;
        Ok(vec![format!(
            "archived {} to {}",
            name.to_string_lossy(),
            target.display()
        )])
    }
}

/// `rename`, falling back to copy + delete across file systems.
fn move_file(from: &Path, to: &Path) -> Result<(), SourceError> {
    if let Some(dir) = to.parent() {
        fs::create_dir_all(dir).map_err(SourceError::io(dir))?;
    }
    if fs::rename(from, to).is_ok() {
        return Ok(());
    }
    fs::copy(from, to).map_err(SourceError::io(to))?;
    fs::remove_file(from).map_err(SourceError::io(from))
}

#[cfg(test)]
mod tests {
    use vdp_vaultspeed_domain::Priority;

    use super::*;

    fn pml_source(dir: &Path) -> DiscoveredSource {
        DiscoveredSource {
            kind: SourceKind::Pml,
            priority: Priority::HIGHEST,
            location: SourceLocation::Directory(dir.to_owned()),
        }
    }

    #[test]
    fn pml_moves_successes_keeps_failures_and_never_touches_preview() {
        let staging = tempfile::tempdir().unwrap();
        let deployed = tempfile::tempdir().unwrap();
        fs::write(staging.path().join("ok_script.sql"), "SELECT 1").unwrap();
        fs::write(staging.path().join("Failing_Script.sql"), "SELEC 1").unwrap();
        let source = pml_source(staging.path());
        let lifecycle = PmlLifecycle::new(deployed.path().to_owned());
        let preview_lifecycle = PmlLifecycle::preview(deployed.path().to_owned());
        fs::write(staging.path().join("never_reached.sql"), "SELECT 2").unwrap();
        let outcome = SourceOutcome {
            source: &source,
            succeeded: false,
            completed_files: BTreeSet::from([RelPath::new("ok_script.sql")]),
        };

        preview_lifecycle.complete(&outcome).unwrap();
        assert!(
            staging.path().join("ok_script.sql").exists(),
            "preview must not move files"
        );

        lifecycle.complete(&outcome).unwrap();
        assert!(!staging.path().join("ok_script.sql").exists());
        assert!(deployed.path().join("ok_script.sql").exists());
        assert!(
            staging.path().join("Failing_Script.sql").exists(),
            "failed scripts stay staged"
        );
        assert!(
            staging.path().join("never_reached.sql").exists(),
            "unexecuted scripts stay staged"
        );
    }

    #[test]
    fn zip_with_failures_stays_staged_unless_configured() {
        let staging = tempfile::tempdir().unwrap();
        let archive = tempfile::tempdir().unwrap();
        let zip = staging.path().join("12_DDL.zip");
        fs::write(&zip, "zip").unwrap();
        let source = DiscoveredSource {
            kind: SourceKind::Generation("12_DDL".parse().unwrap()),
            priority: Priority::new(1012),
            location: SourceLocation::Zip(zip.clone()),
        };
        let failed = SourceOutcome {
            source: &source,
            succeeded: false,
            completed_files: BTreeSet::new(),
        };

        ZipArchiveLifecycle::new(archive.path().to_owned(), ArchiveOnFailure::KeepStaged)
            .complete(&failed)
            .unwrap();
        assert!(zip.exists());

        ZipArchiveLifecycle::new(archive.path().to_owned(), ArchiveOnFailure::Archive)
            .complete(&failed)
            .unwrap();
        assert!(!zip.exists());
        assert!(archive.path().join("12_DDL.zip").exists());
    }

    #[test]
    fn existing_archive_removes_identical_duplicate_and_errors_on_conflict() {
        let staging = tempfile::tempdir().unwrap();
        let archive = tempfile::tempdir().unwrap();
        let staged = staging.path().join("12_DDL.zip");
        let archived = archive.path().join("12_DDL.zip");
        let source = DiscoveredSource {
            kind: SourceKind::Generation("12_DDL".parse().unwrap()),
            priority: Priority::new(1012),
            location: SourceLocation::Zip(staged.clone()),
        };
        let ok = SourceOutcome {
            source: &source,
            succeeded: true,
            completed_files: BTreeSet::new(),
        };
        let lifecycle =
            ZipArchiveLifecycle::new(archive.path().to_owned(), ArchiveOnFailure::KeepStaged);

        fs::write(&staged, "same bytes").unwrap();
        fs::write(&archived, "same bytes").unwrap();
        lifecycle.complete(&ok).unwrap();
        assert!(!staged.exists());

        fs::write(&staged, "new bytes").unwrap();
        let err = lifecycle.complete(&ok).unwrap_err();
        assert!(matches!(err, SourceError::ArchiveConflict { .. }));
        assert!(staged.exists());
    }
}
