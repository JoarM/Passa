//! Protocol logic without networking (architecture.md §3.2).
//!
//! Everything in protocol.md that can be checked without a network lives
//! here. This crate never touches sockets, files, clocks or an async runtime.
//!
//! Planned contents:
//! - Length-prefixed framing for `Envelope` and `FileHeader` (protocol.md §5).
//! - `SenderSession` and `ReceiverSession` state machines (protocol.md §6).
//! - Offer and path validation (protocol.md §6.2 and §8.1).
//! - The verification code calculation (protocol.md §7.3).

pub mod limits;

pub use ferry_proto::v1 as proto;
