//! The connection driver (architecture.md §3.5).
//!
//! One tokio task per connection owns the sans-IO session from
//! `passa-protocol`. It passes in everything that happens (control messages,
//! file stream events, storage results, commands from the engine and
//! timeouts) and carries out the actions that come back. Helper tasks read
//! and write the control stream and move file bytes; they only report back
//! through a channel, so the session is never shared.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime};

use passa_identity::Fingerprint;
use passa_protocol::codes::{CloseCode, FileFailure, StreamCode};
use passa_protocol::framing::{FrameDecoder, encode_frame};
use passa_protocol::offer::{Kind, OfferError, TransferId, kind};
use passa_protocol::proto::{CancelReason, Entry, Envelope, FileHeader, Offer};
use passa_protocol::session::{
    Action, Decision, LocalInfo, Outcome, ReceiverSession, SenderSession, SessionConfig,
    SessionEvent, StreamRejection, UsageError,
};
use passa_storage::{FileHandle, StorageProvider};
use quinn::{RecvStream, SendStream, VarInt};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::{mpsc, oneshot};
use tokio::task::{JoinHandle, JoinSet};

use crate::endpoint::PeerConnection;

/// Size of each read from a file or a stream.
const CHUNK_SIZE: usize = 256 * 1024;

/// Largest `FileHeader` accepted. Real headers are under 100 bytes; this
/// stops a peer from making us buffer 16 MiB per stream.
const MAX_FILE_HEADER_SIZE: usize = 64 * 1024;

/// How long closing waits for queued control messages (e.g. `Cancel`) to
/// reach the peer.
const FLUSH_TIMEOUT: Duration = Duration::from_secs(1);

/// What to send: the offer, and where to read each file that has data.
#[derive(Debug, Clone)]
pub struct SendRequest {
    pub offer: Offer,
    /// Source of each file entry with data, by `entry_id`.
    pub sources: HashMap<u32, Source>,
}

/// Where a file to send is read from. Opened only when the file's turn
/// comes, so a large folder doesn't hold thousands of files open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    Path(std::path::PathBuf),
    /// A `source_id` for [`StorageProvider::open_source`]. It's released
    /// with `release_source` once the file is sent or has failed.
    Platform(String),
}

/// Something the engine asks a running transfer to do.
#[derive(Debug, Clone, PartialEq)]
enum Command {
    Respond(Decision),
    Cancel(CancelReason),
    RequestVerification,
    ConfirmVerification(bool),
}

/// Controls a running transfer. Dropping the handle doesn't stop the
/// transfer; use [`cancel`](Self::cancel).
#[derive(Debug)]
pub struct TransferHandle {
    commands: mpsc::UnboundedSender<Command>,
    progress: Arc<AtomicU64>,
    task: JoinHandle<Outcome>,
}

impl TransferHandle {
    /// Receiver: answers the offer from `SessionEvent::OfferReceived`.
    pub fn respond(&self, decision: Decision) {
        let _ = self.commands.send(Command::Respond(decision));
    }

    pub fn cancel(&self, reason: CancelReason) {
        let _ = self.commands.send(Command::Cancel(reason));
    }

    /// Starts comparing verification codes (protocol.md §7.3).
    pub fn request_verification(&self) {
        let _ = self.commands.send(Command::RequestVerification);
    }

    /// The local user compared the codes.
    pub fn confirm_verification(&self, matched: bool) {
        let _ = self.commands.send(Command::ConfirmVerification(matched));
    }

    /// File bytes sent or received so far.
    pub fn bytes_transferred(&self) -> u64 {
        self.progress.load(Ordering::Relaxed)
    }

    pub fn is_finished(&self) -> bool {
        self.task.is_finished()
    }

    /// Waits for the transfer to end. The same outcome is also the last
    /// event (`SessionEvent::Finished`).
    pub async fn outcome(self) -> Outcome {
        self.task
            .await
            .unwrap_or_else(|e| Outcome::ProtocolViolation(format!("transfer task failed: {e}")))
    }
}

/// Starts sending `request` over `connection`. Events, ending with
/// `SessionEvent::Finished`, are sent to `events`.
///
/// Fails at once if the offer is invalid.
pub fn spawn_sender(
    connection: PeerConnection,
    local: LocalInfo,
    local_fingerprint: Fingerprint,
    request: SendRequest,
    storage: Arc<dyn StorageProvider>,
    events: mpsc::UnboundedSender<SessionEvent>,
) -> Result<TransferHandle, OfferError> {
    let config = session_config(&connection, local, local_fingerprint);
    let session = SenderSession::new(config, request.offer, Instant::now())?;
    let (driver, handle) = Driver::new(
        Session::Sender(session),
        connection,
        events,
        Side::Sender {
            sources: request.sources,
            storage,
            stops: HashMap::new(),
        },
    );
    Ok(handle.spawn(driver))
}

/// Starts receiving on an incoming `connection`. Files are written through
/// `storage`. Answer the offer with [`TransferHandle::respond`] after
/// `SessionEvent::OfferReceived`.
pub fn spawn_receiver(
    connection: PeerConnection,
    local: LocalInfo,
    local_fingerprint: Fingerprint,
    storage: Arc<dyn StorageProvider>,
    events: mpsc::UnboundedSender<SessionEvent>,
) -> TransferHandle {
    let config = session_config(&connection, local, local_fingerprint);
    let session = ReceiverSession::new(config, Instant::now());
    let (driver, handle) = Driver::new(
        Session::Receiver(session),
        connection,
        events,
        Side::Receiver {
            storage,
            files: HashMap::new(),
        },
    );
    handle.spawn(driver)
}

