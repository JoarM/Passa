//! The receiving side of a session (protocol.md §6). The receiver is the
//! QUIC server.

use std::time::Instant;

use super::{Action, Core, Outcome, SessionConfig, SessionEvent, Side, UsageError, message_name};
use crate::codes::{CloseCode, FileFailure, StreamCode};
use crate::limits::{HELLO_TIMEOUT, OFFER_TIMEOUT, USER_PROMPT_TIMEOUT};
use crate::offer::{ValidatedOffer, has_data, validate_offer};
use crate::proto::{
    Cancel, CancelReason, DeclineReason, Envelope, FileDone, FileHeader, FileResult, Offer,
    OfferResponse, OfferStatus, TransferResult, envelope::Message,
};

/// The answer to an incoming offer (§6.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Accept,
    /// DECLINED, e.g. because the user said no.
    Decline(DeclineReason),
    /// BUSY: already receiving from this sender, or rate-limited (§11).
    Busy(DeclineReason),
    /// INSUFFICIENT_SPACE (§8.4).
    InsufficientSpace,
}

/// Why `file_stream_opened` didn't accept a stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamRejection {
    /// The entry already has a result (e.g. the sender reported a read
    /// failure first). Stop the stream with `FILE_CANCELLED`.
    Unwanted,
    /// The stream broke the protocol. The session is closing the connection.
    Invalid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    AwaitingHello,
    AwaitingOffer,
    AwaitingDecision,
    Receiving,
    Done,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// Data file: waiting for its stream data and FileDone.
    Waiting,
    /// Directory or empty file: waiting for `entry_created`.
    Creating,
    /// Verified: waiting for `file_committed`.
    Committing,
    Resolved,
}

#[derive(Debug, Clone)]
struct EntryState {
    phase: Phase,
    stream_open: bool,
    /// Bytes received and their BLAKE3 hash, once the stream ended.
    received: Option<(u64, [u8; 32])>,
    /// The hash from FileDone.
    expected: Option<[u8; 32]>,
    done_received: bool,
}

/// The receiver's side of one connection.
#[derive(Debug)]
pub struct ReceiverSession {
    core: Core,
    state: State,
    offer: Option<ValidatedOffer>,
    /// Same order as `offer.entries()`.
    entries: Vec<EntryState>,
    unresolved: usize,
    succeeded: u32,
    failed: u32,
}

impl ReceiverSession {
    /// Starts a session for an incoming connection. Waits for the sender's
    /// Hello.
    pub fn new(config: SessionConfig, now: Instant) -> Self {
        let mut core = Core::new(config);
        core.deadline = Some(now + HELLO_TIMEOUT);
        Self {
            core,
            state: State::AwaitingHello,
            offer: None,
            entries: Vec::new(),
            unresolved: 0,
            succeeded: 0,
            failed: 0,
        }
    }

    pub fn poll_action(&mut self) -> Option<Action> {
        self.core.actions.pop_front()
    }

    /// When to call [`handle_timeout`](Self::handle_timeout), if at all.
    pub fn poll_timeout(&self) -> Option<Instant> {
        self.core.deadline
    }

    pub fn is_finished(&self) -> bool {
        self.core.finished
    }

    /// The offer, once a valid one has arrived.
    pub fn offer(&self) -> Option<&ValidatedOffer> {
        self.offer.as_ref()
    }

    /// Handles one decoded control message from the sender.
    pub fn handle_message(&mut self, envelope: Envelope, now: Instant) {
        if self.core.finished || self.core.closed {
            return;
        }
        let Some(message) = envelope.message else {
            if self.core.peer.is_none() {
                self.violation("unknown message before Hello");
            }
            return;
        };

        match (self.state, message) {
            (State::AwaitingHello, Message::Hello(hello)) => {
                let our_hello = self.core.hello();
                self.core.send(our_hello);
                self.core.connected(hello);
                self.state = State::AwaitingOffer;
                self.core.deadline = Some(now + OFFER_TIMEOUT);
            }
            (State::AwaitingHello, other) => {
                self.violation(&format!("{} before Hello", message_name(&other)));
            }
            (_, Message::Hello(_)) => self.violation("second Hello"),
            (_, trust @ (Message::TrustRequest(_) | Message::TrustConfirm(_))) => {
                if let Err(reason) = self.core.handle_trust(trust) {
                    self.violation(&reason);
                }
            }
            (_, Message::Cancel(cancel)) => self.peer_cancelled(cancel),
            (State::AwaitingOffer, Message::Offer(offer)) => self.on_offer(offer, now),
            (State::Receiving, Message::FileDone(done)) => self.on_file_done(done, now),
            (_, other) => self.violation(&format!("unexpected {}", message_name(&other))),
        }
    }

