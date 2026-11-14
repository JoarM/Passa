//! `FsStorage`: the built-in `StorageProvider` for Windows and macOS.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

use passa_protocol::limits::PARTIAL_FILE_EXTENSION;
use passa_protocol::offer::TransferId;
use passa_protocol::path::{comparison_key, validate_path};

use crate::names::{MAX_CONFLICT_NUMBER, NameRules, fit_name, numbered_name, sanitize_component};
use crate::provider::{FileHandle, OutputFile, StorageError, StorageProvider};

/// Writes received files into a receive folder on the local file system.
///
/// - Each incoming file is written to `<name>.passapart` in its destination
///   folder, so the final rename stays on one volume.
/// - Committing never replaces an existing file: it picks `name (1).ext`,
///   `name (2).ext`, … instead (protocol.md §8.3).
/// - A top-level folder in a transfer that already exists gets the same
///   treatment, so `Photos/` arrives as `Photos (1)/` and is never merged
///   into an existing folder.
/// - Names the file system can't store are fixed (§8.2).
///
/// Sources are plain paths: [`open_source`](StorageProvider::open_source)
/// treats the source ID as a path.
#[derive(Debug)]
pub struct FsStorage {
    root: PathBuf,
    rules: NameRules,
    state: Mutex<State>,
    /// Lists the temporary files that exist, so they can be deleted after a
    /// crash. See [`with_journal`](Self::with_journal).
    journal: Option<PathBuf>,
}

#[derive(Debug, Default)]
struct State {
    next_output: u64,
    outputs: HashMap<String, Output>,
    transfers: HashMap<TransferId, TransferState>,
}

#[derive(Debug, Default)]
struct TransferState {
    /// Offered top-level folder (comparison key) → local folder name.
    top_level: HashMap<String, String>,
}

#[derive(Debug)]
struct Output {
    transfer: TransferId,
    temp: PathBuf,
    dir: PathBuf,
    name: String,
}