fn session_config(
    connection: &PeerConnection,
    local: LocalInfo,
    local_fingerprint: Fingerprint,
) -> SessionConfig {
    SessionConfig {
        local,
        local_fingerprint: local_fingerprint.to_bytes(),
        peer_fingerprint: connection.peer_fingerprint().to_bytes(),
    }
}

/// Builds the handle before the task exists.
struct HandleParts {
    commands: mpsc::UnboundedSender<Command>,
    progress: Arc<AtomicU64>,
}

impl HandleParts {
    fn spawn(self, driver: Driver) -> TransferHandle {
        TransferHandle {
            commands: self.commands,
            progress: self.progress,
            task: tokio::spawn(driver.run()),
        }
    }
}

/// Either session, so one driver loop serves both sides.
#[derive(Debug)]
enum Session {
    Sender(SenderSession),
    Receiver(ReceiverSession),
}

impl Session {
    fn poll_action(&mut self) -> Option<Action> {
        match self {
            Self::Sender(s) => s.poll_action(),
            Self::Receiver(s) => s.poll_action(),
        }
    }

    fn poll_timeout(&self) -> Option<Instant> {
        match self {
            Self::Sender(s) => s.poll_timeout(),
            Self::Receiver(s) => s.poll_timeout(),
        }
    }

    fn is_finished(&self) -> bool {
        match self {
            Self::Sender(s) => s.is_finished(),
            Self::Receiver(s) => s.is_finished(),
        }
    }

    fn handle_message(&mut self, envelope: Envelope, now: Instant) {
        match self {
            Self::Sender(s) => s.handle_message(envelope, now),
            Self::Receiver(s) => s.handle_message(envelope, now),
        }
    }

    fn malformed_message(&mut self, reason: &str, now: Instant) {
        match self {
            Self::Sender(s) => s.malformed_message(reason, now),
            Self::Receiver(s) => s.malformed_message(reason, now),
        }
    }

    fn handle_timeout(&mut self, now: Instant) {
        match self {
            Self::Sender(s) => s.handle_timeout(now),
            Self::Receiver(s) => s.handle_timeout(now),
        }
    }

    fn connection_lost(&mut self, now: Instant) {
        match self {
            Self::Sender(s) => s.connection_lost(now),
            Self::Receiver(s) => s.connection_lost(now),
        }
    }

    fn cancel(&mut self, reason: CancelReason, now: Instant) -> Result<(), UsageError> {
        match self {
            Self::Sender(s) => s.cancel(reason, now),
            Self::Receiver(s) => s.cancel(reason, now),
        }
    }

    fn request_verification(&mut self) -> Result<(), UsageError> {
        match self {
            Self::Sender(s) => s.request_verification(),
            Self::Receiver(s) => s.request_verification(),
        }
    }

    fn confirm_verification(&mut self, matched: bool) -> Result<(), UsageError> {
        match self {
            Self::Sender(s) => s.confirm_verification(matched),
            Self::Receiver(s) => s.confirm_verification(matched),
        }
    }

    fn transfer_id(&self) -> Option<TransferId> {
        match self {
            Self::Sender(s) => Some(*s.transfer_id()),
            Self::Receiver(s) => s.offer().map(|o| *o.transfer_id()),
        }
    }

    fn entry(&self, entry_id: u32) -> Option<Entry> {
        let offer = match self {
            Self::Sender(s) => Some(s.offer()),
            Self::Receiver(s) => s.offer(),
        };
        offer.and_then(|o| o.entry(entry_id)).cloned()
    }
}

/// State only one side needs.
enum Side {
    Sender {
        sources: HashMap<u32, Source>,
        /// Opens platform sources.
        storage: Arc<dyn StorageProvider>,
        /// Stop signals for running file streams.
        stops: HashMap<u32, oneshot::Sender<StreamCode>>,
    },
    Receiver {
        storage: Arc<dyn StorageProvider>,
        /// Output files that exist, by entry_id.
        files: HashMap<u32, IncomingFile>,
    },
}

/// A file being received: its storage output and the task writing it.
struct IncomingFile {
    output_id: String,
    stop: Option<oneshot::Sender<StreamCode>>,
    task: Option<JoinHandle<()>>,
}

impl IncomingFile {
    /// Stops the writer task (with `code`, or by aborting it) and waits for
    /// it, so the file is closed before it's committed or deleted.
    async fn stop_writer(&mut self, code: Option<StreamCode>) {
        if let (Some(code), Some(stop)) = (code, self.stop.take()) {
            let _ = stop.send(code);
        }
        if let Some(task) = self.task.take() {
            if code.is_none() {
                task.abort();
            }
            let _ = task.await;
        }
    }
}

