//! The sending side of a session (protocol.md §6). The sender is the QUIC
//! client.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::time::Instant;

use super::{Action, Core, Outcome, SessionConfig, SessionEvent, Side, UsageError, message_name};
use crate::codes::{CloseCode, FileFailure, StreamCode};
use crate::limits::{HELLO_TIMEOUT, MAX_CONCURRENT_FILE_STREAMS, OFFER_RESPONSE_TIMEOUT};
use crate::offer::{OfferError, TransferId, ValidatedOffer, has_data, validate_offer};
use crate::proto::{
    Cancel, CancelReason, DeclineReason, Envelope, FileDone, FileHeader, FileResult, Offer,
    OfferResponse, OfferStatus, TransferResult, envelope::Message,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    AwaitingHello,
    AwaitingResponse,
    Transferring,
    Done,
}

/// The sender's side of one connection.
///
/// Created right after the TLS handshake. It queues Hello immediately; the
/// Offer follows once the receiver's Hello arrives.
#[derive(Debug)]
pub struct SenderSession {
    core: Core,
    offer: ValidatedOffer,
    state: State,
    /// Data entries whose streams haven't been opened yet, in entry_id order.
    queue: VecDeque<u32>,
    /// Streams that are open and haven't had FileDone sent yet.
    streaming: BTreeSet<u32>,
    /// FileResult for each entry that has one.
    results: BTreeMap<u32, Option<FileFailure>>,
}

