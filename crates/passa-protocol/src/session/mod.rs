//! Session state machines (protocol.md §6 and §7.3).
//!
//! A session handles one connection from one side. It never does I/O. The
//! connection driver (in `passa-transport`):
//!
//! 1. creates a session once the TLS handshake gives it the peer fingerprint;
//! 2. passes in everything that happens: decoded control messages, file
//!    stream events, storage results, user decisions and timeouts;
//! 3. after every input, drains [`Action`]s with `poll_action` and carries
//!    them out in order;
//! 4. calls `handle_timeout` when the instant from `poll_timeout` is reached.
//!
//! Every input takes the current time, so tests can control time completely.

mod receiver;
mod sender;

use std::collections::VecDeque;
use std::time::Instant;

pub use receiver::{Decision, ReceiverSession, StreamRejection};
pub use sender::SenderSession;

use crate::codes::{CloseCode, FileFailure, StreamCode};
use crate::limits::{LINGER_TIMEOUT, PROTOCOL_MINOR_VERSION};
use crate::offer::{OfferError, ValidatedOffer};
use crate::proto::{
    CancelReason, DeclineReason, DeviceType, Envelope, FileHeader, Hello, OfferStatus,
    TrustConfirm, TrustRequest, envelope::Message,
};
use crate::verification::{Fingerprint, verification_code};

/// Information about this device, sent in Hello.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalInfo {
    pub device_name: String,
    pub device_type: DeviceType,
    /// "windows", "macos", "android", "ios" or "linux".
    pub os: String,
    pub app_version: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionConfig {
    pub local: LocalInfo,
    pub local_fingerprint: Fingerprint,
    /// Taken from the peer's certificate during the TLS handshake.
    pub peer_fingerprint: Fingerprint,
}

/// What the peer said about itself in Hello.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerInfo {
    pub device_name: String,
    pub device_type: DeviceType,
    pub os: String,
    pub app_version: String,
    /// The minor version both sides use: the lower of the two (§6.1).
    pub protocol_version: u32,
    /// Optional features both sides support. Empty in v1.0.
    pub capabilities: Vec<String>,
}

/// Which side of the connection did something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Local,
    Peer,
}

/// Something the driver must do, in the order returned.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// Write this message to the control stream.
    Send(Envelope),
    /// Sender: open a file stream, write `header` (framed), then the file's
    /// bytes, hashing them with BLAKE3. Report the end with
    /// `SenderSession::file_stream_finished`.
    OpenFileStream { entry_id: u32, header: FileHeader },
    /// Stop a file stream with this reset code (sender: reset the send side;
    /// receiver: stop reading). Ignore it if the stream already ended.
    StopFileStream { entry_id: u32, code: StreamCode },
    /// Receiver: create a directory or an empty file from the offer, then
    /// report with `ReceiverSession::entry_created`.
    CreateEntry { entry_id: u32 },
    /// Receiver: the file is verified. Move its temporary file to the final
    /// name, then report with `ReceiverSession::file_committed`.
    CommitFile { entry_id: u32 },
    /// Receiver: delete the file's temporary file, if there is one.
    DiscardFile { entry_id: u32 },
    /// Close the connection with this code. No more actions follow, except
    /// that `Finished` may come right after.
    Close(CloseCode),
    /// Tell the engine or UI.
    Event(SessionEvent),
}

#[derive(Debug, Clone, PartialEq)]
pub enum SessionEvent {
    /// The Hello exchange finished.
    Connected(PeerInfo),
    /// Receiver: a valid offer arrived. Answer with `ReceiverSession::respond`.
    OfferReceived(ValidatedOffer),
    /// Sender: the receiver accepted; file streams are starting.
    OfferAccepted,
    /// One entry finished, successfully or not.
    FileFinished {
        entry_id: u32,
        failure: Option<FileFailure>,
    },
    /// Verification codes are being compared (§7.3). Show `code`. If
    /// `requested_by` is `Local`, ask the user whether the codes match and
    /// call `confirm_verification`.
    VerificationStarted { code: String, requested_by: Side },
    /// The requesting side's user compared the codes. When `confirmed_by` is
    /// `Local` and `matched` is true, mark the peer as trusted.
    VerificationFinished { matched: bool, confirmed_by: Side },
    /// The session is over. Always the last event.
    Finished(Outcome),
}

