//! Session tests: a sender and a receiver wired together in memory.

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use super::*;
use crate::codes::{CloseCode, FileFailure, StreamCode};
use crate::framing::{FrameDecoder, encode_frame};
use crate::limits::*;
use crate::offer::tests::{dir, file, offer};
use crate::proto::{self, *};

const SENDER_FP: Fingerprint = [0xaa; 32];
const RECEIVER_FP: Fingerprint = [0xbb; 32];

fn config(local: Fingerprint, peer: Fingerprint, name: &str) -> SessionConfig {
    SessionConfig {
        local: LocalInfo {
            device_name: name.into(),
            device_type: DeviceType::Laptop,
            os: "windows".into(),
            app_version: "0.1.0".into(),
        },
        local_fingerprint: local,
        peer_fingerprint: peer,
    }
}

/// Stand-in for BLAKE3; the session only compares hashes.
fn hash(data: &[u8]) -> [u8; 32] {
    Sha256::digest(data).into()
}

/// Sends a message through the real framing code.
fn over_wire(envelope: Envelope) -> Envelope {
    let frame = encode_frame(&envelope).unwrap();
    let mut decoder = FrameDecoder::new();
    decoder.push(&frame);
    decoder.next_frame().unwrap().unwrap()
}

fn env(message: proto::envelope::Message) -> Envelope {
    Envelope {
        message: Some(message),
    }
}

/// How the simulated network should mangle a file stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fault {
    /// The receiver computes a different hash than the sender.
    WrongHash,
    /// The stream carries one byte fewer than the entry's size.
    ShortData,
    /// The sender fails to read the file.
    ReadFails,
    /// The stream never ends: the test drives it by hand.
    Hold,
}

/// Everything one side did.
#[derive(Debug, Default)]
struct Log {
    events: Vec<SessionEvent>,
    closed: Option<CloseCode>,
    stopped: Vec<(u32, StreamCode)>,
    discarded: Vec<u32>,
    committed: Vec<u32>,
    created: Vec<u32>,
}

impl Log {
    fn outcome(&self) -> Option<&Outcome> {
        self.events.iter().rev().find_map(|e| match e {
            SessionEvent::Finished(outcome) => Some(outcome),
            _ => None,
        })
    }

    fn finished_count(&self) -> usize {
        self.events
            .iter()
            .filter(|e| matches!(e, SessionEvent::Finished(_)))
            .count()
    }

    fn file_results(&self) -> Vec<(u32, Option<FileFailure>)> {
        let mut results: Vec<_> = self
            .events
            .iter()
            .filter_map(|e| match e {
                SessionEvent::FileFinished { entry_id, failure } => Some((*entry_id, *failure)),
                _ => None,
            })
            .collect();
        results.sort_by_key(|(id, _)| *id);
        results
    }
}

struct Harness {
    now: Instant,
    sender: SenderSession,
    receiver: ReceiverSession,
    s: Log,
    r: Log,
    to_receiver: VecDeque<Envelope>,
    to_sender: VecDeque<Envelope>,
    /// Streams the sender opened that haven't been delivered yet.
    pending_streams: VecDeque<u32>,
    open_streams: BTreeSet<u32>,
    max_open_streams: usize,
    contents: HashMap<u32, Vec<u8>>,
    faults: HashMap<u32, Fault>,
    /// The receiver answers offers automatically with this decision.
    auto_decision: Option<Decision>,
    sender_close_seen: bool,
    receiver_close_seen: bool,
}

impl Harness {
    fn new(entries: Vec<(Entry, &str)>) -> Self {
        let now = Instant::now();
        let contents = entries
            .iter()
            .map(|(e, data)| (e.entry_id, data.as_bytes().to_vec()))
            .collect();
        let offer = offer(entries.into_iter().map(|(e, _)| e).collect());
        Self {
            now,
            sender: SenderSession::new(config(SENDER_FP, RECEIVER_FP, "Sender"), offer, now)
                .unwrap(),
            receiver: ReceiverSession::new(config(RECEIVER_FP, SENDER_FP, "Receiver"), now),
            s: Log::default(),
            r: Log::default(),
            to_receiver: VecDeque::new(),
            to_sender: VecDeque::new(),
            pending_streams: VecDeque::new(),
            open_streams: BTreeSet::new(),
            max_open_streams: 0,
            contents,
            faults: HashMap::new(),
            auto_decision: Some(Decision::Accept),
            sender_close_seen: false,
            receiver_close_seen: false,
        }
    }

    /// A transfer of `count` files with distinct contents.
    fn with_files(count: u32) -> Self {
        let data: Vec<String> = (0..count)
            .map(|i| format!("contents of file {i}"))
            .collect();
        let entries = data
            .iter()
            .zip(1..)
            .map(|(d, id)| {
                (
                    file(id, &format!("file{id}.txt"), d.len() as u64),
                    d.as_str(),
                )
            })
            .collect();
        Self::new(entries)
    }

    /// Finishes a held stream normally on both sides.
    fn release(&mut self, entry_id: u32) {
        self.faults.remove(&entry_id);
        self.open_streams.remove(&entry_id);
        let data = self.contents[&entry_id].clone();
        self.receiver
            .file_data_finished(entry_id, data.len() as u64, hash(&data), self.now);
        self.sender
            .file_stream_finished(entry_id, Ok(hash(&data)), self.now);
        self.run();
    }

    /// Runs both sides until nothing more happens.
    fn run(&mut self) {
        loop {
            let mut progress = false;
            while let Some(action) = self.sender.poll_action() {
                progress = true;
                self.sender_action(action);
            }
            let mut storage = Vec::new();
            while let Some(action) = self.receiver.poll_action() {
                progress = true;
                if let Some(op) = self.receiver_action(action) {
                    storage.push(op);
                }
            }
            for action in storage {
                match action {
                    Action::CreateEntry { entry_id } => {
                        self.receiver.entry_created(entry_id, Ok(()), self.now);
                    }
                    Action::CommitFile { entry_id } => {
                        self.receiver.file_committed(entry_id, Ok(()), self.now);
                    }
                    _ => unreachable!(),
                }
            }
            if let Some(envelope) = self.to_receiver.pop_front() {
                progress = true;
                self.receiver.handle_message(envelope, self.now);
            }
            if let Some(envelope) = self.to_sender.pop_front() {
                progress = true;
                self.sender.handle_message(envelope, self.now);
            }
            if let Some(entry_id) = self.pending_streams.pop_front() {
                progress = true;
                self.deliver_stream(entry_id);
            }
            if self.s.closed.is_some() && !self.sender_close_seen && self.to_receiver.is_empty() {
                self.sender_close_seen = true;
                progress = true;
                self.receiver.connection_lost(self.now);
            }
            if self.r.closed.is_some() && !self.receiver_close_seen && self.to_sender.is_empty() {
                self.receiver_close_seen = true;
                progress = true;
                self.sender.connection_lost(self.now);
            }
            if !progress {
                break;
            }
        }
    }

