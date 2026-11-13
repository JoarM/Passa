//! Device discovery (architecture.md §3.6, protocol.md §3).
//!
//! Planned contents:
//! - `MdnsSource` (`_ferry._udp`), `UdpAnnounceSource` (multicast/broadcast
//!   fallback) and `ExternalSource` (peers reported by the platform, for iOS).
//! - A peer table that merges sources by device ID and expires stale devices.