/// Reports from helper tasks to the driver.
enum Internal {
    /// A decoded control message.
    Message(Envelope),
    /// The control stream is done: its reader stopped (the stream ended,
    /// broke, or the connection closed and every message that arrived before
    /// has been passed on), or the receiver never got one.
    ControlEnded,
    /// The control stream or a file header couldn't be decoded.
    Malformed(String),
    /// Receiver: the sender opened the control stream.
    ControlStream(SendStream, RecvStream),
    /// Sender: a file stream ended with a result for the session.
    FileSent {
        entry_id: u32,
        result: Result<[u8; 32], FileFailure>,
    },
    /// Sender: a file stream was stopped (by us or the receiver) or the
    /// connection was lost. Nothing to tell the session.
    FileStopped { entry_id: u32 },
    /// Receiver: a file stream arrived and its header was read.
    StreamOpened {
        header: FileHeader,
        stream: RecvStream,
        /// File bytes that arrived together with the header.
        leftover: Vec<u8>,
    },
    /// Receiver: a file's bytes were all written, or writing failed.
    FileReceived {
        entry_id: u32,
        result: Result<(u64, [u8; 32]), FileFailure>,
    },
}

enum WriterMessage {
    Frame(Vec<u8>),
    /// Finish the stream, wait (briefly) for the peer to receive it, then
    /// signal.
    Flush(oneshot::Sender<()>),
}

struct Driver {
    session: Session,
    connection: PeerConnection,
    side: Side,
    events: mpsc::UnboundedSender<SessionEvent>,
    commands: mpsc::UnboundedReceiver<Command>,
    commands_open: bool,
    internal_tx: mpsc::UnboundedSender<Internal>,
    internal_rx: mpsc::UnboundedReceiver<Internal>,
    writer_tx: mpsc::UnboundedSender<WriterMessage>,
    /// Taken when the control stream exists and the writer task starts.
    writer_rx: Option<mpsc::UnboundedReceiver<WriterMessage>>,
    progress: Arc<AtomicU64>,
    /// Helper tasks that are aborted when the driver ends.
    tasks: JoinSet<()>,
    outcome: Option<Outcome>,
    closed: bool,
    /// The control stream is still being accepted (receiver) or read. Until
    /// `ControlEnded`, messages that arrived before a close may still come.
    control_pending: bool,
    /// The connection closed while `control_pending`. The session hears
    /// about it once every message that arrived before has been handled.
    lost_pending: bool,
}

impl Driver {
    fn new(
        session: Session,
        connection: PeerConnection,
        events: mpsc::UnboundedSender<SessionEvent>,
        side: Side,
    ) -> (Self, HandleParts) {
        let (commands_tx, commands) = mpsc::unbounded_channel();
        let (internal_tx, internal_rx) = mpsc::unbounded_channel();
        let (writer_tx, writer_rx) = mpsc::unbounded_channel();
        let progress = Arc::new(AtomicU64::new(0));
        let driver = Self {
            session,
            connection,
            side,
            events,
            commands,
            commands_open: true,
            internal_tx,
            internal_rx,
            writer_tx,
            writer_rx: Some(writer_rx),
            progress: progress.clone(),
            tasks: JoinSet::new(),
            outcome: None,
            closed: false,
            control_pending: false,
            lost_pending: false,
        };
        let handle = HandleParts {
            commands: commands_tx,
            progress,
        };
        (driver, handle)
    }

    fn quinn(&self) -> &quinn::Connection {
        &self.connection.connection
    }

    async fn run(mut self) -> Outcome {
        self.start().await;
        loop {
            while let Some(action) = self.session.poll_action() {
                self.execute(action).await;
            }
            if self.session.is_finished() && self.closed {
                break;
            }
            let deadline = self.session.poll_timeout();
            let sleep = async {
                match deadline {
                    Some(deadline) => {
                        tokio::time::sleep_until(tokio::time::Instant::from_std(deadline)).await;
                    }
                    None => std::future::pending().await,
                }
            };
            let connection = self.connection.connection.clone();
            tokio::select! {
                // Messages first, so everything the peer sent before closing
                // (e.g. a Cancel) is handled before the close.
                biased;
                Some(internal) = self.internal_rx.recv() => self.handle_internal(internal).await,
                command = self.commands.recv(), if self.commands_open => match command {
                    Some(command) => self.handle_command(command),
                    None => self.commands_open = false,
                },
                () = sleep => self.session.handle_timeout(Instant::now()),
                _ = connection.closed(), if !self.closed => {
                    self.closed = true;
                    // quinn still hands out streams and data that arrived before
                    // the close. Let the control stream be accepted and read
                    // to the end first.
                    if self.control_pending {
                        self.lost_pending = true;
                    } else {
                        self.session.connection_lost(Instant::now());
                    }
                }
            }
        }
        self.shut_down().await;
        self.outcome.unwrap_or(Outcome::ConnectionLost)
    }

    /// Opens (sender) or waits for (receiver) the control stream, and
    /// starts accepting file streams on the receiver.
    async fn start(&mut self) {
        match &self.side {
            Side::Sender { .. } => match self.quinn().open_bi().await {
                Ok((send, recv)) => self.start_control(send, recv),
                Err(_) => {
                    self.closed = true;
                    self.session.connection_lost(Instant::now());
                }
            },
            Side::Receiver { .. } => {
                self.control_pending = true;
                let connection = self.quinn().clone();
                let tx = self.internal_tx.clone();
                self.tasks.spawn(async move {
                    let _ = match connection.accept_bi().await {
                        Ok((send, recv)) => tx.send(Internal::ControlStream(send, recv)),
                        Err(_) => tx.send(Internal::ControlEnded),
                    };
                });
                let connection = self.quinn().clone();
                let tx = self.internal_tx.clone();
                self.tasks.spawn(accept_file_streams(connection, tx));
            }
        }
    }

