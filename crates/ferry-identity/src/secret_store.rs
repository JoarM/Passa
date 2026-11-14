//! The `SecretStore` platform interface (architecture.md §5.2).

use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::Mutex;

/// Keeps small secrets (the device key) at rest.
///
/// Each platform implements this with its secure storage: DPAPI on Windows,
/// the Keychain on macOS and iOS, and a Keystore-wrapped key on Android.
/// `ferry-ffi` adapts the foreign implementations to this trait.
pub trait SecretStore: Send + Sync {
    fn get(&self, key: &str) -> Result<Option<Vec<u8>>, SecretStoreError>;
    fn set(&self, key: &str, value: &[u8]) -> Result<(), SecretStoreError>;
    fn delete(&self, key: &str) -> Result<(), SecretStoreError>;
}

/// The platform's secret storage failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretStoreError {
    pub message: String,
}

impl SecretStoreError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for SecretStoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "secret store error: {}", self.message)
    }
}

impl std::error::Error for SecretStoreError {}

impl From<io::Error> for SecretStoreError {
    fn from(error: io::Error) -> Self {
        Self::new(error.to_string())
    }
}

/// Keeps secrets in memory only. For tests.
#[derive(Debug, Default)]
pub struct MemorySecretStore {
    values: Mutex<HashMap<String, Vec<u8>>>,
}

impl MemorySecretStore {
    pub fn new() -> Self {
        Self::default()
    }

    fn values(&self) -> std::sync::MutexGuard<'_, HashMap<String, Vec<u8>>> {
        // A panic while holding the lock can't leave the map half-updated.
        self.values.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl SecretStore for MemorySecretStore {
    fn get(&self, key: &str) -> Result<Option<Vec<u8>>, SecretStoreError> {
        Ok(self.values().get(key).cloned())
    }

    fn set(&self, key: &str, value: &[u8]) -> Result<(), SecretStoreError> {
        self.values().insert(key.to_owned(), value.to_vec());
        Ok(())
    }

    fn delete(&self, key: &str) -> Result<(), SecretStoreError> {
        self.values().remove(key);
        Ok(())
    }
}

/// Keeps each secret in a plain file in a folder.
///
/// **Not secure:** the secret is only protected by file permissions (owner
/// only on Unix). Use it for `ferry-cli` and tests, never in the apps.
#[derive(Debug)]
pub struct FileSecretStore {
    dir: PathBuf,
}

impl FileSecretStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    fn path(&self, key: &str) -> Result<PathBuf, SecretStoreError> {
        let valid = !key.is_empty()
            && key
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        if !valid {
            return Err(SecretStoreError::new(format!("invalid key name {key:?}")));
        }
        Ok(self.dir.join(format!("{key}.secret")))
    }
}

impl SecretStore for FileSecretStore {
    fn get(&self, key: &str) -> Result<Option<Vec<u8>>, SecretStoreError> {
        match fs::read(self.path(key)?) {
            Ok(value) => Ok(Some(value)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    fn set(&self, key: &str, value: &[u8]) -> Result<(), SecretStoreError> {
        let path = self.path(key)?;
        fs::create_dir_all(&self.dir)?;
        // Write to a temporary file and rename it, so a crash never leaves a
        // half-written key.
        let tmp = path.with_extension("secret.tmp");
        let mut options = fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&tmp)?;
        file.write_all(value)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, &path)?;
        Ok(())
    }

    fn delete(&self, key: &str) -> Result<(), SecretStoreError> {
        match fs::remove_file(self.path(key)?) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exercise(store: &dyn SecretStore) {
        assert_eq!(store.get("device-key").unwrap(), None);
        store.set("device-key", b"one").unwrap();
        assert_eq!(
            store.get("device-key").unwrap().as_deref(),
            Some(&b"one"[..])
        );
        store.set("device-key", b"two").unwrap();
        assert_eq!(
            store.get("device-key").unwrap().as_deref(),
            Some(&b"two"[..])
        );
        store.delete("device-key").unwrap();
        assert_eq!(store.get("device-key").unwrap(), None);
        // Deleting a missing key is not an error.
        store.delete("device-key").unwrap();
    }

    #[test]
    fn memory_store() {
        exercise(&MemorySecretStore::new());
    }

    #[test]
    fn file_store() {
        let dir = tempfile::tempdir().unwrap();
        // The folder is created on first write.
        exercise(&FileSecretStore::new(dir.path().join("secrets")));
    }

    #[test]
    fn file_store_rejects_bad_key_names() {
        let dir = tempfile::tempdir().unwrap();
        let store = FileSecretStore::new(dir.path());
        for key in ["", "../x", "a/b", "A", "a.b", "a b"] {
            assert!(store.get(key).is_err(), "{key:?}");
            assert!(store.set(key, b"x").is_err(), "{key:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn file_store_is_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let store = FileSecretStore::new(dir.path());
        store.set("device-key", b"x").unwrap();
        let mode = fs::metadata(dir.path().join("device-key.secret"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}
