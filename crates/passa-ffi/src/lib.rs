//! The UniFFI surface (architecture.md §3.8 and §4).
//!
//! The only crate the platform apps link to. It will hold the `PassaCore`
//! object, commands, records, events and the platform interfaces
//! (`EventListener`, `StorageProvider`, `SecretStore`).

uniffi::setup_scaffolding!();

/// Version of the core library, so each platform can check it loaded the
/// library it was built against.
#[uniffi::export]
pub fn core_version() -> String {
    passa_core::VERSION.to_owned()
}