    fn start_control(&mut self, send: SendStream, recv: RecvStream) {
        if let Some(writer_rx) = self.writer_rx.take() {
            self.tasks.spawn(control_writer(send, writer_rx));
            self.control_pending = true;
            self.tasks
                .spawn(control_reader(recv, self.internal_tx.clone()));
        }
    }

    async fn shut_down(&mut self) {
        self.tasks.shutdown().await;
        if let Side::Receiver { storage, files } = &mut self.side {
            for file in files.values_mut() {
                file.stop_writer(None).await;
            }
            files.clear();
            if let Some(transfer_id) = self.session.transfer_id() {
                let storage = storage.clone();
                let _ =
                    tokio::task::spawn_blocking(move || storage.end_transfer(&transfer_id)).await;
            }
        }
    }

    fn handle_command(&mut self, command: Command) {
        let now = Instant::now();
        // A command that doesn't fit the current state (e.g. answering an
        // offer twice, or after the transfer ended) is ignored.
        let _ = match command {
            Command::Respond(decision) => match &mut self.session {
                Session::Receiver(session) => session.respond(decision, now),
                Session::Sender(_) => Err(UsageError::WrongState),
            },
            Command::Cancel(reason) => self.session.cancel(reason, now),
            Command::RequestVerification => self.session.request_verification(),
            Command::ConfirmVerification(matched) => self.session.confirm_verification(matched),
        };
    }

    async fn handle_internal(&mut self, internal: Internal) {
        let now = Instant::now();
        match internal {
            Internal::Message(envelope) => self.session.handle_message(envelope, now),
            Internal::ControlEnded => {
                self.control_pending = false;
                if std::mem::take(&mut self.lost_pending) {
                    self.session.connection_lost(now);
                }
            }
            Internal::Malformed(reason) => self.session.malformed_message(&reason, now),
            Internal::ControlStream(send, recv) => self.start_control(send, recv),
            Internal::FileSent { entry_id, result } => {
                if let (Side::Sender { stops, .. }, Session::Sender(session)) =
                    (&mut self.side, &mut self.session)
                {
                    stops.remove(&entry_id);
                    session.file_stream_finished(entry_id, result, now);
                }
            }
            Internal::FileStopped { entry_id } => {
                if let Side::Sender { stops, .. } = &mut self.side {
                    stops.remove(&entry_id);
                }
            }
            Internal::StreamOpened {
                header,
                stream,
                leftover,
            } => self.stream_opened(header, stream, leftover).await,
            Internal::FileReceived { entry_id, result } => {
                if let Session::Receiver(session) = &mut self.session {
                    match result {
                        Ok((bytes, hash)) => session.file_data_finished(entry_id, bytes, hash, now),
                        Err(failure) => session.file_failed(entry_id, failure, now),
                    }
                }
            }
        }
    }

    async fn execute(&mut self, action: Action) {
        match action {
            Action::Send(envelope) => match encode_frame(&envelope) {
                Ok(frame) => {
                    let _ = self.writer_tx.send(WriterMessage::Frame(frame));
                }
                Err(_) => {
                    // Only possible for our own oversized message, e.g. an
                    // offer with hundreds of thousands of entries.
                    self.close(CloseCode::InternalError).await;
                    self.session.connection_lost(Instant::now());
                }
            },
            Action::OpenFileStream { entry_id, header } => self.open_file_stream(entry_id, header),
            Action::StopFileStream { entry_id, code } => match &mut self.side {
                Side::Sender { stops, .. } => {
                    if let Some(stop) = stops.remove(&entry_id) {
                        let _ = stop.send(code);
                    }
                }
                Side::Receiver { files, .. } => {
                    if let Some(file) = files.get_mut(&entry_id) {
                        file.stop_writer(Some(code)).await;
                    }
                }
            },
            Action::CreateEntry { entry_id } => self.create_entry(entry_id).await,
            Action::CommitFile { entry_id } => self.commit_file(entry_id).await,
            Action::DiscardFile { entry_id } => self.discard_file(entry_id).await,
            Action::Close(code) => self.close(code).await,
            Action::Event(event) => {
                if let SessionEvent::Finished(outcome) = &event {
                    self.outcome = Some(outcome.clone());
                }
                let _ = self.events.send(event);
            }
        }
    }

    /// Closes the connection, first giving queued control messages a moment
    /// to reach the peer.
    async fn close(&mut self, code: CloseCode) {
        if self.closed {
            return;
        }
        if self.writer_rx.is_none() {
            let (done_tx, done_rx) = oneshot::channel();
            if self.writer_tx.send(WriterMessage::Flush(done_tx)).is_ok() {
                let _ = tokio::time::timeout(FLUSH_TIMEOUT, done_rx).await;
            }
        }
        self.connection.close(code);
        self.closed = true;
    }

    // Sender

