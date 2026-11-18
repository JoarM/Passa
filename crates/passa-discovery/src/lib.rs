//! Device discovery (architecture.md §3.6, protocol.md §3).
//!
//! [`Discovery`] runs the discovery sources and merges what they find in a
//! [`PeerTable`]:
//!
//! - **mDNS** (`_passa._udp`), the primary method on every platform.
//! - **UDP announcements**, the multicast/broadcast fallback for networks
//!   that block mDNS. Not used on iOS.
//! - **External** peers reported by the platform: on iOS, Swift browses
//!   with Bonjour and calls [`Discovery::report_peer`].
//!
//! Changes are reported as [`PeerChange`]s. [`address`] handles the QR code
//! pairing link and manually entered addresses.

pub mod address;
pub mod announce;
mod mdns;
pub mod peer;
mod udp;

use std::fmt;
use std::io;
use std::net::SocketAddr;
use std::time::Instant;

use passa_identity::Fingerprint;
use passa_protocol::proto::DeviceType;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;

pub use mdns::{MDNS_PORT, MdnsConfig};
pub use peer::{Peer, PeerChange, PeerTable, Sighting, Source};
pub use udp::UdpConfig;

use mdns::MdnsSource;
use udp::{UdpCommand, UdpSource};

/// What this device advertises.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalDevice {
    pub device_id: Fingerprint,
    pub name: String,
    pub device_type: DeviceType,
    /// The QUIC port the endpoint listens on.
    pub port: u16,
}

/// Which sources to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveryConfig {
    pub local: LocalDevice,
    /// Whether to advertise this device. Off when receiving is turned off;
    /// other devices are still found.
    pub advertise: bool,
    /// `None` turns mDNS off.
    pub mdns: Option<MdnsConfig>,
    /// `None` turns the UDP fallback off.
    pub udp: Option<UdpConfig>,
}

impl DiscoveryConfig {
    /// mDNS and UDP with the protocol's default settings.
    pub fn new(local: LocalDevice) -> Self {
        Self {
            local,
            advertise: true,
            mdns: Some(MdnsConfig::default()),
            udp: Some(UdpConfig::default()),
        }
    }

    /// Only peers the platform reports (iOS, architecture.md §5.3).
    pub fn external_only(local: LocalDevice) -> Self {
        Self {
            local,
            advertise: true,
            mdns: None,
            udp: None,
        }
    }
}

/// A device the platform found, e.g. through Bonjour on iOS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalPeer {
    pub device_id: Fingerprint,
    pub name: String,
    pub device_type: DeviceType,
    pub addresses: Vec<SocketAddr>,
}

/// Starting a source failed.
#[derive(Debug)]
pub enum DiscoveryError {
    Mdns(String),
    Udp(io::Error),
}

impl fmt::Display for DiscoveryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Mdns(e) => write!(f, "mDNS failed to start: {e}"),
            Self::Udp(e) => write!(f, "UDP announcements failed to start: {e}"),
        }
    }
}

impl std::error::Error for DiscoveryError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Udp(e) => Some(e),
            Self::Mdns(_) => None,
        }
    }
}

/// What sources report to the discovery task.
#[derive(Debug)]
pub(crate) enum SourceEvent {
    Seen(Sighting),
    Gone(Fingerprint, Source),
}

enum Command {
    ReportPeer(ExternalPeer, Source),
    RemovePeer(Fingerprint, Source),
    NetworkChanged,
    SetLocal(LocalDevice),
    SetAdvertising(bool),
    Peers(oneshot::Sender<Vec<Peer>>),
    Stop(oneshot::Sender<()>),
}

/// Running discovery. Must be started inside a tokio runtime.
#[derive(Debug)]
pub struct Discovery {
    commands: mpsc::UnboundedSender<Command>,
    task: JoinHandle<()>,
}

impl Discovery {
    /// Starts the configured sources. Peer changes are sent to `events`.
    pub fn start(
        config: DiscoveryConfig,
        events: mpsc::UnboundedSender<PeerChange>,
    ) -> Result<Self, DiscoveryError> {
        let (source_tx, source_rx) = mpsc::unbounded_channel();
        let mdns = match &config.mdns {
            Some(mdns) => Some(
                MdnsSource::start(
                    mdns,
                    config.local.clone(),
                    config.advertise,
                    source_tx.clone(),
                )
                .map_err(|e| DiscoveryError::Mdns(e.to_string()))?,
            ),
            None => None,
        };
        let udp = match config.udp {
            Some(udp) => Some(
                UdpSource::start(
                    udp,
                    config.local.clone(),
                    config.advertise,
                    source_tx.clone(),
                )
                .map_err(DiscoveryError::Udp)?,
            ),
            None => None,
        };
        let worker = Worker {
            table: PeerTable::new(config.local.device_id),
            mdns,
            udp,
            events,
            sources: source_rx,
            _source_tx: source_tx,
        };
        let (commands, commands_rx) = mpsc::unbounded_channel();
        let task = tokio::spawn(worker.run(commands_rx));
        Ok(Self { commands, task })
    }