    /// The control stream or a file header carried something that couldn't
    /// be decoded, e.g. a frame over the size limit (§5.1). Closes with
    /// PROTOCOL_ERROR.
    pub fn malformed_message(&mut self, reason: &str, _now: Instant) {
        if !self.core.finished && !self.core.closed {
            self.violation(reason);
        }
    }

    /// Answers the offer from `OfferReceived` (§6.3).
    pub fn respond(&mut self, decision: Decision, now: Instant) -> Result<(), UsageError> {
        if self.core.finished || self.core.closed {
            return Err(UsageError::Finished);
        }
        if self.state != State::AwaitingDecision {
            return Err(UsageError::WrongState);
        }
        let offer = self
            .offer
            .as_ref()
            .expect("offer is set while awaiting a decision");
        let transfer_id = offer.transfer_id().to_vec();

        let (status, reason) = match decision {
            Decision::Accept => {
                self.core.send(Message::OfferResponse(OfferResponse {
                    transfer_id,
                    status: OfferStatus::Accepted as i32,
                    reason: DeclineReason::Unspecified as i32,
                }));
                self.state = State::Receiving;
                self.core.deadline = None;
                self.entries = offer
                    .entries()
                    .iter()
                    .map(|entry| EntryState {
                        phase: if has_data(entry) {
                            Phase::Waiting
                        } else {
                            Phase::Creating
                        },
                        stream_open: false,
                        received: None,
                        expected: None,
                        done_received: false,
                    })
                    .collect();
                self.unresolved = self.entries.len();
                let to_create: Vec<u32> = offer
                    .entries()
                    .iter()
                    .filter(|e| !has_data(e))
                    .map(|e| e.entry_id)
                    .collect();
                for entry_id in to_create {
                    self.core.push(Action::CreateEntry { entry_id });
                }
                return Ok(());
            }
            Decision::Decline(reason) => (OfferStatus::Declined, reason),
            Decision::Busy(reason) => (OfferStatus::Busy, reason),
            Decision::InsufficientSpace => {
                (OfferStatus::InsufficientSpace, DeclineReason::Unspecified)
            }
        };
        self.core.send(Message::OfferResponse(OfferResponse {
            transfer_id,
            status: status as i32,
            reason: reason as i32,
        }));
        self.state = State::Done;
        self.core
            .finish_and_linger(Outcome::Declined { status, reason }, now);
        Ok(())
    }

    /// A file stream arrived and its `FileHeader` was decoded. On `Ok`, write
    /// the stream's bytes to a temporary file. The driver must stop reading
    /// and call [`file_failed`](Self::file_failed) with `SizeMismatch` if the
    /// stream carries more bytes than the entry's size.
    pub fn file_stream_opened(
        &mut self,
        header: &FileHeader,
        _now: Instant,
    ) -> Result<(), StreamRejection> {
        if self.core.finished || self.core.closed {
            return Err(StreamRejection::Unwanted);
        }
        if self.state != State::Receiving {
            self.violation("file stream before the offer was accepted");
            return Err(StreamRejection::Invalid);
        }
        let offer = self.offer.as_ref().expect("offer is set while receiving");
        if header.transfer_id != offer.transfer_id() {
            self.violation("file stream for another transfer");
            return Err(StreamRejection::Invalid);
        }
        let Some(index) = offer.position(header.entry_id) else {
            self.violation("file stream for an unknown entry");
            return Err(StreamRejection::Invalid);
        };
        if !has_data(&offer.entries()[index]) {
            self.violation("file stream for a directory or empty file");
            return Err(StreamRejection::Invalid);
        }
        if header.offset != 0 {
            self.violation("file stream with a non-zero offset");
            return Err(StreamRejection::Invalid);
        }
        let entry = &mut self.entries[index];
        if entry.stream_open {
            self.violation("second file stream for an entry");
            return Err(StreamRejection::Invalid);
        }
        entry.stream_open = true;
        if entry.phase == Phase::Waiting {
            Ok(())
        } else {
            Err(StreamRejection::Unwanted)
        }
    }

    /// A file stream ended normally. `bytes` is how many bytes were written
    /// and `blake3` is their hash.
    pub fn file_data_finished(
        &mut self,
        entry_id: u32,
        bytes: u64,
        blake3: [u8; 32],
        now: Instant,
    ) {
        let Some(index) = self.active_entry(entry_id) else {
            return;
        };
        let entry = &mut self.entries[index];
        if entry.phase != Phase::Waiting || !entry.stream_open || entry.received.is_some() {
            return;
        }
        entry.received = Some((bytes, blake3));
        self.try_complete(index, now);
    }

