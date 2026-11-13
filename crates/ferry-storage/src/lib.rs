//! File storage (architecture.md §3.4 and §5.1, protocol.md §8).
//!
//! Planned contents:
//! - The `StorageProvider` interface that Android and iOS implement.
//! - `FsStorage`, the built-in implementation for Windows and macOS:
//!   `.ferrypart` temporary files, atomic rename, ` (1)` names on conflict and
//!   fixing names the local file system cannot store.