    fn sender_action(&mut self, action: Action) {
        match action {
            Action::Send(envelope) => self.to_receiver.push_back(over_wire(envelope)),
            Action::OpenFileStream { entry_id, header } => {
                assert_eq!(header.entry_id, entry_id);
                assert_eq!(header.offset, 0);
                assert_eq!(&header.transfer_id, self.sender.transfer_id());
                self.open_streams.insert(entry_id);
                self.max_open_streams = self.max_open_streams.max(self.open_streams.len());
                self.pending_streams.push_back(entry_id);
            }
            Action::StopFileStream { entry_id, code } => {
                self.s.stopped.push((entry_id, code));
                self.open_streams.remove(&entry_id);
                self.pending_streams.retain(|&id| id != entry_id);
            }
            Action::Close(code) => {
                assert!(self.s.closed.is_none(), "sender closed twice");
                self.s.closed = Some(code);
            }
            Action::Event(event) => self.s.events.push(event),
            other => panic!("sender produced a receiver action: {other:?}"),
        }
    }

    /// Returns storage actions to run after the action queue is drained.
    fn receiver_action(&mut self, action: Action) -> Option<Action> {
        match action {
            Action::Send(envelope) => self.to_sender.push_back(over_wire(envelope)),
            Action::StopFileStream { entry_id, code } => {
                self.r.stopped.push((entry_id, code));
            }
            Action::CreateEntry { entry_id } => {
                self.r.created.push(entry_id);
                return Some(action);
            }
            Action::CommitFile { entry_id } => {
                self.r.committed.push(entry_id);
                return Some(action);
            }
            Action::DiscardFile { entry_id } => self.r.discarded.push(entry_id),
            Action::Close(code) => {
                assert!(self.r.closed.is_none(), "receiver closed twice");
                self.r.closed = Some(code);
            }
            Action::Event(event) => {
                if let SessionEvent::OfferReceived(_) = &event
                    && let Some(decision) = self.auto_decision
                {
                    self.receiver.respond(decision, self.now).unwrap();
                }
                self.r.events.push(event);
            }
            other => panic!("receiver produced a sender action: {other:?}"),
        }
        None
    }

    fn deliver_stream(&mut self, entry_id: u32) {
        let fault = self.faults.get(&entry_id).copied();
        if fault == Some(Fault::Hold) {
            // Only open it on the receiver; the test finishes it.
            let header = self.header(entry_id);
            self.receiver.file_stream_opened(&header, self.now).unwrap();
            return;
        }
        if fault == Some(Fault::ReadFails) {
            self.open_streams.remove(&entry_id);
            self.sender
                .file_stream_finished(entry_id, Err(FileFailure::ReadFailed), self.now);
            return;
        }
        let data = self.contents[&entry_id].clone();
        let header = self.header(entry_id);
        if self.receiver.file_stream_opened(&header, self.now).is_ok() {
            let (len, received_hash) = match fault {
                Some(Fault::WrongHash) => (data.len() as u64, hash(b"corrupted")),
                Some(Fault::ShortData) => {
                    let short = &data[..data.len() - 1];
                    (short.len() as u64, hash(short))
                }
                _ => (data.len() as u64, hash(&data)),
            };
            self.receiver
                .file_data_finished(entry_id, len, received_hash, self.now);
        }
        self.open_streams.remove(&entry_id);
        self.sender
            .file_stream_finished(entry_id, Ok(hash(&data)), self.now);
    }

    fn header(&self, entry_id: u32) -> FileHeader {
        FileHeader {
            transfer_id: self.sender.transfer_id().to_vec(),
            entry_id,
            offset: 0,
        }
    }

    fn advance(&mut self, by: Duration) {
        self.now += by;
        self.sender.handle_timeout(self.now);
        self.receiver.handle_timeout(self.now);
        self.run();
    }
}

/// A receiver on its own, connected to a sender the test plays by hand.
struct LoneReceiver {
    now: Instant,
    session: ReceiverSession,
    log: Log,
    sent: Vec<Envelope>,
}

impl LoneReceiver {
    fn new() -> Self {
        let now = Instant::now();
        Self {
            now,
            session: ReceiverSession::new(config(RECEIVER_FP, SENDER_FP, "Receiver"), now),
            log: Log::default(),
            sent: Vec::new(),
        }
    }

    /// Completes the Hello exchange.
    fn connected() -> Self {
        let mut lone = Self::new();
        lone.feed(env(Message::Hello(Hello::default())));
        lone
    }

    /// Connected and has accepted `entries`.
    fn receiving(entries: Vec<Entry>) -> Self {
        let mut lone = Self::connected();
        lone.feed(env(Message::Offer(offer(entries))));
        lone.session.respond(Decision::Accept, lone.now).unwrap();
        lone.drain();
        lone
    }

    fn feed(&mut self, envelope: Envelope) {
        self.session.handle_message(over_wire(envelope), self.now);
        self.drain();
    }

    fn drain(&mut self) {
        while let Some(action) = self.session.poll_action() {
            match action {
                Action::Send(e) => self.sent.push(e),
                Action::Event(e) => self.log.events.push(e),
                Action::Close(code) => self.log.closed = Some(code),
                Action::DiscardFile { entry_id } => self.log.discarded.push(entry_id),
                Action::StopFileStream { entry_id, code } => {
                    self.log.stopped.push((entry_id, code));
                }
                Action::CreateEntry { entry_id } => self.log.created.push(entry_id),
                Action::CommitFile { entry_id } => self.log.committed.push(entry_id),
                Action::OpenFileStream { .. } => panic!("receiver opened a stream"),
            }
        }
    }

    fn violation(&self) -> Option<&str> {
        match self.log.outcome() {
            Some(Outcome::ProtocolViolation(reason)) => Some(reason),
            _ => None,
        }
    }
}

/// A sender on its own, connected to a receiver the test plays by hand.
struct LoneSender {
    now: Instant,
    session: SenderSession,
    log: Log,
    sent: Vec<Envelope>,
    opened: Vec<u32>,
}

impl LoneSender {
    fn new(entries: Vec<Entry>) -> Self {
        let now = Instant::now();
        let mut lone = Self {
            now,
            session: SenderSession::new(
                config(SENDER_FP, RECEIVER_FP, "Sender"),
                offer(entries),
                now,
            )
            .unwrap(),
            log: Log::default(),
            sent: Vec::new(),
            opened: Vec::new(),
        };
        lone.drain();
        lone
    }

    fn accepted(entries: Vec<Entry>) -> Self {
        let mut lone = Self::new(entries);
        lone.feed(env(Message::Hello(Hello::default())));
        lone.feed(env(Message::OfferResponse(OfferResponse {
            transfer_id: vec![1; 16],
            status: OfferStatus::Accepted as i32,
            reason: 0,
        })));
        lone
    }

    fn feed(&mut self, envelope: Envelope) {
        self.session.handle_message(over_wire(envelope), self.now);
        self.drain();
    }

    fn drain(&mut self) {
        while let Some(action) = self.session.poll_action() {
            match action {
                Action::Send(e) => self.sent.push(e),
                Action::Event(e) => self.log.events.push(e),
                Action::Close(code) => self.log.closed = Some(code),
                Action::OpenFileStream { entry_id, .. } => self.opened.push(entry_id),
                Action::StopFileStream { entry_id, code } => {
                    self.log.stopped.push((entry_id, code));
                }
                other => panic!("sender produced a receiver action: {other:?}"),
            }
        }
    }

    fn violation(&self) -> Option<&str> {
        match self.log.outcome() {
            Some(Outcome::ProtocolViolation(reason)) => Some(reason),
            _ => None,
        }
    }
}

