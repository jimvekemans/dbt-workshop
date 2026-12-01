use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use vdp_vaultspeed_domain::{Fingerprint, LedgerEntry};

use crate::ledger::{LedgerError, LedgerReader, LedgerSink, LedgerWriter, MemoryLedger};

#[derive(Debug)]
struct LockedFile {
    file: File,
    offset: u64,
    line_count: usize,
}

struct FileLockGuard(File);

impl Drop for FileLockGuard {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

fn acquire_lock(file: &File, path: &Path) -> Result<FileLockGuard, LedgerError> {
    let io = |source| LedgerError::Io {
        path: path.to_owned(),
        source,
    };
    let handle = file.try_clone().map_err(io)?;
    handle.lock().map_err(io)?;
    Ok(FileLockGuard(handle))
}

fn serialize_line(path: &Path, entry: &LedgerEntry) -> Result<String, LedgerError> {
    let mut line = serde_json::to_string(entry).map_err(|source| LedgerError::Corrupt {
        path: path.to_owned(),
        line: 0,
        source,
    })?;
    line.push('\n');
    Ok(line)
}

fn append_line(path: &Path, file: &mut File, line: &str) -> Result<u64, LedgerError> {
    let io = |source| LedgerError::Io {
        path: path.to_owned(),
        source,
    };
    let len = file.metadata().map_err(io)?.len();
    if len > 0 {
        file.seek(SeekFrom::Start(len - 1)).map_err(io)?;
        let mut last = [0u8; 1];
        file.read_exact(&mut last).map_err(io)?;
        if last[0] != b'\n' {
            file.write_all(b"\n").map_err(io)?;
        }
    }
    file.write_all(line.as_bytes()).map_err(io)?;
    file.flush().map_err(io)?;
    file.metadata().map_err(io).map(|m| m.len())
}

/// Append-only JSON-lines ledger, one entry per line. Diff-friendly in git.
#[derive(Debug)]
pub struct JsonlLedger {
    path: PathBuf,
    memory: MemoryLedger,
    state: Mutex<LockedFile>,
}

impl JsonlLedger {
    /// Opens (creating if needed) the ledger file and loads all entries.
    ///
    /// # Errors
    ///
    /// [`LedgerError::Io`] when the file cannot be created, read or appended to; [`LedgerError::Corrupt`] when a line is not
    /// a ledger entry.
    pub fn open(path: impl Into<PathBuf>) -> Result<Self, LedgerError> {
        Self::open_in(path, "")
    }

    /// Like [`JsonlLedger::open`]; unqualified object keys of older lines are qualified with `database` in
    /// memory (see [`MemoryLedger::from_entries_in`]). The file is never rewritten.
    ///
    /// # Errors
    ///
    /// As [`JsonlLedger::open`].
    pub fn open_in(path: impl Into<PathBuf>, database: &str) -> Result<Self, LedgerError> {
        let path = path.into();
        let io = |source| LedgerError::Io {
            path: path.clone(),
            source,
        };
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(io)?;
        }
        let mut file = OpenOptions::new()
            .create(true)
            .read(true)
            .append(true)
            .open(&path)
            .map_err(io)?;
        let lock = acquire_lock(&file, &path)?;
        file.seek(SeekFrom::Start(0)).map_err(io)?;
        let (entries, line_count) = read_entries_with_count(&file, &path)?;
        let offset = file.metadata().map_err(io)?.len();
        drop(lock);
        Ok(Self {
            memory: MemoryLedger::from_entries_in(database, entries),
            state: Mutex::new(LockedFile {
                file,
                offset,
                line_count,
            }),
            path,
        })
    }

    /// Reads the file into memory without creating or locking anything (preview runs).
    ///
    /// # Errors
    ///
    /// [`LedgerError::Io`] when the file exists but cannot be read; [`LedgerError::Corrupt`] when a line is not a ledger entry.
    pub fn snapshot(path: &Path) -> Result<MemoryLedger, LedgerError> {
        Self::snapshot_in(path, "")
    }

    /// Like [`JsonlLedger::snapshot`], qualifying unqualified keys with `database`.
    ///
    /// # Errors
    ///
    /// As [`JsonlLedger::snapshot`].
    pub fn snapshot_in(path: &Path, database: &str) -> Result<MemoryLedger, LedgerError> {
        let entries = if path.exists() {
            read_entries(path)?
        } else {
            Vec::new()
        };
        Ok(MemoryLedger::from_entries_in(database, entries))
    }

