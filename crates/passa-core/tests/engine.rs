//! Two engines in one process, talking over loopback (roadmap Milestone 5).
//!
//! These tests use the public, synchronous API the apps use: commands on
//! `PassaCore`, events through an `EventListener`.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use passa_core::{
    BindOptions, CoreConfig, CoreError, DeclineReason, Device, DeviceId, DeviceType, Direction,
    DiscoveryMode, Event, EventListener, OfferStatus, PassaCore, SendItem, TransferId,
    TransferOutcome, TrustState,
};
use passa_identity::MemorySecretStore;
use passa_storage::{FileHandle, FsStorage, OutputFile, StorageError, StorageProvider};

const WAIT: Duration = Duration::from_secs(20);

struct Recorder(Sender<Event>);

impl EventListener for Recorder {
    fn on_event(&self, event: Event) {
        let _ = self.0.send(event);
    }
}

/// One device: an engine, its events and its folders.
struct Node {
    core: Option<PassaCore>,
    events: Receiver<Event>,
    dir: tempfile::TempDir,
    secrets: Arc<MemorySecretStore>,
    name: &'static str,
    storage: Option<Arc<dyn StorageProvider>>,
}

impl Node {
    fn new(name: &'static str) -> Self {
        Self::with_storage(name, None)
    }

    fn with_storage(name: &'static str, storage: Option<Arc<dyn StorageProvider>>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let secrets = Arc::new(MemorySecretStore::new());
        let (core, events) = Self::create(name, dir.path(), &secrets, storage.clone());
        Self {
            core: Some(core),
            events,
            dir,
            secrets,
            name,
            storage,
        }
    }

    fn create(
        name: &str,
        dir: &Path,
        secrets: &Arc<MemorySecretStore>,
        storage: Option<Arc<dyn StorageProvider>>,
    ) -> (PassaCore, Receiver<Event>) {
        let (tx, events) = channel();
        let config = CoreConfig {
            data_dir: dir.join("data"),
            default_device_name: name.into(),
            device_type: DeviceType::Laptop,
            os: "test".into(),
            app_version: "0.0.0".into(),
            discovery: DiscoveryMode::Custom {
                mdns: None,
                udp: None,
            },
            bind: BindOptions::loopback(),
            default_receive_folder: Some(dir.join("inbox")),
        };
        let core =
            PassaCore::new(config, Arc::new(Recorder(tx)), storage, secrets.clone()).unwrap();
        core.start();
        (core, events)
    }

    fn core(&self) -> &PassaCore {
        self.core.as_ref().unwrap()
    }

    /// Stops the engine and starts a new one with the same identity and
    /// data folder, like quitting and reopening the app.
    fn restart(&mut self) {
        drop(self.core.take());
        let (core, events) = Self::create(
            self.name,
            self.dir.path(),
            &self.secrets,
            self.storage.clone(),
        );
        self.core = Some(core);
        self.events = events;
    }

    fn id(&self) -> DeviceId {
        self.core().this_device().id
    }

    fn inbox(&self) -> PathBuf {
        self.dir.path().join("inbox")
    }

    fn address(&self) -> String {
        let deadline = Instant::now() + WAIT;
        loop {
            if let Some(port) = self.core().this_device().port {
                return format!("127.0.0.1:{port}");
            }
            assert!(Instant::now() < deadline, "engine didn't start");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Waits for an event matching `want`, skipping others.
    fn wait(&self, what: &str, mut want: impl FnMut(&Event) -> bool) -> Event {
        let deadline = Instant::now() + WAIT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.events.recv_timeout(left) {
                Ok(event) if want(&event) => return event,
                Ok(_) => {}
                Err(_) => panic!("{}: timed out waiting for {what}", self.name),
            }
        }
    }

    /// Collects events until `TransferFinished` for `transfer`.
    fn until_finished(&self, transfer: TransferId) -> (Vec<Event>, TransferOutcome) {
        let mut seen = Vec::new();
        let deadline = Instant::now() + WAIT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let event = self
                .events
                .recv_timeout(left)
                .unwrap_or_else(|_| panic!("{}: transfer didn't finish", self.name));
            if let Event::TransferFinished {
                transfer: id,
                outcome,
                ..
            } = &event
                && *id == transfer
            {
                return (seen, outcome.clone());
            }
            seen.push(event);
        }
    }