fn file_result(entry_id: u32, error: i32) -> Envelope {
    env(Message::FileResult(FileResult { entry_id, error }))
}

fn file_done(entry_id: u32, data: &[u8]) -> Envelope {
    env(Message::FileDone(FileDone {
        entry_id,
        blake3: hash(data).to_vec(),
        error: 0,
    }))
}

fn data_header(entry_id: u32) -> FileHeader {
    FileHeader {
        transfer_id: vec![1; 16],
        entry_id,
        offset: 0,
    }
}

// ---------------------------------------------------------------------------
// Complete transfers
// ---------------------------------------------------------------------------

#[test]
fn transfers_a_folder() {
    let mut h = Harness::new(vec![
        (dir(1, "Photos"), ""),
        (file(2, "Photos/a.jpg", 5), "aaaaa"),
        (file(3, "Photos/empty.txt", 0), ""),
        (dir(4, "Photos/Nested"), ""),
        (file(5, "Photos/Nested/b.jpg", 3), "bbb"),
    ]);
    h.run();

    let expected = Outcome::Completed {
        succeeded: 5,
        failed: 0,
    };
    assert_eq!(h.s.outcome(), Some(&expected));
    assert_eq!(h.r.outcome(), Some(&expected));
    assert_eq!(h.s.closed, Some(CloseCode::Ok));
    // The receiver lingers instead of closing; the sender closes.
    assert_eq!(h.r.closed, None);
    assert_eq!(h.r.created, vec![1, 3, 4]);
    let mut committed = h.r.committed.clone();
    committed.sort_unstable();
    assert_eq!(committed, vec![2, 5]);
    assert!(h.r.discarded.is_empty());
    assert_eq!(h.s.file_results(), h.r.file_results());
    assert_eq!(h.s.finished_count(), 1);
    assert_eq!(h.r.finished_count(), 1);
}

#[test]
fn exchanges_hello_first() {
    let mut h = Harness::with_files(1);
    h.run();
    let SessionEvent::Connected(peer) = &h.s.events[0] else {
        panic!("first sender event is {:?}", h.s.events[0]);
    };
    assert_eq!(peer.device_name, "Receiver");
    assert_eq!(peer.protocol_version, 0);
    assert!(peer.capabilities.is_empty());
    let SessionEvent::Connected(peer) = &h.r.events[0] else {
        panic!("first receiver event is {:?}", h.r.events[0]);
    };
    assert_eq!(peer.device_name, "Sender");
    assert_eq!(peer.device_type, DeviceType::Laptop);
}

#[test]
fn negotiates_the_lower_minor_version() {
    let mut lone = LoneReceiver::new();
    lone.feed(env(Message::Hello(Hello {
        protocol_version: 7,
        capabilities: vec!["future-feature".into()],
        ..Default::default()
    })));
    let SessionEvent::Connected(peer) = &lone.log.events[0] else {
        panic!();
    };
    assert_eq!(peer.protocol_version, PROTOCOL_MINOR_VERSION);
    assert!(peer.capabilities.is_empty());
}

#[test]
fn keeps_at_most_four_streams_open() {
    let mut h = Harness::with_files(10);
    // Hold every stream so they pile up.
    for id in 1..=10 {
        h.faults.insert(id, Fault::Hold);
    }
    h.run();
    assert_eq!(h.open_streams.len(), MAX_CONCURRENT_FILE_STREAMS);
    assert_eq!(h.open_streams, BTreeSet::from([1, 2, 3, 4]));

    // Finishing one stream opens the next, in entry_id order.
    h.release(1);
    assert_eq!(h.open_streams, BTreeSet::from([2, 3, 4, 5]));

    // Release the rest, one at a time, until all are done.
    while let Some(&id) = h.open_streams.first() {
        h.release(id);
    }
    assert_eq!(h.max_open_streams, MAX_CONCURRENT_FILE_STREAMS);
    assert_eq!(
        h.s.outcome(),
        Some(&Outcome::Completed {
            succeeded: 10,
            failed: 0
        })
    );
}

#[test]
fn many_files_complete() {
    let mut h = Harness::with_files(25);
    h.run();
    assert_eq!(
        h.s.outcome(),
        Some(&Outcome::Completed {
            succeeded: 25,
            failed: 0
        })
    );
    assert!(h.max_open_streams <= MAX_CONCURRENT_FILE_STREAMS);
}

// ---------------------------------------------------------------------------
// Declining and timeouts
// ---------------------------------------------------------------------------

#[test]
fn receiver_declines() {
    let mut h = Harness::with_files(2);
    h.auto_decision = Some(Decision::Decline(DeclineReason::User));
    h.run();
    let expected = Outcome::Declined {
        status: OfferStatus::Declined,
        reason: DeclineReason::User,
    };
    assert_eq!(h.s.outcome(), Some(&expected));
    assert_eq!(h.r.outcome(), Some(&expected));
    assert_eq!(h.s.closed, Some(CloseCode::Ok));
    assert!(h.r.committed.is_empty());
}

#[test]
fn busy_and_insufficient_space() {
    for (decision, status, reason) in [
        (
            Decision::Busy(DeclineReason::RateLimited),
            OfferStatus::Busy,
            DeclineReason::RateLimited,
        ),
        (
            Decision::InsufficientSpace,
            OfferStatus::InsufficientSpace,
            DeclineReason::Unspecified,
        ),
    ] {
        let mut h = Harness::with_files(1);
        h.auto_decision = Some(decision);
        h.run();
        assert_eq!(h.s.outcome(), Some(&Outcome::Declined { status, reason }));
    }
}

#[test]
fn unanswered_prompt_is_declined_after_timeout() {
    let mut h = Harness::with_files(1);
    h.auto_decision = None;
    h.run();
    assert!(h.r.outcome().is_none());

    h.advance(USER_PROMPT_TIMEOUT - Duration::from_millis(1));
    assert!(h.r.outcome().is_none());

    h.advance(Duration::from_millis(1));
    let expected = Outcome::Declined {
        status: OfferStatus::Declined,
        reason: DeclineReason::Timeout,
    };
    assert_eq!(h.r.outcome(), Some(&expected));
    assert_eq!(h.s.outcome(), Some(&expected));
}

#[test]
fn receiver_closes_after_lingering() {
    let mut lone = LoneReceiver::receiving(vec![file(1, "a", 1)]);
    lone.session
        .file_stream_opened(&data_header(1), lone.now)
        .unwrap();
    lone.session.file_data_finished(1, 1, hash(b"x"), lone.now);
    lone.feed(file_done(1, b"x"));
    lone.session.file_committed(1, Ok(()), lone.now);
    lone.drain();
    assert!(lone.session.is_finished());
    assert_eq!(lone.log.closed, None);
    assert_eq!(lone.session.poll_timeout(), Some(lone.now + LINGER_TIMEOUT));

    lone.session.handle_timeout(lone.now + LINGER_TIMEOUT);
    lone.drain();
    assert_eq!(lone.log.closed, Some(CloseCode::Ok));
    assert_eq!(lone.log.finished_count(), 1);
    assert_eq!(lone.session.poll_timeout(), None);
}

#[test]
fn receiver_times_out_without_hello() {
    let mut lone = LoneReceiver::new();
    lone.session.handle_timeout(lone.now + HELLO_TIMEOUT);
    lone.drain();
    assert_eq!(lone.log.outcome(), Some(&Outcome::TimedOut));
    assert_eq!(lone.log.closed, Some(CloseCode::Timeout));
}

