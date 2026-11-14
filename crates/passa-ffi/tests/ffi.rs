//! Drives two engines through the FFI types and platform interfaces, the
//! way the apps do: IDs as strings, events through `EventListener`, keys
//! through `SecretStore`, and files through a platform `StorageProvider`.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use passa_ffi::{
    CoreConfig, CoreError, DeviceType, Direction, DiscoveryMode, Event, EventListener, OutputFile,
    PassaCore, PlatformFile, SecretStore, SendItem, StorageError, StorageProvider, TransferOutcome,
    TrustState,
};

struct Listener(Mutex<Sender<Event>>);

impl EventListener for Listener {
    fn on_event(&self, event: Event) {
        let _ = self.0.lock().unwrap().send(event);
    }
}

#[derive(Default)]
struct Secrets(Mutex<HashMap<String, Vec<u8>>>);

impl SecretStore for Secrets {
    fn get(&self, key: String) -> Result<Option<Vec<u8>>, StorageError> {
        Ok(self.0.lock().unwrap().get(&key).cloned())
    }
    fn set(&self, key: String, value: Vec<u8>) -> Result<(), StorageError> {
        self.0.lock().unwrap().insert(key, value);
        Ok(())
    }
    fn delete(&self, key: String) -> Result<(), StorageError> {
        self.0.lock().unwrap().remove(&key);
        Ok(())
    }
}

/// A storage provider like a mobile app's: sources are IDs the app maps to
/// files, and outputs are temporary files it renames on commit.
struct AppStorage {
    sources: HashMap<String, PathBuf>,
    folder: PathBuf,
    outputs: Mutex<HashMap<String, (PathBuf, PathBuf)>>,
    released: Mutex<Vec<String>>,
}

impl StorageProvider for AppStorage {
    fn open_source(&self, source_id: String) -> Result<PlatformFile, StorageError> {
        let path = self.sources.get(&source_id).ok_or(StorageError::NotFound)?;
        Ok(PlatformFile::Path {
            path: path.display().to_string(),
        })
    }
    fn release_source(&self, source_id: String) {
        self.released.lock().unwrap().push(source_id);
    }
    fn create_directory(&self, _: String, relative_path: String) -> Result<(), StorageError> {
        fs::create_dir_all(self.folder.join(relative_path)).map_err(|e| StorageError::Io {
            detail: e.to_string(),
        })
    }
    fn create_output(
        &self,
        transfer: String,
        relative_path: String,
        _size: u64,
    ) -> Result<OutputFile, StorageError> {
        let final_path = self.folder.join(&relative_path);
        let temp = self.folder.join(format!("{transfer}.tmp"));
        fs::File::create(&temp).map_err(|e| StorageError::Io {
            detail: e.to_string(),
        })?;
        let output_id = format!("{transfer}/{relative_path}");
        self.outputs
            .lock()
            .unwrap()
            .insert(output_id.clone(), (temp.clone(), final_path));
        Ok(OutputFile {
            output_id,
            handle: PlatformFile::Path {
                path: temp.display().to_string(),
            },
        })
    }
    fn commit_output(&self, output_id: String, _: Option<i64>) -> Result<String, StorageError> {
        let (temp, final_path) = self
            .outputs
            .lock()
            .unwrap()
            .remove(&output_id)
            .ok_or(StorageError::UnknownOutput)?;
        fs::rename(&temp, &final_path).map_err(|e| StorageError::Io {
            detail: e.to_string(),
        })?;
        Ok(final_path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned())
    }
    fn discard_output(&self, output_id: String) {
        if let Some((temp, _)) = self.outputs.lock().unwrap().remove(&output_id) {
            let _ = fs::remove_file(temp);
        }
    }
    fn end_transfer(&self, _: String) {}
    fn free_space(&self) -> Option<u64> {
        None
    }
}

fn config(data_dir: &Path, name: &str, receive_folder: Option<&Path>) -> CoreConfig {
    CoreConfig {
        data_dir: data_dir.display().to_string(),
        default_device_name: name.into(),
        device_type: DeviceType::Laptop,
        os: "test".into(),
        app_version: "0.0.0".into(),
        discovery: DiscoveryMode::External,
        bind_address: Some("127.0.0.1".into()),
        port: Some(0),
        default_receive_folder: receive_folder.map(|p| p.display().to_string()),
    }
}

fn listener() -> (Arc<Listener>, Receiver<Event>) {
    let (tx, rx) = channel();
    (Arc::new(Listener(Mutex::new(tx))), rx)
}

