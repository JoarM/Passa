//! Device identity (architecture.md §3.3, protocol.md §2).
//!
//! Planned contents:
//! - Ed25519 key pair generation and the self-signed certificate.
//! - Fingerprint calculation (SHA-256 of the SubjectPublicKeyInfo) and the
//!   display formats in protocol.md §2.2.
//! - Loading and saving the private key through the platform `SecretStore`.