    /// Adds `other` by typed address and waits until it's in the device
    /// list.
    fn add(&self, other: &Node) -> Device {
        let id = other.id();
        self.core().connect_address(&other.address()).unwrap();
        match self.wait("the other device", |e| {
            matches!(e, Event::DeviceFound { device } | Event::DeviceUpdated { device } if device.id == id)
        }) {
            Event::DeviceFound { device } | Event::DeviceUpdated { device } => device,
            _ => unreachable!(),
        }
    }

    fn incoming(&self) -> (TransferId, passa_core::OfferSummary) {
        match self.wait("an incoming offer", |e| {
            matches!(e, Event::IncomingOffer { .. })
        }) {
            Event::IncomingOffer { transfer, offer } => (transfer, offer),
            _ => unreachable!(),
        }
    }
}

fn write(path: &Path, data: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, data).unwrap();
}

/// A small folder and a file to send.
fn items(dir: &Path) -> Vec<SendItem> {
    let folder = dir.join("outbox/Holiday");
    write(&folder.join("beach.jpg"), &vec![7u8; 300_000]);
    write(&folder.join("notes/day1.txt"), b"sunny");
    let single = dir.join("outbox/readme.txt");
    write(&single, b"hello");
    vec![
        SendItem::Path { path: folder },
        SendItem::Path { path: single },
    ]
}

fn completed(succeeded: u32) -> TransferOutcome {
    TransferOutcome::Completed {
        succeeded,
        failed: 0,
    }
}

#[test]
fn prompt_accept_and_receive() {
    let (alice, bob) = (Node::new("Alice"), Node::new("Bob"));
    let device = alice.add(&bob);
    assert_eq!(device.trust, TrustState::Unknown);
    assert_eq!(alice.core().devices().len(), 1);

    let id = alice
        .core()
        .send(bob.id(), items(alice.dir.path()))
        .unwrap();
    let (offered, summary) = bob.incoming();
    assert_eq!(offered, id);
    assert_eq!(summary.sender, alice.id());
    assert_eq!(summary.sender_name, "Alice");
    // Three files; the two folders (Holiday, Holiday/notes) aren't counted.
    assert_eq!(summary.file_count, 3);
    assert_eq!(summary.total_size, 300_000 + 5 + 5);
    assert_eq!(summary.names, ["Holiday", "readme.txt"]);
    bob.core().respond_to_offer(id, true);

    let (sent, outcome) = alice.until_finished(id);
    assert_eq!(outcome, completed(3));
    assert!(sent.iter().any(|e| matches!(
        e,
        Event::SendStarted { file_count: 3, skipped, .. } if skipped.is_empty()
    )));
    assert!(
        sent.iter()
            .any(|e| matches!(e, Event::OfferResolved { accepted: true, .. }))
    );
    let last_progress = sent.iter().rev().find_map(|e| match e {
        Event::TransferProgress {
            bytes_done,
            bytes_total,
            ..
        } => Some((*bytes_done, *bytes_total)),
        _ => None,
    });
    assert_eq!(last_progress, Some((300_010, 300_010)));

    let (received, outcome) = bob.until_finished(id);
    assert_eq!(outcome, completed(3));
    let finished: Vec<&str> = received
        .iter()
        .filter_map(|e| match e {
            Event::FileFinished {
                path, error: None, ..
            } => Some(path.as_str()),
            _ => None,
        })
        .collect();
    // One per file: folders get no FileFinished.
    assert_eq!(finished.len(), 3);
    assert!(finished.contains(&"Holiday/notes/day1.txt"));
    assert_eq!(
        fs::read(bob.inbox().join("Holiday/notes/day1.txt")).unwrap(),
        b"sunny"
    );
    assert_eq!(fs::read(bob.inbox().join("readme.txt")).unwrap(), b"hello");
}

#[test]
fn declined_offer() {
    let (alice, bob) = (Node::new("Alice"), Node::new("Bob"));
    alice.add(&bob);
    let id = alice
        .core()
        .send(bob.id(), items(alice.dir.path()))
        .unwrap();
    bob.incoming();
    bob.core().respond_to_offer(id, false);

    let (sent, outcome) = alice.until_finished(id);
    assert_eq!(
        outcome,
        TransferOutcome::Declined {
            status: OfferStatus::Declined,
            reason: DeclineReason::User
        }
    );
    assert!(sent.iter().any(|e| matches!(
        e,
        Event::OfferResolved {
            accepted: false,
            reason: Some(DeclineReason::User),
            ..
        }
    )));
    bob.until_finished(id);
    assert!(!bob.inbox().join("readme.txt").exists());
}

