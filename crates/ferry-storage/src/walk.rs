//! Turning the files and folders a user picked into offer entries.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use ferry_protocol::path::{PathError, comparison_key, validate_path};
use unicode_normalization::UnicodeNormalization;

use crate::names::{MAX_CONFLICT_NUMBER, numbered_name};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceKind {
    File,
    Directory,
}

/// One file or folder to offer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceEntry {
    /// The offer path: relative, `/`-separated and NFC (protocol.md §8.1).
    pub relative_path: String,
    pub kind: SourceKind,
    /// Size in bytes when walked. 0 for folders.
    pub size: u64,
    pub modified_unix_ms: Option<i64>,
    /// Where to read the file from.
    pub source: PathBuf,
}

/// Something that was left out of the offer, to tell the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skipped {
    pub path: PathBuf,
    pub reason: SkipReason,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkipReason {
    /// Symbolic links and junctions inside a folder aren't followed.
    Symlink,
    /// The name isn't valid Unicode.
    NotUnicode,
    /// The name can't be sent, e.g. it contains a control character or the
    /// path is too long.
    InvalidName(PathError),
    /// Another name in the same folder differs only in case or Unicode
    /// normalization (possible on case-sensitive file systems).
    Duplicate,
    /// Not a regular file or folder, e.g. a socket or device.
    Unsupported,
    /// Reading it or listing it failed.
    Unreadable(String),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WalkResult {
    /// In offer order: each folder comes before its contents, and names are
    /// sorted within a folder.
    pub entries: Vec<SourceEntry>,
    pub skipped: Vec<Skipped>,
}

/// Walks the files and folders a user picked and lists everything to offer.
///
/// - Each picked item becomes a top-level entry named after its last path
///   component. Two picked items with the same name get ` (1)`, ` (2)`, …
/// - Picked items are followed if they are symbolic links, but links found
///   inside folders are skipped, so walking can't loop.
/// - Names are converted to NFC, since macOS can report decomposed names.
///
/// Anything that can't be offered is listed in [`WalkResult::skipped`]
/// instead of failing the whole walk.
pub fn walk_paths(paths: &[PathBuf]) -> WalkResult {
    let mut result = WalkResult::default();
    let mut top_level_names = HashSet::new();

    for path in paths {
        let metadata = match fs::metadata(path) {
            Ok(metadata) => metadata,
            Err(e) => {
                result.skip(path, SkipReason::Unreadable(e.to_string()));
                continue;
            }
        };
        let name = match nfc_name(path) {
            Ok(name) => name,
            Err(reason) => {
                result.skip(path, reason);
                continue;
            }
        };
        let Some(name) = unique_name(&name, &mut top_level_names) else {
            result.skip(path, SkipReason::Duplicate);
            continue;
        };
        if let Err(e) = validate_path(&name) {
            result.skip(path, SkipReason::InvalidName(e));
            continue;
        }

        if metadata.is_dir() {
            result.push(name.clone(), SourceKind::Directory, &metadata, path);
            walk_folder(path, &name, &mut result);
        } else if metadata.is_file() {
            result.push(name, SourceKind::File, &metadata, path);
        } else {
            result.skip(path, SkipReason::Unsupported);
        }
    }
    result
}

/// Adds the contents of `folder` (offered as `prefix`), depth first.
fn walk_folder(folder: &Path, prefix: &str, result: &mut WalkResult) {
    // An explicit stack instead of recursion, because paths can be up to
    // 4,096 bytes deep. Children are pushed in reverse so they pop sorted.
    let mut stack = vec![(folder.to_path_buf(), prefix.to_owned())];
    while let Some((dir, prefix)) = stack.pop() {
        let mut children: Vec<(PathBuf, fs::FileType)> = match fs::read_dir(&dir) {
            Ok(entries) => entries
                .filter_map(
                    |entry| match entry.and_then(|e| Ok((e.path(), e.file_type()?))) {
                        Ok(child) => Some(child),
                        Err(e) => {
                            result.skip(&dir, SkipReason::Unreadable(e.to_string()));
                            None
                        }
                    },
                )
                .collect(),
            Err(e) => {
                result.skip(&dir, SkipReason::Unreadable(e.to_string()));
                continue;
            }
        };
        children.sort_by(|a, b| a.0.file_name().cmp(&b.0.file_name()));

        let mut seen = HashSet::new();
        let mut subfolders = Vec::new();
        for (path, file_type) in children {
            if file_type.is_symlink() {
                result.skip(&path, SkipReason::Symlink);
                continue;
            }
            let name = match nfc_name(&path) {
                Ok(name) => name,
                Err(reason) => {
                    result.skip(&path, reason);
                    continue;
                }
            };
            if !seen.insert(comparison_key(&name)) {
                result.skip(&path, SkipReason::Duplicate);
                continue;
            }
            let relative = format!("{prefix}/{name}");
            if let Err(e) = validate_path(&relative) {
                result.skip(&path, SkipReason::InvalidName(e));
                continue;
            }
            let metadata = match fs::metadata(&path) {
                Ok(metadata) => metadata,
                Err(e) => {
                    result.skip(&path, SkipReason::Unreadable(e.to_string()));
                    continue;
                }
            };
            if file_type.is_dir() {
                result.push(relative.clone(), SourceKind::Directory, &metadata, &path);
                subfolders.push((path, relative));
            } else if file_type.is_file() {
                result.push(relative, SourceKind::File, &metadata, &path);
            } else {
                result.skip(&path, SkipReason::Unsupported);
            }
        }
        // Folders are listed in place but walked after their siblings, so
        // walking order is: a folder, its files and folder names, then each
        // subfolder's contents. Reverse so the first subfolder pops first.
        stack.extend(subfolders.into_iter().rev());
    }
}

impl WalkResult {
    fn push(
        &mut self,
        relative_path: String,
        kind: SourceKind,
        metadata: &fs::Metadata,
        source: &Path,
    ) {
        let size = match kind {
            SourceKind::File => metadata.len(),
            SourceKind::Directory => 0,
        };
        self.entries.push(SourceEntry {
            relative_path,
            kind,
            size,
            modified_unix_ms: metadata.modified().ok().and_then(unix_ms),
            source: source.to_path_buf(),
        });
    }

    fn skip(&mut self, path: &Path, reason: SkipReason) {
        self.skipped.push(Skipped {
            path: path.to_path_buf(),
            reason,
        });
    }
}

/// The last component of `path` as an NFC string.
fn nfc_name(path: &Path) -> Result<String, SkipReason> {
    let name = path
        .file_name()
        .ok_or(SkipReason::InvalidName(PathError::Empty))?;
    let name = name.to_str().ok_or(SkipReason::NotUnicode)?;
    Ok(name.nfc().collect())
}

/// `name`, or `name (n)` if it's already in `taken` (ignoring case).
fn unique_name(name: &str, taken: &mut HashSet<String>) -> Option<String> {
    (0..=MAX_CONFLICT_NUMBER)
        .map(|n| numbered_name(name, n))
        .find(|candidate| taken.insert(comparison_key(candidate)))
}

fn unix_ms(time: SystemTime) -> Option<i64> {
    match time.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(after) => i64::try_from(after.as_millis()).ok(),
        Err(before) => i64::try_from(before.duration().as_millis())
            .ok()
            .map(|ms| -ms),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(result: &WalkResult) -> Vec<&str> {
        result
            .entries
            .iter()
            .map(|e| e.relative_path.as_str())
            .collect()
    }

    fn write(path: &Path, data: &[u8]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, data).unwrap();
    }

    #[test]
    fn walks_files_and_folders() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Album");
        write(&root.join("b.jpg"), b"bb");
        write(&root.join("a.jpg"), b"a");
        write(&root.join("sub/c.txt"), b"ccc");
        write(&root.join("sub/deeper/d.txt"), b"");
        fs::create_dir_all(root.join("empty")).unwrap();
        let single = dir.path().join("single.txt");
        write(&single, b"single");

        let result = walk_paths(&[root.clone(), single.clone()]);
        assert_eq!(result.skipped, []);
        assert_eq!(
            paths(&result),
            [
                "Album",
                "Album/a.jpg",
                "Album/b.jpg",
                "Album/empty",
                "Album/sub",
                "Album/sub/c.txt",
                "Album/sub/deeper",
                "Album/sub/deeper/d.txt",
                "single.txt",
            ]
        );
        let entry = |p: &str| {
            result
                .entries
                .iter()
                .find(|e| e.relative_path == p)
                .unwrap()
        };
        assert_eq!(entry("Album").kind, SourceKind::Directory);
        assert_eq!(entry("Album").size, 0);
        assert_eq!(entry("Album/b.jpg").size, 2);
        assert_eq!(entry("Album/b.jpg").kind, SourceKind::File);
        assert_eq!(
            entry("Album/sub/c.txt").source,
            root.join("sub").join("c.txt")
        );
        assert_eq!(entry("single.txt").source, single);
        assert!(entry("single.txt").modified_unix_ms.unwrap() > 1_600_000_000_000);
    }

    #[test]
    fn every_folder_comes_before_its_contents() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("r");
        write(&root.join("a/x/1"), b"");
        write(&root.join("a/y/2"), b"");
        write(&root.join("b/3"), b"");
        let result = walk_paths(&[root]);
        let paths = paths(&result);
        for (i, path) in paths.iter().enumerate() {
            if let Some((parent, _)) = path.rsplit_once('/') {
                let parent_index = paths.iter().position(|p| *p == parent).unwrap();
                assert!(parent_index < i, "{parent} after {path}");
            }
        }
        assert_eq!(paths.len(), 8);
    }

    #[test]
    fn duplicate_top_level_names_get_numbers() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("one/notes.txt");
        let b = dir.path().join("two/notes.txt");
        let c = dir.path().join("three/NOTES.txt");
        for path in [&a, &b, &c] {
            write(path, b"x");
        }
        let result = walk_paths(&[a, b, c]);
        assert_eq!(
            paths(&result),
            ["notes.txt", "notes (1).txt", "NOTES (2).txt"]
        );
    }

    #[test]
    fn missing_paths_are_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("missing");
        let result = walk_paths(std::slice::from_ref(&missing));
        assert_eq!(result.entries, []);
        assert_eq!(result.skipped.len(), 1);
        assert_eq!(result.skipped[0].path, missing);
        assert!(matches!(
            result.skipped[0].reason,
            SkipReason::Unreadable(_)
        ));
    }

    #[test]
    fn names_are_nfc() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("r");
        // "é" as "e" + combining acute accent (NFD), as macOS can report it.
        write(&root.join("cafe\u{301}.txt"), b"x");
        let result = walk_paths(&[root]);
        assert_eq!(paths(&result), ["r", "r/caf\u{e9}.txt"]);
    }

    #[test]
    fn names_that_differ_only_in_case() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("r");
        write(&root.join("a.txt"), b"lower");
        write(&root.join("A.txt"), b"upper");
        let case_sensitive = fs::read_dir(&root).unwrap().count() == 2;
        let result = walk_paths(&[root]);
        assert_eq!(result.entries.len(), 2);
        if case_sensitive {
            // Only the first name in sort order ("A.txt") is sent.
            assert_eq!(paths(&result), ["r", "r/A.txt"]);
            assert_eq!(result.skipped.len(), 1);
            assert_eq!(result.skipped[0].reason, SkipReason::Duplicate);
        } else {
            assert_eq!(result.skipped, []);
        }
    }

    #[test]
    fn paths_that_are_too_long_are_skipped() {
        let dir = tempfile::tempdir().unwrap();
        // Build a chain of folders whose offer path passes 4,096 bytes. Use
        // relative steps so the OS path limit isn't hit first on macOS.
        let root = dir.path().join("r");
        let component = "x".repeat(200);
        let mut path = root.clone();
        let mut depth = 0;
        while format!("r/{}", vec![component.as_str(); depth].join("/")).len() <= 4_096 {
            path.push(&component);
            depth += 1;
        }
        if fs::create_dir_all(&path).is_err() {
            // The OS itself can't create paths this long (e.g. macOS's 1,024
            // byte limit), so there is nothing to test.
            return;
        }
        let result = walk_paths(&[root]);
        assert_eq!(result.entries.len(), depth);
        assert_eq!(
            result.skipped.last().unwrap().reason,
            SkipReason::InvalidName(PathError::TooLong)
        );
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_inside_folders_are_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("r");
        write(&root.join("real.txt"), b"x");
        std::os::unix::fs::symlink(&root, root.join("loop")).unwrap();
        std::os::unix::fs::symlink(root.join("real.txt"), root.join("link.txt")).unwrap();
        let result = walk_paths(std::slice::from_ref(&root));
        assert_eq!(paths(&result), ["r", "r/real.txt"]);
        assert_eq!(result.skipped.len(), 2);
        assert!(
            result
                .skipped
                .iter()
                .all(|s| s.reason == SkipReason::Symlink)
        );

        // A picked symlink is followed.
        let picked = dir.path().join("picked");
        std::os::unix::fs::symlink(root.join("real.txt"), &picked).unwrap();
        let result = walk_paths(&[picked]);
        assert_eq!(paths(&result), ["picked"]);
        assert_eq!(result.entries[0].kind, SourceKind::File);
    }

    #[cfg(unix)]
    #[test]
    fn control_characters_are_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("r");
        write(&root.join("bad\nname"), b"x");
        write(&root.join("back\\slash"), b"x");
        write(&root.join("good"), b"x");
        let result = walk_paths(&[root]);
        assert_eq!(paths(&result), ["r", "r/good"]);
        let reasons: Vec<_> = result.skipped.iter().map(|s| s.reason.clone()).collect();
        assert!(reasons.contains(&SkipReason::InvalidName(PathError::ControlCharacter)));
        assert!(reasons.contains(&SkipReason::InvalidName(PathError::Backslash)));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn non_unicode_names_are_skipped() {
        use std::os::unix::ffi::OsStrExt;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("r");
        write(&root.join(std::ffi::OsStr::from_bytes(b"bad\xff")), b"x");
        let result = walk_paths(&[root]);
        assert_eq!(paths(&result), ["r"]);
        assert_eq!(result.skipped[0].reason, SkipReason::NotUnicode);
    }

    #[test]
    fn unix_ms_before_and_after_the_epoch() {
        use std::time::Duration;
        assert_eq!(unix_ms(SystemTime::UNIX_EPOCH), Some(0));
        assert_eq!(
            unix_ms(SystemTime::UNIX_EPOCH + Duration::from_millis(1_234)),
            Some(1_234)
        );
        assert_eq!(
            unix_ms(SystemTime::UNIX_EPOCH - Duration::from_millis(1_234)),
            Some(-1_234)
        );
    }
}