    fn open_file_stream(&mut self, entry_id: u32, header: FileHeader) {
        let Some(size) = self.session.entry(entry_id).map(|e| e.size) else {
            return;
        };
        let Side::Sender {
            sources,
            storage,
            stops,
        } = &mut self.side
        else {
            return;
        };
        let (stop_tx, stop_rx) = oneshot::channel();
        stops.insert(entry_id, stop_tx);
        let file = OutgoingFile {
            connection: self.connection.connection.clone(),
            header,
            source: sources.get(&entry_id).cloned(),
            storage: storage.clone(),
            size,
            progress: self.progress.clone(),
        };
        let tx = self.internal_tx.clone();
        self.tasks.spawn(async move {
            let report = match file.send(stop_rx).await {
                Some(result) => Internal::FileSent { entry_id, result },
                None => Internal::FileStopped { entry_id },
            };
            let _ = tx.send(report);
        });
    }

    // Receiver

    async fn stream_opened(
        &mut self,
        header: FileHeader,
        mut stream: RecvStream,
        leftover: Vec<u8>,
    ) {
        let now = Instant::now();
        let entry_id = header.entry_id;
        let Session::Receiver(session) = &mut self.session else {
            return;
        };
        match session.file_stream_opened(&header, now) {
            Ok(()) => {}
            Err(StreamRejection::Unwanted) => {
                let _ = stream.stop(stream_code(StreamCode::FileCancelled));
                return;
            }
            Err(StreamRejection::Invalid) => return,
        }
        let (Some(entry), Some(transfer_id)) =
            (self.session.entry(entry_id), self.session.transfer_id())
        else {
            return;
        };
        let Side::Receiver { storage, files } = &mut self.side else {
            return;
        };

        let output = {
            let storage = storage.clone();
            let path = entry.path.clone();
            tokio::task::spawn_blocking(move || {
                storage.create_output(&transfer_id, &path, entry.size)
            })
            .await
        };
        let output = match output {
            Ok(Ok(output)) => output,
            _ => {
                let _ = stream.stop(stream_code(StreamCode::WriteFailed));
                if let Session::Receiver(session) = &mut self.session {
                    session.file_failed(entry_id, FileFailure::WriteFailed, now);
                }
                return;
            }
        };

        let mut file = IncomingFile {
            output_id: output.output_id,
            stop: None,
            task: None,
        };
        let (stop_tx, stop_rx) = oneshot::channel();
        let writer = FileWriter {
            stream,
            handle: output.handle,
            size: entry.size,
            leftover,
            progress: self.progress.clone(),
        };
        let tx = self.internal_tx.clone();
        file.stop = Some(stop_tx);
        file.task = Some(tokio::spawn(async move {
            if let Some(result) = writer.receive(stop_rx).await {
                let _ = tx.send(Internal::FileReceived { entry_id, result });
            }
        }));
        files.insert(entry_id, file);
    }

    async fn create_entry(&mut self, entry_id: u32) {
        let (Some(entry), Some(transfer_id)) =
            (self.session.entry(entry_id), self.session.transfer_id())
        else {
            return;
        };
        let Side::Receiver { storage, .. } = &self.side else {
            return;
        };
        let storage = storage.clone();
        let result = tokio::task::spawn_blocking(move || match kind(&entry) {
            Kind::Directory => storage.create_directory(&transfer_id, &entry.path),
            Kind::File => {
                let output = storage.create_output(&transfer_id, &entry.path, 0)?;
                // Nothing to write; an Android descriptor must still be closed.
                output.handle.close();
                storage
                    .commit_output(&output.output_id, entry.modified_unix_ms)
                    .inspect_err(|_| storage.discard_output(&output.output_id))
                    .map(|_| ())
            }
        })
        .await;
        let result = match result {
            Ok(Ok(())) => Ok(()),
            _ => Err(FileFailure::WriteFailed),
        };
        if let Session::Receiver(session) = &mut self.session {
            session.entry_created(entry_id, result, Instant::now());
        }
    }

    async fn commit_file(&mut self, entry_id: u32) {
        let modified = self
            .session
            .entry(entry_id)
            .and_then(|e| e.modified_unix_ms);
        let Side::Receiver { storage, files } = &mut self.side else {
            return;
        };
        let Some(mut file) = files.remove(&entry_id) else {
            return;
        };
        // The writer reported the data finished, so it has already ended.
        file.stop_writer(None).await;
        let result = {
            let storage = storage.clone();
            let output_id = file.output_id.clone();
            tokio::task::spawn_blocking(move || storage.commit_output(&output_id, modified)).await
        };
        let result = match result {
            Ok(Ok(_)) => Ok(()),
            _ => {
                // Keep it so the DiscardFile that follows can delete it.
                files.insert(entry_id, file);
                Err(FileFailure::WriteFailed)
            }
        };
        if let Session::Receiver(session) = &mut self.session {
            session.file_committed(entry_id, result, Instant::now());
        }
    }

    async fn discard_file(&mut self, entry_id: u32) {
        let Side::Receiver { storage, files } = &mut self.side else {
            return;
        };
        if let Some(mut file) = files.remove(&entry_id) {
            file.stop_writer(None).await;
            let storage = storage.clone();
            let _ =
                tokio::task::spawn_blocking(move || storage.discard_output(&file.output_id)).await;
        }
    }
}

