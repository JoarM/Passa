//! The trust store (protocol.md §7.1) and settings, as JSON files in the
//! data folder. Both are small, hold no secrets and are written atomically.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use ferry_identity::Fingerprint;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::api::{TrustState, TrustedDevice};

const FILE_VERSION: u32 = 1;

pub(crate) fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// Writes `value` as JSON to a temporary file, then renames it over `path`,
/// so a crash never leaves a half-written file.
fn write_json<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_vec_pretty(value).map_err(io::Error::other)?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json)?;
    fs::rename(&tmp, path)
}

/// What reading a JSON file found.
#[derive(Debug)]
pub(crate) enum Loaded<T> {
    Ok(T),
    Missing,
    /// The file couldn't be parsed. It was moved aside to `moved_to` so it
    /// isn't lost, and defaults are used.
    Corrupt {
        moved_to: PathBuf,
    },
}

fn read_json<T: DeserializeOwned>(path: &Path) -> io::Result<Loaded<T>> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Loaded::Missing),
        Err(e) => return Err(e),
    };
    match serde_json::from_slice(&bytes) {
        Ok(value) => Ok(Loaded::Ok(value)),
        Err(_) => {
            let moved_to = path.with_extension(format!("json.corrupt-{}", now_unix_ms()));
            fs::rename(path, &moved_to)?;
            Ok(Loaded::Corrupt { moved_to })
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum StoredTrust {
    Trusted,
    Blocked,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct TrustRecord {
    /// Device ID: the fingerprint in lowercase Base32.
    id: String,
    name: String,
    state: StoredTrust,
    since_unix_ms: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_seen_unix_ms: Option<i64>,
}

#[derive(Debug, Serialize, Deserialize)]
struct TrustFile {
    version: u32,
    devices: Vec<TrustRecord>,
}

/// Trusted and blocked devices. Trust is always by fingerprint, never by
/// name (protocol.md §7.2).
#[derive(Debug)]
pub(crate) struct TrustStore {
    path: PathBuf,
    records: HashMap<Fingerprint, TrustRecord>,
}

impl TrustStore {
    pub(crate) fn load(path: PathBuf) -> io::Result<(Self, Option<PathBuf>)> {
        let (records, corrupt) = match read_json::<TrustFile>(&path)? {
            Loaded::Ok(file) => (file.devices, None),
            Loaded::Missing => (Vec::new(), None),
            Loaded::Corrupt { moved_to } => (Vec::new(), Some(moved_to)),
        };
        let records = records
            .into_iter()
            .filter_map(|r| Some((Fingerprint::parse_device_id(&r.id).ok()?, r)))
            .collect();
        Ok((Self { path, records }, corrupt))
    }

    fn save(&self) -> io::Result<()> {
        let mut devices: Vec<TrustRecord> = self.records.values().cloned().collect();
        devices.sort_by(|a, b| a.id.cmp(&b.id));
        write_json(
            &self.path,
            &TrustFile {
                version: FILE_VERSION,
                devices,
            },
        )
    }

    pub(crate) fn state(&self, device: &Fingerprint) -> TrustState {
        match self.records.get(device).map(|r| r.state) {
            Some(StoredTrust::Trusted) => TrustState::Trusted,
            Some(StoredTrust::Blocked) => TrustState::Blocked,
            None => TrustState::Unknown,
        }
    }

    /// Changes a device's trust and saves. Returns whether it changed.
    pub(crate) fn set(
        &mut self,
        device: Fingerprint,
        name: &str,
        state: TrustState,
    ) -> io::Result<bool> {
        if self.state(&device) == state {
            return Ok(false);
        }
        let stored = match state {
            TrustState::Trusted => Some(StoredTrust::Trusted),
            TrustState::Blocked => Some(StoredTrust::Blocked),
            TrustState::Unknown => None,
        };
        match stored {
            Some(stored) => {
                let last_seen = self.records.get(&device).and_then(|r| r.last_seen_unix_ms);
                self.records.insert(
                    device,
                    TrustRecord {
                        id: device.device_id(),
                        name: name.to_owned(),
                        state: stored,
                        since_unix_ms: now_unix_ms(),
                        last_seen_unix_ms: last_seen,
                    },
                );
            }
            None => {
                self.records.remove(&device);
            }
        }
        self.save()?;
        Ok(true)
    }

    /// Records that a known device was seen under `name`. Only saves when
    /// the device is in the store.
    pub(crate) fn seen(&mut self, device: &Fingerprint, name: &str) -> io::Result<()> {
        if let Some(record) = self.records.get_mut(device) {
            record.last_seen_unix_ms = Some(now_unix_ms());
            if !name.is_empty() {
                record.name = name.to_owned();
            }
            self.save()?;
        }
        Ok(())
    }

    pub(crate) fn devices(&self) -> Vec<TrustedDevice> {
        let mut devices: Vec<TrustedDevice> = self
            .records
            .iter()
            .map(|(id, r)| TrustedDevice {
                id: *id,
                name: r.name.clone(),
                trust: match r.state {
                    StoredTrust::Trusted => TrustState::Trusted,
                    StoredTrust::Blocked => TrustState::Blocked,
                },
                since_unix_ms: r.since_unix_ms,
                last_seen_unix_ms: r.last_seen_unix_ms,
            })
            .collect();
        devices.sort_by(|a, b| a.name.cmp(&b.name));
        devices
    }
}

/// Settings the user changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Settings {
    #[serde(default = "version")]
    version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) device_name: Option<String>,
    #[serde(default = "yes")]
    pub(crate) receiving: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) receive_folder: Option<PathBuf>,
}

