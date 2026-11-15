//! FFI-friendly records and enums (architecture.md §4), and conversions
//! from the `passa-core` types.
//!
//! Device IDs are the 52-character Base32 form of the fingerprint, and
//! transfer IDs are 32 lowercase hex characters. Both are opaque strings to
//! the platforms.

use std::fmt;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;

use passa_core as pc;
use passa_core::Fingerprint;

// ---------------------------------------------------------------------------
// IDs
// ---------------------------------------------------------------------------

pub(crate) fn device_id(fingerprint: &Fingerprint) -> String {
    fingerprint.device_id()
}

pub(crate) fn parse_device_id(id: &str) -> Result<Fingerprint, CoreError> {
    Fingerprint::parse_device_id(id).map_err(|e| CoreError::InvalidArgument {
        detail: format!("{e}: {id:?}"),
    })
}

pub(crate) fn transfer_id(id: &pc::TransferId) -> String {
    id.iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn parse_transfer_id(id: &str) -> Option<pc::TransferId> {
    if id.len() != 32 || !id.is_ascii() {
        return None;
    }
    let mut out = [0u8; 16];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&id[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

// ---------------------------------------------------------------------------
// Configuration
// ---------------------------------------------------------------------------

/// Settings that come from the app, not from the user.
#[derive(Debug, Clone, uniffi::Record)]
pub struct CoreConfig {
    /// Where settings, the trust store and the crash journal are kept.
    pub data_dir: String,
    /// The name used until the user picks one.
    pub default_device_name: String,
    pub device_type: DeviceType,
    /// "windows", "macos", "android", "ios" or "linux".
    pub os: String,
    pub app_version: String,
    pub discovery: DiscoveryMode,
    /// The IP address to listen on. `None` listens on all addresses.
    pub bind_address: Option<String>,
    /// `None` tries port 47470 and falls back to a free port. `Some(0)`
    /// always picks a free port.
    pub port: Option<u16>,
    /// Where the built-in storage saves files until the user picks a
    /// folder. Required unless a `StorageProvider` is given.
    pub default_receive_folder: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum DiscoveryMode {
    /// mDNS and UDP announcements, run by the core.
    Network,
    /// Only devices the platform reports with `report_peer` (iOS).
    External,
}

impl TryFrom<CoreConfig> for pc::CoreConfig {
    type Error = CoreError;

    fn try_from(config: CoreConfig) -> Result<Self, CoreError> {
        let ip = config
            .bind_address
            .map(|ip| {
                ip.parse::<IpAddr>()
                    .map_err(|_| CoreError::InvalidArgument {
                        detail: format!("not an IP address: {ip:?}"),
                    })
            })
            .transpose()?;
        Ok(Self {
            data_dir: PathBuf::from(config.data_dir),
            default_device_name: config.default_device_name,
            device_type: config.device_type.into(),
            os: config.os,
            app_version: config.app_version,
            discovery: match config.discovery {
                DiscoveryMode::Network => pc::DiscoveryMode::Network,
                DiscoveryMode::External => pc::DiscoveryMode::External,
            },
            bind: pc::BindOptions {
                ip,
                port: config.port,
            },
            default_receive_folder: config.default_receive_folder.map(PathBuf::from),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum DeviceType {
    Unspecified,
    Desktop,
    Laptop,
    Phone,
    Tablet,
}

impl From<DeviceType> for pc::DeviceType {
    fn from(value: DeviceType) -> Self {
        match value {
            DeviceType::Unspecified => Self::Unspecified,
            DeviceType::Desktop => Self::Desktop,
            DeviceType::Laptop => Self::Laptop,
            DeviceType::Phone => Self::Phone,
            DeviceType::Tablet => Self::Tablet,
        }
    }
}

impl From<pc::DeviceType> for DeviceType {
    fn from(value: pc::DeviceType) -> Self {
        match value {
            pc::DeviceType::Unspecified => Self::Unspecified,
            pc::DeviceType::Desktop => Self::Desktop,
            pc::DeviceType::Laptop => Self::Laptop,
            pc::DeviceType::Phone => Self::Phone,
            pc::DeviceType::Tablet => Self::Tablet,
        }
    }
}

// ---------------------------------------------------------------------------
// Devices
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum TrustState {
    Unknown,
    /// Offers are accepted automatically.
    Trusted,
    /// Offers are declined without telling the user.
    Blocked,
}

impl From<pc::TrustState> for TrustState {
    fn from(value: pc::TrustState) -> Self {
        match value {
            pc::TrustState::Unknown => Self::Unknown,
            pc::TrustState::Trusted => Self::Trusted,
            pc::TrustState::Blocked => Self::Blocked,
        }
    }
}

/// A device that can be sent to.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Device {
    pub id: String,
    /// Shown next to the name, e.g. "MFRG".
    pub short_fingerprint: String,
    pub name: String,
    pub device_type: DeviceType,
    /// "192.168.1.20:47470" or "[fe80::1%3]:47470".
    pub addresses: Vec<String>,
    pub trust: TrustState,
}

impl From<pc::Device> for Device {
    fn from(device: pc::Device) -> Self {
        Self {
            id: device_id(&device.id),
            short_fingerprint: device.id.short(),
            name: device.name,
            device_type: device.device_type.into(),
            addresses: device.addresses.iter().map(ToString::to_string).collect(),
            trust: device.trust.into(),
        }
    }
}

/// This device, for display.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ThisDevice {
    pub id: String,
    /// The full fingerprint for display, e.g. "MFRG-GZDF-MZTW-Q2LK-NNWG-23TP".
    pub fingerprint: String,
    pub short_fingerprint: String,
    pub name: String,
    pub device_type: DeviceType,
    /// The QUIC port, once started.
    pub port: Option<u16>,
    pub receiving: bool,
    /// Where the built-in storage saves files. `None` with a platform
    /// `StorageProvider`.
    pub receive_folder: Option<String>,
}

impl From<pc::ThisDevice> for ThisDevice {
    fn from(device: pc::ThisDevice) -> Self {
        Self {
            id: device_id(&device.id),
            fingerprint: device.id.display(),
            short_fingerprint: device.id.short(),
            name: device.name,
            device_type: device.device_type.into(),
            port: device.port,
            receiving: device.receiving,
            receive_folder: device
                .receive_folder
                .map(|p| p.to_string_lossy().into_owned()),
        }
    }
}

/// A device in the trust store.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TrustedDevice {
    pub id: String,
    pub short_fingerprint: String,
    pub name: String,
    pub trust: TrustState,
    pub since_unix_ms: i64,
    pub last_seen_unix_ms: Option<i64>,
}

impl From<pc::TrustedDevice> for TrustedDevice {
    fn from(device: pc::TrustedDevice) -> Self {
        Self {
            id: device_id(&device.id),
            short_fingerprint: device.id.short(),
            name: device.name,
            trust: device.trust.into(),
            since_unix_ms: device.since_unix_ms,
            last_seen_unix_ms: device.last_seen_unix_ms,
        }
    }
}

/// A device found by the platform's own discovery (iOS).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ExternalPeer {
    pub device_id: String,
    pub name: String,
    pub device_type: DeviceType,
    /// Socket addresses, e.g. "192.168.1.20:47470".
    pub addresses: Vec<String>,
}

impl TryFrom<ExternalPeer> for pc::ExternalPeer {
    type Error = CoreError;

    fn try_from(peer: ExternalPeer) -> Result<Self, CoreError> {
        let addresses = peer
            .addresses
            .iter()
            .map(|a| {
                a.parse::<SocketAddr>()
                    .map_err(|_| CoreError::InvalidArgument {
                        detail: format!("not a socket address: {a:?}"),
                    })
            })
            .collect::<Result<_, _>>()?;
        Ok(Self {
            device_id: parse_device_id(&peer.device_id)?,
            name: peer.name,
            device_type: peer.device_type.into(),
            addresses,
        })
    }
}

// ---------------------------------------------------------------------------
// Transfers
// ---------------------------------------------------------------------------

/// Something to send (architecture.md §4.2).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum SendItem {
    /// A file or folder path. Folders are walked. Windows, macOS.
    Path { path: String },
    /// A file the platform described. Opened through
    /// `StorageProvider::open_source` when its turn comes. Android, iOS.
    Handle {
        source_id: String,
        relative_path: String,
        size: u64,
        modified_unix_ms: Option<i64>,
    },
}

impl From<SendItem> for pc::SendItem {
    fn from(item: SendItem) -> Self {
        match item {
            SendItem::Path { path } => Self::Path {
                path: PathBuf::from(path),
            },
            SendItem::Handle {
                source_id,
                relative_path,
                size,
                modified_unix_ms,
            } => Self::Handle {
                source_id,
                relative_path,
                size,
                modified_unix_ms,
            },
        }
    }
}

/// What the receiver's prompt shows (protocol.md §6.3).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct OfferSummary {
    pub sender: String,
    pub sender_short_fingerprint: String,
    pub sender_name: String,
    /// Files only: folders aren't counted, the files in them are.
    pub file_count: u64,
    pub total_size: u64,
    /// The first few top-level names, e.g. "Photos" for a folder.
    pub names: Vec<String>,
}

impl From<pc::OfferSummary> for OfferSummary {
    fn from(offer: pc::OfferSummary) -> Self {
        Self {
            sender: device_id(&offer.sender),
            sender_short_fingerprint: offer.sender.short(),
            sender_name: offer.sender_name,
            file_count: offer.file_count,
            total_size: offer.total_size,
            names: offer.names,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Direction {
    Sending,
    Receiving,
}

impl From<pc::Direction> for Direction {
    fn from(value: pc::Direction) -> Self {
        match value {
            pc::Direction::Sending => Self::Sending,
            pc::Direction::Receiving => Self::Receiving,
        }
    }
}

/// The receiver's answer to an offer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum OfferStatus {
    Unspecified,
    Accepted,
    Declined,
    Busy,
    InsufficientSpace,
    InvalidOffer,
}

impl From<pc::OfferStatus> for OfferStatus {
    fn from(value: pc::OfferStatus) -> Self {
        match value {
            pc::OfferStatus::Unspecified => Self::Unspecified,
            pc::OfferStatus::Accepted => Self::Accepted,
            pc::OfferStatus::Declined => Self::Declined,
            pc::OfferStatus::Busy => Self::Busy,
            pc::OfferStatus::InsufficientSpace => Self::InsufficientSpace,
            pc::OfferStatus::InvalidOffer => Self::InvalidOffer,
        }
    }
}

/// Why an offer was declined.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum DeclineReason {
    Unspecified,
    User,
    Timeout,
    Blocked,
    RateLimited,
}

impl From<pc::DeclineReason> for DeclineReason {
    fn from(value: pc::DeclineReason) -> Self {
        match value {
            pc::DeclineReason::Unspecified => Self::Unspecified,
            pc::DeclineReason::User => Self::User,
            pc::DeclineReason::Timeout => Self::Timeout,
            pc::DeclineReason::Blocked => Self::Blocked,
            pc::DeclineReason::RateLimited => Self::RateLimited,
        }
    }
}

/// Why one file failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FileFailure {
    HashMismatch,
    SizeMismatch,
    WriteFailed,
    SourceChanged,
    ReadFailed,
    /// A failure code from a newer protocol version.
    Unknown {
        code: i32,
    },
}

impl From<pc::FileFailure> for FileFailure {
    fn from(value: pc::FileFailure) -> Self {
        match value {
            pc::FileFailure::HashMismatch => Self::HashMismatch,
            pc::FileFailure::SizeMismatch => Self::SizeMismatch,
            pc::FileFailure::WriteFailed => Self::WriteFailed,
            pc::FileFailure::SourceChanged => Self::SourceChanged,
            pc::FileFailure::ReadFailed => Self::ReadFailed,
            pc::FileFailure::Unknown(code) => Self::Unknown { code },
        }
    }
}

/// How a transfer ended.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum TransferOutcome {
    /// Every file has a result; some may have failed. Counts files, not
    /// folders. (Not `succeeded` and
    /// `failed`: C# can't have a field named like a sibling variant.)
    Completed {
        files_succeeded: u32,
        files_failed: u32,
    },
    Declined {
        status: OfferStatus,
        reason: DeclineReason,
    },
    Cancelled {
        by_peer: bool,
    },
    Failed {
        error: TransferError,
    },
}

impl From<pc::TransferOutcome> for TransferOutcome {
    fn from(value: pc::TransferOutcome) -> Self {
        match value {
            pc::TransferOutcome::Completed { succeeded, failed } => Self::Completed {
                files_succeeded: succeeded,
                files_failed: failed,
            },
            pc::TransferOutcome::Declined { status, reason } => Self::Declined {
                status: status.into(),
                reason: reason.into(),
            },
            pc::TransferOutcome::Cancelled { by_peer } => Self::Cancelled { by_peer },
            pc::TransferOutcome::Failed(error) => Self::Failed {
                error: error.into(),
            },
        }
    }
}

/// Why a transfer failed. `transfer_error_message` gives an English
/// description.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum TransferError {
    /// No address answered. A firewall may be blocking UDP.
    Unreachable,
    /// A different device answered at the address.
    IdentityMismatch,
    /// Connecting failed, e.g. the device isn't receiving.
    ConnectFailed {
        detail: String,
    },
    /// None of the picked items could be sent.
    NothingToSend,
    /// The offer is larger than 16 MiB. Send fewer files at once.
    OfferTooLarge,
    /// Building the offer or reading a source failed.
    Storage {
        detail: String,
    },
    /// The receiver said our offer was invalid.
    InvalidOffer,
    /// The peer didn't answer in time.
    TimedOut,
    /// The peer broke the protocol.
    ProtocolViolation {
        detail: String,
    },
    ConnectionLost,
}

