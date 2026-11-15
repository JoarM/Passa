//! Types of the engine's public API (architecture.md §4).

use std::fmt;
use std::net::SocketAddr;
use std::path::PathBuf;

use passa_discovery::{MdnsConfig, UdpConfig};
use passa_transport::BindOptions;

pub use passa_identity::Fingerprint;
pub use passa_protocol::codes::FileFailure;
pub use passa_protocol::proto::{DeclineReason, DeviceType, OfferStatus};

/// A device's permanent identity: its fingerprint.
pub type DeviceId = Fingerprint;

/// 16 random bytes chosen by the sender (protocol.md §6.2).
pub type TransferId = [u8; 16];

/// Settings that come from the app, not from the user.
#[derive(Debug, Clone)]
pub struct CoreConfig {
    /// Where settings, the trust store and the crash journal are kept.
    pub data_dir: PathBuf,
    /// The name used until the user picks one.
    pub default_device_name: String,
    pub device_type: DeviceType,
    /// "windows", "macos", "android", "ios" or "linux".
    pub os: String,
    pub app_version: String,
    pub discovery: DiscoveryMode,
    /// Where to listen. The default listens on all addresses, port 47470.
    pub bind: BindOptions,
    /// Where the built-in storage saves files until the user picks a
    /// folder. Required when no storage provider is given.
    pub default_receive_folder: Option<PathBuf>,
}

/// How devices are found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiscoveryMode {
    /// mDNS and UDP announcements with the protocol's settings.
    Network,
    /// Only devices the platform reports (iOS).
    External,
    /// Custom sources, e.g. for tests.
    Custom {
        mdns: Option<MdnsConfig>,
        udp: Option<UdpConfig>,
    },
}

/// Something to send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendItem {
    /// A file or folder path. Folders are walked. Windows, macOS.
    Path { path: PathBuf },
    /// A file the platform described. Opened through
    /// `StorageProvider::open_source`. Android, iOS.
    Handle {
        source_id: String,
        relative_path: String,
        size: u64,
        modified_unix_ms: Option<i64>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TrustState {
    Unknown,
    /// Offers are accepted automatically.
    Trusted,
    /// Offers are declined without telling the user.
    Blocked,
}

/// A device that can be sent to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub id: DeviceId,
    pub name: String,
    pub device_type: DeviceType,
    pub addresses: Vec<SocketAddr>,
    pub trust: TrustState,
}

/// This device, for display.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThisDevice {
    pub id: DeviceId,
    pub name: String,
    pub device_type: DeviceType,
    /// The QUIC port, once started.
    pub port: Option<u16>,
    pub receiving: bool,
    /// Where the built-in storage saves files. `None` with a platform
    /// storage provider.
    pub receive_folder: Option<PathBuf>,
}

/// A device in the trust store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustedDevice {
    pub id: DeviceId,
    pub name: String,
    pub trust: TrustState,
    pub since_unix_ms: i64,
    pub last_seen_unix_ms: Option<i64>,
}

/// What the receiver's prompt shows (protocol.md §6.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfferSummary {
    pub sender: DeviceId,
    pub sender_name: String,
    /// Files only: folders aren't counted, the files in them are.
    pub file_count: u64,
    pub total_size: u64,
    /// The first few top-level names, e.g. "Photos" for a folder.
    pub names: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Sending,
    Receiving,
}

/// How a transfer ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransferOutcome {
    /// Every file has a result; some may have failed. Counts files, not
    /// folders (the protocol's own counts include folders).
    Completed {
        succeeded: u32,
        failed: u32,
    },
    Declined {
        status: OfferStatus,
        reason: DeclineReason,
    },
    Cancelled {
        by_peer: bool,
    },
    Failed(TransferError),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransferError {
    /// No address answered. A firewall may be blocking UDP (§4.2).
    Unreachable,
    /// A different device answered at the address (§2.3).
    IdentityMismatch,
    /// Connecting failed, e.g. the device refused because it isn't
    /// receiving.
    ConnectFailed(String),
    /// None of the picked items could be sent.
    NothingToSend,
    /// The offer is larger than 16 MiB. Send fewer files at once.
    OfferTooLarge,
    /// Building the offer or reading a source failed.
    Storage(String),
    /// The receiver said our offer was invalid.
    InvalidOffer,
    /// The peer didn't answer in time.
    TimedOut,
    /// The peer broke the protocol.
    ProtocolViolation(String),
    ConnectionLost,
}