#[test]
fn receiver_times_out_without_offer() {
    let mut lone = LoneReceiver::connected();
    lone.session
        .handle_timeout(lone.now + OFFER_TIMEOUT - Duration::from_millis(1));
    lone.drain();
    assert!(lone.log.outcome().is_none());
    lone.session.handle_timeout(lone.now + OFFER_TIMEOUT);
    lone.drain();
    assert_eq!(lone.log.outcome(), Some(&Outcome::TimedOut));
}

#[test]
fn sender_times_out_without_hello() {
    let mut lone = LoneSender::new(vec![file(1, "a", 1)]);
    lone.session.handle_timeout(lone.now + HELLO_TIMEOUT);
    lone.drain();
    assert_eq!(lone.log.outcome(), Some(&Outcome::TimedOut));
    assert_eq!(lone.log.closed, Some(CloseCode::Timeout));
}

#[test]
fn sender_times_out_without_response() {
    let mut lone = LoneSender::new(vec![file(1, "a", 1)]);
    lone.feed(env(Message::Hello(Hello::default())));
    lone.session
        .handle_timeout(lone.now + OFFER_RESPONSE_TIMEOUT - Duration::from_millis(1));
    lone.drain();
    assert!(lone.log.outcome().is_none());
    lone.session
        .handle_timeout(lone.now + OFFER_RESPONSE_TIMEOUT);
    lone.drain();
    assert_eq!(lone.log.outcome(), Some(&Outcome::TimedOut));
}

#[test]
fn sender_has_no_timeout_while_transferring() {
    let lone = LoneSender::accepted(vec![file(1, "a", 1)]);
    assert_eq!(lone.session.poll_timeout(), None);
}

// ---------------------------------------------------------------------------
// File failures
// ---------------------------------------------------------------------------

#[test]
fn hash_mismatch_fails_one_file() {
    let mut h = Harness::with_files(3);
    h.faults.insert(2, Fault::WrongHash);
    h.run();
    let expected = Outcome::Completed {
        succeeded: 2,
        failed: 1,
    };
    assert_eq!(h.s.outcome(), Some(&expected));
    assert_eq!(h.r.outcome(), Some(&expected));
    assert_eq!(h.r.discarded, vec![2]);
    assert!(!h.r.committed.contains(&2));
    assert_eq!(h.s.file_results()[1], (2, Some(FileFailure::HashMismatch)));
}

#[test]
fn size_mismatch_fails_one_file() {
    let mut h = Harness::with_files(2);
    h.faults.insert(1, Fault::ShortData);
    h.run();
    assert_eq!(h.s.file_results()[0], (1, Some(FileFailure::SizeMismatch)));
    assert_eq!(h.r.discarded, vec![1]);
}

#[test]
fn sender_read_failure_fails_one_file() {
    let mut h = Harness::with_files(2);
    h.faults.insert(1, Fault::ReadFails);
    h.run();
    assert_eq!(h.s.stopped, vec![(1, StreamCode::FileCancelled)]);
    assert_eq!(h.r.file_results()[0], (1, Some(FileFailure::ReadFailed)));
    assert_eq!(
        h.s.outcome(),
        Some(&Outcome::Completed {
            succeeded: 1,
            failed: 1
        })
    );
}

#[test]
fn source_changed_uses_its_stream_code() {
    let mut lone = LoneSender::accepted(vec![file(1, "a", 1)]);
    lone.session
        .file_stream_finished(1, Err(FileFailure::SourceChanged), lone.now);
    lone.drain();
    assert_eq!(lone.log.stopped, vec![(1, StreamCode::SourceChanged)]);
    let Some(Message::FileDone(done)) = lone.sent.last().and_then(|e| e.message.clone()) else {
        panic!("expected FileDone");
    };
    assert_eq!(
        FileFailure::from_wire(done.error),
        Some(FileFailure::SourceChanged)
    );
    assert!(done.blake3.is_empty());
}

#[test]
fn receiver_write_failure_stops_the_stream() {
    let mut h = Harness::with_files(6);
    h.faults.insert(1, Fault::Hold);
    h.run();
    h.receiver.file_failed(1, FileFailure::WriteFailed, h.now);
    h.run();
    assert_eq!(h.r.stopped, vec![(1, StreamCode::WriteFailed)]);
    assert_eq!(h.r.discarded, vec![1]);
    // The sender stops sending and moves on to the next file.
    assert_eq!(h.s.stopped, vec![(1, StreamCode::FileCancelled)]);
    assert_eq!(
        h.s.outcome(),
        Some(&Outcome::Completed {
            succeeded: 5,
            failed: 1
        })
    );
}

#[test]
fn failed_commit_fails_the_file() {
    let mut lone = LoneReceiver::receiving(vec![file(1, "a", 1)]);
    lone.session
        .file_stream_opened(&data_header(1), lone.now)
        .unwrap();
    lone.session.file_data_finished(1, 1, hash(b"x"), lone.now);
    lone.feed(file_done(1, b"x"));
    assert_eq!(lone.log.committed, vec![1]);
    lone.session
        .file_committed(1, Err(FileFailure::WriteFailed), lone.now);
    lone.drain();
    assert_eq!(lone.log.discarded, vec![1]);
    assert_eq!(
        lone.log.outcome(),
        Some(&Outcome::Completed {
            succeeded: 0,
            failed: 1
        })
    );
}

#[test]
fn file_done_may_arrive_before_the_data() {
    let mut lone = LoneReceiver::receiving(vec![file(1, "a", 1)]);
    lone.feed(file_done(1, b"x"));
    assert!(lone.log.committed.is_empty());
    lone.session
        .file_stream_opened(&data_header(1), lone.now)
        .unwrap();
    lone.session.file_data_finished(1, 1, hash(b"x"), lone.now);
    lone.drain();
    assert_eq!(lone.log.committed, vec![1]);
}

#[test]
fn stream_after_a_failed_file_done_is_unwanted() {
    let mut lone = LoneReceiver::receiving(vec![file(1, "a", 1)]);
    lone.feed(env(Message::FileDone(FileDone {
        entry_id: 1,
        blake3: vec![],
        error: FileFailure::to_wire(Some(FileFailure::ReadFailed)),
    })));
    assert_eq!(
        lone.session.file_stream_opened(&data_header(1), lone.now),
        Err(StreamRejection::Unwanted)
    );
}

#[test]
fn unknown_file_error_from_peer_is_a_failure() {
    let mut lone = LoneSender::accepted(vec![file(1, "a", 1)]);
    lone.session
        .file_stream_finished(1, Ok(hash(b"x")), lone.now);
    lone.drain();
    lone.feed(file_result(1, 99));
    assert_eq!(
        lone.log.file_results(),
        vec![(1, Some(FileFailure::Unknown(99)))]
    );
}

// ---------------------------------------------------------------------------
// Cancelling and lost connections
// ---------------------------------------------------------------------------