impl From<pc::TransferError> for TransferError {
    fn from(value: pc::TransferError) -> Self {
        use pc::TransferError as E;
        match value {
            E::Unreachable => Self::Unreachable,
            E::IdentityMismatch => Self::IdentityMismatch,
            E::ConnectFailed(detail) => Self::ConnectFailed { detail },
            E::NothingToSend => Self::NothingToSend,
            E::OfferTooLarge => Self::OfferTooLarge,
            E::Storage(detail) => Self::Storage { detail },
            E::InvalidOffer => Self::InvalidOffer,
            E::TimedOut => Self::TimedOut,
            E::ProtocolViolation(detail) => Self::ProtocolViolation { detail },
            E::ConnectionLost => Self::ConnectionLost,
        }
    }
}

impl From<TransferError> for pc::TransferError {
    fn from(value: TransferError) -> Self {
        use TransferError as E;
        match value {
            E::Unreachable => Self::Unreachable,
            E::IdentityMismatch => Self::IdentityMismatch,
            E::ConnectFailed { detail } => Self::ConnectFailed(detail),
            E::NothingToSend => Self::NothingToSend,
            E::OfferTooLarge => Self::OfferTooLarge,
            E::Storage { detail } => Self::Storage(detail),
            E::InvalidOffer => Self::InvalidOffer,
            E::TimedOut => Self::TimedOut,
            E::ProtocolViolation { detail } => Self::ProtocolViolation(detail),
            E::ConnectionLost => Self::ConnectionLost,
        }
    }
}