impl FsStorage {
    /// Receives into `root`, using the current platform's name rules. The
    /// folder is created when the first file arrives.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self::with_name_rules(root, NameRules::native())
    }

    /// Like [`new`](Self::new) with explicit name rules, e.g. to test the
    /// Windows rules on another platform.
    pub fn with_name_rules(root: impl Into<PathBuf>, rules: NameRules) -> Self {
        Self {
            root: root.into(),
            rules,
            state: Mutex::new(State::default()),
            journal: None,
        }
    }

    /// Keeps a list of the temporary files that exist in `journal`, a file in
    /// the app's data folder. If the app crashes or the power fails during a
    /// transfer, [`recover_journal`](Self::recover_journal) deletes them on the
    /// next start, so no partial files are left behind.
    pub fn with_journal(mut self, journal: impl Into<PathBuf>) -> Self {
        self.journal = Some(journal.into());
        self
    }

    /// Deletes the temporary files listed in `journal` by an earlier run, then
    /// the journal itself. Call it before creating the `FsStorage` that uses
    /// the journal. Returns how many files were deleted.
    ///
    /// Only files ending in `.passapart` are deleted, so a damaged journal
    /// can't remove anything else.
    pub fn recover_journal(journal: &Path) -> usize {
        let Ok(contents) = fs::read_to_string(journal) else {
            return 0;
        };
        let suffix = format!(".{PARTIAL_FILE_EXTENSION}");
        let deleted = contents
            .lines()
            .filter(|line| line.ends_with(&suffix))
            .filter(|line| fs::remove_file(line).is_ok())
            .count();
        let _ = fs::remove_file(journal);
        deleted
    }

    /// Rewrites the journal from the current outputs. Errors are ignored: the
    /// journal only helps clean up after a crash.
    fn write_journal(&self, state: &State) {
        let Some(journal) = &self.journal else {
            return;
        };
        if state.outputs.is_empty() {
            let _ = fs::remove_file(journal);
            return;
        }
        let mut contents = String::new();
        for output in state.outputs.values() {
            contents.push_str(&output.temp.to_string_lossy());
            contents.push('\n');
        }
        let tmp = journal.with_extension("tmp");
        if fs::write(&tmp, contents).is_ok() {
            let _ = fs::rename(&tmp, journal);
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn state(&self) -> MutexGuard<'_, State> {
        // Every update to State is a single insert or remove, so a panic
        // can't leave it inconsistent.
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Creates (if needed) and returns the local folder for the offered
    /// folder `components`, resolving the top-level folder name once per
    /// transfer.
    fn local_dir(
        &self,
        state: &mut State,
        transfer: &TransferId,
        components: &[&str],
    ) -> Result<PathBuf, StorageError> {
        fs::create_dir_all(&self.root)?;
        let Some((top, rest)) = components.split_first() else {
            return Ok(self.root.clone());
        };

        let key = comparison_key(top);
        let transfer_state = state.transfers.entry(*transfer).or_default();
        let top_name = match transfer_state.top_level.get(&key) {
            Some(name) => name.clone(),
            None => {
                let name = self.create_new_dir(&sanitize_component(top, self.rules))?;
                transfer_state.top_level.insert(key, name.clone());
                name
            }
        };

        let mut dir = self.root.join(top_name);
        for component in rest {
            dir.push(sanitize_component(component, self.rules));
        }
        fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    /// Creates a new folder in the root named `name`, or `name (n)` if that
    /// exists. Returns the name used.
    fn create_new_dir(&self, name: &str) -> Result<String, StorageError> {
        for n in 0..=MAX_CONFLICT_NUMBER {
            let candidate = numbered_name(name, n);
            match fs::create_dir(self.root.join(&candidate)) {
                Ok(()) => return Ok(candidate),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.into()),
            }
        }
        Err(StorageError::Io(format!("too many folders named {name:?}")))
    }

    fn split(relative_path: &str) -> Result<(Vec<&str>, &str), StorageError> {
        validate_path(relative_path)
            .map_err(|e| StorageError::InvalidPath(format!("{relative_path}: {e}")))?;
        let mut components: Vec<&str> = relative_path.split('/').collect();
        // A valid path has at least one component.
        let last = components.pop().unwrap_or_default();
        Ok((components, last))
    }
}

impl StorageProvider for FsStorage {
    fn open_source(&self, source_id: &str) -> Result<FileHandle, StorageError> {
        let path = PathBuf::from(source_id);
        if !fs::metadata(&path)?.is_file() {
            return Err(StorageError::NotFound);
        }
        Ok(FileHandle::Path(path))
    }

    fn release_source(&self, _source_id: &str) {}

    fn create_directory(
        &self,
        transfer: &TransferId,
        relative_path: &str,
    ) -> Result<(), StorageError> {
        let (mut components, last) = Self::split(relative_path)?;
        components.push(last);
        let mut state = self.state();
        self.local_dir(&mut state, transfer, &components)?;
        Ok(())
    }

    fn create_output(
        &self,
        transfer: &TransferId,
        relative_path: &str,
        _size: u64,
    ) -> Result<OutputFile, StorageError> {
        let (dirs, file_name) = Self::split(relative_path)?;
        let mut state = self.state();
        let dir = self.local_dir(&mut state, transfer, &dirs)?;
        let name = sanitize_component(file_name, self.rules);

        let suffix = format!(".{PARTIAL_FILE_EXTENSION}");
        let mut temp = None;
        for n in 0..=MAX_CONFLICT_NUMBER {
            let insert = if n == 0 {
                String::new()
            } else {
                format!(" ({n})")
            };
            let candidate = dir.join(fit_name(&name, &insert, &suffix));
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&candidate)
            {
                Ok(_) => {
                    temp = Some(candidate);
                    break;
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.into()),
            }
        }
        let temp =
            temp.ok_or_else(|| StorageError::Io(format!("too many files named {name:?}")))?;

        let output_id = format!("out-{}", state.next_output);
        state.next_output += 1;
        state.outputs.insert(
            output_id.clone(),
            Output {
                transfer: *transfer,
                temp: temp.clone(),
                dir,
                name,
            },
        );
        self.write_journal(&state);
        Ok(OutputFile {
            output_id,
            handle: FileHandle::Path(temp),
        })
    }

    fn commit_output(
        &self,
        output_id: &str,
        modified_unix_ms: Option<i64>,
    ) -> Result<String, StorageError> {
        let mut state = self.state();
        let output = state
            .outputs
            .get(output_id)
            .ok_or(StorageError::UnknownOutput)?;

        if let Some(modified) = modified_unix_ms.and_then(system_time_from_unix_ms) {
            // Keeping the modification time is best effort (protocol.md §6.2).
            let _ = fs::OpenOptions::new()
                .write(true)
                .open(&output.temp)
                .and_then(|file| file.set_modified(modified));
        }

        let final_path = place_without_overwrite(&output.temp, &output.dir, &output.name)?;
        state.outputs.remove(output_id);
        self.write_journal(&state);
        Ok(final_path.to_string_lossy().into_owned())
    }

    fn discard_output(&self, output_id: &str) {
        let mut state = self.state();
        if let Some(output) = state.outputs.remove(output_id) {
            let _ = fs::remove_file(output.temp);
            self.write_journal(&state);
        }
    }

    fn end_transfer(&self, transfer: &TransferId) {
        let mut state = self.state();
        state.transfers.remove(transfer);
        let leftover: Vec<String> = state
            .outputs
            .iter()
            .filter(|(_, output)| output.transfer == *transfer)
            .map(|(id, _)| id.clone())
            .collect();
        for id in leftover {
            if let Some(output) = state.outputs.remove(&id) {
                let _ = fs::remove_file(output.temp);
            }
        }
        self.write_journal(&state);
    }

    fn free_space(&self) -> Option<u64> {
        // The receive folder may not exist yet; measure its nearest
        // existing parent, which is on the same volume in practice.
        let existing = self.root.ancestors().find(|p| p.is_dir())?;
        fs4::available_space(existing).ok()
    }
}

