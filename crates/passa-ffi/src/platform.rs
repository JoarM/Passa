//! Platform interfaces (architecture.md §4.3 and §5): traits the apps
//! implement in C#, Swift or Kotlin, and adapters that let the core call
//! them through its own Rust traits.

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

use passa_core as pc;
use passa_identity::SecretStoreError;
use passa_storage as storage;

use crate::types::{Event, transfer_id};

/// Receives events on one dedicated core thread, in order. Must return
/// quickly: move the work onto the UI thread, and never wait for the UI
/// thread from here.
#[uniffi::export(with_foreign)]
pub trait EventListener: Send + Sync {
    fn on_event(&self, event: Event);
}

/// Saves received files and opens files to send, on platforms where plain
/// paths aren't enough (Android, iOS). Windows and macOS use the built-in
/// storage. Called on a background thread, never the event thread.
#[uniffi::export(with_foreign)]
pub trait StorageProvider: Send + Sync {
    /// Opens a file the platform passed as `SendItem::Handle`.
    fn open_source(&self, source_id: String) -> Result<PlatformFile, StorageError>;
    /// The core is done with a source; release any access to it.
    fn release_source(&self, source_id: String);

    /// Creates a directory entry from an offer, and any missing parents.
    fn create_directory(&self, transfer: String, relative_path: String)
    -> Result<(), StorageError>;
    /// Creates a temporary output file for an incoming entry.
    fn create_output(
        &self,
        transfer: String,
        relative_path: String,
        size: u64,
    ) -> Result<OutputFile, StorageError>;
    /// Makes a completed output file visible under its final name, never
    /// replacing an existing file. Returns that name.
    fn commit_output(
        &self,
        output_id: String,
        modified_unix_ms: Option<i64>,
    ) -> Result<String, StorageError>;
    /// Deletes a failed or cancelled output file.
    fn discard_output(&self, output_id: String);
    /// The transfer is over: discard its uncommitted outputs and drop
    /// per-transfer state (protocol.md §8.3).
    fn end_transfer(&self, transfer: String);

    /// Free space where files are saved, if known.
    fn free_space(&self) -> Option<u64>;
}

/// Keeps the device's private key (32 bytes) protected at rest: DPAPI on
/// Windows, the Keychain on Apple platforms, the Android Keystore on Android.
#[uniffi::export(with_foreign)]
pub trait SecretStore: Send + Sync {
    fn get(&self, key: String) -> Result<Option<Vec<u8>>, StorageError>;
    fn set(&self, key: String, value: Vec<u8>) -> Result<(), StorageError>;
    fn delete(&self, key: String) -> Result<(), StorageError>;
}

/// How the core reads or writes a file. All file bytes are read and written
/// in Rust.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum PlatformFile {
    Path {
        path: String,
    },
    /// A raw file descriptor (Android). The core takes ownership and
    /// closes it.
    Fd {
        fd: i32,
    },
}

impl From<PlatformFile> for storage::FileHandle {
    fn from(handle: PlatformFile) -> Self {
        match handle {
            PlatformFile::Path { path } => Self::Path(PathBuf::from(path)),
            PlatformFile::Fd { fd } => Self::Fd(fd),
        }
    }
}