#[test]
fn sender_cancels_mid_transfer() {
    let mut h = Harness::with_files(3);
    h.faults.insert(1, Fault::Hold);
    h.faults.insert(2, Fault::Hold);
    h.run();
    h.sender.cancel(CancelReason::User, h.now).unwrap();
    h.run();

    assert_eq!(
        h.s.outcome(),
        Some(&Outcome::Cancelled {
            by: Side::Local,
            reason: CancelReason::User
        })
    );
    assert_eq!(
        h.r.outcome(),
        Some(&Outcome::Cancelled {
            by: Side::Peer,
            reason: CancelReason::User
        })
    );
    assert_eq!(h.s.closed, Some(CloseCode::Cancelled));
    let mut discarded = h.r.discarded.clone();
    discarded.sort_unstable();
    assert_eq!(discarded, vec![1, 2]);
    assert!(h.sender.cancel(CancelReason::User, h.now).is_err());
}

#[test]
fn receiver_cancels_mid_transfer() {
    let mut h = Harness::with_files(2);
    h.faults.insert(1, Fault::Hold);
    h.run();
    h.receiver.cancel(CancelReason::AppClosing, h.now).unwrap();
    h.run();
    assert_eq!(
        h.s.outcome(),
        Some(&Outcome::Cancelled {
            by: Side::Peer,
            reason: CancelReason::AppClosing
        })
    );
    assert_eq!(h.r.discarded, vec![1]);
    assert_eq!(h.r.stopped, vec![(1, StreamCode::FileCancelled)]);
}

#[test]
fn receiver_cancels_before_the_offer() {
    let mut lone = LoneReceiver::connected();
    lone.session.cancel(CancelReason::User, lone.now).unwrap();
    lone.drain();
    let Some(Message::Cancel(cancel)) = lone.sent.last().and_then(|e| e.message.clone()) else {
        panic!("expected Cancel");
    };
    assert!(cancel.transfer_id.is_empty());

    // The sender accepts a Cancel without a transfer ID.
    let mut sender = LoneSender::new(vec![file(1, "a", 1)]);
    sender.feed(env(Message::Hello(Hello::default())));
    sender.feed(env(Message::Cancel(cancel)));
    assert!(matches!(
        sender.log.outcome(),
        Some(Outcome::Cancelled { by: Side::Peer, .. })
    ));
}

#[test]
fn receiver_cancels_before_hello_sends_nothing() {
    let mut lone = LoneReceiver::new();
    lone.session.cancel(CancelReason::User, lone.now).unwrap();
    lone.drain();
    assert!(lone.sent.is_empty());
    assert_eq!(lone.log.closed, Some(CloseCode::Cancelled));
}

#[test]
fn lost_connection_discards_unfinished_files() {
    let mut lone = LoneReceiver::receiving(vec![file(1, "a", 1), file(2, "b", 1)]);
    lone.session
        .file_stream_opened(&data_header(1), lone.now)
        .unwrap();
    lone.session.connection_lost(lone.now);
    lone.drain();
    assert_eq!(lone.log.discarded, vec![1]);
    assert!(lone.log.stopped.is_empty());
    assert_eq!(lone.log.outcome(), Some(&Outcome::ConnectionLost));
    assert_eq!(lone.log.closed, None);
}

#[test]
fn lost_connection_after_finishing_is_quiet() {
    let mut h = Harness::with_files(1);
    h.run();
    h.sender.connection_lost(h.now);
    h.receiver.connection_lost(h.now);
    h.run();
    assert_eq!(h.s.finished_count(), 1);
    assert_eq!(h.r.finished_count(), 1);
    assert_eq!(h.receiver.poll_timeout(), None);
}

// ---------------------------------------------------------------------------
// Invalid offers
// ---------------------------------------------------------------------------

#[test]
fn invalid_offer_is_answered_with_invalid_offer() {
    let mut lone = LoneReceiver::connected();
    lone.feed(env(Message::Offer(offer(vec![file(1, "../escape", 1)]))));
    let Some(Message::OfferResponse(response)) = lone.sent.last().and_then(|e| e.message.clone())
    else {
        panic!("expected OfferResponse");
    };
    assert_eq!(response.status, OfferStatus::InvalidOffer as i32);
    assert!(matches!(lone.log.outcome(), Some(Outcome::InvalidOffer(_))));
    assert_eq!(lone.log.closed, None, "the receiver lingers");
}

#[test]
fn sender_rejects_its_own_invalid_offer() {
    let result = SenderSession::new(
        config(SENDER_FP, RECEIVER_FP, "Sender"),
        offer(vec![file(1, "/absolute", 1)]),
        Instant::now(),
    );
    assert!(result.is_err());
}

#[test]
fn unknown_offer_status_counts_as_declined() {
    let mut lone = LoneSender::new(vec![file(1, "a", 1)]);
    lone.feed(env(Message::Hello(Hello::default())));
    lone.feed(env(Message::OfferResponse(OfferResponse {
        transfer_id: vec![1; 16],
        status: 42,
        reason: 0,
    })));
    assert!(matches!(
        lone.log.outcome(),
        Some(Outcome::Declined {
            status: OfferStatus::Declined,
            ..
        })
    ));
}

// ---------------------------------------------------------------------------
// Protocol violations
// ---------------------------------------------------------------------------

#[test]
fn message_before_hello_is_a_violation() {
    let mut lone = LoneReceiver::new();
    lone.feed(env(Message::Offer(offer(vec![file(1, "a", 1)]))));
    assert_eq!(lone.violation(), Some("Offer before Hello"));
    assert_eq!(lone.log.closed, Some(CloseCode::ProtocolError));

    let mut sender = LoneSender::new(vec![file(1, "a", 1)]);
    sender.feed(file_result(1, 0));
    assert_eq!(sender.violation(), Some("FileResult before Hello"));
}

#[test]
fn unknown_message_type_before_hello_is_a_violation() {
    let mut lone = LoneReceiver::new();
    lone.feed(Envelope { message: None });
    assert_eq!(lone.violation(), Some("unknown message before Hello"));
}

#[test]
fn unknown_message_type_after_hello_is_ignored() {
    let mut lone = LoneReceiver::connected();
    lone.feed(Envelope { message: None });
    assert!(lone.log.outcome().is_none());
}

#[test]
fn second_hello_is_a_violation() {
    let mut lone = LoneReceiver::connected();
    lone.feed(env(Message::Hello(Hello::default())));
    assert_eq!(lone.violation(), Some("second Hello"));
}

#[test]
fn second_offer_is_a_violation() {
    let mut lone = LoneReceiver::receiving(vec![file(1, "a", 1)]);
    lone.feed(env(Message::Offer(offer(vec![file(1, "a", 1)]))));
    assert_eq!(lone.violation(), Some("unexpected Offer"));
}

#[test]
fn receiver_rejects_bad_file_streams() {
    let entries = || vec![dir(1, "folder"), file(2, "folder/a", 1)];
    let cases = [
        (
            FileHeader {
                transfer_id: vec![9; 16],
                entry_id: 2,
                offset: 0,
            },
            "file stream for another transfer",
        ),
        (data_header(7), "file stream for an unknown entry"),
        (data_header(1), "file stream for a directory or empty file"),
        (
            FileHeader {
                offset: 5,
                ..data_header(2)
            },
            "file stream with a non-zero offset",
        ),
    ];
    for (header, reason) in cases {
        let mut lone = LoneReceiver::receiving(entries());
        assert_eq!(
            lone.session.file_stream_opened(&header, lone.now),
            Err(StreamRejection::Invalid)
        );
        lone.drain();
        assert_eq!(lone.violation(), Some(reason));
    }

    let mut lone = LoneReceiver::receiving(entries());
    lone.session
        .file_stream_opened(&data_header(2), lone.now)
        .unwrap();
    assert_eq!(
        lone.session.file_stream_opened(&data_header(2), lone.now),
        Err(StreamRejection::Invalid)
    );
    lone.drain();
    assert_eq!(lone.violation(), Some("second file stream for an entry"));
}

