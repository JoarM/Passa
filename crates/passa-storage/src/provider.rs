//! The `StorageProvider` platform interface (architecture.md §5.1).

use std::fmt;
use std::fs::{File, OpenOptions};
use std::io;
use std::path::PathBuf;

use passa_protocol::offer::TransferId;

/// Where received files are written, and how files picked through the
/// platform are opened.
///
/// All file **bytes** are read and written in Rust through the returned
/// [`FileHandle`]s. The provider only opens, names and finalizes files.
///
/// Received files go through three steps: [`create_output`] makes a
/// temporary file, the engine writes and verifies it, then
/// [`commit_output`] gives it its final name or [`discard_output`] deletes
/// it. A committed file MUST NOT replace an existing one (protocol.md §8.3).
///
/// [`create_output`]: Self::create_output
/// [`commit_output`]: Self::commit_output
/// [`discard_output`]: Self::discard_output
pub trait StorageProvider: Send + Sync {
    /// Opens a file the platform described with a source ID (`SendItem::Handle`).
    fn open_source(&self, source_id: &str) -> Result<FileHandle, StorageError>;
    /// The engine has finished reading the source.
    fn release_source(&self, source_id: &str);

    /// Creates a directory entry from an offer. `relative_path` is a valid
    /// offer path (protocol.md §8.1); missing parents are created too.
    fn create_directory(
        &self,
        transfer: &TransferId,
        relative_path: &str,
    ) -> Result<(), StorageError>;

    /// Creates a temporary output file for an incoming file entry.
    fn create_output(
        &self,
        transfer: &TransferId,
        relative_path: &str,
        size: u64,
    ) -> Result<OutputFile, StorageError>;

    /// Makes a completed output file visible under its final name, sets its
    /// modification time if it's known, and returns where it was saved.
    /// On failure the output stays registered so it can be discarded.
    fn commit_output(
        &self,
        output_id: &str,
        modified_unix_ms: Option<i64>,
    ) -> Result<String, StorageError>;

    /// Deletes a failed or cancelled output file. Unknown IDs are ignored.
    fn discard_output(&self, output_id: &str);

    /// The transfer is over. Outputs that were never committed are
    /// discarded, and per-transfer state (e.g. renamed top-level folders) is
    /// dropped.
    fn end_transfer(&self, transfer: &TransferId);

    /// Free space where files are received, if it can be measured.
    fn free_space(&self) -> Option<u64>;
}

/// An open file, or where to open it.
///
/// Not `Clone`: an `Fd` has exactly one owner, and opening it twice would
/// close the descriptor twice.
#[derive(Debug, PartialEq, Eq)]
pub enum FileHandle {
    /// A path the engine opens itself.
    Path(PathBuf),
    /// A raw file descriptor (Android). The platform hands it over, for
    /// example with `ParcelFileDescriptor.detachFd()`, and must not use or
    /// close it afterwards: the engine takes ownership and closes it.
    Fd(i32),
}

impl FileHandle {
    /// Opens the file for reading.
    pub fn open_read(self) -> io::Result<File> {
        match self {
            Self::Path(path) => File::open(path),
            Self::Fd(fd) => file_from_fd(fd),
        }
    }

    /// Opens an output file, which the provider has already created, for
    /// writing from the start.
    pub fn open_write(self) -> io::Result<File> {
        match self {
            Self::Path(path) => OpenOptions::new().write(true).open(path),
            Self::Fd(fd) => file_from_fd(fd),
        }
    }

    /// Releases the handle without using it: closes a descriptor.
    pub fn close(self) {
        if let Self::Fd(fd) = self {
            drop(file_from_fd(fd));
        }
    }
}

/// Takes ownership of a raw file descriptor from the platform.
///
/// This is the workspace's only `unsafe` code. It is sound because of the
/// contract on [`FileHandle::Fd`]: the platform detached the descriptor
/// and gave up ownership, nothing else in the process closes it, and
/// `FileHandle` isn't `Clone`, so the value is consumed exactly once here.
/// The returned `File` closes it when dropped.
#[cfg(unix)]
#[allow(unsafe_code)]
fn file_from_fd(fd: i32) -> io::Result<File> {
    use std::os::fd::{FromRawFd, OwnedFd};
    if fd < 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid file descriptor",
        ));
    }
    // SAFETY: see above. `fd` is non-negative, open and owned by us.
    let owned = unsafe { OwnedFd::from_raw_fd(fd) };
    Ok(File::from(owned))
}

/// Raw file descriptors only come from Android.
#[cfg(not(unix))]
fn file_from_fd(_fd: i32) -> io::Result<File> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "file descriptors are only supported on Unix",
    ))
}

/// A temporary file created by [`StorageProvider::create_output`].
#[derive(Debug, PartialEq, Eq)]
pub struct OutputFile {
    pub output_id: String,
    pub handle: FileHandle,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StorageError {
    NotFound,
    PermissionDenied,
    /// The disk is full.
    NoSpace,
    /// The path isn't a valid offer path, or the file system can't store it.
    InvalidPath(String),
    /// No output file has this ID.
    UnknownOutput,
    /// The provider doesn't support this operation.
    Unsupported,
    Io(String),
}

impl fmt::Display for StorageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound => f.write_str("file not found"),
            Self::PermissionDenied => f.write_str("permission denied"),
            Self::NoSpace => f.write_str("not enough disk space"),
            Self::InvalidPath(path) => write!(f, "invalid path {path:?}"),
            Self::UnknownOutput => f.write_str("unknown output file"),
            Self::Unsupported => f.write_str("not supported"),
            Self::Io(e) => f.write_str(e),
        }
    }
}

impl std::error::Error for StorageError {}

impl From<io::Error> for StorageError {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::NotFound => Self::NotFound,
            io::ErrorKind::PermissionDenied => Self::PermissionDenied,
            io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => Self::NoSpace,
            io::ErrorKind::InvalidFilename => Self::InvalidPath(error.to_string()),
            _ => Self::Io(error.to_string()),
        }
    }
}