impl SenderSession {
    /// Starts a session that will send `offer`. The offer is validated with
    /// the same rules the receiver uses, so a bad offer is caught here.
    pub fn new(config: SessionConfig, offer: Offer, now: Instant) -> Result<Self, OfferError> {
        let offer = validate_offer(offer)?;
        let mut core = Core::new(config);
        let hello = core.hello();
        core.send(hello);
        core.deadline = Some(now + HELLO_TIMEOUT);
        Ok(Self {
            core,
            offer,
            state: State::AwaitingHello,
            queue: VecDeque::new(),
            streaming: BTreeSet::new(),
            results: BTreeMap::new(),
        })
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

    pub fn transfer_id(&self) -> &TransferId {
        self.offer.transfer_id()
    }

    pub fn offer(&self) -> &ValidatedOffer {
        &self.offer
    }

    /// Handles one decoded control message from the receiver.
    pub fn handle_message(&mut self, envelope: Envelope, now: Instant) {
        if self.core.finished || self.core.closed {
            return;
        }
        let Some(message) = envelope.message else {
            // A message type from a newer protocol version. Ignored after
            // Hello so newer optional messages don't break older peers.
            if self.core.peer.is_none() {
                self.violation("unknown message before Hello");
            }
            return;
        };

        match (self.state, message) {
            (State::AwaitingHello, Message::Hello(hello)) => {
                self.core.connected(hello);
                let offer = self.offer.to_proto();
                self.core.send(Message::Offer(offer));
                self.state = State::AwaitingResponse;
                self.core.deadline = Some(now + OFFER_RESPONSE_TIMEOUT);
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
            (State::AwaitingResponse, Message::OfferResponse(response)) => {
                self.on_offer_response(response);
            }
            (State::Transferring, Message::FileResult(result)) => self.on_file_result(result),
            (State::Transferring, Message::TransferResult(result)) => {
                self.on_transfer_result(result);
            }
            (_, other) => self.violation(&format!("unexpected {}", message_name(&other))),
        }
    }

    /// The control stream carried something that couldn't be decoded, e.g.
    /// a frame over the size limit (§5.1). Closes with PROTOCOL_ERROR.
    pub fn malformed_message(&mut self, reason: &str, _now: Instant) {
        if !self.core.finished && !self.core.closed {
            self.violation(reason);
        }
    }

    /// Reports that a file stream ended: all bytes were written and the
    /// stream finished (`Ok` with the BLAKE3 hash), or reading the file
    /// failed (`Err`). Calls for streams that were already stopped are
    /// ignored.
    pub fn file_stream_finished(
        &mut self,
        entry_id: u32,
        result: Result<[u8; 32], FileFailure>,
        _now: Instant,
    ) {
        if self.core.finished || !self.streaming.remove(&entry_id) {
            return;
        }
        let done = match result {
            Ok(hash) => FileDone {
                entry_id,
                blake3: hash.to_vec(),
                error: FileFailure::to_wire(None),
            },
            Err(failure) => {
                self.core.push(Action::StopFileStream {
                    entry_id,
                    code: failure.stream_code(),
                });
                FileDone {
                    entry_id,
                    blake3: Vec::new(),
                    error: FileFailure::to_wire(Some(failure)),
                }
            }
        };
        self.core.send(Message::FileDone(done));
        self.open_streams();
    }

    /// Cancels the transfer: sends Cancel and closes with CANCELLED (§6.6).
    pub fn cancel(&mut self, reason: CancelReason, _now: Instant) -> Result<(), UsageError> {
        if self.core.finished || self.core.closed {
            return Err(UsageError::Finished);
        }
        self.core.send(Message::Cancel(Cancel {
            transfer_id: self.offer.transfer_id().to_vec(),
            reason: reason as i32,
        }));
        self.stop_all_streams();
        self.core.close(CloseCode::Cancelled);
        self.state = State::Done;
        self.core.finish(Outcome::Cancelled {
            by: Side::Local,
            reason,
        });
        Ok(())
    }

    /// Starts comparing verification codes before trusting the receiver.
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
        if matches!(self.state, State::AwaitingHello | State::AwaitingResponse) {
            self.core.close(CloseCode::Timeout);
            self.state = State::Done;
            self.core.finish(Outcome::TimedOut);
        }
    }

    /// The connection closed, for any reason. No further actions follow
    /// except `Finished`, if the session hadn't finished yet.
    pub fn connection_lost(&mut self, _now: Instant) {
        self.core.closed = true;
        self.core.deadline = None;
        if !self.core.finished {
            self.state = State::Done;
            self.core.finish(Outcome::ConnectionLost);
        }
    }

    fn on_offer_response(&mut self, response: OfferResponse) {
        if response.transfer_id != self.offer.transfer_id() {
            return self.violation("OfferResponse for another transfer");
        }
        match OfferStatus::try_from(response.status) {
            Ok(OfferStatus::Accepted) => {
                self.state = State::Transferring;
                self.core.deadline = None;
                self.core.event(SessionEvent::OfferAccepted);
                let mut data_entries: Vec<u32> = self
                    .offer
                    .entries()
                    .iter()
                    .filter(|e| has_data(e))
                    .map(|e| e.entry_id)
                    .collect();
                data_entries.sort_unstable();
                self.queue = data_entries.into();
                self.open_streams();
            }
            Ok(OfferStatus::Unspecified) => self.violation("OfferResponse without a status"),
            status => {
                // Statuses from newer versions count as a plain decline.
                let status = status.unwrap_or(OfferStatus::Declined);
                let reason = DeclineReason::try_from(response.reason).unwrap_or_default();
                self.core.close(CloseCode::Ok);
                self.state = State::Done;
                self.core.finish(Outcome::Declined { status, reason });
            }
        }
    }

    fn on_file_result(&mut self, result: FileResult) {
        let entry_id = result.entry_id;
        let Some(entry) = self.offer.entry(entry_id) else {
            return self.violation("FileResult for an unknown entry");
        };
        if self.results.contains_key(&entry_id) {
            return self.violation("second FileResult for an entry");
        }
        let failure = FileFailure::from_wire(result.error);

        if has_data(entry) {
            let queued = self.queue.iter().position(|&id| id == entry_id);
            let streaming = self.streaming.contains(&entry_id);
            if (queued.is_some() || streaming) && failure.is_none() {
                return self.violation("FileResult success before FileDone");
            }
            if let Some(position) = queued {
                // The receiver gave up on the file before we started it.
                self.queue.remove(position);
            }
            if streaming {
                // The receiver failed while we were still sending.
                self.streaming.remove(&entry_id);
                self.core.push(Action::StopFileStream {
                    entry_id,
                    code: StreamCode::FileCancelled,
                });
                self.open_streams();
            }
        }

        self.results.insert(entry_id, failure);
        self.core
            .event(SessionEvent::FileFinished { entry_id, failure });
    }

    fn on_transfer_result(&mut self, result: TransferResult) {
        if result.transfer_id != self.offer.transfer_id() {
            return self.violation("TransferResult for another transfer");
        }
        if self.results.len() != self.offer.total_count() {
            return self.violation("TransferResult before every FileResult");
        }
        let failed = self.results.values().filter(|f| f.is_some()).count() as u32;
        let succeeded = self.results.len() as u32 - failed;
        if result.succeeded != succeeded || result.failed != failed {
            return self.violation("TransferResult counts don't match the FileResults");
        }
        self.core.close(CloseCode::Ok);
        self.state = State::Done;
        self.core.finish(Outcome::Completed { succeeded, failed });
    }

    fn peer_cancelled(&mut self, cancel: Cancel) {
        // The receiver may cancel before it has seen the Offer, in which
        // case it doesn't know the transfer ID and sends it empty.
        if !cancel.transfer_id.is_empty() && cancel.transfer_id != self.offer.transfer_id() {
            return self.violation("Cancel for another transfer");
        }
        let reason = CancelReason::try_from(cancel.reason).unwrap_or_default();
        self.stop_all_streams();
        self.core.close(CloseCode::Cancelled);
        self.state = State::Done;
        self.core.finish(Outcome::Cancelled {
            by: Side::Peer,
            reason,
        });
    }

    fn open_streams(&mut self) {
        while self.streaming.len() < MAX_CONCURRENT_FILE_STREAMS {
            let Some(entry_id) = self.queue.pop_front() else {
                break;
            };
            self.streaming.insert(entry_id);
            self.core.push(Action::OpenFileStream {
                entry_id,
                header: FileHeader {
                    transfer_id: self.offer.transfer_id().to_vec(),
                    entry_id,
                    offset: 0,
                },
            });
        }
    }

    fn stop_all_streams(&mut self) {
        for entry_id in std::mem::take(&mut self.streaming) {
            self.core.push(Action::StopFileStream {
                entry_id,
                code: StreamCode::FileCancelled,
            });
        }
        self.queue.clear();
    }

    fn violation(&mut self, reason: &str) {
        self.stop_all_streams();
        self.core.close(CloseCode::ProtocolError);
        self.state = State::Done;
        self.core
            .finish(Outcome::ProtocolViolation(reason.to_owned()));
    }
}