/// Waits for the first event `pick` accepts.
fn wait_for<T>(events: &Receiver<Event>, mut pick: impl FnMut(Event) -> Option<T>) -> T {
    let mut seen = Vec::new();
    loop {
        let event = events
            .recv_timeout(Duration::from_secs(20))
            .unwrap_or_else(|_| panic!("timed out waiting for an event; saw {seen:#?}"));
        seen.push(event.clone());
        if let Some(found) = pick(event) {
            return found;
        }
    }
}

fn wait_for_port(core: &PassaCore) -> u16 {
    for _ in 0..200 {
        if let Some(port) = core.this_device().port {
            return port;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    panic!("the engine didn't start listening");
}

#[test]
fn transfer_through_platform_interfaces() {
    let dir = tempfile::tempdir().unwrap();

    // Receiver: the built-in storage, as on Windows and macOS.
    let inbox = dir.path().join("inbox");
    let (receiver_listener, receiver_events) = listener();
    let receiver = PassaCore::new(
        config(&dir.path().join("receiver"), "Receiver", Some(&inbox)),
        receiver_listener,
        Arc::new(Secrets::default()),
    )
    .unwrap();
    receiver.start();
    let port = wait_for_port(&receiver);
    let me = receiver.this_device();
    assert_eq!(
        me.receive_folder.as_deref(),
        Some(inbox.display().to_string().as_str())
    );
    assert_eq!(me.id.len(), 52);
    assert_eq!(me.fingerprint.len(), 29);
    assert!(me.fingerprint.starts_with(&me.short_fingerprint));

    // Sender: a platform storage provider and Handle items, as on Android.
    let outbox = dir.path().join("outbox");
    fs::create_dir_all(&outbox).unwrap();
    fs::write(outbox.join("a.bin"), vec![7u8; 300_000]).unwrap();
    let storage = Arc::new(AppStorage {
        sources: HashMap::from([("content://a".to_owned(), outbox.join("a.bin"))]),
        folder: dir.path().join("unused"),
        outputs: Mutex::default(),
        released: Mutex::default(),
    });
    let (sender_listener, sender_events) = listener();
    let sender = PassaCore::with_storage(
        config(&dir.path().join("sender"), "Sender", None),
        sender_listener,
        storage.clone(),
        Arc::new(Secrets::default()),
    )
    .unwrap();
    sender.start();

    sender.connect_address(format!("127.0.0.1:{port}")).unwrap();
    let device = wait_for(&sender_events, |e| match e {
        // Connecting by address learns the identity, not the name.
        Event::DeviceFound { device } => Some(device),
        _ => None,
    });
    assert_eq!(device.id, me.id);
    assert_eq!(device.trust, TrustState::Unknown);

    let transfer = sender
        .send(
            device.id.clone(),
            vec![SendItem::Handle {
                source_id: "content://a".into(),
                relative_path: "Album/a.bin".into(),
                size: 300_000,
                modified_unix_ms: Some(1_700_000_000_000),
            }],
        )
        .unwrap();
    assert_eq!(transfer.len(), 32);

    let (incoming, offer) = wait_for(&receiver_events, |e| match e {
        Event::IncomingOffer { transfer, offer } => Some((transfer, offer)),
        _ => None,
    });
    assert_eq!(incoming, transfer, "both sides use the same transfer ID");
    assert_eq!(offer.sender_name, "Sender");
    assert_eq!(offer.file_count, 1);
    assert_eq!(offer.total_size, 300_000);
    assert_eq!(offer.names, ["Album"]);
    receiver.respond_to_offer(incoming, true).unwrap();

    for (events, direction) in [
        (&receiver_events, Direction::Receiving),
        (&sender_events, Direction::Sending),
    ] {
        let outcome = wait_for(events, |e| match e {
            Event::TransferFinished {
                transfer: t,
                direction: d,
                outcome,
            } if t == transfer => {
                assert_eq!(d, direction);
                Some(outcome)
            }
            _ => None,
        });
        assert_eq!(
            outcome,
            TransferOutcome::Completed {
                files_succeeded: 1,
                files_failed: 0
            }
        );
    }
    assert_eq!(
        fs::read(inbox.join("Album/a.bin")).unwrap(),
        vec![7u8; 300_000]
    );
    // The source is released on a background thread once it's sent.
    for _ in 0..200 {
        if !storage.released.lock().unwrap().is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    assert_eq!(*storage.released.lock().unwrap(), ["content://a"]);
}

#[test]
fn receiving_through_a_storage_provider() {
    let dir = tempfile::tempdir().unwrap();
    let saved = dir.path().join("saved");
    fs::create_dir_all(&saved).unwrap();
    let storage = Arc::new(AppStorage {
        sources: HashMap::new(),
        folder: saved.clone(),
        outputs: Mutex::default(),
        released: Mutex::default(),
    });
    let (receiver_listener, receiver_events) = listener();
    let receiver = PassaCore::with_storage(
        config(&dir.path().join("receiver"), "Phone", None),
        receiver_listener,
        storage,
        Arc::new(Secrets::default()),
    )
    .unwrap();
    receiver.start();
    // A platform storage provider has no receive folder.
    assert_eq!(receiver.this_device().receive_folder, None);
    let port = wait_for_port(&receiver);

    let file = dir.path().join("note.txt");
    fs::write(&file, b"hello").unwrap();
    let (sender_listener, sender_events) = listener();
    let sender = PassaCore::new(
        config(
            &dir.path().join("sender"),
            "Desktop",
            Some(&dir.path().join("unused")),
        ),
        sender_listener,
        Arc::new(Secrets::default()),
    )
    .unwrap();
    sender.start();
    sender.connect_address(format!("127.0.0.1:{port}")).unwrap();
    let device = wait_for(&sender_events, |e| match e {
        Event::DeviceFound { device } => Some(device),
        _ => None,
    });
    let transfer = sender
        .send(
            device.id,
            vec![SendItem::Path {
                path: file.display().to_string(),
            }],
        )
        .unwrap();
    let incoming = wait_for(&receiver_events, |e| match e {
        Event::IncomingOffer { transfer, .. } => Some(transfer),
        _ => None,
    });
    receiver.respond_to_offer(incoming, true).unwrap();
    let outcome = wait_for(&sender_events, |e| match e {
        Event::TransferFinished {
            transfer: t,
            outcome,
            ..
        } if t == transfer => Some(outcome),
        _ => None,
    });
    assert_eq!(
        outcome,
        TransferOutcome::Completed {
            files_succeeded: 1,
            files_failed: 0
        }
    );
    // The receiver's TransferFinished comes after the file is committed.
    wait_for(&receiver_events, |e| {
        matches!(e, Event::TransferFinished { .. }).then_some(())
    });
    assert_eq!(fs::read(saved.join("note.txt")).unwrap(), b"hello");
}

#[test]
fn identity_is_kept_in_the_secret_store() {
    let dir = tempfile::tempdir().unwrap();
    let secrets = Arc::new(Secrets::default());
    let first = PassaCore::new(
        config(&dir.path().join("a"), "A", Some(dir.path())),
        listener().0,
        secrets.clone(),
    )
    .unwrap()
    .this_device()
    .id;
    assert_eq!(secrets.0.lock().unwrap().len(), 1);
    let second = PassaCore::new(
        config(&dir.path().join("b"), "A", Some(dir.path())),
        listener().0,
        secrets,
    )
    .unwrap()
    .this_device()
    .id;
    assert_eq!(first, second);
}

#[test]
fn invalid_arguments_are_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let mut bad = config(dir.path(), "A", Some(dir.path()));
    bad.bind_address = Some("not-an-ip".into());
    assert!(matches!(
        PassaCore::new(bad, listener().0, Arc::new(Secrets::default())),
        Err(CoreError::InvalidArgument { .. })
    ));

    // No receive folder and no storage provider.
    let core = PassaCore::new(
        config(dir.path(), "A", None),
        listener().0,
        Arc::new(Secrets::default()),
    );
    assert!(matches!(core, Err(CoreError::InvalidArgument { .. })));

    let core = PassaCore::new(
        config(dir.path(), "A", Some(dir.path())),
        listener().0,
        Arc::new(Secrets::default()),
    )
    .unwrap();
    assert!(matches!(
        core.send("abc".into(), vec![]),
        Err(CoreError::InvalidArgument { .. })
    ));
    assert_eq!(
        core.respond_to_offer("xyz".into(), true),
        Err(CoreError::UnknownTransfer)
    );
    assert_eq!(
        core.cancel_transfer("0".repeat(31) + "g"),
        Err(CoreError::UnknownTransfer)
    );
    assert!(matches!(
        core.report_peer(passa_ffi::ExternalPeer {
            device_id: core.this_device().id,
            name: "x".into(),
            device_type: DeviceType::Phone,
            addresses: vec!["10.0.0.1".into()], // no port
        }),
        Err(CoreError::InvalidArgument { .. })
    ));
    // A well-formed but unknown device.
    assert_eq!(
        core.trust_device("a".repeat(52)),
        Err(CoreError::NotConnected)
    );
    assert!(core.trusted_devices().is_empty());
}

#[test]
fn errors_have_messages() {
    assert_eq!(
        passa_ffi::transfer_error_message(passa_ffi::TransferError::Unreachable),
        "the device didn't answer; a firewall may be blocking UDP connections"
    );
    assert_eq!(
        CoreError::Network {
            detail: "port in use".into()
        }
        .to_string(),
        "network: port in use"
    );
    assert_eq!(StorageError::NoSpace.to_string(), "not enough disk space");
}