#[test]
fn file_stream_before_accepting_is_a_violation() {
    let mut lone = LoneReceiver::connected();
    lone.feed(env(Message::Offer(offer(vec![file(1, "a", 1)]))));
    assert_eq!(
        lone.session.file_stream_opened(&data_header(1), lone.now),
        Err(StreamRejection::Invalid)
    );
    lone.drain();
    assert_eq!(
        lone.violation(),
        Some("file stream before the offer was accepted")
    );
}

#[test]
fn bad_file_done_is_a_violation() {
    let mut lone = LoneReceiver::receiving(vec![file(1, "a", 1)]);
    lone.feed(env(Message::FileDone(FileDone {
        entry_id: 1,
        blake3: vec![0; 31],
        error: 0,
    })));
    assert_eq!(lone.violation(), Some("FileDone hash is not 32 bytes"));

    let mut lone = LoneReceiver::receiving(vec![file(1, "a", 1)]);
    lone.feed(file_done(1, b"x"));
    lone.feed(file_done(1, b"x"));
    assert_eq!(lone.violation(), Some("second FileDone for an entry"));

    let mut lone = LoneReceiver::receiving(vec![file(1, "a", 1)]);
    lone.feed(file_done(2, b"x"));
    assert_eq!(lone.violation(), Some("FileDone for an unknown entry"));
}

#[test]
fn early_file_result_success_is_a_violation() {
    let mut lone = LoneSender::accepted(vec![file(1, "a", 1)]);
    assert_eq!(lone.opened, vec![1]);
    lone.feed(file_result(1, 0));
    assert_eq!(lone.violation(), Some("FileResult success before FileDone"));
    assert_eq!(lone.log.stopped, vec![(1, StreamCode::FileCancelled)]);
}

#[test]
fn duplicate_or_unknown_file_result_is_a_violation() {
    let mut lone = LoneSender::accepted(vec![dir(1, "d")]);
    lone.feed(file_result(1, 0));
    lone.feed(file_result(1, 0));
    assert_eq!(lone.violation(), Some("second FileResult for an entry"));

    let mut lone = LoneSender::accepted(vec![dir(1, "d")]);
    lone.feed(file_result(5, 0));
    assert_eq!(lone.violation(), Some("FileResult for an unknown entry"));
}

#[test]
fn transfer_result_must_match_file_results() {
    let mut lone = LoneSender::accepted(vec![dir(1, "d"), dir(2, "e")]);
    lone.feed(file_result(1, 0));
    lone.feed(env(Message::TransferResult(TransferResult {
        transfer_id: vec![1; 16],
        succeeded: 1,
        failed: 0,
    })));
    assert_eq!(
        lone.violation(),
        Some("TransferResult before every FileResult")
    );

    let mut lone = LoneSender::accepted(vec![dir(1, "d")]);
    lone.feed(file_result(1, 0));
    lone.feed(env(Message::TransferResult(TransferResult {
        transfer_id: vec![1; 16],
        succeeded: 0,
        failed: 1,
    })));
    assert_eq!(
        lone.violation(),
        Some("TransferResult counts don't match the FileResults")
    );
}

#[test]
fn messages_for_another_transfer_are_violations() {
    let mut lone = LoneSender::new(vec![file(1, "a", 1)]);
    lone.feed(env(Message::Hello(Hello::default())));
    lone.feed(env(Message::OfferResponse(OfferResponse {
        transfer_id: vec![2; 16],
        status: OfferStatus::Accepted as i32,
        reason: 0,
    })));
    assert_eq!(lone.violation(), Some("OfferResponse for another transfer"));

    let mut lone = LoneReceiver::receiving(vec![file(1, "a", 1)]);
    lone.feed(env(Message::Cancel(Cancel {
        transfer_id: vec![2; 16],
        reason: 0,
    })));
    assert_eq!(lone.violation(), Some("Cancel for another transfer"));
}

#[test]
fn violation_discards_open_files() {
    let mut lone = LoneReceiver::receiving(vec![file(1, "a", 1)]);
    lone.session
        .file_stream_opened(&data_header(1), lone.now)
        .unwrap();
    lone.feed(env(Message::Hello(Hello::default())));
    assert_eq!(lone.log.discarded, vec![1]);
    assert_eq!(lone.log.stopped, vec![(1, StreamCode::FileCancelled)]);
}

#[test]
fn nothing_happens_after_finishing() {
    let mut lone = LoneReceiver::new();
    lone.feed(env(Message::Offer(offer(vec![file(1, "a", 1)]))));
    let actions_before = lone.sent.len();
    lone.feed(env(Message::Hello(Hello::default())));
    assert_eq!(lone.sent.len(), actions_before);
    assert_eq!(lone.log.finished_count(), 1);
}

// ---------------------------------------------------------------------------
// Verification codes
// ---------------------------------------------------------------------------

#[test]
fn verification_flow() {
    let mut h = Harness::with_files(1);
    h.faults.insert(1, Fault::Hold);
    h.run();

    h.sender.request_verification().unwrap();
    h.run();
    let codes: Vec<(&String, Side)> = h
        .s
        .events
        .iter()
        .chain(&h.r.events)
        .filter_map(|e| match e {
            SessionEvent::VerificationStarted { code, requested_by } => Some((code, *requested_by)),
            _ => None,
        })
        .collect();
    assert_eq!(codes.len(), 2);
    assert_eq!(codes[0].0, codes[1].0, "both sides show the same code");
    assert_eq!(codes[0].1, Side::Local);
    assert_eq!(codes[1].1, Side::Peer);

    h.sender.confirm_verification(true).unwrap();
    h.run();
    assert!(h.s.events.contains(&SessionEvent::VerificationFinished {
        matched: true,
        confirmed_by: Side::Local
    }));
    assert!(h.r.events.contains(&SessionEvent::VerificationFinished {
        matched: true,
        confirmed_by: Side::Peer
    }));
    // The transfer is unaffected.
    assert!(!h.sender.is_finished());
}

#[test]
fn verification_usage_errors() {
    let mut lone = LoneReceiver::new();
    assert_eq!(
        lone.session.request_verification(),
        Err(UsageError::NotConnected)
    );

    let mut lone = LoneReceiver::connected();
    assert_eq!(
        lone.session.confirm_verification(true),
        Err(UsageError::NoVerificationPending)
    );
    lone.session.request_verification().unwrap();
    assert_eq!(
        lone.session.request_verification(),
        Err(UsageError::WrongState)
    );
}

#[test]
fn trust_confirm_without_request_is_a_violation() {
    let mut lone = LoneReceiver::connected();
    lone.feed(env(Message::TrustConfirm(TrustConfirm { matched: true })));
    assert_eq!(
        lone.violation(),
        Some("TrustConfirm without a TrustRequest")
    );
}

// ---------------------------------------------------------------------------
// Usage errors
// ---------------------------------------------------------------------------