// ---------------------------------------------------------------------------
// Events
// ---------------------------------------------------------------------------

/// Everything the UI is told (architecture.md §4.3). Events arrive in order
/// on one thread.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum Event {
    DeviceFound {
        device: Device,
    },
    /// Name, addresses or trust changed.
    DeviceUpdated {
        device: Device,
    },
    DeviceLost {
        device: String,
    },

    /// Show the prompt; answer with `respond_to_offer`.
    IncomingOffer {
        transfer: String,
        offer: OfferSummary,
    },
    /// A trusted device's offer was accepted without asking.
    OfferAutoAccepted {
        transfer: String,
        offer: OfferSummary,
    },
    /// The offer was answered: by the local user, the peer, or a timeout.
    OfferResolved {
        transfer: String,
        accepted: bool,
        reason: Option<DeclineReason>,
    },
    /// Sending started. Items that couldn't be sent are listed.
    SendStarted {
        transfer: String,
        device: String,
        /// Files only, without folders.
        file_count: u64,
        total_size: u64,
        skipped: Vec<String>,
    },

    /// At most 10 times per second per transfer.
    TransferProgress {
        transfer: String,
        bytes_done: u64,
        bytes_total: u64,
        bytes_per_sec: u64,
    },
    /// One file is done, intact or not. Folders get no event.
    FileFinished {
        transfer: String,
        /// The path from the offer.
        path: String,
        /// `None` if the file arrived intact. (Not `error`, which C# can't
        /// have alongside the `Error` variant.)
        failure: Option<FileFailure>,
    },
    TransferFinished {
        transfer: String,
        direction: Direction,
        outcome: TransferOutcome,
    },

    /// Show this code. If `requested_by_peer` is false, ask the user whether
    /// it matches the other screen and call `confirm_verification`.
    VerificationCode {
        device: String,
        code: String,
        requested_by_peer: bool,
    },
    /// The codes were compared; stop showing the code.
    VerificationFinished {
        device: String,
        matched: bool,
    },
    TrustChanged {
        device: String,
        state: TrustState,
    },

    /// Something failed outside a transfer, e.g. the port is in use.
    Error {
        kind: ErrorKind,
        message: String,
    },
}

