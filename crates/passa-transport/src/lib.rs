//! Network transport (architecture.md §3.5, protocol.md §4).
//!
//! - [`Endpoint`]: a QUIC endpoint with mutual TLS 1.3 that accepts only
//!   Ed25519 certificates (§2.3). It listens for incoming connections and
//!   connects to devices, trying all their addresses at once (§4.1).
//! - [`spawn_sender`] and [`spawn_receiver`]: the connection driver that
//!   runs a `passa-protocol` session over a connection, moves file bytes
//!   with BLAKE3 hashing, and reports [`SessionEvent`]s.
//!
//! This is the only crate that depends on QUIC.
//!
//! [`SessionEvent`]: passa_protocol::session::SessionEvent

mod driver;
mod endpoint;
mod tls;

use std::fmt;
use std::io;

pub use driver::{SendRequest, Source, TransferHandle, spawn_receiver, spawn_sender};
pub use endpoint::{BindOptions, ConnectError, Endpoint, Incoming, PeerConnection};
pub use tls::peer_fingerprint;

/// Setting up the endpoint or a connection failed.
#[derive(Debug)]
pub enum TransportError {
    /// The UDP socket couldn't be opened.
    Bind(io::Error),
    /// The TLS configuration couldn't be built.
    Tls(String),
    /// An incoming handshake failed or timed out.
    Handshake(String),
}

impl fmt::Display for TransportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bind(e) => write!(f, "couldn't open the UDP socket: {e}"),
            Self::Tls(e) => write!(f, "TLS setup failed: {e}"),
            Self::Handshake(e) => write!(f, "handshake failed: {e}"),
        }
    }
}

impl std::error::Error for TransportError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Bind(e) => Some(e),
            _ => None,
        }
    }
}