#[test]
fn respond_only_while_awaiting_a_decision() {
    let mut lone = LoneReceiver::connected();
    assert_eq!(
        lone.session.respond(Decision::Accept, lone.now),
        Err(UsageError::WrongState)
    );
    let mut lone = LoneReceiver::receiving(vec![file(1, "a", 1)]);
    assert_eq!(
        lone.session.respond(Decision::Accept, lone.now),
        Err(UsageError::WrongState)
    );
}

// ---------------------------------------------------------------------------
// Property tests
// ---------------------------------------------------------------------------

mod properties {
    use super::*;
    use proptest::collection::vec;
    use proptest::prelude::*;

    /// Checks the action-ordering rules every session must follow: at most
    /// one Close and one Finished, nothing but Finished after Close, and
    /// nothing but Close after Finished.
    #[derive(Debug, Default)]
    struct Invariants {
        closed: bool,
        finished: bool,
    }

    impl Invariants {
        fn check(&mut self, action: &Action) -> Result<(), TestCaseError> {
            let is_finished = matches!(action, Action::Event(SessionEvent::Finished(_)));
            let is_close = matches!(action, Action::Close(_));
            prop_assert!(!(self.closed && !is_finished), "{action:?} after Close");
            prop_assert!(!(self.finished && !is_close), "{action:?} after Finished");
            if is_close {
                prop_assert!(!self.closed, "second Close");
                self.closed = true;
            }
            if is_finished {
                prop_assert!(!self.finished, "second Finished");
                self.finished = true;
            }
            Ok(())
        }
    }

    fn arb_transfer_id() -> impl Strategy<Value = Vec<u8>> {
        prop_oneof![
            4 => Just(vec![1u8; 16]),
            1 => Just(Vec::new()),
            1 => vec(any::<u8>(), 0..20),
        ]
    }

    fn arb_message() -> impl Strategy<Value = Envelope> {
        let entry_id = 0u32..5;
        prop_oneof![
            Just(Message::Hello(Hello::default())),
            (
                arb_transfer_id(),
                vec(
                    (entry_id.clone(), "[a-c]{1,2}(/[a-c])?", 0i32..4, 0u64..4),
                    0..4
                )
            )
                .prop_map(|(transfer_id, entries)| {
                    let entries: Vec<Entry> = entries
                        .into_iter()
                        .map(|(entry_id, path, kind, size)| Entry {
                            entry_id,
                            path,
                            kind,
                            size,
                            modified_unix_ms: None,
                        })
                        .collect();
                    Message::Offer(Offer {
                        transfer_id,
                        total_size: entries.iter().map(|e| e.size).sum(),
                        total_count: entries.len() as u32,
                        entries,
                    })
                }),
            (arb_transfer_id(), 0i32..7, 0i32..6).prop_map(|(transfer_id, status, reason)| {
                Message::OfferResponse(OfferResponse {
                    transfer_id,
                    status,
                    reason,
                })
            }),
            (entry_id.clone(), vec(any::<u8>(), 31..=32), 0i32..7).prop_map(
                |(entry_id, blake3, error)| Message::FileDone(FileDone {
                    entry_id,
                    blake3,
                    error,
                })
            ),
            (entry_id, 0i32..7)
                .prop_map(|(entry_id, error)| Message::FileResult(FileResult { entry_id, error })),
            (arb_transfer_id(), 0u32..4, 0u32..4).prop_map(|(transfer_id, succeeded, failed)| {
                Message::TransferResult(TransferResult {
                    transfer_id,
                    succeeded,
                    failed,
                })
            }),
            (arb_transfer_id(), 0i32..5).prop_map(|(transfer_id, reason)| Message::Cancel(
                Cancel {
                    transfer_id,
                    reason
                }
            )),
            Just(Message::TrustRequest(TrustRequest {})),
            any::<bool>().prop_map(|matched| Message::TrustConfirm(TrustConfirm { matched })),
        ]
        .prop_map(env)
    }

    #[derive(Debug, Clone)]
    enum ReceiverOp {
        Message(Envelope),
        UnknownMessage,
        StreamOpened(u32, bool),
        DataFinished(u32, u64, u8),
        Failed(u32),
        Committed(u32, bool),
        Created(u32, bool),
        Respond(u8),
        Advance(u64),
        Cancel,
        Lost,
        RequestVerification,
        Confirm(bool),
    }

    fn arb_receiver_op() -> impl Strategy<Value = ReceiverOp> {
        prop_oneof![
            6 => arb_message().prop_map(ReceiverOp::Message),
            1 => Just(ReceiverOp::UnknownMessage),
            2 => (0u32..5, any::<bool>()).prop_map(|(e, ok)| ReceiverOp::StreamOpened(e, ok)),
            2 => (0u32..5, 0u64..4, 0u8..3).prop_map(|(e, n, h)| ReceiverOp::DataFinished(e, n, h)),
            1 => (0u32..5).prop_map(ReceiverOp::Failed),
            1 => (0u32..5, any::<bool>()).prop_map(|(e, ok)| ReceiverOp::Committed(e, ok)),
            1 => (0u32..5, any::<bool>()).prop_map(|(e, ok)| ReceiverOp::Created(e, ok)),
            2 => (0u8..4).prop_map(ReceiverOp::Respond),
            1 => (0u64..200).prop_map(ReceiverOp::Advance),
            1 => Just(ReceiverOp::Cancel),
            1 => Just(ReceiverOp::Lost),
            1 => Just(ReceiverOp::RequestVerification),
            1 => any::<bool>().prop_map(ReceiverOp::Confirm),
        ]
    }

    #[derive(Debug, Clone)]
    enum SenderOp {
        Message(Envelope),
        UnknownMessage,
        StreamFinished(u32, bool),
        Advance(u64),
        Cancel,
        Lost,
        RequestVerification,
        Confirm(bool),
    }

    fn arb_sender_op() -> impl Strategy<Value = SenderOp> {
        prop_oneof![
            6 => arb_message().prop_map(SenderOp::Message),
            1 => Just(SenderOp::UnknownMessage),
            3 => (0u32..5, any::<bool>()).prop_map(|(e, ok)| SenderOp::StreamFinished(e, ok)),
            1 => (0u64..200).prop_map(SenderOp::Advance),
            1 => Just(SenderOp::Cancel),
            1 => Just(SenderOp::Lost),
            1 => Just(SenderOp::RequestVerification),
            1 => any::<bool>().prop_map(SenderOp::Confirm),
        ]
    }

    fn storage_result(ok: bool) -> Result<(), FileFailure> {
        if ok {
            Ok(())
        } else {
            Err(FileFailure::WriteFailed)
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(2_000))]