    /// Adds or updates a device the platform found.
    pub fn report_peer(&self, peer: ExternalPeer) {
        let _ = self
            .commands
            .send(Command::ReportPeer(peer, Source::External));
    }

    /// Adds a device the user added by hand (QR code or typed address). It
    /// stays until [`remove_manual_peer`](Self::remove_manual_peer).
    pub fn add_manual_peer(&self, peer: ExternalPeer) {
        let _ = self
            .commands
            .send(Command::ReportPeer(peer, Source::Manual));
    }

    pub fn remove_manual_peer(&self, device_id: Fingerprint) {
        let _ = self
            .commands
            .send(Command::RemovePeer(device_id, Source::Manual));
    }

    /// The platform no longer sees a device it reported.
    pub fn remove_peer(&self, device_id: Fingerprint) {
        let _ = self
            .commands
            .send(Command::RemovePeer(device_id, Source::External));
    }

    /// The network changed: look again and re-announce.
    pub fn network_changed(&self) {
        let _ = self.commands.send(Command::NetworkChanged);
    }

    /// The device name or port changed.
    pub fn set_local(&self, local: LocalDevice) {
        let _ = self.commands.send(Command::SetLocal(local));
    }

    /// Starts or stops advertising this device.
    pub fn set_advertising(&self, advertise: bool) {
        let _ = self.commands.send(Command::SetAdvertising(advertise));
    }

    /// All devices currently known, sorted by name.
    pub async fn peers(&self) -> Vec<Peer> {
        let (tx, rx) = oneshot::channel();
        if self.commands.send(Command::Peers(tx)).is_err() {
            return Vec::new();
        }
        rx.await.unwrap_or_default()
    }

    /// Stops every source. mDNS says goodbye so other devices drop this one
    /// at once.
    pub async fn stop(self) {
        let (tx, rx) = oneshot::channel();
        if self.commands.send(Command::Stop(tx)).is_ok() {
            let _ = rx.await;
        }
        let _ = self.task.await;
    }
}

struct Worker {
    table: PeerTable,
    mdns: Option<MdnsSource>,
    udp: Option<UdpSource>,
    events: mpsc::UnboundedSender<PeerChange>,
    sources: mpsc::UnboundedReceiver<SourceEvent>,
    /// Keeps `sources` open even with no sources running.
    _source_tx: mpsc::UnboundedSender<SourceEvent>,
}

impl Worker {
    async fn run(mut self, mut commands: mpsc::UnboundedReceiver<Command>) {
        loop {
            let next_expiry = self.table.next_expiry();
            let expiry = async {
                match next_expiry {
                    Some(at) => tokio::time::sleep_until(at.into()).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                command = commands.recv() => match command {
                    Some(Command::Stop(done)) => {
                        self.stop().await;
                        let _ = done.send(());
                        return;
                    }
                    Some(command) => self.handle(command),
                    None => {
                        self.stop().await;
                        return;
                    }
                },
                Some(event) = self.sources.recv() => {
                    let change = match event {
                        SourceEvent::Seen(sighting) => self.table.seen(sighting),
                        SourceEvent::Gone(device_id, source) => self.table.gone(&device_id, source),
                    };
                    self.emit(change);
                }
                () = expiry => {
                    for change in self.table.expire(Instant::now()) {
                        self.emit(Some(change));
                    }
                }
            }
        }
    }

    fn handle(&mut self, command: Command) {
        match command {
            Command::ReportPeer(peer, source) => {
                let change = self.table.seen(Sighting {
                    device_id: peer.device_id,
                    name: peer.name,
                    device_type: peer.device_type,
                    addresses: peer.addresses,
                    source,
                    expires: None,
                });
                self.emit(change);
            }
            Command::RemovePeer(device_id, source) => {
                let change = self.table.gone(&device_id, source);
                self.emit(change);
            }
            Command::NetworkChanged => {
                if let Some(mdns) = &mut self.mdns {
                    mdns.network_changed();
                }
                if let Some(udp) = &self.udp {
                    udp.send(UdpCommand::NetworkChanged);
                }
            }
            Command::SetLocal(local) => {
                if let Some(mdns) = &mut self.mdns {
                    mdns.set_local(local.clone());
                }
                if let Some(udp) = &self.udp {
                    udp.send(UdpCommand::SetLocal(local));
                }
            }
            Command::SetAdvertising(advertise) => {
                if let Some(mdns) = &mut self.mdns {
                    mdns.set_advertising(advertise);
                }
                if let Some(udp) = &self.udp {
                    udp.send(UdpCommand::SetAdvertising(advertise));
                }
            }
            Command::Peers(reply) => {
                let _ = reply.send(self.table.peers());
            }
            Command::Stop(_) => unreachable!("handled in run"),
        }
    }

    fn emit(&self, change: Option<PeerChange>) {
        if let Some(change) = change {
            let _ = self.events.send(change);
        }
    }

    async fn stop(&mut self) {
        if let Some(udp) = self.udp.take() {
            udp.stop().await;
        }
        if let Some(mdns) = self.mdns.take() {
            mdns.stop().await;
        }
    }
}