#[test]
fn verified_trust_auto_accepts_and_survives_a_restart() {
    let (alice, mut bob) = (Node::new("Alice"), Node::new("Bob"));
    alice.add(&bob);

    // Trusting needs a connection: there is none yet.
    assert_eq!(
        bob.core().trust_device(alice.id()),
        Err(CoreError::NotConnected)
    );

    // While the prompt is showing, Bob verifies Alice and trusts her.
    let id = alice
        .core()
        .send(bob.id(), items(alice.dir.path()))
        .unwrap();
    bob.incoming();
    bob.core().trust_device(alice.id()).unwrap();
    let code = match bob.wait("Bob's code", |e| {
        matches!(e, Event::VerificationCode { .. })
    }) {
        Event::VerificationCode {
            code,
            requested_by_peer: false,
            device,
        } => {
            assert_eq!(device, alice.id());
            code
        }
        other => panic!("{other:?}"),
    };
    match alice.wait("Alice's code", |e| {
        matches!(e, Event::VerificationCode { .. })
    }) {
        Event::VerificationCode {
            code: alice_code,
            requested_by_peer: true,
            ..
        } => assert_eq!(alice_code, code),
        other => panic!("{other:?}"),
    }
    bob.core().confirm_verification(alice.id(), true);
    bob.wait("trust", |e| {
        matches!(
            e,
            Event::TrustChanged {
                state: TrustState::Trusted,
                ..
            }
        )
    });
    alice.wait("verification finished", |e| {
        matches!(e, Event::VerificationFinished { matched: true, .. })
    });
    bob.core().respond_to_offer(id, true);
    assert_eq!(bob.until_finished(id).1, completed(3));
    assert_eq!(alice.until_finished(id).1, completed(3));

    // Trust is one way: Alice doesn't trust Bob.
    assert!(alice.core().trusted_devices().is_empty());
    let trusted = bob.core().trusted_devices();
    assert_eq!(trusted.len(), 1);
    assert_eq!(trusted[0].id, alice.id());
    assert_eq!(trusted[0].name, "Alice");

    // The next offer is accepted without asking.
    let second = alice
        .core()
        .send(
            bob.id(),
            vec![SendItem::Path {
                path: alice.dir.path().join("outbox/readme.txt"),
            }],
        )
        .unwrap();
    let (received, outcome) = bob.until_finished(second);
    assert_eq!(outcome, completed(1));
    assert!(
        received
            .iter()
            .any(|e| matches!(e, Event::OfferAutoAccepted { .. }))
    );
    assert!(
        !received
            .iter()
            .any(|e| matches!(e, Event::IncomingOffer { .. }))
    );
    alice.until_finished(second);

    // Still trusted after restarting (the port changes, so add Bob again).
    bob.restart();
    assert_eq!(bob.core().trusted_devices()[0].trust, TrustState::Trusted);
    alice.add(&bob);
    let third = alice
        .core()
        .send(
            bob.id(),
            vec![SendItem::Path {
                path: alice.dir.path().join("outbox/readme.txt"),
            }],
        )
        .unwrap();
    let (received, _) = bob.until_finished(third);
    assert!(
        received
            .iter()
            .any(|e| matches!(e, Event::OfferAutoAccepted { .. }))
    );
}

#[test]
fn blocked_devices_are_declined_silently_and_invisibly() {
    let (alice, bob) = (Node::new("Alice"), Node::new("Bob"));
    alice.add(&bob);
    bob.core().block_device(alice.id());
    bob.wait("blocked", |e| {
        matches!(
            e,
            Event::TrustChanged {
                state: TrustState::Blocked,
                ..
            }
        )
    });

    let started = Instant::now();
    let id = alice
        .core()
        .send(bob.id(), items(alice.dir.path()))
        .unwrap();
    let (_, outcome) = alice.until_finished(id);
    // Alice can't tell this from Bob pressing Decline: the same outcome,
    // after a pause like a person's (protocol.md §11).
    assert_eq!(
        outcome,
        TransferOutcome::Declined {
            status: OfferStatus::Declined,
            reason: DeclineReason::User
        }
    );
    assert!(
        started.elapsed() >= Duration::from_secs(2),
        "{:?}",
        started.elapsed()
    );
    // Bob was never told.
    std::thread::sleep(Duration::from_millis(300));
    let shown: Vec<Event> = bob.events.try_iter().collect();
    assert!(
        !shown.iter().any(|e| matches!(
            e,
            Event::IncomingOffer { .. } | Event::TransferFinished { .. }
        )),
        "{shown:?}"
    );

    bob.core().untrust_device(alice.id());
    bob.wait("unblocked", |e| {
        matches!(
            e,
            Event::TrustChanged {
                state: TrustState::Unknown,
                ..
            }
        )
    });
    alice
        .core()
        .send(bob.id(), items(alice.dir.path()))
        .unwrap();
    bob.incoming();
}

