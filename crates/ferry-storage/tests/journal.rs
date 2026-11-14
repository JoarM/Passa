//! The temporary-file journal that cleans up after a crash.

use std::fs;

use ferry_storage::{FileHandle, FsStorage, StorageProvider};

const T: [u8; 16] = [1; 16];

fn temp_path(output: &ferry_storage::OutputFile) -> std::path::PathBuf {
    match &output.handle {
        FileHandle::Path(path) => path.clone(),
        FileHandle::Fd(_) => unreachable!(),
    }
}

#[test]
fn journal_lists_open_temporary_files() {
    let dir = tempfile::tempdir().unwrap();
    let journal = dir.path().join("data/partial-files");
    fs::create_dir_all(journal.parent().unwrap()).unwrap();
    let storage = FsStorage::new(dir.path().join("in")).with_journal(&journal);

    let a = storage.create_output(&T, "a.txt", 1).unwrap();
    let b = storage.create_output(&T, "b.txt", 1).unwrap();
    let listed = fs::read_to_string(&journal).unwrap();
    assert!(listed.contains(&*temp_path(&a).to_string_lossy()));
    assert!(listed.contains(&*temp_path(&b).to_string_lossy()));

    storage.commit_output(&a.output_id, None).unwrap();
    let listed = fs::read_to_string(&journal).unwrap();
    assert!(!listed.contains(&*temp_path(&a).to_string_lossy()));
    assert!(listed.contains(&*temp_path(&b).to_string_lossy()));

    // With nothing open, the journal is gone.
    storage.discard_output(&b.output_id);
    assert!(!journal.exists());
}

#[test]
fn recovering_deletes_files_left_by_a_crash() {
    let dir = tempfile::tempdir().unwrap();
    let journal = dir.path().join("partial-files");
    let storage = FsStorage::new(dir.path().join("in")).with_journal(&journal);
    let output = storage.create_output(&T, "big.iso", 10).unwrap();
    fs::write(temp_path(&output), b"partial").unwrap();
    let done = storage.create_output(&T, "done.txt", 1).unwrap();
    let saved = storage.commit_output(&done.output_id, None).unwrap();
    // The app "crashes": the storage is dropped without cleaning up.
    drop(storage);
    assert!(temp_path(&output).exists());

    assert_eq!(FsStorage::recover_journal(&journal), 1);
    assert!(!temp_path(&output).exists());
    assert!(!journal.exists());
    // Completed files are kept.
    assert!(std::path::Path::new(&saved).exists());
    // Nothing to do the second time.
    assert_eq!(FsStorage::recover_journal(&journal), 0);
}

#[test]
fn recovering_only_deletes_partial_files() {
    let dir = tempfile::tempdir().unwrap();
    let keep = dir.path().join("important.txt");
    fs::write(&keep, b"keep me").unwrap();
    let partial = dir.path().join("x.ferrypart");
    fs::write(&partial, b"").unwrap();
    let journal = dir.path().join("partial-files");
    fs::write(
        &journal,
        format!("{}\n{}\n", keep.display(), partial.display()),
    )
    .unwrap();

    assert_eq!(FsStorage::recover_journal(&journal), 1);
    assert!(keep.exists());
    assert!(!partial.exists());
}