fn stream_code(code: StreamCode) -> VarInt {
    VarInt::from_u32(code.to_wire() as u32)
}

/// Writes queued control messages in order.
async fn control_writer(mut send: SendStream, mut rx: mpsc::UnboundedReceiver<WriterMessage>) {
    let mut broken = false;
    while let Some(message) = rx.recv().await {
        match message {
            WriterMessage::Frame(frame) => {
                if !broken && send.write_all(&frame).await.is_err() {
                    broken = true;
                }
            }
            WriterMessage::Flush(done) => {
                if !broken && send.finish().is_ok() {
                    let _ = tokio::time::timeout(FLUSH_TIMEOUT, send.stopped()).await;
                }
                let _ = done.send(());
                return;
            }
        }
    }
}

/// Reads and decodes control messages until the stream ends.
async fn control_reader(recv: RecvStream, tx: mpsc::UnboundedSender<Internal>) {
    read_control(recv, &tx).await;
    let _ = tx.send(Internal::ControlEnded);
}

async fn read_control(mut recv: RecvStream, tx: &mpsc::UnboundedSender<Internal>) {
    let mut decoder = FrameDecoder::new();
    let mut buffer = vec![0u8; 64 * 1024];
    while let Ok(Some(read)) = recv.read(&mut buffer).await {
        decoder.push(&buffer[..read]);
        loop {
            match decoder.next_frame::<Envelope>() {
                Ok(Some(envelope)) => {
                    if tx.send(Internal::Message(envelope)).is_err() {
                        return;
                    }
                }
                Ok(None) => break,
                Err(error) => {
                    let _ = tx.send(Internal::Malformed(format!("control stream: {error}")));
                    return;
                }
            }
        }
    }
}

/// Receiver: accepts file streams and reads each one's header.
async fn accept_file_streams(connection: quinn::Connection, tx: mpsc::UnboundedSender<Internal>) {
    let mut headers = JoinSet::new();
    loop {
        tokio::select! {
            stream = connection.accept_uni() => match stream {
                Ok(stream) => {
                    headers.spawn(read_file_header(stream, tx.clone()));
                }
                Err(_) => return,
            },
            Some(_) = headers.join_next(), if !headers.is_empty() => {}
        }
    }
}

async fn read_file_header(mut stream: RecvStream, tx: mpsc::UnboundedSender<Internal>) {
    let mut decoder = FrameDecoder::with_max_size(MAX_FILE_HEADER_SIZE);
    let mut buffer = vec![0u8; 4096];
    loop {
        match stream.read(&mut buffer).await {
            Ok(Some(read)) => {
                decoder.push(&buffer[..read]);
                match decoder.next_frame::<FileHeader>() {
                    Ok(Some(header)) => {
                        let leftover = decoder.into_remaining();
                        let _ = tx.send(Internal::StreamOpened {
                            header,
                            stream,
                            leftover,
                        });
                        return;
                    }
                    Ok(None) => {}
                    Err(error) => {
                        let _ = tx.send(Internal::Malformed(format!("file header: {error}")));
                        return;
                    }
                }
            }
            Ok(None) => {
                let _ = tx.send(Internal::Malformed(
                    "file stream ended before its header".into(),
                ));
                return;
            }
            // Reset by the sender or the connection closed.
            Err(_) => return,
        }
    }
}

/// Releases a platform source when dropped, on the blocking thread pool
/// (architecture.md §5: platform code never runs on an async worker).
struct ReleaseSource {
    storage: Arc<dyn StorageProvider>,
    source_id: String,
}

impl Drop for ReleaseSource {
    fn drop(&mut self) {
        let storage = self.storage.clone();
        let id = std::mem::take(&mut self.source_id);
        match tokio::runtime::Handle::try_current() {
            Ok(runtime) => {
                runtime.spawn_blocking(move || storage.release_source(&id));
            }
            Err(_) => storage.release_source(&id),
        }
    }
}

/// Sender: one file stream.
struct OutgoingFile {
    connection: quinn::Connection,
    header: FileHeader,
    source: Option<Source>,
    storage: Arc<dyn StorageProvider>,
    size: u64,
    progress: Arc<AtomicU64>,
}

impl OutgoingFile {
    /// Opens the source, sends the file and releases a platform source.
    /// Returns the result for the session, or `None` if the stream was
    /// stopped or the connection lost.
    async fn send(
        mut self,
        stop: oneshot::Receiver<StreamCode>,
    ) -> Option<Result<[u8; 32], FileFailure>> {
        let Some(source) = self.source.take() else {
            return Some(Err(FileFailure::ReadFailed));
        };
        let storage = self.storage.clone();
        // The file, and the platform source to release: each successful
        // `open_source` is released exactly once.
        let opened = tokio::task::spawn_blocking(move || match source {
            Source::Path(path) => (FileHandle::Path(path).open_read().ok(), None),
            Source::Platform(id) => match storage.open_source(&id) {
                // Opened even if unusable, so a descriptor is always closed.
                Ok(handle) => (handle.open_read().ok(), Some(id)),
                Err(_) => (None, None),
            },
        })
        .await;
        let (file, release) = opened.unwrap_or((None, None));
        // Also runs if the transfer ends and this task is aborted mid-file.
        let _release = release.map(|id| ReleaseSource {
            storage: self.storage.clone(),
            source_id: id,
        });

        match file {
            Some(file) => self.send_from(tokio::fs::File::from_std(file), stop).await,
            None => Some(Err(FileFailure::ReadFailed)),
        }
    }