    /// Receiving a file failed locally, e.g. writing failed or the stream had
    /// too many bytes.
    pub fn file_failed(&mut self, entry_id: u32, failure: FileFailure, now: Instant) {
        let Some(index) = self.active_entry(entry_id) else {
            return;
        };
        if self.entries[index].phase != Phase::Waiting {
            return;
        }
        if self.entries[index].stream_open {
            self.core.push(Action::StopFileStream {
                entry_id,
                code: failure.stream_code(),
            });
        }
        self.core.push(Action::DiscardFile { entry_id });
        self.resolve(index, Some(failure), now);
    }

    /// Result of a `CommitFile` action.
    pub fn file_committed(&mut self, entry_id: u32, result: Result<(), FileFailure>, now: Instant) {
        let Some(index) = self.active_entry(entry_id) else {
            return;
        };
        if self.entries[index].phase != Phase::Committing {
            return;
        }
        if result.is_err() {
            self.core.push(Action::DiscardFile { entry_id });
        }
        self.resolve(index, result.err(), now);
    }

    /// Result of a `CreateEntry` action.
    pub fn entry_created(&mut self, entry_id: u32, result: Result<(), FileFailure>, now: Instant) {
        let Some(index) = self.active_entry(entry_id) else {
            return;
        };
        if self.entries[index].phase != Phase::Creating {
            return;
        }
        self.resolve(index, result.err(), now);
    }

    /// Cancels the transfer: sends Cancel and closes with CANCELLED (§6.6).
    pub fn cancel(&mut self, reason: CancelReason, _now: Instant) -> Result<(), UsageError> {
        if self.core.finished || self.core.closed {
            return Err(UsageError::Finished);
        }
        // Before our Hello, nothing may be sent on the control stream; the
        // close code alone tells the sender.
        if self.state != State::AwaitingHello {
            let transfer_id = self
                .offer
                .as_ref()
                .map(|o| o.transfer_id().to_vec())
                .unwrap_or_default();
            self.core.send(Message::Cancel(Cancel {
                transfer_id,
                reason: reason as i32,
            }));
        }
        self.clean_up(true);
        self.core.close(CloseCode::Cancelled);
        self.state = State::Done;
        self.core.finish(Outcome::Cancelled {
            by: Side::Local,
            reason,
        });
        Ok(())
    }

    /// Starts comparing verification codes before trusting the sender.
    pub fn request_verification(&mut self) -> Result<(), UsageError> {
        self.core.request_verification()
    }

    /// The local user compared the codes after `request_verification`.
    pub fn confirm_verification(&mut self, matched: bool) -> Result<(), UsageError> {
        self.core.confirm_verification(matched)
    }

    pub fn handle_timeout(&mut self, now: Instant) {
        if self.core.linger_expired(now) || self.core.finished || !self.core.deadline_passed(now) {
            return;
        }
        match self.state {
            State::AwaitingHello | State::AwaitingOffer => {
                self.core.close(CloseCode::Timeout);
                self.state = State::Done;
                self.core.finish(Outcome::TimedOut);
            }
            State::AwaitingDecision => {
                self.respond(Decision::Decline(DeclineReason::Timeout), now)
                    .expect("awaiting a decision, so responding is allowed");
            }
            State::Receiving | State::Done => {}
        }
    }

    /// The connection closed, for any reason. Temporary files of unfinished
    /// entries are discarded.
    pub fn connection_lost(&mut self, _now: Instant) {
        if !self.core.finished {
            self.clean_up(false);
            self.state = State::Done;
            self.core.finish(Outcome::ConnectionLost);
        }
        self.core.closed = true;
        self.core.deadline = None;
        self.core.lingering = false;
    }

    fn on_offer(&mut self, offer: Offer, now: Instant) {
        let raw_transfer_id = offer.transfer_id.clone();
        match validate_offer(offer) {
            Ok(offer) => {
                self.offer = Some(offer.clone());
                self.state = State::AwaitingDecision;
                self.core.deadline = Some(now + USER_PROMPT_TIMEOUT);
                self.core.event(SessionEvent::OfferReceived(offer));
            }
            Err(error) => {
                self.core.send(Message::OfferResponse(OfferResponse {
                    transfer_id: raw_transfer_id,
                    status: OfferStatus::InvalidOffer as i32,
                    reason: DeclineReason::Unspecified as i32,
                }));
                self.state = State::Done;
                self.core
                    .finish_and_linger(Outcome::InvalidOffer(error), now);
            }
        }
    }

