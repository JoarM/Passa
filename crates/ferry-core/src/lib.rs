//! The engine (architecture.md §3.7).
//!
//! Planned contents:
//! - The tokio runtime and the engine actor that owns all state: device list,
//!   active transfers, trust store and settings.
//! - The plain Rust command/event API that `ferry-ffi` and tests use.

/// Version of the core library.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
