//! File storage (architecture.md §3.4 and §5.1, protocol.md §8).
//!
//! - [`StorageProvider`]: the interface the engine uses to create, commit
//!   and discard received files. Android and iOS implement it in Kotlin and
//!   Swift; Windows and macOS use [`FsStorage`].
//! - [`FsStorage`]: writes to `<name>.passapart` files in the receive folder
//!   and moves them to their final name without ever overwriting a file.
//! - [`names`]: name fixes for file systems that can't store a name, and
//!   ` (1)` names for conflicts. Shared with the platform implementations.
//! - [`walk_paths`]: turns the files and folders a user picked into offer
//!   entries.

mod fs_storage;
pub mod names;
mod provider;
mod walk;

pub use fs_storage::FsStorage;
pub use provider::{FileHandle, OutputFile, StorageError, StorageProvider};
pub use walk::{SkipReason, Skipped, SourceEntry, SourceKind, WalkResult, walk_paths};