        /// Whatever a sender and the local engine do, the receiver never
        /// panics and follows the action-ordering rules.
        #[test]
        fn receiver_survives_any_input(
            mid_transfer in any::<bool>(),
            ops in vec(arb_receiver_op(), 0..40),
        ) {
            let mut now = Instant::now();
            let mut session = ReceiverSession::new(config(RECEIVER_FP, SENDER_FP, "R"), now);
            let mut invariants = Invariants::default();
            let mut ops = ops;
            if mid_transfer {
                // Random sequences rarely reach this state on their own.
                let entries = vec![dir(0, "d"), file(1, "d/a", 2), file(2, "b", 3), file(3, "c", 0)];
                ops.splice(0..0, [
                    ReceiverOp::Message(env(Message::Hello(Hello::default()))),
                    ReceiverOp::Message(env(Message::Offer(offer(entries)))),
                    ReceiverOp::Respond(0),
                ]);
            }
            for op in ops {
                match op {
                    ReceiverOp::Message(e) => session.handle_message(over_wire(e), now),
                    ReceiverOp::UnknownMessage => {
                        session.handle_message(Envelope { message: None }, now);
                    }
                    ReceiverOp::StreamOpened(entry_id, good) => {
                        let header = FileHeader {
                            transfer_id: if good { vec![1; 16] } else { vec![2; 16] },
                            entry_id,
                            offset: 0,
                        };
                        let _ = session.file_stream_opened(&header, now);
                    }
                    ReceiverOp::DataFinished(e, n, h) => {
                        session.file_data_finished(e, n, [h; 32], now);
                    }
                    ReceiverOp::Failed(e) => session.file_failed(e, FileFailure::WriteFailed, now),
                    ReceiverOp::Committed(e, ok) => session.file_committed(e, storage_result(ok), now),
                    ReceiverOp::Created(e, ok) => session.entry_created(e, storage_result(ok), now),
                    ReceiverOp::Respond(d) => {
                        let decision = match d {
                            0 => Decision::Accept,
                            1 => Decision::Decline(DeclineReason::User),
                            2 => Decision::Busy(DeclineReason::RateLimited),
                            _ => Decision::InsufficientSpace,
                        };
                        let _ = session.respond(decision, now);
                    }
                    ReceiverOp::Advance(secs) => {
                        now += Duration::from_secs(secs);
                        session.handle_timeout(now);
                    }
                    ReceiverOp::Cancel => {
                        let _ = session.cancel(CancelReason::User, now);
                    }
                    ReceiverOp::Lost => session.connection_lost(now),
                    ReceiverOp::RequestVerification => {
                        let _ = session.request_verification();
                    }
                    ReceiverOp::Confirm(matched) => {
                        let _ = session.confirm_verification(matched);
                    }
                }
                while let Some(action) = session.poll_action() {
                    invariants.check(&action)?;
                }
                prop_assert_eq!(session.is_finished(), invariants.finished);
            }
        }

        /// Whatever a receiver and the local engine do, the sender never
        /// panics and follows the action-ordering rules.
        #[test]
        fn sender_survives_any_input(
            mid_transfer in any::<bool>(),
            ops in vec(arb_sender_op(), 0..40),
        ) {
            let mut now = Instant::now();
            let entries = vec![dir(10, "d"), file(1, "d/a", 2), file(2, "b", 3), file(3, "c", 0)];
            let mut session =
                SenderSession::new(config(SENDER_FP, RECEIVER_FP, "S"), offer(entries), now)
                    .unwrap();
            let mut invariants = Invariants::default();
            let mut ops = ops;
            if mid_transfer {
                ops.splice(0..0, [
                    SenderOp::Message(env(Message::Hello(Hello::default()))),
                    SenderOp::Message(env(Message::OfferResponse(OfferResponse {
                        transfer_id: vec![1; 16],
                        status: OfferStatus::Accepted as i32,
                        reason: 0,
                    }))),
                ]);
            }
            for op in ops {
                match op {
                    SenderOp::Message(e) => session.handle_message(over_wire(e), now),
                    SenderOp::UnknownMessage => {
                        session.handle_message(Envelope { message: None }, now);
                    }
                    SenderOp::StreamFinished(e, ok) => {
                        let result = if ok { Ok([7; 32]) } else { Err(FileFailure::ReadFailed) };
                        session.file_stream_finished(e, result, now);
                    }
                    SenderOp::Advance(secs) => {
                        now += Duration::from_secs(secs);
                        session.handle_timeout(now);
                    }
                    SenderOp::Cancel => {
                        let _ = session.cancel(CancelReason::User, now);
                    }
                    SenderOp::Lost => session.connection_lost(now),
                    SenderOp::RequestVerification => {
                        let _ = session.request_verification();
                    }
                    SenderOp::Confirm(matched) => {
                        let _ = session.confirm_verification(matched);
                    }
                }
                while let Some(action) = session.poll_action() {
                    invariants.check(&action)?;
                }
                prop_assert_eq!(session.is_finished(), invariants.finished);
            }
        }
    }

    fn arb_fault() -> impl Strategy<Value = Option<Fault>> {
        prop_oneof![
            6 => Just(None),
            1 => Just(Some(Fault::WrongHash)),
            1 => Just(Some(Fault::ShortData)),
            1 => Just(Some(Fault::ReadFails)),
        ]
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(512))]

        /// Any transfer with any mix of failing files ends with both sides
        /// agreeing on every result, only the failed files discarded, and
        /// never more than four streams open.
        #[test]
        fn transfers_agree_on_every_result(
            files in vec(("[a-z]{1,8}", arb_fault()), 1..16),
            empty_dirs in 0u32..3,
        ) {
            let mut entries = Vec::new();
            let mut faults = HashMap::new();
            for (id, (contents, fault)) in (1..).zip(&files) {
                entries.push((file(id, &format!("f{id}"), contents.len() as u64), contents.as_str()));
                if let Some(fault) = fault {
                    faults.insert(id, *fault);
                }
            }
            for d in 0..empty_dirs {
                entries.push((dir(100 + d, &format!("dir{d}")), ""));
            }
            let total = entries.len() as u32;
            let mut h = Harness::new(entries);
            h.faults = faults.clone();
            h.run();

            let failed = faults.len() as u32;
            let expected = Outcome::Completed { succeeded: total - failed, failed };
            prop_assert_eq!(h.s.outcome(), Some(&expected));
            prop_assert_eq!(h.r.outcome(), Some(&expected));
            prop_assert_eq!(h.s.file_results(), h.r.file_results());
            prop_assert!(h.max_open_streams <= MAX_CONCURRENT_FILE_STREAMS);
            prop_assert_eq!(h.s.closed, Some(CloseCode::Ok));

            let mut discarded = h.r.discarded.clone();
            discarded.sort_unstable();
            let mut faulty: Vec<u32> = faults.keys().copied().collect();
            faulty.sort_unstable();
            prop_assert_eq!(discarded, faulty);
        }
    }
}

#[test]
fn malformed_control_data_is_a_violation() {
    let mut lone = LoneReceiver::receiving(vec![file(1, "a", 1)]);
    lone.session
        .file_stream_opened(&data_header(1), lone.now)
        .unwrap();
    lone.session.malformed_message("frame too large", lone.now);
    lone.drain();
    assert_eq!(lone.violation(), Some("frame too large"));
    assert_eq!(lone.log.closed, Some(CloseCode::ProtocolError));
    assert_eq!(lone.log.discarded, vec![1]);

    let mut lone = LoneSender::accepted(vec![file(1, "a", 1)]);
    lone.session.malformed_message("bad frame", lone.now);
    lone.drain();
    assert_eq!(lone.violation(), Some("bad frame"));
    assert_eq!(lone.log.closed, Some(CloseCode::ProtocolError));
    assert_eq!(lone.log.stopped, vec![(1, StreamCode::FileCancelled)]);

    // Ignored once the session has finished.
    lone.session.malformed_message("again", lone.now);
    assert_eq!(lone.session.poll_action(), None);
}