impl From<storage::FileHandle> for PlatformFile {
    fn from(handle: storage::FileHandle) -> Self {
        match handle {
            storage::FileHandle::Path(path) => Self::Path {
                path: path.to_string_lossy().into_owned(),
            },
            storage::FileHandle::Fd(fd) => Self::Fd { fd },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct OutputFile {
    pub output_id: String,
    pub handle: PlatformFile,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum StorageError {
    NotFound,
    PermissionDenied,
    NoSpace,
    InvalidPath { detail: String },
    UnknownOutput,
    Unsupported,
    Io { detail: String },
}

impl fmt::Display for StorageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        storage::StorageError::from(self.clone()).fmt(f)
    }
}

impl std::error::Error for StorageError {}

// An exception thrown by the platform code that the interface doesn't
// declare.
impl From<uniffi::UnexpectedUniFFICallbackError> for StorageError {
    fn from(error: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Io {
            detail: error.reason,
        }
    }
}

impl From<StorageError> for storage::StorageError {
    fn from(error: StorageError) -> Self {
        match error {
            StorageError::NotFound => Self::NotFound,
            StorageError::PermissionDenied => Self::PermissionDenied,
            StorageError::NoSpace => Self::NoSpace,
            StorageError::InvalidPath { detail } => Self::InvalidPath(detail),
            StorageError::UnknownOutput => Self::UnknownOutput,
            StorageError::Unsupported => Self::Unsupported,
            StorageError::Io { detail } => Self::Io(detail),
        }
    }
}

impl From<storage::StorageError> for StorageError {
    fn from(error: storage::StorageError) -> Self {
        match error {
            storage::StorageError::NotFound => Self::NotFound,
            storage::StorageError::PermissionDenied => Self::PermissionDenied,
            storage::StorageError::NoSpace => Self::NoSpace,
            storage::StorageError::InvalidPath(detail) => Self::InvalidPath { detail },
            storage::StorageError::UnknownOutput => Self::UnknownOutput,
            storage::StorageError::Unsupported => Self::Unsupported,
            storage::StorageError::Io(detail) => Self::Io { detail },
        }
    }
}

// ---------------------------------------------------------------------------
// Adapters: the core's traits, implemented by calling the platform.
// ---------------------------------------------------------------------------

pub(crate) struct ListenerAdapter(pub Arc<dyn EventListener>);

impl pc::EventListener for ListenerAdapter {
    fn on_event(&self, event: pc::Event) {
        self.0.on_event(event.into());
    }
}

pub(crate) struct StorageAdapter(pub Arc<dyn StorageProvider>);

impl storage::StorageProvider for StorageAdapter {
    fn open_source(&self, source_id: &str) -> Result<storage::FileHandle, storage::StorageError> {
        self.0
            .open_source(source_id.to_owned())
            .map(Into::into)
            .map_err(Into::into)
    }

    fn release_source(&self, source_id: &str) {
        self.0.release_source(source_id.to_owned());
    }

    fn create_directory(
        &self,
        transfer: &pc::TransferId,
        relative_path: &str,
    ) -> Result<(), storage::StorageError> {
        self.0
            .create_directory(transfer_id(transfer), relative_path.to_owned())
            .map_err(Into::into)
    }

    fn create_output(
        &self,
        transfer: &pc::TransferId,
        relative_path: &str,
        size: u64,
    ) -> Result<storage::OutputFile, storage::StorageError> {
        let output = self
            .0
            .create_output(transfer_id(transfer), relative_path.to_owned(), size)?;
        Ok(storage::OutputFile {
            output_id: output.output_id,
            handle: output.handle.into(),
        })
    }

    fn commit_output(
        &self,
        output_id: &str,
        modified_unix_ms: Option<i64>,
    ) -> Result<String, storage::StorageError> {
        self.0
            .commit_output(output_id.to_owned(), modified_unix_ms)
            .map_err(Into::into)
    }

    fn discard_output(&self, output_id: &str) {
        self.0.discard_output(output_id.to_owned());
    }

    fn end_transfer(&self, transfer: &pc::TransferId) {
        self.0.end_transfer(transfer_id(transfer));
    }

    fn free_space(&self) -> Option<u64> {
        self.0.free_space()
    }
}

pub(crate) struct SecretAdapter(pub Arc<dyn SecretStore>);

fn secret_error(error: StorageError) -> SecretStoreError {
    SecretStoreError::new(error.to_string())
}

impl passa_identity::SecretStore for SecretAdapter {
    fn get(&self, key: &str) -> Result<Option<Vec<u8>>, SecretStoreError> {
        self.0.get(key.to_owned()).map_err(secret_error)
    }

    fn set(&self, key: &str, value: &[u8]) -> Result<(), SecretStoreError> {
        self.0
            .set(key.to_owned(), value.to_vec())
            .map_err(secret_error)
    }

    fn delete(&self, key: &str) -> Result<(), SecretStoreError> {
        self.0.delete(key.to_owned()).map_err(secret_error)
    }
}