fn version() -> u32 {
    FILE_VERSION
}

fn yes() -> bool {
    true
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: FILE_VERSION,
            device_name: None,
            receiving: true,
            receive_folder: None,
        }
    }
}

impl Settings {
    pub(crate) fn load(path: &Path) -> io::Result<(Self, Option<PathBuf>)> {
        Ok(match read_json(path)? {
            Loaded::Ok(settings) => (settings, None),
            Loaded::Missing => (Self::default(), None),
            Loaded::Corrupt { moved_to } => (Self::default(), Some(moved_to)),
        })
    }

    pub(crate) fn save(&self, path: &Path) -> io::Result<()> {
        write_json(path, self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Fingerprint = Fingerprint::from_bytes([1; 32]);
    const B: Fingerprint = Fingerprint::from_bytes([2; 32]);

    #[test]
    fn trust_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data/trust.json");
        let (mut store, corrupt) = TrustStore::load(path.clone()).unwrap();
        assert_eq!(corrupt, None);
        assert_eq!(store.state(&A), TrustState::Unknown);

        assert!(store.set(A, "Laptop", TrustState::Trusted).unwrap());
        assert!(!store.set(A, "Laptop", TrustState::Trusted).unwrap());
        assert!(store.set(B, "Spammer", TrustState::Blocked).unwrap());
        store.seen(&A, "Laptop 2").unwrap();
        // Unknown devices aren't recorded.
        store.seen(&Fingerprint::from_bytes([3; 32]), "x").unwrap();

        let (store, _) = TrustStore::load(path.clone()).unwrap();
        assert_eq!(store.state(&A), TrustState::Trusted);
        assert_eq!(store.state(&B), TrustState::Blocked);
        let devices = store.devices();
        assert_eq!(devices.len(), 2);
        assert_eq!(devices[0].name, "Laptop 2");
        assert!(devices[0].last_seen_unix_ms.is_some());
        let json = fs::read_to_string(&path).unwrap();
        assert!(json.contains(&A.device_id()));
        assert!(json.contains("\"blocked\""));
    }

    #[test]
    fn untrusting_removes_the_record() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("trust.json");
        let (mut store, _) = TrustStore::load(path.clone()).unwrap();
        store.set(A, "A", TrustState::Trusted).unwrap();
        assert!(store.set(A, "A", TrustState::Unknown).unwrap());
        let (store, _) = TrustStore::load(path).unwrap();
        assert!(store.devices().is_empty());
    }

    #[test]
    fn corrupt_files_are_kept_aside() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("trust.json");
        fs::write(&path, b"{ not json").unwrap();
        let (store, corrupt) = TrustStore::load(path.clone()).unwrap();
        assert!(store.devices().is_empty());
        let moved = corrupt.unwrap();
        assert_eq!(fs::read(&moved).unwrap(), b"{ not json");
        assert!(!path.exists());

        let settings_path = dir.path().join("settings.json");
        fs::write(&settings_path, b"{\"receiving\": maybe}").unwrap();
        let (settings, corrupt) = Settings::load(&settings_path).unwrap();
        assert_eq!(settings, Settings::default());
        assert!(corrupt.is_some());
    }

    #[test]
    fn settings_round_trip_and_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let (settings, _) = Settings::load(&path).unwrap();
        assert!(settings.receiving);

        let changed = Settings {
            device_name: Some("Desk".into()),
            receiving: false,
            receive_folder: Some(dir.path().join("in")),
            ..Settings::default()
        };
        changed.save(&path).unwrap();
        assert_eq!(Settings::load(&path).unwrap().0, changed);

        // Missing fields (e.g. from an older version) get defaults.
        fs::write(&path, br#"{"device_name":"Old"}"#).unwrap();
        let (old, _) = Settings::load(&path).unwrap();
        assert_eq!(old.device_name.as_deref(), Some("Old"));
        assert!(old.receiving);
    }
}