    /// The ledger file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    fn sync_new_lines(&self, state: &mut LockedFile) -> Result<(), LedgerError> {
        let io = |source| LedgerError::Io {
            path: self.path.clone(),
            source,
        };
        let len = state.file.metadata().map_err(io)?.len();
        if len <= state.offset {
            return Ok(());
        }
        state.file.seek(SeekFrom::Start(state.offset)).map_err(io)?;
        let mut bytes = Vec::new();
        state.file.read_to_end(&mut bytes).map_err(io)?;
        state.offset = state
            .offset
            .saturating_add(u64::try_from(bytes.len()).unwrap_or(u64::MAX));
        for line in BufReader::new(bytes.as_slice()).lines() {
            let line = line.map_err(io)?;
            state.line_count += 1;
            if line.trim().is_empty() {
                continue;
            }
            let entry: LedgerEntry =
                serde_json::from_str(&line).map_err(|source| LedgerError::Corrupt {
                    path: self.path.clone(),
                    line: state.line_count,
                    source,
                })?;
            if entry.sequence > self.memory.last_sequence()? {
                LedgerSink::append(&self.memory, &entry)?;
            }
        }
        Ok(())
    }
}

/// Write-only JSONL audit mirror used when the database ledger is the source of truth.
///
/// Unlike [`JsonlLedger::open`], opening a mirror does not read or parse existing lines, so an
/// older corrupted or truncated line never blocks startup; appends repair a missing trailing
/// newline under an advisory file lock.
#[derive(Debug)]
pub struct JsonlMirror {
    path: PathBuf,
    file: Mutex<File>,
}

impl JsonlMirror {
    /// Opens (creating if needed) the mirror file for locked appending without reading existing
    /// entries.
    ///
    /// # Errors
    ///
    /// [`LedgerError::Io`] when the mirror file or its parent directory cannot be opened.
    pub fn open(path: impl Into<PathBuf>) -> Result<Self, LedgerError> {
        let path = path.into();
        let io = |source| LedgerError::Io {
            path: path.clone(),
            source,
        };
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(io)?;
        }
        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .append(true)
            .open(&path)
            .map_err(io)?;
        Ok(Self {
            path,
            file: Mutex::new(file),
        })
    }

    /// The mirror file.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl LedgerSink for JsonlMirror {
    fn append(&self, entry: &LedgerEntry) -> Result<(), LedgerError> {
        let line = serialize_line(&self.path, entry)?;
        let mut file = self.file.lock().map_err(|_| LedgerError::Poisoned)?;
        let _flock = acquire_lock(&file, &self.path)?;
        append_line(&self.path, &mut file, &line)?;
        Ok(())
    }
}

fn read_entries(path: &Path) -> Result<Vec<LedgerEntry>, LedgerError> {
    let file = File::open(path).map_err(|source| LedgerError::Io {
        path: path.to_owned(),
        source,
    })?;
    let (entries, _) = read_entries_with_count(&file, path)?;
    Ok(entries)
}

fn read_entries_with_count(
    file: &File,
    path: &Path,
) -> Result<(Vec<LedgerEntry>, usize), LedgerError> {
    let mut entries = Vec::new();
    let mut line_count = 0;
    for (index, line) in BufReader::new(file).lines().enumerate() {
        line_count = index + 1;
        let line = line.map_err(|source| LedgerError::Io {
            path: path.to_owned(),
            source,
        })?;
        if line.trim().is_empty() {
            continue;
        }
        let entry = serde_json::from_str(&line).map_err(|source| LedgerError::Corrupt {
            path: path.to_owned(),
            line: line_count,
            source,
        })?;
        entries.push(entry);
    }
    Ok((entries, line_count))
}

impl LedgerReader for JsonlLedger {
    fn find_applied(
        &self,
        raw: Option<&Fingerprint>,
        effective: &Fingerprint,
    ) -> Result<Option<LedgerEntry>, LedgerError> {
        self.memory.find_applied(raw, effective)
    }

    fn latest_for_object(&self, object_key: &str) -> Result<Option<LedgerEntry>, LedgerError> {
        self.memory.latest_for_object(object_key)
    }

    fn object_history(&self, object_key: &str) -> Result<Vec<LedgerEntry>, LedgerError> {
        self.memory.object_history(object_key)
    }

    fn last_sequence(&self) -> Result<u64, LedgerError> {
        self.memory.last_sequence()
    }

    fn entries(&self) -> Result<Vec<LedgerEntry>, LedgerError> {
        self.memory.entries()
    }
}

impl LedgerWriter for JsonlLedger {
    fn record(&self, mut entry: LedgerEntry) -> Result<LedgerEntry, LedgerError> {
        let mut state = self.state.lock().map_err(|_| LedgerError::Poisoned)?;
        let _flock = acquire_lock(&state.file, &self.path)?;
        self.sync_new_lines(&mut state)?;
        entry.sequence = self.memory.last_sequence()? + 1;
        let line = serialize_line(&self.path, &entry)?;
        let new_offset = append_line(&self.path, &mut state.file, &line)?;
        state.offset = new_offset;
        state.line_count += 1;
        LedgerSink::append(&self.memory, &entry)?;
        Ok(entry)
    }
}