/// Moves `temp` to `dir/name`, or `dir/name (n).ext` if a file with that
/// name exists. Never replaces an existing file.
///
/// `fs::rename` replaces existing files on every platform, so this creates
/// a hard link first, which fails if the name is taken, and then removes the
/// temporary name. File systems without hard links (FAT, exFAT) fall back to
/// checking the name and renaming, which leaves a tiny window for a race
/// with another program.
fn place_without_overwrite(temp: &Path, dir: &Path, name: &str) -> Result<PathBuf, StorageError> {
    let mut links_work = true;
    for n in 0..=MAX_CONFLICT_NUMBER {
        let candidate = dir.join(numbered_name(name, n));
        if links_work {
            match fs::hard_link(temp, &candidate) {
                Ok(()) => {
                    // If this fails the file is still complete under its
                    // final name; only the temporary name is left over.
                    let _ = fs::remove_file(temp);
                    return Ok(candidate);
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(e.into()),
                Err(_) => links_work = false,
            }
        }
        if candidate.try_exists()? {
            continue;
        }
        fs::rename(temp, &candidate)?;
        return Ok(candidate);
    }
    Err(StorageError::Io(format!("too many files named {name:?}")))
}

fn system_time_from_unix_ms(ms: i64) -> Option<SystemTime> {
    let offset = Duration::from_millis(ms.unsigned_abs());
    if ms >= 0 {
        SystemTime::UNIX_EPOCH.checked_add(offset)
    } else {
        SystemTime::UNIX_EPOCH.checked_sub(offset)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const T1: TransferId = [1; 16];
    const T2: TransferId = [2; 16];

    fn storage() -> (tempfile::TempDir, FsStorage) {
        let dir = tempfile::tempdir().unwrap();
        let storage = FsStorage::new(dir.path().join("Downloads"));
        (dir, storage)
    }

    fn handle_path(output: &OutputFile) -> &Path {
        match &output.handle {
            FileHandle::Path(path) => path,
            FileHandle::Fd(_) => panic!("FsStorage returns paths"),
        }
    }

    /// Creates, writes and commits a file. Returns the final path.
    fn receive(storage: &FsStorage, transfer: &TransferId, path: &str, data: &[u8]) -> PathBuf {
        let output = storage
            .create_output(transfer, path, data.len() as u64)
            .unwrap();
        fs::write(handle_path(&output), data).unwrap();
        PathBuf::from(storage.commit_output(&output.output_id, None).unwrap())
    }

    /// Every file under `dir`, relative, with `/` separators, sorted.
    fn tree(dir: &Path) -> Vec<String> {
        let mut found = Vec::new();
        let mut stack = vec![dir.to_path_buf()];
        while let Some(current) = stack.pop() {
            for entry in fs::read_dir(&current).unwrap() {
                let entry = entry.unwrap();
                let path = entry.path();
                let relative = path
                    .strip_prefix(dir)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                if entry.file_type().unwrap().is_dir() {
                    found.push(format!("{relative}/"));
                    stack.push(path);
                } else {
                    found.push(relative);
                }
            }
        }
        found.sort();
        found
    }

    fn no_partial_files(dir: &Path) {
        let partial: Vec<String> = tree(dir)
            .into_iter()
            .filter(|p| p.ends_with(".passapart"))
            .collect();
        assert!(partial.is_empty(), "left over: {partial:?}");
    }

    #[test]
    fn receives_a_file() {
        let (_dir, storage) = storage();
        let output = storage.create_output(&T1, "hello.txt", 5).unwrap();
        let temp = handle_path(&output).to_path_buf();
        assert_eq!(temp.file_name().unwrap(), "hello.txt.passapart");
        assert_eq!(temp.parent().unwrap(), storage.root());
        fs::write(&temp, b"hello").unwrap();

        let saved = storage.commit_output(&output.output_id, None).unwrap();
        assert_eq!(PathBuf::from(saved), storage.root().join("hello.txt"));
        assert_eq!(
            fs::read(storage.root().join("hello.txt")).unwrap(),
            b"hello"
        );
        assert_eq!(tree(storage.root()), ["hello.txt"]);
    }

    #[test]
    fn empty_file() {
        let (_dir, storage) = storage();
        let output = storage.create_output(&T1, "empty", 0).unwrap();
        storage.commit_output(&output.output_id, None).unwrap();
        assert_eq!(fs::read(storage.root().join("empty")).unwrap(), b"");
    }

    #[test]
    fn never_overwrites_existing_files() {
        let (_dir, storage) = storage();
        fs::create_dir_all(storage.root()).unwrap();
        fs::write(storage.root().join("a.txt"), b"original").unwrap();

        let first = receive(&storage, &T1, "a.txt", b"one");
        let second = receive(&storage, &T2, "a.txt", b"two");
        assert_eq!(first.file_name().unwrap(), "a (1).txt");
        assert_eq!(second.file_name().unwrap(), "a (2).txt");
        assert_eq!(fs::read(storage.root().join("a.txt")).unwrap(), b"original");
        assert_eq!(fs::read(&first).unwrap(), b"one");
        assert_eq!(fs::read(&second).unwrap(), b"two");
    }

    #[test]
    fn file_created_while_receiving_is_not_overwritten() {
        let (_dir, storage) = storage();
        let output = storage.create_output(&T1, "race.txt", 3).unwrap();
        fs::write(handle_path(&output), b"new").unwrap();
        // Another program creates the final name before the commit.
        fs::write(storage.root().join("race.txt"), b"other").unwrap();

        let saved = PathBuf::from(storage.commit_output(&output.output_id, None).unwrap());
        assert_eq!(saved.file_name().unwrap(), "race (1).txt");
        assert_eq!(fs::read(storage.root().join("race.txt")).unwrap(), b"other");
        no_partial_files(storage.root());
    }

    #[test]
    fn existing_name_conflicts_ignore_case() {
        let (_dir, storage) = storage();
        fs::create_dir_all(storage.root()).unwrap();
        fs::write(storage.root().join("Report.PDF"), b"x").unwrap();
        let saved = receive(&storage, &T1, "report.pdf", b"y");
        // On case-insensitive file systems (Windows, macOS) the existing
        // file blocks the name; on case-sensitive ones it doesn't.
        let case_insensitive = storage.root().join("REPORT.pdf").exists();
        let expected = if case_insensitive {
            "report (1).pdf"
        } else {
            "report.pdf"
        };
        assert_eq!(saved.file_name().unwrap(), expected);
        assert_eq!(fs::read(storage.root().join("Report.PDF")).unwrap(), b"x");
    }

    #[test]
    fn concurrent_outputs_with_the_same_name() {
        let (_dir, storage) = storage();
        let a = storage.create_output(&T1, "same.bin", 1).unwrap();
        let b = storage.create_output(&T2, "same.bin", 1).unwrap();
        assert_ne!(handle_path(&a), handle_path(&b));
        assert_eq!(
            handle_path(&b).file_name().unwrap(),
            "same (1).bin.passapart"
        );
        fs::write(handle_path(&a), b"a").unwrap();
        fs::write(handle_path(&b), b"b").unwrap();
        // Commit in the opposite order.
        let b_saved = storage.commit_output(&b.output_id, None).unwrap();
        let a_saved = storage.commit_output(&a.output_id, None).unwrap();
        assert!(b_saved.ends_with("same.bin"));
        assert!(a_saved.ends_with("same (1).bin"));
        assert_eq!(fs::read(&b_saved).unwrap(), b"b");
        assert_eq!(fs::read(&a_saved).unwrap(), b"a");
    }

    #[test]
    fn discard_removes_the_temporary_file() {
        let (_dir, storage) = storage();
        let output = storage.create_output(&T1, "bad.bin", 10).unwrap();
        fs::write(handle_path(&output), b"partial").unwrap();
        storage.discard_output(&output.output_id);
        assert!(!handle_path(&output).exists());
        assert_eq!(tree(storage.root()), Vec::<String>::new());
        // Unknown and repeated IDs are ignored.
        storage.discard_output(&output.output_id);
        storage.discard_output("nope");
        assert_eq!(
            storage.commit_output(&output.output_id, None),
            Err(StorageError::UnknownOutput)
        );
    }

    #[test]
    fn end_transfer_discards_uncommitted_outputs() {
        let (_dir, storage) = storage();
        let kept = receive(&storage, &T1, "done.txt", b"done");
        let open = storage.create_output(&T1, "dir/open.txt", 4).unwrap();
        let mut file = fs::OpenOptions::new()
            .write(true)
            .open(handle_path(&open))
            .unwrap();
        file.write_all(b"pa").unwrap();
        drop(file);
        let other = storage.create_output(&T2, "other.txt", 1).unwrap();

        storage.end_transfer(&T1);
        assert!(kept.exists());
        assert!(!handle_path(&open).exists());
        // Other transfers are untouched.
        assert!(handle_path(&other).exists());
        storage.end_transfer(&T2);
        no_partial_files(storage.root());
        assert_eq!(tree(storage.root()), ["dir/", "done.txt"]);
    }

    #[test]
    fn folders_and_nested_files() {
        let (_dir, storage) = storage();
        storage.create_directory(&T1, "Photos").unwrap();
        storage.create_directory(&T1, "Photos/2024/empty").unwrap();
        receive(&storage, &T1, "Photos/2024/a.jpg", b"a");
        // No directory entry for the parents: they're created anyway.
        receive(&storage, &T1, "Docs/notes/b.txt", b"b");
        assert_eq!(
            tree(storage.root()),
            [
                "Docs/",
                "Docs/notes/",
                "Docs/notes/b.txt",
                "Photos/",
                "Photos/2024/",
                "Photos/2024/a.jpg",
                "Photos/2024/empty/",
            ]
        );
    }

    #[test]
    fn existing_top_level_folder_gets_a_new_name() {
        let (_dir, storage) = storage();
        fs::create_dir_all(storage.root().join("Photos")).unwrap();
        fs::write(storage.root().join("Photos/old.jpg"), b"old").unwrap();

        storage.create_directory(&T1, "Photos").unwrap();
        receive(&storage, &T1, "Photos/new.jpg", b"new");
        // Paths in one offer that differ only in case can't both exist, so
        // the mapping is found by comparison key.
        receive(&storage, &T1, "PHOTOS/more.jpg", b"more");
        storage.end_transfer(&T1);

        // A second transfer of the same folder gets its own name too.
        receive(&storage, &T2, "Photos/new.jpg", b"again");
        assert_eq!(
            tree(storage.root()),
            [
                "Photos (1)/",
                "Photos (1)/more.jpg",
                "Photos (1)/new.jpg",
                "Photos (2)/",
                "Photos (2)/new.jpg",
                "Photos/",
                "Photos/old.jpg",
            ]
        );
    }

    #[test]
    fn a_file_in_the_way_of_a_top_level_folder() {
        let (_dir, storage) = storage();
        fs::create_dir_all(storage.root()).unwrap();
        fs::write(storage.root().join("Music"), b"file").unwrap();
        receive(&storage, &T1, "Music/song.mp3", b"la");
        assert_eq!(
            tree(storage.root()),
            ["Music", "Music (1)/", "Music (1)/song.mp3"]
        );
    }

    #[test]
    fn rejects_invalid_paths() {
        let (_dir, storage) = storage();
        for path in ["", "../x", "/etc/passwd", "a//b", "C:/x", "a\\b", "a/./b"] {
            assert!(
                matches!(
                    storage.create_output(&T1, path, 0),
                    Err(StorageError::InvalidPath(_))
                ),
                "{path:?}"
            );
            assert!(
                matches!(
                    storage.create_directory(&T1, path),
                    Err(StorageError::InvalidPath(_))
                ),
                "{path:?}"
            );
        }
        assert!(!storage.root().exists());
    }

    #[test]
    fn windows_names_are_fixed() {
        // The Windows rules run on every platform so CI covers them
        // everywhere; on Windows they also prove the names can be created.
        let dir = tempfile::tempdir().unwrap();
        let storage = FsStorage::with_name_rules(dir.path(), NameRules::Windows);
        receive(&storage, &T1, "CON.txt", b"1");
        receive(&storage, &T1, "what?.txt", b"2");
        receive(&storage, &T1, "dots...", b"3");
        receive(&storage, &T1, "a<b/nul/c|d.txt", b"4");
        storage.create_directory(&T1, "trailing. ").unwrap();
        assert_eq!(
            tree(dir.path()),
            [
                "CON_.txt",
                "a_b/",
                "a_b/nul_/",
                "a_b/nul_/c_d.txt",
                "dots___",
                "trailing__/",
                "what_.txt",
            ]
        );
    }

    #[test]
    fn sanitized_names_that_collide_get_numbers() {
        let dir = tempfile::tempdir().unwrap();
        let storage = FsStorage::with_name_rules(dir.path(), NameRules::Windows);
        receive(&storage, &T1, "a?", b"1");
        receive(&storage, &T1, "a*", b"2");
        storage.create_directory(&T1, "d<").unwrap();
        storage.create_directory(&T1, "d>").unwrap();
        assert_eq!(tree(dir.path()), ["a_", "a_ (1)", "d_ (1)/", "d_/"]);
    }

    #[test]
    fn long_paths() {
        // Longer than Windows' old 260-character MAX_PATH. Rust's standard
        // library handles long paths on Windows by itself.
        let (_dir, storage) = storage();
        let component = "d".repeat(100);
        let path = format!("{component}/{component}/{component}/{component}/file.txt");
        let saved = receive(&storage, &T1, &path, b"deep");
        assert!(saved.to_string_lossy().len() > 400);
        assert_eq!(fs::read(saved).unwrap(), b"deep");
    }

    #[test]
    fn long_names_fit_with_the_partial_extension() {
        let (_dir, storage) = storage();
        let name = format!("{}.txt", "n".repeat(251));
        let output = storage.create_output(&T1, &name, 1).unwrap();
        let temp_name = handle_path(&output)
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        assert!(temp_name.len() <= 255);
        assert!(temp_name.ends_with(".txt.passapart"));
        fs::write(handle_path(&output), b"x").unwrap();
        let saved = PathBuf::from(storage.commit_output(&output.output_id, None).unwrap());
        assert_eq!(saved.file_name().unwrap().to_string_lossy(), name);
    }

    #[test]
    fn keeps_the_modification_time() {
        let (_dir, storage) = storage();
        let output = storage.create_output(&T1, "old.txt", 1).unwrap();
        fs::write(handle_path(&output), b"x").unwrap();
        let ms = 1_600_000_000_123;
        let saved = storage.commit_output(&output.output_id, Some(ms)).unwrap();
        let modified = fs::metadata(saved).unwrap().modified().unwrap();
        let got = modified
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_millis();
        assert_eq!(got, ms as u128);
    }

    #[test]
    fn unix_ms_conversion() {
        assert_eq!(system_time_from_unix_ms(0), Some(SystemTime::UNIX_EPOCH));
        assert_eq!(
            system_time_from_unix_ms(-1_000),
            SystemTime::UNIX_EPOCH.checked_sub(Duration::from_secs(1))
        );
        // Must not panic for extreme values.
        let _ = system_time_from_unix_ms(i64::MIN);
        let _ = system_time_from_unix_ms(i64::MAX);
    }

    #[test]
    fn free_space_before_and_after_the_folder_exists() {
        let (_dir, storage) = storage();
        assert!(!storage.root().exists());
        assert!(storage.free_space().unwrap() > 0);
        fs::create_dir_all(storage.root()).unwrap();
        assert!(storage.free_space().unwrap() > 0);
    }

    #[test]
    fn open_source_opens_existing_files_only() {
        let (dir, storage) = storage();
        let file = dir.path().join("send.txt");
        fs::write(&file, b"x").unwrap();
        let id = file.to_str().unwrap();
        assert_eq!(storage.open_source(id), Ok(FileHandle::Path(file.clone())));
        assert_eq!(
            storage.open_source(dir.path().to_str().unwrap()),
            Err(StorageError::NotFound)
        );
        assert_eq!(
            storage.open_source(dir.path().join("missing").to_str().unwrap()),
            Err(StorageError::NotFound)
        );
    }
}