#[test]
fn one_prompt_per_sender_and_three_offers_a_minute() {
    let (alice, bob) = (Node::new("Alice"), Node::new("Bob"));
    alice.add(&bob);
    let file = alice.dir.path().join("f.txt");
    write(&file, b"x");
    let send = || {
        alice
            .core()
            .send(bob.id(), vec![SendItem::Path { path: file.clone() }])
            .unwrap()
    };
    let busy = |reason| TransferOutcome::Declined {
        status: OfferStatus::Busy,
        reason,
    };

    // While a prompt from Alice is open, another offer from her is BUSY.
    let first = send();
    bob.incoming();
    let second = send();
    assert_eq!(
        alice.until_finished(second).1,
        busy(DeclineReason::Unspecified)
    );
    bob.core().respond_to_offer(first, false);
    alice.until_finished(first);

    // Two more prompts are allowed this minute, then she's rate-limited.
    for _ in 0..2 {
        let id = send();
        bob.incoming();
        bob.core().respond_to_offer(id, false);
        alice.until_finished(id);
    }
    let fourth = send();
    assert_eq!(
        alice.until_finished(fourth).1,
        busy(DeclineReason::RateLimited)
    );
}

#[test]
fn not_receiving_refuses_connections() {
    let (alice, mut bob) = (Node::new("Alice"), Node::new("Bob"));
    alice.add(&bob);
    bob.core().set_receiving(false);
    let deadline = Instant::now() + WAIT;
    while bob.core().this_device().receiving {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    }

    let id = alice
        .core()
        .send(bob.id(), items(alice.dir.path()))
        .unwrap();
    let (_, outcome) = alice.until_finished(id);
    assert!(
        matches!(
            outcome,
            TransferOutcome::Failed(passa_core::TransferError::ConnectFailed(_))
        ),
        "{outcome:?}"
    );

    // The setting is saved.
    bob.restart();
    assert!(!bob.core().this_device().receiving);
}

#[test]
fn sender_cancels_while_the_prompt_is_open() {
    let (alice, bob) = (Node::new("Alice"), Node::new("Bob"));
    alice.add(&bob);
    let id = alice
        .core()
        .send(bob.id(), items(alice.dir.path()))
        .unwrap();
    bob.incoming();
    alice.core().cancel_transfer(id);
    assert_eq!(
        alice.until_finished(id).1,
        TransferOutcome::Cancelled { by_peer: false }
    );
    assert_eq!(
        bob.until_finished(id).1,
        TransferOutcome::Cancelled { by_peer: true }
    );
}

#[test]
fn qr_code_pairing_trusts_the_receiver() {
    let (alice, bob) = (Node::new("Alice"), Node::new("Bob"));
    bob.address();
    let uri = bob.core().pairing_uri().unwrap();
    assert!(uri.starts_with("passa://connect?v=1&h=127.0.0.1&p="));

    assert_eq!(alice.core().connect_uri(&uri, true).unwrap(), bob.id());
    alice.wait("trust", |e| {
        matches!(e, Event::TrustChanged { device, state: TrustState::Trusted } if *device == bob.id())
    });
    alice.wait("the device", |e| matches!(e, Event::DeviceFound { .. }));
    let devices = alice.core().devices();
    assert_eq!(devices[0].id, bob.id());
    assert_eq!(devices[0].trust, TrustState::Trusted);

    // Sending to the paired device works.
    let id = alice
        .core()
        .send(bob.id(), items(alice.dir.path()))
        .unwrap();
    bob.incoming();
    bob.core().respond_to_offer(id, true);
    assert_eq!(alice.until_finished(id).1, completed(3));

    assert!(matches!(
        alice.core().connect_uri("passa://connect?v=9", false),
        Err(CoreError::InvalidArgument(_))
    ));
}

