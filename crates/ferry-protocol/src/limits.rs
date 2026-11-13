//! Protocol constants from protocol.md.
//!
//! Several of these are estimates that still need testing on real devices and
//! networks (see roadmap.md "Check the estimated numbers through testing").

use std::time::Duration;

/// ALPN identifier for protocol major version 1 (§4.1).
pub const ALPN: &[u8] = b"ferry/1";

/// Minor protocol version this implementation speaks (§6.1).
pub const PROTOCOL_MINOR_VERSION: u32 = 0;

/// Default QUIC port (§4.1).
pub const DEFAULT_QUIC_PORT: u16 = 47470;

/// mDNS service type (§3.1).
pub const MDNS_SERVICE_TYPE: &str = "_ferry._udp.local.";

/// UDP announcement multicast group, port and magic prefix (§3.2).
pub const ANNOUNCE_MULTICAST_GROUP: [u8; 4] = [239, 255, 70, 70];
pub const ANNOUNCE_PORT: u16 = 47471;
pub const ANNOUNCE_MAGIC: &[u8; 4] = b"FRY1";
/// Announcements larger than this are ignored (§3.2).
pub const ANNOUNCE_MAX_SIZE: usize = 1_200;
pub const ANNOUNCE_INTERVAL: Duration = Duration::from_secs(30);
pub const ANNOUNCE_EXPIRY: Duration = Duration::from_secs(90);

/// QUIC settings (§4.1, §4.2).
pub const QUIC_IDLE_TIMEOUT: Duration = Duration::from_secs(30);
pub const QUIC_KEEP_ALIVE: Duration = Duration::from_secs(10);
pub const QUIC_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);

/// Largest encoded control message or file header (§5.1).
pub const MAX_MESSAGE_SIZE: usize = 16 * 1024 * 1024;

/// Session timeouts (§6.1, §6.3).
pub const HELLO_TIMEOUT: Duration = Duration::from_secs(10);
pub const USER_PROMPT_TIMEOUT: Duration = Duration::from_secs(120);

/// How many file streams a sender keeps open at once (§6.4).
pub const MAX_CONCURRENT_FILE_STREAMS: usize = 4;

/// Offers per minute accepted from unknown senders (§11).
pub const UNKNOWN_SENDER_OFFERS_PER_MINUTE: u32 = 3;

/// Temporary file extension for incoming files (§6.4).
pub const PARTIAL_FILE_EXTENSION: &str = "ferrypart";