    fn on_file_done(&mut self, done: FileDone, now: Instant) {
        let offer = self.offer.as_ref().expect("offer is set while receiving");
        let Some(index) = offer.position(done.entry_id) else {
            return self.violation("FileDone for an unknown entry");
        };
        if !has_data(&offer.entries()[index]) {
            return self.violation("FileDone for a directory or empty file");
        }
        let entry = &mut self.entries[index];
        if entry.done_received {
            return self.violation("second FileDone for an entry");
        }
        entry.done_received = true;
        if entry.phase != Phase::Waiting {
            // Already failed locally; FileDone adds nothing.
            return;
        }
        let entry_id = done.entry_id;
        match FileFailure::from_wire(done.error) {
            Some(failure) => {
                if entry.stream_open {
                    self.core.push(Action::StopFileStream {
                        entry_id,
                        code: StreamCode::FileCancelled,
                    });
                }
                self.core.push(Action::DiscardFile { entry_id });
                self.resolve(index, Some(failure), now);
            }
            None => {
                let Ok(hash) = <[u8; 32]>::try_from(done.blake3.as_slice()) else {
                    return self.violation("FileDone hash is not 32 bytes");
                };
                entry.expected = Some(hash);
                self.try_complete(index, now);
            }
        }
    }

    /// Verifies a data file once both its bytes and FileDone have arrived.
    fn try_complete(&mut self, index: usize, now: Instant) {
        let entry = &mut self.entries[index];
        let (Some((bytes, actual)), Some(expected)) = (entry.received, entry.expected) else {
            return;
        };
        let offer_entry = &self.offer.as_ref().expect("receiving").entries()[index];
        let entry_id = offer_entry.entry_id;
        let failure = if bytes != offer_entry.size {
            Some(FileFailure::SizeMismatch)
        } else if actual != expected {
            Some(FileFailure::HashMismatch)
        } else {
            None
        };
        match failure {
            Some(failure) => {
                self.core.push(Action::DiscardFile { entry_id });
                self.resolve(index, Some(failure), now);
            }
            None => {
                entry.phase = Phase::Committing;
                self.core.push(Action::CommitFile { entry_id });
            }
        }
    }

    /// Sends the entry's FileResult, and TransferResult after the last one.
    fn resolve(&mut self, index: usize, failure: Option<FileFailure>, now: Instant) {
        let offer = self.offer.as_ref().expect("receiving");
        let entry_id = offer.entries()[index].entry_id;
        self.entries[index].phase = Phase::Resolved;
        self.core.send(Message::FileResult(FileResult {
            entry_id,
            error: FileFailure::to_wire(failure),
        }));
        self.core
            .event(SessionEvent::FileFinished { entry_id, failure });
        if failure.is_some() {
            self.failed += 1;
        } else {
            self.succeeded += 1;
        }
        self.unresolved -= 1;

        if self.unresolved == 0 {
            let transfer_id = offer.transfer_id().to_vec();
            self.core.send(Message::TransferResult(TransferResult {
                transfer_id,
                succeeded: self.succeeded,
                failed: self.failed,
            }));
            self.state = State::Done;
            self.core.finish_and_linger(
                Outcome::Completed {
                    succeeded: self.succeeded,
                    failed: self.failed,
                },
                now,
            );
        }
    }

    /// Index of an entry while receiving, or `None` if the session isn't in
    /// that phase or the entry is unknown.
    fn active_entry(&self, entry_id: u32) -> Option<usize> {
        if self.core.finished || self.state != State::Receiving {
            return None;
        }
        self.offer.as_ref()?.position(entry_id)
    }

    fn peer_cancelled(&mut self, cancel: Cancel) {
        if let Some(offer) = &self.offer
            && cancel.transfer_id != offer.transfer_id()
        {
            return self.violation("Cancel for another transfer");
        }
        let reason = CancelReason::try_from(cancel.reason).unwrap_or_default();
        self.clean_up(true);
        self.core.close(CloseCode::Cancelled);
        self.state = State::Done;
        self.core.finish(Outcome::Cancelled {
            by: Side::Peer,
            reason,
        });
    }

    /// Discards unfinished data files (§6.6). Files already being committed
    /// or created are left to finish: completed files are kept.
    fn clean_up(&mut self, stop_streams: bool) {
        let Some(offer) = &self.offer else {
            return;
        };
        for (entry, state) in offer.entries().iter().zip(&mut self.entries) {
            if state.phase != Phase::Waiting {
                continue;
            }
            if state.stream_open {
                if stop_streams {
                    self.core.actions.push_back(Action::StopFileStream {
                        entry_id: entry.entry_id,
                        code: StreamCode::FileCancelled,
                    });
                }
                self.core.actions.push_back(Action::DiscardFile {
                    entry_id: entry.entry_id,
                });
            }
            state.phase = Phase::Resolved;
        }
    }

    fn violation(&mut self, reason: &str) {
        self.clean_up(true);
        self.core.close(CloseCode::ProtocolError);
        self.state = State::Done;
        self.core
            .finish(Outcome::ProtocolViolation(reason.to_owned()));
    }
}
