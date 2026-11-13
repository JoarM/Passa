//! Network transport (architecture.md §3.5, protocol.md §4).
//!
//! Planned contents:
//! - A `quinn` endpoint with mutual TLS 1.3 that accepts only Ed25519
//!   certificates and extracts the peer fingerprint (protocol.md §2.3).
//! - The connection driver that feeds the `ferry-protocol` state machines and
//!   carries out their actions.
//! - File streams with BLAKE3 hashing and the 4-files-at-once limit.
//!
//! This is the only crate that depends on QUIC.