    async fn send_from(
        &self,
        mut file: tokio::fs::File,
        mut stop: oneshot::Receiver<StreamCode>,
    ) -> Option<Result<[u8; 32], FileFailure>> {
        let Ok(before) = file.metadata().await else {
            return Some(Err(FileFailure::ReadFailed));
        };
        if before.len() != self.size {
            return Some(Err(FileFailure::SourceChanged));
        }

        let Ok(mut stream) = self.connection.open_uni().await else {
            return None;
        };
        let fail = |stream: &mut SendStream, failure: FileFailure| {
            let _ = stream.reset(stream_code(failure.stream_code()));
            Some(Err(failure))
        };

        let Ok(header) = encode_frame(&self.header) else {
            return fail(&mut stream, FileFailure::ReadFailed);
        };
        tokio::select! {
            Ok(code) = &mut stop => {
                let _ = stream.reset(stream_code(code));
                return None;
            }
            written = stream.write_all(&header) => if written.is_err() {
                return None;
            }
        }

        let mut hasher = blake3::Hasher::new();
        let mut buffer = vec![0u8; CHUNK_SIZE];
        let mut sent = 0u64;
        loop {
            let read = tokio::select! {
                Ok(code) = &mut stop => {
                    let _ = stream.reset(stream_code(code));
                    return None;
                }
                read = file.read(&mut buffer) => read,
            };
            let read = match read {
                Ok(0) => break,
                Ok(read) => read,
                Err(_) => return fail(&mut stream, FileFailure::ReadFailed),
            };
            sent += read as u64;
            if sent > self.size {
                return fail(&mut stream, FileFailure::SourceChanged);
            }
            let chunk = &buffer[..read];
            hasher.update(chunk);
            tokio::select! {
                Ok(code) = &mut stop => {
                    let _ = stream.reset(stream_code(code));
                    return None;
                }
                written = stream.write_all(chunk) => if written.is_err() {
                    // Stopped by the receiver, or the connection was lost.
                    // The receiver's FileResult explains it.
                    return None;
                }
            }
            self.progress.fetch_add(read as u64, Ordering::Relaxed);
        }

        if sent != self.size || changed(&before, file.metadata().await.ok().as_ref()) {
            return fail(&mut stream, FileFailure::SourceChanged);
        }
        if stream.finish().is_err() {
            return None;
        }
        Some(Ok(hasher.finalize().into()))
    }
}

/// Whether a file's size or modification time changed while it was read.
fn changed(before: &std::fs::Metadata, after: Option<&std::fs::Metadata>) -> bool {
    let modified = |m: &std::fs::Metadata| -> Option<SystemTime> { m.modified().ok() };
    match after {
        Some(after) => after.len() != before.len() || modified(after) != modified(before),
        None => true,
    }
}

/// Receiver: writes one file stream to its temporary file.
struct FileWriter {
    stream: RecvStream,
    /// Taken when the writer starts.
    handle: FileHandle,
    size: u64,
    leftover: Vec<u8>,
    progress: Arc<AtomicU64>,
}

impl FileWriter {
    /// Returns the byte count and hash, a local failure, or `None` if the
    /// stream was stopped, reset by the sender or the connection was lost
    /// (the session learns why from `FileDone` or the connection).
    async fn receive(
        mut self,
        mut stop: oneshot::Receiver<StreamCode>,
    ) -> Option<Result<(u64, [u8; 32]), FileFailure>> {
        let handle = std::mem::replace(&mut self.handle, FileHandle::Fd(-1));
        let opened = tokio::task::spawn_blocking(move || handle.open_write()).await;
        let Ok(Ok(file)) = opened else {
            return self.fail(FileFailure::WriteFailed);
        };
        let mut file = tokio::fs::File::from_std(file);
        let mut hasher = blake3::Hasher::new();
        let mut total = 0u64;

        let leftover = std::mem::take(&mut self.leftover);
        if !leftover.is_empty()
            && let Err(failure) = self
                .write(&mut file, &mut hasher, &mut total, &leftover)
                .await
        {
            return self.fail(failure);
        }
        loop {
            let chunk = tokio::select! {
                Ok(code) = &mut stop => {
                    let _ = self.stream.stop(stream_code(code));
                    let _ = file.flush().await;
                    return None;
                }
                chunk = self.stream.read_chunk(CHUNK_SIZE, true) => chunk,
            };
            match chunk {
                Ok(Some(chunk)) => {
                    if let Err(failure) = self
                        .write(&mut file, &mut hasher, &mut total, &chunk.bytes)
                        .await
                    {
                        let _ = file.flush().await;
                        return self.fail(failure);
                    }
                }
                Ok(None) => break,
                Err(_) => {
                    let _ = file.flush().await;
                    return None;
                }
            }
        }
        if file.flush().await.is_err() {
            return self.fail(FileFailure::WriteFailed);
        }
        drop(file);
        Some(Ok((total, hasher.finalize().into())))
    }