impl LedgerSink for JsonlLedger {
    fn append(&self, entry: &LedgerEntry) -> Result<(), LedgerError> {
        let line = serialize_line(&self.path, entry)?;
        let mut state = self.state.lock().map_err(|_| LedgerError::Poisoned)?;
        let _flock = acquire_lock(&state.file, &self.path)?;
        self.sync_new_lines(&mut state)?;
        let new_offset = append_line(&self.path, &mut state.file, &line)?;
        state.offset = new_offset;
        state.line_count += 1;
        if entry.sequence > self.memory.last_sequence()? {
            LedgerSink::append(&self.memory, entry)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use vdp_vaultspeed_domain::LedgerOutcome;

    use super::*;
    use crate::ledger::memory::tests::entry;

    #[test]
    fn survives_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ledger/LDV.jsonl");
        {
            let ledger = JsonlLedger::open(&path).unwrap();
            ledger
                .record(entry(Some("a"), "a", LedgerOutcome::Applied))
                .unwrap();
            ledger
                .record(entry(Some("b"), "b", LedgerOutcome::Failed))
                .unwrap();
        }
        let reopened = JsonlLedger::open(&path).unwrap();
        assert_eq!(reopened.entries().unwrap().len(), 2);
        assert_eq!(reopened.last_sequence().unwrap(), 2);
        assert!(
            reopened
                .find_applied(Some(&Fingerprint::of("a")), &Fingerprint::of("a"))
                .unwrap()
                .is_some()
        );
        assert!(
            reopened
                .find_applied(Some(&Fingerprint::of("b")), &Fingerprint::of("b"))
                .unwrap()
                .is_none()
        );
        let next = reopened
            .record(entry(Some("c"), "c", LedgerOutcome::Applied))
            .unwrap();
        assert_eq!(next.sequence, 3);
    }

    #[test]
    fn snapshots_never_create_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ledger/LDV.jsonl");
        assert_eq!(
            JsonlLedger::snapshot(&path)
                .unwrap()
                .last_sequence()
                .unwrap(),
            0
        );
        assert!(!path.exists());
    }

    #[test]
    fn reports_corrupt_lines() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bad.jsonl");
        fs::write(&path, "{not json}\n").unwrap();
        assert!(matches!(
            JsonlLedger::open(&path),
            Err(LedgerError::Corrupt { line: 1, .. })
        ));
    }

    #[test]
    fn renamed_to_round_trips_and_old_lines_still_parse() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("LDV.jsonl");
        {
            let ledger = JsonlLedger::open(&path).unwrap();
            let mut moved = entry(Some("a"), "a", LedgerOutcome::Applied);
            moved.statement_kind = "ALTER TABLE RENAME".into();
            moved.renamed_to = Some("relation:s.u".into());
            ledger.record(moved).unwrap();
            ledger
                .record(entry(Some("b"), "b", LedgerOutcome::Applied))
                .unwrap();
        }
        let text = fs::read_to_string(&path).unwrap();
        let lines: Vec<_> = text.lines().collect();
        assert!(lines[0].contains("\"renamed_to\":\"relation:s.u\""));
        assert!(
            !lines[1].contains("renamed_to"),
            "absent when there is none"
        );

        // A line written before the field existed.
        let old: serde_json::Value = serde_json::from_str(lines[1]).unwrap();
        assert!(old.get("renamed_to").is_none());
        let reopened = JsonlLedger::open(&path).unwrap();
        let entries = reopened.entries().unwrap();
        assert_eq!(entries[0].renamed_to.as_deref(), Some("relation:s.u"));
        assert_eq!(entries[1].renamed_to, None);
        assert_eq!(reopened.object_history("relation:s.u").unwrap().len(), 1);
    }

    #[test]
    fn concurrent_writers_sync_before_sequence_and_repair_missing_newline() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("LDV.jsonl");

        let first = JsonlLedger::open(&path).unwrap();
        let second = JsonlLedger::open(&path).unwrap();

        let e1 = first
            .record(entry(Some("a"), "a", LedgerOutcome::Applied))
            .unwrap();
        assert_eq!(e1.sequence, 1);

        // Simulate another writer leaving a valid JSON entry without a trailing newline.
        let text = fs::read_to_string(&path).unwrap();
        fs::write(&path, text.trim_end_matches('\n')).unwrap();

        let e2 = second
            .record(entry(Some("b"), "b", LedgerOutcome::Applied))
            .unwrap();
        assert_eq!(e2.sequence, 2);

        let reopened = JsonlLedger::open(&path).unwrap();
        assert_eq!(reopened.entries().unwrap().len(), 2);
        assert_eq!(reopened.last_sequence().unwrap(), 2);
    }

    #[test]
    fn mirror_appends_without_parsing_corrupt_history_and_repairs_newline() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mirror.jsonl");
        fs::write(&path, "{truncated line without newline").unwrap();

        let mirror = JsonlMirror::open(&path).unwrap();
        let mut e = entry(Some("a"), "a", LedgerOutcome::Applied);
        e.sequence = 7;
        mirror.append(&e).unwrap();

        let contents = fs::read_to_string(&path).unwrap();
        let lines: Vec<_> = contents.lines().collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0], "{truncated line without newline");
        let parsed: LedgerEntry = serde_json::from_str(lines[1]).unwrap();
        assert_eq!(parsed.sequence, 7);
    }
}
