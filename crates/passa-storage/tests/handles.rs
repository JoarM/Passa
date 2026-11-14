//! Opening `FileHandle`s, including raw descriptors from Android.

use std::fs;
use std::io::{Read, Write};

use passa_storage::FileHandle;

#[test]
fn paths_open_for_reading_and_writing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("f.txt");
    fs::write(&path, b"old").unwrap();

    let mut text = String::new();
    FileHandle::Path(path.clone())
        .open_read()
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    assert_eq!(text, "old");

    FileHandle::Path(path.clone())
        .open_write()
        .unwrap()
        .write_all(b"new")
        .unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"new");

    // Writing never creates the file: the provider does.
    assert!(
        FileHandle::Path(dir.path().join("missing"))
            .open_write()
            .is_err()
    );
}

#[cfg(unix)]
#[test]
fn descriptors_are_taken_over_and_closed() {
    use std::os::fd::IntoRawFd;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("f.bin");
    fs::write(&path, b"from a descriptor").unwrap();

    // What Android's ParcelFileDescriptor.detachFd() hands over.
    let fd = fs::File::open(&path).unwrap().into_raw_fd();
    let mut text = String::new();
    FileHandle::Fd(fd)
        .open_read()
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    assert_eq!(text, "from a descriptor");

    let fd = fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .unwrap()
        .into_raw_fd();
    FileHandle::Fd(fd)
        .open_write()
        .unwrap()
        .write_all(b"FROM")
        .unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"FROM a descriptor");

    // An unused descriptor is closed too.
    let fd = fs::File::open(&path).unwrap().into_raw_fd();
    FileHandle::Fd(fd).close();

    assert!(FileHandle::Fd(-1).open_read().is_err());
}

#[cfg(not(unix))]
#[test]
fn descriptors_are_unsupported() {
    let error = FileHandle::Fd(3).open_read().unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::Unsupported);
}