/// How a session ended.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// Every entry has a result. Some may have failed.
    Completed {
        succeeded: u32,
        failed: u32,
    },
    /// The receiver declined the offer (or it timed out).
    Declined {
        status: OfferStatus,
        reason: DeclineReason,
    },
    /// Receiver: the offer broke a rule and was answered with INVALID_OFFER.
    InvalidOffer(OfferError),
    Cancelled {
        by: Side,
        reason: CancelReason,
    },
    /// The peer didn't send an expected message in time.
    TimedOut,
    /// The peer broke the protocol. The connection was closed with
    /// PROTOCOL_ERROR.
    ProtocolViolation(String),
    /// The connection closed before the session finished.
    ConnectionLost,
}

/// A method was called at the wrong time. This is a bug in the caller, not
/// something the peer did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsageError {
    /// The session already finished.
    Finished,
    /// The Hello exchange hasn't finished yet.
    NotConnected,
    /// The method doesn't apply in the current state.
    WrongState,
    /// `confirm_verification` without a local verification request.
    NoVerificationPending,
}

impl std::fmt::Display for UsageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Finished => "the session has finished",
            Self::NotConnected => "the Hello exchange hasn't finished",
            Self::WrongState => "not allowed in the current state",
            Self::NoVerificationPending => "no local verification request is pending",
        })
    }
}

impl std::error::Error for UsageError {}

/// State and helpers shared by both sides.
#[derive(Debug)]
struct Core {
    config: SessionConfig,
    actions: VecDeque<Action>,
    deadline: Option<Instant>,
    peer: Option<PeerInfo>,
    finished: bool,
    closed: bool,
    /// Waiting for the peer to close after our last message.
    lingering: bool,
    local_verification: bool,
    peer_verification: bool,
}

impl Core {
    fn new(config: SessionConfig) -> Self {
        Self {
            config,
            actions: VecDeque::new(),
            deadline: None,
            peer: None,
            finished: false,
            closed: false,
            lingering: false,
            local_verification: false,
            peer_verification: false,
        }
    }

    fn push(&mut self, action: Action) {
        self.actions.push_back(action);
    }

    fn send(&mut self, message: Message) {
        self.push(Action::Send(Envelope {
            message: Some(message),
        }));
    }

    fn event(&mut self, event: SessionEvent) {
        self.push(Action::Event(event));
    }

    fn hello(&self) -> Message {
        let local = &self.config.local;
        Message::Hello(Hello {
            protocol_version: PROTOCOL_MINOR_VERSION,
            device_name: local.device_name.clone(),
            device_type: local.device_type as i32,
            os: local.os.clone(),
            app_version: local.app_version.clone(),
            capabilities: Vec::new(),
        })
    }

    // While our minor version is 0, `min` always returns 0; it matters once
    // the version is raised.
    #[allow(clippy::unnecessary_min_or_max)]
    fn connected(&mut self, hello: Hello) {
        let peer = PeerInfo {
            device_type: DeviceType::try_from(hello.device_type).unwrap_or_default(),
            device_name: hello.device_name,
            os: hello.os,
            app_version: hello.app_version,
            protocol_version: hello.protocol_version.min(PROTOCOL_MINOR_VERSION),
            // v1.0 supports no optional features, so the shared set is empty.
            capabilities: Vec::new(),
        };
        self.peer = Some(peer.clone());
        self.event(SessionEvent::Connected(peer));
    }

