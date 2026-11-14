//! Two endpoints in one process, transferring over loopback with the real
//! QUIC stack (roadmap Milestone 3).

use std::collections::HashMap;
use std::fs;
use std::net::{SocketAddr, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Duration;

use passa_identity::{Fingerprint, Identity};
use passa_protocol::codes::FileFailure;
use passa_protocol::proto::{
    CancelReason, DeclineReason, DeviceType, Entry, EntryKind, Offer, OfferStatus,
};
use passa_protocol::session::{Decision, LocalInfo, Outcome, SessionEvent, Side};
use passa_storage::{
    FileHandle, FsStorage, OutputFile, SourceKind, StorageError, StorageProvider, walk_paths,
};
use passa_transport::{
    BindOptions, ConnectError, Endpoint, SendRequest, Source, TransferHandle, spawn_receiver,
    spawn_sender,
};
use tokio::sync::mpsc;

/// Generous upper bound for one test transfer.
const TEST_TIMEOUT: Duration = Duration::from_secs(60);

struct Device {
    identity: Identity,
    endpoint: Endpoint,
    name: &'static str,
}

impl Device {
    fn new(name: &'static str) -> Self {
        let identity = Identity::generate().unwrap();
        let endpoint = Endpoint::bind(&identity, BindOptions::loopback()).unwrap();
        Self {
            identity,
            endpoint,
            name,
        }
    }

    fn info(&self) -> LocalInfo {
        LocalInfo {
            device_name: self.name.into(),
            device_type: DeviceType::Laptop,
            os: "test".into(),
            app_version: "0.0.0".into(),
        }
    }

    fn address(&self) -> SocketAddr {
        self.endpoint.local_addr().unwrap()
    }

    fn fingerprint(&self) -> Fingerprint {
        self.identity.fingerprint()
    }
}

fn transfer_id() -> Vec<u8> {
    static NEXT: AtomicU8 = AtomicU8::new(1);
    vec![NEXT.fetch_add(1, Ordering::Relaxed); 16]
}

/// Builds an offer for the given files and folders, as the engine will.
fn request(paths: &[PathBuf]) -> SendRequest {
    let walk = walk_paths(paths);
    assert_eq!(walk.skipped, [], "test files should all be sendable");
    let mut entries = Vec::new();
    let mut sources = HashMap::new();
    for (index, item) in walk.entries.iter().enumerate() {
        let entry_id = index as u32 + 1;
        let kind = match item.kind {
            SourceKind::File => EntryKind::File,
            SourceKind::Directory => EntryKind::Directory,
        };
        if item.kind == SourceKind::File {
            sources.insert(entry_id, Source::Path(item.source.clone()));
        }
        entries.push(Entry {
            entry_id,
            path: item.relative_path.clone(),
            kind: kind as i32,
            size: item.size,
            modified_unix_ms: item.modified_unix_ms,
        });
    }
    SendRequest {
        offer: Offer {
            transfer_id: transfer_id(),
            total_size: entries.iter().map(|e| e.size).sum(),
            total_count: entries.len() as u32,
            entries,
        },
        sources,
    }
}

/// Deterministic, non-repeating test data.
fn data(len: usize, seed: u8) -> Vec<u8> {
    (0..len)
        .map(|i| (i as u32).wrapping_mul(2_654_435_761).to_le_bytes()[1] ^ seed)
        .collect()
}

fn write(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

/// Every path under `dir`, relative with `/`, sorted. Folders end in `/`.
fn tree(dir: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let Ok(entries) = fs::read_dir(&current) else {
            continue;
        };
        for entry in entries {
            let path = entry.unwrap().path();
            let relative = path
                .strip_prefix(dir)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            if path.is_dir() {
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

fn assert_no_partial_files(dir: &Path) {
    let partial: Vec<String> = tree(dir)
        .into_iter()
        .filter(|p| p.ends_with(".passapart"))
        .collect();
    assert!(partial.is_empty(), "left over: {partial:?}");
}

/// What one side saw.
#[derive(Debug)]
struct Seen {
    events: Vec<SessionEvent>,
    outcome: Outcome,
    bytes: u64,
}

impl Seen {
    fn file_failures(&self) -> Vec<(u32, FileFailure)> {
        self.events
            .iter()
            .filter_map(|e| match e {
                SessionEvent::FileFinished {
                    entry_id,
                    failure: Some(failure),
                } => Some((*entry_id, *failure)),
                _ => None,
            })
            .collect()
    }

    fn verification_code(&self) -> Option<&str> {
        self.events.iter().find_map(|e| match e {
            SessionEvent::VerificationStarted { code, .. } => Some(code.as_str()),
            _ => None,
        })
    }
}

/// Runs a handle's events through `react` until it finishes.
async fn drive(
    handle: TransferHandle,
    mut events: mpsc::UnboundedReceiver<SessionEvent>,
    mut react: impl FnMut(&SessionEvent, &TransferHandle),
) -> Seen {
    let mut seen = Vec::new();
    while let Some(event) = events.recv().await {
        react(&event, &handle);
        let finished = matches!(event, SessionEvent::Finished(_));
        seen.push(event);
        if finished {
            break;
        }
    }
    let bytes = handle.bytes_transferred();
    let outcome = handle.outcome().await;
    Seen {
        events: seen,
        outcome,
        bytes,
    }
}

/// Sends `request` from `sender` to `receiver`, which writes into
/// `storage`. `on_sender` and `on_receiver` react to each side's events;
/// the receiver must answer the offer itself.
async fn transfer(
    sender: &Device,
    receiver: &Device,
    request: SendRequest,
    storage: Arc<dyn StorageProvider>,
    on_sender: impl FnMut(&SessionEvent, &TransferHandle) + Send + 'static,
    on_receiver: impl FnMut(&SessionEvent, &TransferHandle) + Send + 'static,
) -> (Seen, Seen) {
    let receiving = {
        let endpoint = receiver.endpoint.clone();
        let info = receiver.info();
        let fingerprint = receiver.fingerprint();
        tokio::spawn(async move {
            let connection = endpoint.accept().await.unwrap().accept().await.unwrap();
            let (tx, rx) = mpsc::unbounded_channel();
            let handle = spawn_receiver(connection, info, fingerprint, storage, tx);
            drive(handle, rx, on_receiver).await
        })
    };

    let connection = sender
        .endpoint
        .connect(&[receiver.address()], Some(receiver.fingerprint()))
        .await
        .unwrap();
    assert_eq!(connection.peer_fingerprint(), receiver.fingerprint());
    let (tx, rx) = mpsc::unbounded_channel();
    // Only path sources are sent here, so the sender's storage is never used.
    let unused: Arc<dyn StorageProvider> = Arc::new(FsStorage::new(std::env::temp_dir()));
    let handle = spawn_sender(
        connection,
        sender.info(),
        sender.fingerprint(),
        request,
        unused,
        tx,
    )
    .unwrap();

    tokio::time::timeout(TEST_TIMEOUT, async {
        let sent = drive(handle, rx, on_sender).await;
        let received = receiving.await.unwrap();
        (sent, received)
    })
    .await
    .expect("transfer finished in time")
}

fn accept(event: &SessionEvent, handle: &TransferHandle) {
    if let SessionEvent::OfferReceived(_) = event {
        handle.respond(Decision::Accept);
    }
}

fn ignore(_: &SessionEvent, _: &TransferHandle) {}

fn completed(succeeded: u32, failed: u32) -> Outcome {
    Outcome::Completed { succeeded, failed }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn sends_files_and_folders() {
    let source = tempfile::tempdir().unwrap();
    let album = source.path().join("Album");
    let big = data(3 * 1024 * 1024 + 123, 7);
    write(&album.join("a.txt"), b"hello");
    write(&album.join("big.bin"), &big);
    write(&album.join("empty.txt"), b"");
    write(&album.join("sub/deep/c.txt"), b"deep");
    fs::create_dir_all(album.join("empty folder")).unwrap();
    let single = source.path().join("single.txt");
    write(&single, b"single");

    let target = tempfile::tempdir().unwrap();
    let storage = Arc::new(FsStorage::new(target.path()));
    let (sender, receiver) = (Device::new("sender"), Device::new("receiver"));
    let request = request(&[album, single]);
    let total_size = request.offer.total_size;
    let count = request.offer.entries.len() as u32;

    let (sent, received) = transfer(&sender, &receiver, request, storage, ignore, accept).await;

    assert_eq!(sent.outcome, completed(count, 0));
    assert_eq!(received.outcome, completed(count, 0));
    assert_eq!(sent.bytes, total_size);
    assert_eq!(received.bytes, total_size);

    // Each side learned the other's Hello.
    let peer_name = |seen: &Seen| {
        seen.events.iter().find_map(|e| match e {
            SessionEvent::Connected(peer) => Some(peer.device_name.clone()),
            _ => None,
        })
    };
    assert_eq!(peer_name(&sent).as_deref(), Some("receiver"));
    assert_eq!(peer_name(&received).as_deref(), Some("sender"));

    assert_eq!(
        tree(target.path()),
        [
            "Album/",
            "Album/a.txt",
            "Album/big.bin",
            "Album/empty folder/",
            "Album/empty.txt",
            "Album/sub/",
            "Album/sub/deep/",
            "Album/sub/deep/c.txt",
            "single.txt",
        ]
    );
    assert_eq!(fs::read(target.path().join("Album/big.bin")).unwrap(), big);
    assert_eq!(
        fs::read(target.path().join("Album/a.txt")).unwrap(),
        b"hello"
    );
    assert_eq!(
        fs::read(target.path().join("single.txt")).unwrap(),
        b"single"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn more_files_than_streams_at_once() {
    let source = tempfile::tempdir().unwrap();
    let folder = source.path().join("many");
    for i in 0..25u8 {
        write(
            &folder.join(format!("file{i:02}.bin")),
            &data(10_000 + i as usize * 997, i),
        );
    }
    let target = tempfile::tempdir().unwrap();
    let storage = Arc::new(FsStorage::new(target.path()));
    let (sender, receiver) = (Device::new("s"), Device::new("r"));

    let (sent, received) = transfer(
        &sender,
        &receiver,
        request(&[folder]),
        storage,
        ignore,
        accept,
    )
    .await;

    assert_eq!(sent.outcome, completed(26, 0));
    assert_eq!(received.outcome, completed(26, 0));
    for i in 0..25u8 {
        let path = target.path().join(format!("many/file{i:02}.bin"));
        assert_eq!(fs::read(path).unwrap(), data(10_000 + i as usize * 997, i));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn declined_offer() {
    let source = tempfile::tempdir().unwrap();
    let file = source.path().join("nope.txt");
    write(&file, b"x");
    let target = tempfile::tempdir().unwrap();
    let storage = Arc::new(FsStorage::new(target.path()));
    let (sender, receiver) = (Device::new("s"), Device::new("r"));

    let decline = |event: &SessionEvent, handle: &TransferHandle| {
        if let SessionEvent::OfferReceived(offer) = event {
            assert_eq!(offer.entries()[0].path, "nope.txt");
            handle.respond(Decision::Decline(DeclineReason::User));
        }
    };
    let (sent, received) = transfer(
        &sender,
        &receiver,
        request(&[file]),
        storage,
        ignore,
        decline,
    )
    .await;

    let declined = Outcome::Declined {
        status: OfferStatus::Declined,
        reason: DeclineReason::User,
    };
    assert_eq!(sent.outcome, declined);
    assert_eq!(received.outcome, declined);
    assert_eq!(tree(target.path()), Vec::<String>::new());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn sender_cancels_during_transfer() {
    let source = tempfile::tempdir().unwrap();
    let file = source.path().join("big.bin");
    write(&file, &data(48 * 1024 * 1024, 1));
    let target = tempfile::tempdir().unwrap();
    let storage = Arc::new(FsStorage::new(target.path()));
    let (sender, receiver) = (Device::new("s"), Device::new("r"));

    let cancel = |event: &SessionEvent, handle: &TransferHandle| {
        if let SessionEvent::OfferAccepted = event {
            handle.cancel(CancelReason::User);
        }
    };
    let (sent, received) = transfer(
        &sender,
        &receiver,
        request(&[file]),
        storage,
        cancel,
        accept,
    )
    .await;

    assert_eq!(
        sent.outcome,
        Outcome::Cancelled {
            by: Side::Local,
            reason: CancelReason::User
        }
    );
    assert_eq!(
        received.outcome,
        Outcome::Cancelled {
            by: Side::Peer,
            reason: CancelReason::User
        }
    );
    // The receiver's temporary file is gone and nothing was committed.
    assert_eq!(tree(target.path()), Vec::<String>::new());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn receiver_cancels_during_transfer() {
    let source = tempfile::tempdir().unwrap();
    let file = source.path().join("big.bin");
    write(&file, &data(48 * 1024 * 1024, 2));
    let target = tempfile::tempdir().unwrap();
    let storage = Arc::new(FsStorage::new(target.path()));
    let (sender, receiver) = (Device::new("s"), Device::new("r"));

    let accept_then_cancel = |event: &SessionEvent, handle: &TransferHandle| {
        if let SessionEvent::OfferReceived(_) = event {
            handle.respond(Decision::Accept);
            handle.cancel(CancelReason::User);
        }
    };
    let (sent, received) = transfer(
        &sender,
        &receiver,
        request(&[file]),
        storage,
        ignore,
        accept_then_cancel,
    )
    .await;

    assert_eq!(
        received.outcome,
        Outcome::Cancelled {
            by: Side::Local,
            reason: CancelReason::User
        }
    );
    assert_eq!(
        sent.outcome,
        Outcome::Cancelled {
            by: Side::Peer,
            reason: CancelReason::User
        }
    );
    assert_no_partial_files(target.path());
    assert_eq!(tree(target.path()), Vec::<String>::new());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_missing_source_fails_only_that_file() {
    let source = tempfile::tempdir().unwrap();
    let folder = source.path().join("f");
    write(&folder.join("a.txt"), b"a");
    write(&folder.join("gone.txt"), b"soon gone");
    write(&folder.join("z.txt"), b"z");
    let request = request(std::slice::from_ref(&folder));
    fs::remove_file(folder.join("gone.txt")).unwrap();

    let target = tempfile::tempdir().unwrap();
    let storage = Arc::new(FsStorage::new(target.path()));
    let (sender, receiver) = (Device::new("s"), Device::new("r"));
    let (sent, received) = transfer(&sender, &receiver, request, storage, ignore, accept).await;

    assert_eq!(sent.outcome, completed(3, 1));
    assert_eq!(received.outcome, completed(3, 1));
    assert_eq!(received.file_failures(), [(3, FileFailure::ReadFailed)]);
    assert_eq!(tree(target.path()), ["f/", "f/a.txt", "f/z.txt"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_changed_source_is_reported() {
    let source = tempfile::tempdir().unwrap();
    let file = source.path().join("grows.txt");
    write(&file, b"short");
    let request = request(std::slice::from_ref(&file));
    write(&file, b"now it is longer");

    let target = tempfile::tempdir().unwrap();
    let storage = Arc::new(FsStorage::new(target.path()));
    let (sender, receiver) = (Device::new("s"), Device::new("r"));
    let (sent, received) = transfer(&sender, &receiver, request, storage, ignore, accept).await;

    assert_eq!(sent.outcome, completed(0, 1));
    assert_eq!(received.file_failures(), [(1, FileFailure::SourceChanged)]);
    assert_eq!(tree(target.path()), Vec::<String>::new());
}

/// Storage that can't create one particular file.
#[derive(Debug)]
struct FailingStorage {
    inner: FsStorage,
    fail: &'static str,
}

impl StorageProvider for FailingStorage {
    fn open_source(&self, source_id: &str) -> Result<FileHandle, StorageError> {
        self.inner.open_source(source_id)
    }
    fn release_source(&self, source_id: &str) {
        self.inner.release_source(source_id);
    }
    fn create_directory(&self, transfer: &[u8; 16], path: &str) -> Result<(), StorageError> {
        self.inner.create_directory(transfer, path)
    }
    fn create_output(
        &self,
        transfer: &[u8; 16],
        path: &str,
        size: u64,
    ) -> Result<OutputFile, StorageError> {
        if path == self.fail {
            return Err(StorageError::NoSpace);
        }
        self.inner.create_output(transfer, path, size)
    }
    fn commit_output(
        &self,
        output_id: &str,
        modified: Option<i64>,
    ) -> Result<String, StorageError> {
        self.inner.commit_output(output_id, modified)
    }
    fn discard_output(&self, output_id: &str) {
        self.inner.discard_output(output_id);
    }
    fn end_transfer(&self, transfer: &[u8; 16]) {
        self.inner.end_transfer(transfer);
    }
    fn free_space(&self) -> Option<u64> {
        self.inner.free_space()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_write_failure_fails_only_that_file() {
    let source = tempfile::tempdir().unwrap();
    let folder = source.path().join("f");
    write(&folder.join("a.bin"), &data(5 * 1024 * 1024, 3));
    write(&folder.join("b.bin"), &data(5 * 1024 * 1024, 4));
    let target = tempfile::tempdir().unwrap();
    let storage = Arc::new(FailingStorage {
        inner: FsStorage::new(target.path()),
        fail: "f/a.bin",
    });
    let (sender, receiver) = (Device::new("s"), Device::new("r"));

    let (sent, received) = transfer(
        &sender,
        &receiver,
        request(&[folder]),
        storage,
        ignore,
        accept,
    )
    .await;

    assert_eq!(sent.outcome, completed(2, 1));
    assert_eq!(sent.file_failures(), [(2, FileFailure::WriteFailed)]);
    assert_eq!(received.outcome, completed(2, 1));
    assert_eq!(tree(target.path()), ["f/", "f/b.bin"]);
    assert_eq!(
        fs::read(target.path().join("f/b.bin")).unwrap(),
        data(5 * 1024 * 1024, 4)
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn verification_codes_match_on_both_sides() {
    let source = tempfile::tempdir().unwrap();
    let file = source.path().join("a.txt");
    write(&file, b"a");
    let target = tempfile::tempdir().unwrap();
    let storage = Arc::new(FsStorage::new(target.path()));
    let (sender, receiver) = (Device::new("s"), Device::new("r"));

    // The receiver waits at the prompt while the sender verifies, then
    // accepts once the sender's user has confirmed the codes.
    let on_sender = |event: &SessionEvent, handle: &TransferHandle| match event {
        SessionEvent::Connected(_) => handle.request_verification(),
        SessionEvent::VerificationStarted {
            requested_by: Side::Local,
            ..
        } => handle.confirm_verification(true),
        _ => {}
    };
    let on_receiver = |event: &SessionEvent, handle: &TransferHandle| {
        if let SessionEvent::VerificationFinished {
            matched: true,
            confirmed_by: Side::Peer,
        } = event
        {
            handle.respond(Decision::Accept);
        }
    };
    let (sent, received) = transfer(
        &sender,
        &receiver,
        request(&[file]),
        storage,
        on_sender,
        on_receiver,
    )
    .await;

    assert_eq!(sent.outcome, completed(1, 0));
    assert_eq!(received.outcome, completed(1, 0));
    let code = sent.verification_code().unwrap();
    assert_eq!(code.len(), 6);
    assert_eq!(received.verification_code(), Some(code));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn identity_mismatch_is_rejected() {
    let (sender, receiver) = (Device::new("s"), Device::new("r"));
    let endpoint = receiver.endpoint.clone();
    let accepting = tokio::spawn(async move {
        let connection = endpoint.accept().await.unwrap().accept().await.unwrap();
        connection.closed().await
    });
    let someone_else = Identity::generate().unwrap().fingerprint();

    let result = sender
        .endpoint
        .connect(&[receiver.address()], Some(someone_else))
        .await;

    assert_eq!(result.unwrap_err(), ConnectError::IdentityMismatch);
    assert_eq!(
        accepting.await.unwrap(),
        Some(passa_protocol::codes::CloseCode::IdentityMismatch)
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn silent_address_is_unreachable() {
    // A UDP socket that never answers, like a firewall dropping packets.
    let silent = UdpSocket::bind("127.0.0.1:0").unwrap();
    let sender = Device::new("s");

    let started = std::time::Instant::now();
    let result = sender
        .endpoint
        .connect_with_timeout(
            &[silent.local_addr().unwrap()],
            None,
            Duration::from_millis(500),
        )
        .await;

    assert_eq!(result.unwrap_err(), ConnectError::Unreachable);
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(
        sender.endpoint.connect(&[], None).await.unwrap_err(),
        ConnectError::NoAddresses
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn happy_eyeballs_uses_the_address_that_answers() {
    let silent = UdpSocket::bind("127.0.0.1:0").unwrap();
    let (sender, receiver) = (Device::new("s"), Device::new("r"));
    let endpoint = receiver.endpoint.clone();
    tokio::spawn(async move {
        let connection = endpoint.accept().await.unwrap().accept().await.unwrap();
        connection.closed().await
    });

    let connection = sender
        .endpoint
        .connect_with_timeout(
            &[silent.local_addr().unwrap(), receiver.address()],
            Some(receiver.fingerprint()),
            Duration::from_secs(5),
        )
        .await
        .unwrap();

    assert_eq!(connection.remote_address(), receiver.address());
    assert_eq!(connection.peer_fingerprint(), receiver.fingerprint());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn listening_on_all_addresses_accepts_ipv4() {
    let identity = Identity::generate().unwrap();
    let receiver = Endpoint::bind(
        &identity,
        BindOptions {
            ip: None,
            port: Some(0),
        },
    )
    .unwrap();
    let port = receiver.port();
    assert_ne!(port, 0);
    let accepting = {
        let receiver = receiver.clone();
        tokio::spawn(async move { receiver.accept().await.unwrap().accept().await.unwrap() })
    };

    let sender = Device::new("s");
    let address: SocketAddr = ([127, 0, 0, 1], port).into();
    let connection = sender
        .endpoint
        .connect(&[address], Some(identity.fingerprint()))
        .await
        .unwrap();

    let accepted = accepting.await.unwrap();
    assert_eq!(accepted.peer_fingerprint(), sender.fingerprint());
    assert_eq!(connection.peer_fingerprint(), identity.fingerprint());
}
