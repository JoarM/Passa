//! Protocol logic without networking (architecture.md §3.2).
//!
//! Everything in protocol.md that can be checked without a network lives
//! here. This crate never touches sockets, files, clocks or an async runtime:
//! callers pass in bytes, messages and the current time, and get back
//! actions to carry out.
//!
//! - [`framing`]: length-prefixed messages (protocol.md §5).
//! - [`path`] and [`offer`]: validation of incoming offers (§6.2, §8.1).
//! - [`session`]: the sender and receiver state machines (§6, §7.3).
//! - [`verification`]: the 6-digit verification code (§7.3).
//! - [`codes`]: connection and stream error codes (§9).
//! - [`limits`]: protocol constants.

pub mod codes;
pub mod framing;
pub mod limits;
pub mod offer;
pub mod path;
pub mod session;
pub mod verification;

pub use ferry_proto::v1 as proto;