impl fmt::Display for TransferError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreachable => {
                f.write_str("the device didn't answer; a firewall may be blocking UDP connections")
            }
            Self::IdentityMismatch => f.write_str("a different device answered"),
            Self::ConnectFailed(e) => write!(f, "connecting failed: {e}"),
            Self::NothingToSend => f.write_str("none of the items can be sent"),
            Self::OfferTooLarge => f.write_str("too many files to send at once"),
            Self::Storage(e) => write!(f, "reading the files failed: {e}"),
            Self::InvalidOffer => f.write_str("the receiver rejected the list of files"),
            Self::TimedOut => f.write_str("the other device didn't answer in time"),
            Self::ProtocolViolation(e) => write!(f, "the other device misbehaved: {e}"),
            Self::ConnectionLost => f.write_str("the connection was lost"),
        }
    }
}

/// Everything the UI is told (architecture.md §4.3). Events arrive in
/// order on one thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    DeviceFound {
        device: Device,
    },
    /// Name, addresses or trust changed.
    DeviceUpdated {
        device: Device,
    },
    DeviceLost {
        device: DeviceId,
    },

    /// Show the prompt; answer with `respond_to_offer`.
    IncomingOffer {
        transfer: TransferId,
        offer: OfferSummary,
    },
    /// A trusted device's offer was accepted without asking.
    OfferAutoAccepted {
        transfer: TransferId,
        offer: OfferSummary,
    },
    /// The offer was answered: by the local user, the peer, or a timeout.
    OfferResolved {
        transfer: TransferId,
        accepted: bool,
        reason: Option<DeclineReason>,
    },
    /// Sending started. Items that couldn't be sent are listed.
    SendStarted {
        transfer: TransferId,
        device: DeviceId,
        /// Files only, without folders.
        file_count: u64,
        total_size: u64,
        skipped: Vec<String>,
    },

    /// At most 10 times per second per transfer.
    TransferProgress {
        transfer: TransferId,
        bytes_done: u64,
        bytes_total: u64,
        bytes_per_sec: u64,
    },
    /// One file is done, intact or not. Folders get no event.
    FileFinished {
        transfer: TransferId,
        /// The path from the offer.
        path: String,
        error: Option<FileFailure>,
    },
    TransferFinished {
        transfer: TransferId,
        direction: Direction,
        outcome: TransferOutcome,
    },

    /// Show this code. If `requested_by_peer` is false, ask the user
    /// whether it matches the other screen and call `confirm_verification`.
    VerificationCode {
        device: DeviceId,
        code: String,
        requested_by_peer: bool,
    },
    /// The codes were compared; stop showing the code.
    VerificationFinished {
        device: DeviceId,
        matched: bool,
    },
    TrustChanged {
        device: DeviceId,
        state: TrustState,
    },

    /// Something failed outside a transfer, e.g. the port is in use.
    Error {
        error: CoreError,
    },
}

/// Receives events. Must return quickly: move work to the UI thread.
pub trait EventListener: Send + Sync {
    fn on_event(&self, event: Event);
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoreError {
    InvalidArgument(String),
    UnknownDevice,
    UnknownTransfer,
    /// Trusting needs an open connection with the device: start a transfer
    /// first, or scan its QR code.
    NotConnected,
    /// The engine has stopped.
    Stopped,
    Identity(String),
    Storage(String),
    Network(String),
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidArgument(e) => write!(f, "invalid argument: {e}"),
            Self::UnknownDevice => f.write_str("unknown device"),
            Self::UnknownTransfer => f.write_str("unknown transfer"),
            Self::NotConnected => f.write_str("not connected to the device"),
            Self::Stopped => f.write_str("the engine has stopped"),
            Self::Identity(e) => write!(f, "device identity: {e}"),
            Self::Storage(e) => write!(f, "storage: {e}"),
            Self::Network(e) => write!(f, "network: {e}"),
        }
    }
}

impl std::error::Error for CoreError {}