    fn close(&mut self, code: CloseCode) {
        if !self.closed {
            self.closed = true;
            self.push(Action::Close(code));
        }
        self.deadline = None;
        self.lingering = false;
    }

    /// Emits `Finished`. Callers emit cleanup actions and `Close` first.
    fn finish(&mut self, outcome: Outcome) {
        debug_assert!(!self.finished, "session finished twice");
        self.finished = true;
        self.event(SessionEvent::Finished(outcome));
    }

    /// Finishes without closing, giving the peer time to read our last
    /// message and close the connection itself.
    fn finish_and_linger(&mut self, outcome: Outcome, now: Instant) {
        self.finish(outcome);
        self.lingering = true;
        self.deadline = Some(now + LINGER_TIMEOUT);
    }

    /// Handles TrustRequest and TrustConfirm. Returns a violation message if
    /// the peer sent them out of order.
    fn handle_trust(&mut self, message: Message) -> Result<(), String> {
        match message {
            Message::TrustRequest(TrustRequest {}) => {
                if self.peer_verification {
                    return Err("TrustRequest while one is already pending".into());
                }
                self.peer_verification = true;
                let code = self.code();
                self.event(SessionEvent::VerificationStarted {
                    code,
                    requested_by: Side::Peer,
                });
                Ok(())
            }
            Message::TrustConfirm(TrustConfirm { matched }) => {
                if !self.peer_verification {
                    return Err("TrustConfirm without a TrustRequest".into());
                }
                self.peer_verification = false;
                self.event(SessionEvent::VerificationFinished {
                    matched,
                    confirmed_by: Side::Peer,
                });
                Ok(())
            }
            _ => unreachable!("only called for trust messages"),
        }
    }

    fn request_verification(&mut self) -> Result<(), UsageError> {
        self.check_connected()?;
        if self.local_verification {
            return Err(UsageError::WrongState);
        }
        self.local_verification = true;
        self.send(Message::TrustRequest(TrustRequest {}));
        let code = self.code();
        self.event(SessionEvent::VerificationStarted {
            code,
            requested_by: Side::Local,
        });
        Ok(())
    }

    fn confirm_verification(&mut self, matched: bool) -> Result<(), UsageError> {
        self.check_connected()?;
        if !self.local_verification {
            return Err(UsageError::NoVerificationPending);
        }
        self.local_verification = false;
        self.send(Message::TrustConfirm(TrustConfirm { matched }));
        self.event(SessionEvent::VerificationFinished {
            matched,
            confirmed_by: Side::Local,
        });
        Ok(())
    }

    fn check_connected(&self) -> Result<(), UsageError> {
        if self.finished || self.closed {
            Err(UsageError::Finished)
        } else if self.peer.is_none() {
            Err(UsageError::NotConnected)
        } else {
            Ok(())
        }
    }

    fn code(&self) -> String {
        verification_code(
            &self.config.local_fingerprint,
            &self.config.peer_fingerprint,
        )
    }

    /// Returns true if the linger deadline passed and the connection was
    /// closed.
    fn linger_expired(&mut self, now: Instant) -> bool {
        if self.lingering && self.deadline.is_some_and(|d| now >= d) {
            self.close(CloseCode::Ok);
            return true;
        }
        false
    }

    fn deadline_passed(&self, now: Instant) -> bool {
        self.deadline.is_some_and(|d| now >= d)
    }
}

/// Short name of a message, for violation messages.
fn message_name(message: &Message) -> &'static str {
    match message {
        Message::Hello(_) => "Hello",
        Message::Offer(_) => "Offer",
        Message::OfferResponse(_) => "OfferResponse",
        Message::FileDone(_) => "FileDone",
        Message::FileResult(_) => "FileResult",
        Message::TransferResult(_) => "TransferResult",
        Message::Cancel(_) => "Cancel",
        Message::TrustRequest(_) => "TrustRequest",
        Message::TrustConfirm(_) => "TrustConfirm",
    }
}

#[cfg(test)]
mod tests;