#[test]
fn device_name_is_saved_and_sent() {
    let (alice, mut bob) = (Node::new("Alice"), Node::new("Bob"));
    alice.core().set_device_name("Alice's Laptop".into());
    alice.add(&bob);
    let _id = alice
        .core()
        .send(bob.id(), items(alice.dir.path()))
        .unwrap();
    let (_, summary) = bob.incoming();
    assert_eq!(summary.sender_name, "Alice's Laptop");

    bob.core().set_device_name("  ".into()); // Ignored.
    bob.core().set_device_name("Bob's PC".into());
    bob.restart();
    assert_eq!(bob.core().this_device().name, "Bob's PC");
}

#[test]
fn unknown_devices_and_bad_arguments() {
    let alice = Node::new("Alice");
    let stranger = passa_identity::Fingerprint::from_bytes([5; 32]);
    assert_eq!(
        alice
            .core()
            .send(stranger, vec![SendItem::Path { path: "x".into() }]),
        Err(CoreError::UnknownDevice)
    );
    assert!(matches!(
        alice.core().send(stranger, vec![]),
        Err(CoreError::InvalidArgument(_))
    ));
    assert!(matches!(
        alice.core().connect_address("not an address!"),
        Err(CoreError::InvalidArgument(_))
    ));

    // Connecting to nothing reports an error event.
    let silent = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let port = silent.local_addr().unwrap().port();
    alice
        .core()
        .connect_address(&format!("127.0.0.1:{port}"))
        .unwrap();
    alice.wait("an error", |e| {
        matches!(
            e,
            Event::Error {
                error: CoreError::Network(_)
            }
        )
    });
}

/// Storage that reports a full disk.
#[derive(Debug)]
struct FullDisk(FsStorage);

impl StorageProvider for FullDisk {
    fn open_source(&self, id: &str) -> Result<FileHandle, StorageError> {
        self.0.open_source(id)
    }
    fn release_source(&self, id: &str) {
        self.0.release_source(id);
    }
    fn create_directory(&self, t: &[u8; 16], path: &str) -> Result<(), StorageError> {
        self.0.create_directory(t, path)
    }
    fn create_output(
        &self,
        t: &[u8; 16],
        path: &str,
        size: u64,
    ) -> Result<OutputFile, StorageError> {
        self.0.create_output(t, path, size)
    }
    fn commit_output(&self, id: &str, modified: Option<i64>) -> Result<String, StorageError> {
        self.0.commit_output(id, modified)
    }
    fn discard_output(&self, id: &str) {
        self.0.discard_output(id);
    }
    fn end_transfer(&self, t: &[u8; 16]) {
        self.0.end_transfer(t);
    }
    fn free_space(&self) -> Option<u64> {
        Some(10)
    }
}

#[test]
fn not_enough_space() {
    let inbox = tempfile::tempdir().unwrap();
    let alice = Node::new("Alice");
    let bob = Node::with_storage(
        "Bob",
        Some(Arc::new(FullDisk(FsStorage::new(inbox.path())))),
    );
    alice.add(&bob);
    let id = alice
        .core()
        .send(bob.id(), items(alice.dir.path()))
        .unwrap();
    assert_eq!(
        alice.until_finished(id).1,
        TransferOutcome::Declined {
            status: OfferStatus::InsufficientSpace,
            reason: DeclineReason::Unspecified
        }
    );
}

#[test]
fn receiving_direction_is_reported() {
    let (alice, bob) = (Node::new("Alice"), Node::new("Bob"));
    alice.add(&bob);
    let id = alice
        .core()
        .send(bob.id(), items(alice.dir.path()))
        .unwrap();
    bob.incoming();
    bob.core().respond_to_offer(id, true);
    match bob.wait("finish", |e| matches!(e, Event::TransferFinished { .. })) {
        Event::TransferFinished { direction, .. } => assert_eq!(direction, Direction::Receiving),
        _ => unreachable!(),
    }
    match alice.wait("finish", |e| matches!(e, Event::TransferFinished { .. })) {
        Event::TransferFinished { direction, .. } => assert_eq!(direction, Direction::Sending),
        _ => unreachable!(),
    }
}
