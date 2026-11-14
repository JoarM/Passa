//! Device identity (architecture.md §3.3, protocol.md §2).
//!
//! - [`Identity`]: the device's Ed25519 key pair and its self-signed
//!   certificate. The key is created on first launch and kept in a
//!   [`SecretStore`].
//! - [`Fingerprint`]: SHA-256 of the public key's SubjectPublicKeyInfo, the
//!   device's permanent identity, with its display formats.
//! - [`SecretStore`]: the platform interface that keeps the key at rest
//!   (architecture.md §5.2), plus simple stores for tests and development.

mod fingerprint;
mod identity;
mod secret_store;

pub use fingerprint::{Fingerprint, ParseDeviceIdError, ed25519_spki_der};
pub use identity::{DEVICE_KEY_NAME, Identity, IdentityError};
pub use secret_store::{FileSecretStore, MemorySecretStore, SecretStore, SecretStoreError};