impl From<pc::Event> for Event {
    fn from(event: pc::Event) -> Self {
        use pc::Event as E;
        match event {
            E::DeviceFound { device } => Self::DeviceFound {
                device: device.into(),
            },
            E::DeviceUpdated { device } => Self::DeviceUpdated {
                device: device.into(),
            },
            E::DeviceLost { device } => Self::DeviceLost {
                device: device_id(&device),
            },
            E::IncomingOffer { transfer, offer } => Self::IncomingOffer {
                transfer: transfer_id(&transfer),
                offer: offer.into(),
            },
            E::OfferAutoAccepted { transfer, offer } => Self::OfferAutoAccepted {
                transfer: transfer_id(&transfer),
                offer: offer.into(),
            },
            E::OfferResolved {
                transfer,
                accepted,
                reason,
            } => Self::OfferResolved {
                transfer: transfer_id(&transfer),
                accepted,
                reason: reason.map(Into::into),
            },
            E::SendStarted {
                transfer,
                device,
                file_count,
                total_size,
                skipped,
            } => Self::SendStarted {
                transfer: transfer_id(&transfer),
                device: device_id(&device),
                file_count,
                total_size,
                skipped,
            },
            E::TransferProgress {
                transfer,
                bytes_done,
                bytes_total,
                bytes_per_sec,
            } => Self::TransferProgress {
                transfer: transfer_id(&transfer),
                bytes_done,
                bytes_total,
                bytes_per_sec,
            },
            E::FileFinished {
                transfer,
                path,
                error,
            } => Self::FileFinished {
                transfer: transfer_id(&transfer),
                path,
                failure: error.map(Into::into),
            },
            E::TransferFinished {
                transfer,
                direction,
                outcome,
            } => Self::TransferFinished {
                transfer: transfer_id(&transfer),
                direction: direction.into(),
                outcome: outcome.into(),
            },
            E::VerificationCode {
                device,
                code,
                requested_by_peer,
            } => Self::VerificationCode {
                device: device_id(&device),
                code,
                requested_by_peer,
            },
            E::VerificationFinished { device, matched } => Self::VerificationFinished {
                device: device_id(&device),
                matched,
            },
            E::TrustChanged { device, state } => Self::TrustChanged {
                device: device_id(&device),
                state: state.into(),
            },
            E::Error { error } => {
                let error = CoreError::from(error);
                Self::Error {
                    kind: error.kind(),
                    message: error.to_string(),
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// Returned by commands that fail straight away.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum CoreError {
    InvalidArgument {
        detail: String,
    },
    UnknownDevice,
    UnknownTransfer,
    /// Trusting needs an open connection with the device: start a transfer
    /// first, or scan its QR code.
    NotConnected,
    /// The engine has stopped.
    Stopped,
    Identity {
        detail: String,
    },
    Storage {
        detail: String,
    },
    Network {
        detail: String,
    },
}

/// The kind of a `CoreError`, for `Event::Error`. (Error types are kept out
/// of events, because not every binding generator supports them as fields.)
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ErrorKind {
    InvalidArgument,
    UnknownDevice,
    UnknownTransfer,
    NotConnected,
    Stopped,
    Identity,
    Storage,
    Network,
}

impl CoreError {
    pub fn kind(&self) -> ErrorKind {
        match self {
            Self::InvalidArgument { .. } => ErrorKind::InvalidArgument,
            Self::UnknownDevice => ErrorKind::UnknownDevice,
            Self::UnknownTransfer => ErrorKind::UnknownTransfer,
            Self::NotConnected => ErrorKind::NotConnected,
            Self::Stopped => ErrorKind::Stopped,
            Self::Identity { .. } => ErrorKind::Identity,
            Self::Storage { .. } => ErrorKind::Storage,
            Self::Network { .. } => ErrorKind::Network,
        }
    }
}

impl From<pc::CoreError> for CoreError {
    fn from(error: pc::CoreError) -> Self {
        use pc::CoreError as E;
        match error {
            E::InvalidArgument(detail) => Self::InvalidArgument { detail },
            E::UnknownDevice => Self::UnknownDevice,
            E::UnknownTransfer => Self::UnknownTransfer,
            E::NotConnected => Self::NotConnected,
            E::Stopped => Self::Stopped,
            E::Identity(detail) => Self::Identity { detail },
            E::Storage(detail) => Self::Storage { detail },
            E::Network(detail) => Self::Network { detail },
        }
    }
}

impl From<CoreError> for pc::CoreError {
    fn from(error: CoreError) -> Self {
        use CoreError as E;
        match error {
            E::InvalidArgument { detail } => Self::InvalidArgument(detail),
            E::UnknownDevice => Self::UnknownDevice,
            E::UnknownTransfer => Self::UnknownTransfer,
            E::NotConnected => Self::NotConnected,
            E::Stopped => Self::Stopped,
            E::Identity { detail } => Self::Identity(detail),
            E::Storage { detail } => Self::Storage(detail),
            E::Network { detail } => Self::Network(detail),
        }
    }
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // One wording for both layers.
        pc::CoreError::from(self.clone()).fmt(f)
    }
}

impl std::error::Error for CoreError {}