    async fn write(
        &self,
        file: &mut tokio::fs::File,
        hasher: &mut blake3::Hasher,
        total: &mut u64,
        bytes: &[u8],
    ) -> Result<(), FileFailure> {
        *total += bytes.len() as u64;
        if *total > self.size {
            return Err(FileFailure::SizeMismatch);
        }
        hasher.update(bytes);
        file.write_all(bytes)
            .await
            .map_err(|_| FileFailure::WriteFailed)?;
        self.progress
            .fetch_add(bytes.len() as u64, Ordering::Relaxed);
        Ok(())
    }

    fn fail(&mut self, failure: FileFailure) -> Option<Result<(u64, [u8; 32]), FileFailure>> {
        let _ = self.stream.stop(stream_code(failure.stream_code()));
        Some(Err(failure))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::endpoint::{BindOptions, Endpoint};
    use passa_identity::Identity;
    use passa_protocol::proto::DeviceType;

    fn info() -> LocalInfo {
        LocalInfo {
            device_name: "r".into(),
            device_type: DeviceType::Desktop,
            os: "test".into(),
            app_version: "0".into(),
        }
    }

    /// A peer that writes raw bytes on the control stream.
    async fn receiver_outcome_for_control_bytes(bytes: &[u8]) -> (Outcome, Option<CloseCode>) {
        receiver_outcome(bytes, None).await
    }

    /// Writes `bytes` on the control stream as the sender. With `close`, waits
    /// until QUIC confirms the peer received them, then closes at once,
    /// before the peer's app has necessarily read them.
    async fn receiver_outcome(
        bytes: &[u8],
        close: Option<CloseCode>,
    ) -> (Outcome, Option<CloseCode>) {
        let receiver_identity = Identity::generate().unwrap();
        let receiver = Endpoint::bind(&receiver_identity, BindOptions::loopback()).unwrap();
        let sender =
            Endpoint::bind(&Identity::generate().unwrap(), BindOptions::loopback()).unwrap();
        let storage_dir = tempfile::tempdir().unwrap();

        let accepting = {
            let receiver = receiver.clone();
            let fingerprint = receiver_identity.fingerprint();
            let storage: Arc<dyn StorageProvider> =
                Arc::new(passa_storage::FsStorage::new(storage_dir.path()));
            tokio::spawn(async move {
                let connection = receiver.accept().await.unwrap().accept().await.unwrap();
                let (tx, _rx) = mpsc::unbounded_channel();
                spawn_receiver(connection, info(), fingerprint, storage, tx)
                    .outcome()
                    .await
            })
        };
        let connection = sender
            .connect(&[receiver.local_addr().unwrap()], None)
            .await
            .unwrap();
        let (mut send, _recv) = connection.connection.open_bi().await.unwrap();
        send.write_all(bytes).await.unwrap();
        if let Some(code) = close {
            send.finish().unwrap();
            let _ = send.stopped().await;
            connection.close(code);
            let outcome = tokio::time::timeout(Duration::from_secs(10), accepting)
                .await
                .unwrap()
                .unwrap();
            return (outcome, Some(code));
        }

        let outcome = tokio::time::timeout(Duration::from_secs(10), accepting)
            .await
            .unwrap()
            .unwrap();
        let close = tokio::time::timeout(Duration::from_secs(10), connection.closed())
            .await
            .unwrap();
        (outcome, close)
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn messages_sent_just_before_closing_are_handled() {
        // A sender that cancels right after Hello and closes immediately. The
        // receiver must still see the Cancel, not just a lost connection.
        use passa_protocol::proto::{Cancel, Hello, envelope::Message};
        let frame = |message| {
            encode_frame(&Envelope {
                message: Some(message),
            })
            .unwrap()
        };
        let mut bytes = frame(Message::Hello(Hello {
            protocol_version: 0,
            device_name: "s".into(),
            device_type: DeviceType::Laptop as i32,
            os: "test".into(),
            app_version: "0".into(),
            capabilities: vec![],
        }));
        bytes.extend(frame(Message::Cancel(Cancel {
            transfer_id: vec![],
            reason: CancelReason::User as i32,
        })));
        for _ in 0..20 {
            let (outcome, _) = receiver_outcome(&bytes, Some(CloseCode::Cancelled)).await;
            assert_eq!(
                outcome,
                Outcome::Cancelled {
                    by: passa_protocol::session::Side::Peer,
                    reason: CancelReason::User
                }
            );
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn oversized_control_frame_is_a_protocol_error() {
        let (outcome, close) = receiver_outcome_for_control_bytes(&[0xff, 0xff, 0xff, 0xff]).await;
        assert!(
            matches!(&outcome, Outcome::ProtocolViolation(reason) if reason.contains("control stream")),
            "{outcome:?}"
        );
        assert_eq!(close, Some(CloseCode::ProtocolError));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn undecodable_control_frame_is_a_protocol_error() {
        // A 3-byte frame that isn't a valid Envelope.
        let (outcome, close) =
            receiver_outcome_for_control_bytes(&[0, 0, 0, 3, 0xff, 0xff, 0xff]).await;
        assert!(
            matches!(outcome, Outcome::ProtocolViolation(_)),
            "{outcome:?}"
        );
        assert_eq!(close, Some(CloseCode::ProtocolError));
    }
}
