//! The engine task (architecture.md §3.7). It owns all state; the public
//! `PassaCore` sends it commands and reads a shared snapshot.

use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, SocketAddr, SocketAddrV6};
use std::path::PathBuf;
use std::sync::mpsc as std_mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use passa_discovery::address::{ManualAddress, PairingUri};
use passa_discovery::peer::clean_name;
use passa_discovery::{Discovery, DiscoveryConfig, ExternalPeer, LocalDevice, Peer, PeerChange};
use passa_identity::{Fingerprint, Identity};
use passa_protocol::codes::CloseCode;
use passa_protocol::offer::{Kind, ValidatedOffer, kind as offer_kind};
use passa_protocol::proto::{CancelReason, DeclineReason, OfferStatus};
use passa_protocol::session::{Decision, LocalInfo, Outcome, SessionEvent, Side};
use passa_storage::{FsStorage, StorageProvider, names::fits_in_free_space};
use passa_transport::{
    ConnectError, Endpoint, Incoming, PeerConnection, TransferHandle, TransportError,
    spawn_receiver, spawn_sender,
};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;

use crate::api::{
    CoreConfig, CoreError, Device, DeviceId, Direction, DiscoveryMode, Event, OfferSummary,
    SendItem, ThisDevice, TransferError, TransferId, TransferOutcome, TrustState, TrustedDevice,
};
use crate::limits::{OfferLimiter, PROGRESS_INTERVAL, ProgressMeter};
use crate::offer::{BuiltOffer, build_offer};
use crate::store::{Settings, TrustStore};

/// How many top-level names an offer summary lists.
const SUMMARY_NAMES: usize = 5;

/// How long stopping waits for transfers to say goodbye.
const STOP_TIMEOUT: Duration = Duration::from_secs(2);

/// What the public API reads without asking the engine.
#[derive(Debug, Clone)]
pub(crate) struct Shared {
    pub(crate) started: bool,
    pub(crate) devices: Vec<Device>,
    pub(crate) this_device: ThisDevice,
    pub(crate) trusted: Vec<TrustedDevice>,
    pub(crate) pairing: Option<PairingUri>,
}

pub(crate) enum Command {
    Start,
    Stop(std_mpsc::Sender<()>),
    NetworkChanged,
    SetReceiving(bool),
    SetVisible(bool),
    SetDeviceName(String),
    SetReceiveFolder(PathBuf),
    ConnectUri {
        uri: PairingUri,
        trust: bool,
    },
    ConnectAddress(ManualAddress),
    Send {
        id: TransferId,
        device: DeviceId,
        items: Vec<SendItem>,
    },
    Respond {
        transfer: TransferId,
        accept: bool,
    },
    Cancel(TransferId),
    Trust {
        device: DeviceId,
        reply: oneshot::Sender<Result<(), CoreError>>,
    },
    ConfirmVerification {
        device: DeviceId,
        matched: bool,
    },
    SetTrust {
        device: DeviceId,
        state: TrustState,
    },
    ReportPeer(ExternalPeer),
    RemovePeer(DeviceId),
}

enum Internal {
    Incoming(Incoming),
    Accepted {
        key: u64,
        result: Result<PeerConnection, TransportError>,
    },
    Session {
        key: u64,
        event: SessionEvent,
    },
    SendReady {
        key: u64,
        result: Result<(PeerConnection, BuiltOffer), TransferError>,
    },
    PeerChange(PeerChange),
    ManualConnected(Result<(DeviceId, SocketAddr), String>),
    /// An offer from a blocked device, answered after a pause.
    DeclineBlocked {
        key: u64,
    },
}

/// One connection, sending or receiving.
struct Transfer {
    direction: Direction,
    device: DeviceId,
    device_name: String,
    /// Known from the start when sending, from the offer when receiving.
    id: Option<TransferId>,
    handle: Option<TransferHandle>,
    /// Sending: building the offer and connecting.
    prep: Option<JoinHandle<()>>,
    /// Whether the UI knows about it. Offers from blocked devices, and ones
    /// answered BUSY, are never shown.
    visible: bool,
    prompt_pending: bool,
    total_size: u64,
    paths: HashMap<u32, String>,
    /// Entry IDs of the offer's folders. The protocol gives every entry a
    /// result, but the user is told about files.
    directories: HashSet<u32>,
    files_succeeded: u32,
    files_failed: u32,
    meter: ProgressMeter,
    /// The local user asked to verify and should confirm.
    local_verification: bool,
}

impl Transfer {
    fn new(direction: Direction, device: DeviceId, device_name: String) -> Self {
        Self {
            direction,
            device,
            device_name,
            id: None,
            handle: None,
            prep: None,
            visible: false,
            prompt_pending: false,
            total_size: 0,
            paths: HashMap::new(),
            directories: HashSet::new(),
            files_succeeded: 0,
            files_failed: 0,
            meter: ProgressMeter::new(Instant::now()),
            local_verification: false,
        }
    }
}

pub(crate) struct Engine {
    config: CoreConfig,
    identity: Arc<Identity>,
    settings: Settings,
    settings_path: PathBuf,
    trust: TrustStore,
    storage: Arc<dyn StorageProvider>,
    built_in_storage: bool,
    journal_path: PathBuf,
    endpoint: Option<Endpoint>,
    discovery: Option<Discovery>,
    background: Vec<JoinHandle<()>>,
    devices: HashMap<DeviceId, Peer>,
    transfers: HashMap<u64, Transfer>,
    next_key: u64,
    limiter: OfferLimiter,
    stopping: bool,
    /// Not saved: an app that can't receive in the background hides while it's away.
    visible: bool,
    events: std_mpsc::Sender<Event>,
    shared: Arc<Mutex<Shared>>,
    internal_tx: mpsc::UnboundedSender<Internal>,
    internal_rx: mpsc::UnboundedReceiver<Internal>,
}

/// Everything `Engine::new` needs.
pub(crate) struct Parts {
    pub(crate) config: CoreConfig,
    pub(crate) identity: Identity,
    pub(crate) settings: Settings,
    pub(crate) settings_path: PathBuf,
    pub(crate) trust: TrustStore,
    pub(crate) storage: Arc<dyn StorageProvider>,
    pub(crate) built_in_storage: bool,
    pub(crate) journal_path: PathBuf,
    pub(crate) events: std_mpsc::Sender<Event>,
    pub(crate) shared: Arc<Mutex<Shared>>,
}

impl Engine {
    pub(crate) fn new(parts: Parts) -> Self {
        let (internal_tx, internal_rx) = mpsc::unbounded_channel();
        let engine = Self {
            config: parts.config,
            identity: Arc::new(parts.identity),
            settings: parts.settings,
            settings_path: parts.settings_path,
            trust: parts.trust,
            storage: parts.storage,
            built_in_storage: parts.built_in_storage,
            journal_path: parts.journal_path,
            endpoint: None,
            discovery: None,
            background: Vec::new(),
            devices: HashMap::new(),
            transfers: HashMap::new(),
            next_key: 0,
            limiter: OfferLimiter::default(),
            stopping: false,
            visible: true,
            events: parts.events,
            shared: parts.shared,
            internal_tx,
            internal_rx,
        };
        engine.publish();
        engine
    }

    /// The first snapshot, before the engine runs.
    pub(crate) fn initial_shared(
        identity: &Identity,
        name: String,
        config: &CoreConfig,
        settings: &Settings,
        trust: &TrustStore,
        built_in_storage: bool,
    ) -> Shared {
        Shared {
            started: false,
            devices: Vec::new(),
            this_device: ThisDevice {
                id: identity.fingerprint(),
                name,
                device_type: config.device_type,
                port: None,
                receiving: settings.receiving,
                receive_folder: built_in_storage
                    .then(|| receive_folder(settings, config))
                    .flatten(),
            },
            trusted: trust.devices(),
            pairing: None,
        }
    }

    pub(crate) async fn run(mut self, mut commands: mpsc::UnboundedReceiver<Command>) {
        let mut ticker = tokio::time::interval(PROGRESS_INTERVAL);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                command = commands.recv() => match command {
                    Some(Command::Stop(done)) => {
                        self.stop().await;
                        let _ = done.send(());
                    }
                    Some(command) => self.command(command),
                    None => {
                        self.stop().await;
                        return;
                    }
                },
                Some(internal) = self.internal_rx.recv() => self.internal(internal),
                _ = ticker.tick() => self.progress(),
            }
        }
    }

    // Helpers

    fn emit(&self, event: Event) {
        let _ = self.events.send(event);
    }

    fn device_name(&self) -> String {
        self.settings
            .device_name
            .clone()
            .unwrap_or_else(|| clean_name(&self.config.default_device_name))
    }

    fn local_info(&self) -> LocalInfo {
        LocalInfo {
            device_name: self.device_name(),
            device_type: self.config.device_type,
            os: self.config.os.clone(),
            app_version: self.config.app_version.clone(),
        }
    }

    fn local_device(&self) -> Option<LocalDevice> {
        Some(LocalDevice {
            device_id: self.identity.fingerprint(),
            name: self.device_name(),
            device_type: self.config.device_type,
            port: self.endpoint.as_ref()?.port(),
        })
    }

    /// A name for a device that hasn't told us its own.
    fn fallback_name(&self, device: &DeviceId) -> String {
        self.trust
            .devices()
            .into_iter()
            .find(|d| d.id == *device)
            .map(|d| d.name)
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| format!("Device {}", device.short()))
    }

    fn device(&self, peer: &Peer) -> Device {
        let name = if peer.name.is_empty() {
            self.fallback_name(&peer.device_id)
        } else {
            peer.name.clone()
        };
        Device {
            id: peer.device_id,
            name,
            device_type: peer.device_type,
            addresses: peer.addresses.clone(),
            trust: self.trust.state(&peer.device_id),
        }
    }

    /// Updates the snapshot the public API reads.
    fn publish(&self) {
        let mut devices: Vec<Device> = self.devices.values().map(|p| self.device(p)).collect();
        devices.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
        let port = self.endpoint.as_ref().map(Endpoint::port);
        let pairing = self.endpoint.as_ref().and_then(|endpoint| {
            let addresses = pairing_addresses(endpoint.local_addr().ok()?);
            (!addresses.is_empty()).then(|| PairingUri {
                device_id: self.identity.fingerprint(),
                addresses,
            })
        });
        let mut shared = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        *shared = Shared {
            started: self.endpoint.is_some(),
            devices,
            this_device: ThisDevice {
                id: self.identity.fingerprint(),
                name: self.device_name(),
                device_type: self.config.device_type,
                port,
                receiving: self.settings.receiving,
                receive_folder: self
                    .built_in_storage
                    .then(|| receive_folder(&self.settings, &self.config))
                    .flatten(),
            },
            trusted: self.trust.devices(),
            pairing,
        };
    }

    fn save_settings(&self) {
        if let Err(e) = self.settings.save(&self.settings_path) {
            self.emit(Event::Error {
                error: CoreError::Storage(format!("saving settings failed: {e}")),
            });
        }
    }

    fn key(&mut self) -> u64 {
        self.next_key += 1;
        self.next_key
    }

    fn by_id(&self, id: &TransferId) -> Option<u64> {
        self.transfers
            .iter()
            .find(|(_, t)| t.id.as_ref() == Some(id))
            .map(|(key, _)| *key)
    }

    /// Forwards a driver's session events into the engine.
    fn forward_session(&self, key: u64) -> mpsc::UnboundedSender<SessionEvent> {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let internal = self.internal_tx.clone();
        tokio::spawn(async move {
            while let Some(event) = rx.recv().await {
                if internal.send(Internal::Session { key, event }).is_err() {
                    return;
                }
            }
        });
        tx
    }

    // Lifecycle

    fn start(&mut self) {
        if self.endpoint.is_some() {
            return;
        }
        self.stopping = false;
        let endpoint = match Endpoint::bind(&self.identity, self.config.bind.clone()) {
            Ok(endpoint) => endpoint,
            Err(e) => {
                self.emit(Event::Error {
                    error: CoreError::Network(e.to_string()),
                });
                return;
            }
        };
        self.endpoint = Some(endpoint.clone());
        let Some(local) = self.local_device() else {
            return;
        };

        let advertise = self.advertising();
        let config = match &self.config.discovery {
            DiscoveryMode::Network => DiscoveryConfig::new(local.clone()),
            DiscoveryMode::External => DiscoveryConfig::external_only(local.clone()),
            DiscoveryMode::Custom { mdns, udp } => DiscoveryConfig {
                local: local.clone(),
                advertise,
                mdns: mdns.clone(),
                udp: udp.clone(),
            },
        };
        let config = DiscoveryConfig {
            advertise,
            ..config
        };
        let (peer_tx, mut peer_rx) = mpsc::unbounded_channel();
        let discovery = match Discovery::start(config, peer_tx.clone()) {
            Ok(discovery) => discovery,
            Err(e) => {
                self.emit(Event::Error {
                    error: CoreError::Network(e.to_string()),
                });
                // Keep going without network discovery, so typed addresses
                // and QR codes still work.
                let mut fallback = DiscoveryConfig::external_only(local);
                fallback.advertise = advertise;
                match Discovery::start(fallback, peer_tx) {
                    Ok(discovery) => discovery,
                    Err(_) => return,
                }
            }
        };
        self.discovery = Some(discovery);

        let internal = self.internal_tx.clone();
        self.background.push(tokio::spawn(async move {
            while let Some(change) = peer_rx.recv().await {
                if internal.send(Internal::PeerChange(change)).is_err() {
                    return;
                }
            }
        }));
        let internal = self.internal_tx.clone();
        self.background.push(tokio::spawn(async move {
            while let Some(incoming) = endpoint.accept().await {
                if internal.send(Internal::Incoming(incoming)).is_err() {
                    return;
                }
            }
        }));
        self.publish();
    }

    /// Announced to other devices: receiving is on and the app is visible.
    fn advertising(&self) -> bool {
        self.settings.receiving && self.visible
    }

    async fn stop(&mut self) {
        if self.endpoint.is_none() {
            return;
        }
        self.stopping = true;
        for transfer in self.transfers.values() {
            if let Some(handle) = &transfer.handle {
                handle.cancel(CancelReason::AppClosing);
            }
        }
        // Let the transfers say goodbye and report how they ended.
        let deadline = tokio::time::Instant::now() + STOP_TIMEOUT;
        while self.transfers.values().any(|t| t.handle.is_some()) {
            tokio::select! {
                Some(internal) = self.internal_rx.recv() => self.internal(internal),
                () = tokio::time::sleep_until(deadline) => break,
            }
        }
        let keys: Vec<u64> = self.transfers.keys().copied().collect();
        for key in keys {
            self.finish_without_session(key, TransferOutcome::Cancelled { by_peer: false });
        }

        if let Some(discovery) = self.discovery.take() {
            discovery.stop().await;
        }
        for task in self.background.drain(..) {
            task.abort();
        }
        if let Some(endpoint) = self.endpoint.take() {
            endpoint.close();
        }
        let lost: Vec<DeviceId> = std::mem::take(&mut self.devices).into_keys().collect();
        self.publish();
        for id in lost {
            self.emit(Event::DeviceLost { device: id });
        }
    }

    // Commands

    fn command(&mut self, command: Command) {
        match command {
            Command::Start => self.start(),
            Command::Stop(_) => unreachable!("handled in run"),
            Command::NetworkChanged => {
                if let Some(discovery) = &self.discovery {
                    discovery.network_changed();
                }
            }
            Command::SetReceiving(receiving) => {
                if self.settings.receiving != receiving {
                    self.settings.receiving = receiving;
                    self.save_settings();
                    if let Some(discovery) = &self.discovery {
                        discovery.set_advertising(self.advertising());
                    }
                    self.publish();
                }
            }
            Command::SetVisible(visible) => {
                if self.visible != visible {
                    self.visible = visible;
                    if let Some(discovery) = &self.discovery {
                        discovery.set_advertising(self.advertising());
                    }
                }
            }
            Command::SetDeviceName(name) => {
                let name = clean_name(&name);
                if !name.is_empty() && Some(&name) != self.settings.device_name.as_ref() {
                    self.settings.device_name = Some(name);
                    self.save_settings();
                    if let (Some(discovery), Some(local)) = (&self.discovery, self.local_device()) {
                        discovery.set_local(local);
                    }
                    self.publish();
                }
            }
            Command::SetReceiveFolder(folder) => {
                if self.built_in_storage {
                    self.storage =
                        Arc::new(FsStorage::new(&folder).with_journal(&self.journal_path));
                    self.settings.receive_folder = Some(folder);
                    self.save_settings();
                    self.publish();
                }
            }
            Command::ConnectUri { uri, trust } => {
                let name = self.fallback_name(&uri.device_id);
                if let Some(discovery) = &self.discovery {
                    discovery.add_manual_peer(ExternalPeer {
                        device_id: uri.device_id,
                        name: String::new(),
                        device_type: Default::default(),
                        addresses: uri.addresses,
                    });
                }
                // Scanned in person, so no verification code is needed
                // (protocol.md §3.3).
                if trust {
                    self.set_trust(uri.device_id, &name, TrustState::Trusted);
                }
            }
            Command::ConnectAddress(address) => self.connect_address(address),
            Command::Send { id, device, items } => self.send(id, device, items),
            Command::Respond { transfer, accept } => self.respond(transfer, accept),
            Command::Cancel(id) => self.cancel(id),
            Command::Trust { device, reply } => {
                let _ = reply.send(self.request_trust(device));
            }
            Command::ConfirmVerification { device, matched } => {
                if let Some(transfer) = self
                    .transfers
                    .values_mut()
                    .find(|t| t.device == device && t.local_verification)
                {
                    transfer.local_verification = false;
                    if let Some(handle) = &transfer.handle {
                        handle.confirm_verification(matched);
                    }
                }
            }
            Command::SetTrust { device, state } => {
                let name = self
                    .devices
                    .get(&device)
                    .map(|p| self.device(p).name)
                    .unwrap_or_else(|| self.fallback_name(&device));
                self.set_trust(device, &name, state);
            }
            Command::ReportPeer(peer) => {
                if let Some(discovery) = &self.discovery {
                    discovery.report_peer(peer);
                }
            }
            Command::RemovePeer(device) => {
                if let Some(discovery) = &self.discovery {
                    discovery.remove_peer(device);
                }
            }
        }
    }

    fn set_trust(&mut self, device: DeviceId, name: &str, state: TrustState) {
        match self.trust.set(device, name, state) {
            Ok(true) => {
                self.publish();
                self.emit(Event::TrustChanged { device, state });
                if let Some(peer) = self.devices.get(&device) {
                    self.emit(Event::DeviceUpdated {
                        device: self.device(peer),
                    });
                }
            }
            Ok(false) => {}
            Err(e) => self.emit(Event::Error {
                error: CoreError::Storage(format!("saving the trust store failed: {e}")),
            }),
        }
    }

    fn request_trust(&mut self, device: DeviceId) -> Result<(), CoreError> {
        if self.trust.state(&device) == TrustState::Trusted {
            return Ok(());
        }
        // Only transfers the user knows about: a device that connected just to
        // learn our identity (a typed address) doesn't count.
        let handle = self
            .transfers
            .values()
            .filter(|t| t.device == device && t.visible)
            .find_map(|t| t.handle.as_ref())
            .ok_or(CoreError::NotConnected)?;
        handle.request_verification();
        Ok(())
    }

    fn connect_address(&mut self, address: ManualAddress) {
        let Some(endpoint) = self.endpoint.clone() else {
            self.emit(Event::Error {
                error: CoreError::Stopped,
            });
            return;
        };
        let internal = self.internal_tx.clone();
        tokio::spawn(async move {
            let result = async {
                let addresses = address.resolve().await.map_err(|e| e.to_string())?;
                let connection = endpoint
                    .connect(&addresses, None)
                    .await
                    .map_err(|e| e.to_string())?;
                // The handshake told us who it is; that's all we need now.
                connection.close(CloseCode::Ok);
                Ok((connection.peer_fingerprint(), connection.remote_address()))
            }
            .await;
            let _ = internal.send(Internal::ManualConnected(result));
        });
    }

    fn send(&mut self, id: TransferId, device: DeviceId, items: Vec<SendItem>) {
        let key = self.key();
        let name = self
            .devices
            .get(&device)
            .map(|p| self.device(p).name)
            .unwrap_or_else(|| self.fallback_name(&device));
        let mut transfer = Transfer::new(Direction::Sending, device, name);
        transfer.id = Some(id);
        transfer.visible = true;

        let addresses = self
            .devices
            .get(&device)
            .map(|p| p.addresses.clone())
            .unwrap_or_default();
        let (Some(endpoint), false) = (self.endpoint.clone(), addresses.is_empty()) else {
            self.transfers.insert(key, transfer);
            let error = if self.endpoint.is_none() {
                TransferError::ConnectFailed("not started".into())
            } else {
                TransferError::Unreachable
            };
            self.finish_without_session(key, TransferOutcome::Failed(error));
            return;
        };

        let internal = self.internal_tx.clone();
        transfer.prep = Some(tokio::spawn(async move {
            let result = async {
                let built = tokio::task::spawn_blocking(move || build_offer(id, &items))
                    .await
                    .map_err(|e| TransferError::Storage(e.to_string()))??;
                let connection = endpoint
                    .connect(&addresses, Some(device))
                    .await
                    .map_err(|e| match e {
                        ConnectError::Unreachable | ConnectError::NoAddresses => {
                            TransferError::Unreachable
                        }
                        ConnectError::IdentityMismatch => TransferError::IdentityMismatch,
                        ConnectError::Failed(e) => TransferError::ConnectFailed(e),
                    })?;
                Ok((connection, built))
            }
            .await;
            let _ = internal.send(Internal::SendReady { key, result });
        }));
        self.transfers.insert(key, transfer);
    }

    fn respond(&mut self, id: TransferId, accept: bool) {
        let Some(key) = self.by_id(&id) else {
            return;
        };
        let Some(transfer) = self.transfers.get_mut(&key) else {
            return;
        };
        if !transfer.prompt_pending {
            return;
        }
        transfer.prompt_pending = false;
        let Some(handle) = &transfer.handle else {
            return;
        };
        if accept {
            handle.respond(Decision::Accept);
        } else {
            handle.respond(Decision::Decline(DeclineReason::User));
        }
        self.emit(Event::OfferResolved {
            transfer: id,
            accepted: accept,
            reason: (!accept).then_some(DeclineReason::User),
        });
    }

    fn cancel(&mut self, id: TransferId) {
        let Some(key) = self.by_id(&id) else {
            return;
        };
        let Some(transfer) = self.transfers.get_mut(&key) else {
            return;
        };
        match &transfer.handle {
            Some(handle) => handle.cancel(CancelReason::User),
            None => {
                if let Some(prep) = transfer.prep.take() {
                    prep.abort();
                }
                self.finish_without_session(key, TransferOutcome::Cancelled { by_peer: false });
            }
        }
    }

    // Internal events

    fn internal(&mut self, internal: Internal) {
        match internal {
            Internal::Incoming(incoming) => {
                if !self.settings.receiving || self.stopping {
                    incoming.refuse();
                    return;
                }
                let key = self.key();
                let tx = self.internal_tx.clone();
                tokio::spawn(async move {
                    let result = incoming.accept().await;
                    let _ = tx.send(Internal::Accepted { key, result });
                });
            }
            Internal::Accepted { key, result } => {
                let Ok(connection) = result else {
                    return;
                };
                if self.stopping {
                    connection.close(CloseCode::Cancelled);
                    return;
                }
                let device = connection.peer_fingerprint();
                let events = self.forward_session(key);
                let handle = spawn_receiver(
                    connection,
                    self.local_info(),
                    self.identity.fingerprint(),
                    self.storage.clone(),
                    events,
                );
                let mut transfer = Transfer::new(Direction::Receiving, device, String::new());
                transfer.handle = Some(handle);
                self.transfers.insert(key, transfer);
            }
            Internal::Session { key, event } => self.session_event(key, event),
            Internal::SendReady { key, result } => self.send_ready(key, result),
            Internal::DeclineBlocked { key } => {
                if let Some(handle) = self.transfers.get(&key).and_then(|t| t.handle.as_ref()) {
                    handle.respond(Decision::Decline(DeclineReason::User));
                }
            }
            Internal::PeerChange(change) => self.peer_change(change),
            Internal::ManualConnected(Ok((device, address))) => {
                if device == self.identity.fingerprint() {
                    self.emit(Event::Error {
                        error: CoreError::InvalidArgument("that address is this device".into()),
                    });
                } else if let Some(discovery) = &self.discovery {
                    discovery.add_manual_peer(ExternalPeer {
                        device_id: device,
                        name: String::new(),
                        device_type: Default::default(),
                        addresses: vec![address],
                    });
                }
            }
            Internal::ManualConnected(Err(error)) => self.emit(Event::Error {
                error: CoreError::Network(error),
            }),
        }
    }

    /// Updates the device list. The snapshot is published before the event,
    /// so a UI that calls `devices()` when the event arrives sees the change.
    fn peer_change(&mut self, change: PeerChange) {
        let event = match change {
            PeerChange::Found(peer) => {
                let device = self.device(&peer);
                self.devices.insert(peer.device_id, peer);
                Event::DeviceFound { device }
            }
            PeerChange::Updated(peer) => {
                let device = self.device(&peer);
                self.devices.insert(peer.device_id, peer);
                Event::DeviceUpdated { device }
            }
            PeerChange::Lost(id) => {
                self.devices.remove(&id);
                Event::DeviceLost { device: id }
            }
        };
        self.publish();
        self.emit(event);
    }

    fn send_ready(
        &mut self,
        key: u64,
        result: Result<(PeerConnection, BuiltOffer), TransferError>,
    ) {
        let (connection, built) = match result {
            Ok(ready) => ready,
            Err(error) => {
                self.finish_without_session(key, TransferOutcome::Failed(error));
                return;
            }
        };
        let local_info = self.local_info();
        let fingerprint = self.identity.fingerprint();
        let events = self.forward_session(key);
        let Some(transfer) = self.transfers.get_mut(&key) else {
            connection.close(CloseCode::Cancelled);
            return;
        };
        transfer.prep = None;
        transfer.total_size = built.total_size();
        transfer.paths = built.paths.clone();
        transfer.directories = built.directories();
        let event = Event::SendStarted {
            transfer: transfer.id.unwrap_or_default(),
            device: transfer.device,
            file_count: built.file_count(),
            total_size: built.total_size(),
            skipped: built.skipped.clone(),
        };
        let storage = self.storage.clone();
        match spawn_sender(
            connection,
            local_info,
            fingerprint,
            built.request,
            storage,
            events,
        ) {
            Ok(handle) => {
                transfer.handle = Some(handle);
                self.emit(event);
            }
            Err(e) => self.finish_without_session(
                key,
                TransferOutcome::Failed(TransferError::Storage(e.to_string())),
            ),
        }
    }

    fn session_event(&mut self, key: u64, event: SessionEvent) {
        match event {
            SessionEvent::Connected(peer) => {
                if let Some(transfer) = self.transfers.get_mut(&key) {
                    let name = clean_name(&peer.device_name);
                    if !name.is_empty() {
                        transfer.device_name = name;
                    }
                }
            }
            SessionEvent::OfferReceived(offer) => self.offer_received(key, offer),
            SessionEvent::OfferAccepted => {
                if let Some(id) = self.transfers.get(&key).and_then(|t| t.id) {
                    self.emit(Event::OfferResolved {
                        transfer: id,
                        accepted: true,
                        reason: None,
                    });
                }
            }
            SessionEvent::FileFinished { entry_id, failure } => {
                let Some(transfer) = self.transfers.get_mut(&key) else {
                    return;
                };
                // A folder's result isn't a file's: the files in it have their own.
                if transfer.directories.contains(&entry_id) {
                    return;
                }
                if failure.is_some() {
                    transfer.files_failed += 1;
                } else {
                    transfer.files_succeeded += 1;
                }
                if transfer.visible {
                    let event = Event::FileFinished {
                        transfer: transfer.id.unwrap_or_default(),
                        path: transfer.paths.get(&entry_id).cloned().unwrap_or_default(),
                        error: failure,
                    };
                    self.emit(event);
                }
            }
            SessionEvent::VerificationStarted { code, requested_by } => {
                let Some(transfer) = self.transfers.get_mut(&key) else {
                    return;
                };
                // A peer can't make a code pop up before the user has seen
                // its offer.
                if requested_by == Side::Peer && !transfer.visible {
                    return;
                }
                if requested_by == Side::Local {
                    transfer.local_verification = true;
                }
                let device = transfer.device;
                self.emit(Event::VerificationCode {
                    device,
                    code,
                    requested_by_peer: requested_by == Side::Peer,
                });
            }
            SessionEvent::VerificationFinished {
                matched,
                confirmed_by,
            } => {
                let Some(transfer) = self.transfers.get(&key) else {
                    return;
                };
                if confirmed_by == Side::Peer && !transfer.visible {
                    return;
                }
                let (device, name) = (transfer.device, transfer.device_name.clone());
                self.emit(Event::VerificationFinished { device, matched });
                if confirmed_by == Side::Local && matched {
                    self.set_trust(device, &name, TrustState::Trusted);
                }
            }
            SessionEvent::Finished(outcome) => self.session_finished(key, outcome),
        }
    }

    fn offer_received(&mut self, key: u64, offer: ValidatedOffer) {
        let id = *offer.transfer_id();
        let duplicate = self.by_id(&id).is_some();
        let Some(transfer) = self.transfers.get(&key) else {
            return;
        };
        let device = transfer.device;
        let sender_name = if transfer.device_name.is_empty() {
            self.fallback_name(&device)
        } else {
            transfer.device_name.clone()
        };
        let trust = self.trust.state(&device);
        let prompt_open = self
            .transfers
            .values()
            .any(|t| t.device == device && t.prompt_pending);
        let space_ok = self
            .storage
            .free_space()
            .is_none_or(|free| fits_in_free_space(offer.total_size(), free));

        // A blocked device must not learn it's blocked (protocol.md §7.2,
        // §11): its offer is declined like a person would, after a pause,
        // and before anything else about this device (its free space) is
        // given away.
        if trust == TrustState::Blocked && !duplicate {
            let tx = self.internal_tx.clone();
            let pause = blocked_decline_delay();
            tokio::spawn(async move {
                tokio::time::sleep(pause).await;
                let _ = tx.send(Internal::DeclineBlocked { key });
            });
            return;
        }

        let decision = if duplicate {
            Some(Decision::Busy(DeclineReason::Unspecified))
        } else {
            match trust {
                // Handled above.
                TrustState::Blocked => None,
                _ if !space_ok => Some(Decision::InsufficientSpace),
                TrustState::Trusted => None,
                TrustState::Unknown if prompt_open => {
                    Some(Decision::Busy(DeclineReason::Unspecified))
                }
                TrustState::Unknown if !self.limiter.allow(device, Instant::now()) => {
                    Some(Decision::Busy(DeclineReason::RateLimited))
                }
                TrustState::Unknown => None,
            }
        };

        let summary = summarize(device, sender_name.clone(), &offer);
        let Some(transfer) = self.transfers.get_mut(&key) else {
            return;
        };
        transfer.device_name = sender_name;
        if let Some(decision) = decision {
            // Not shown to the user (protocol.md §7.2, §11).
            if let Some(handle) = &transfer.handle {
                handle.respond(decision);
            }
            return;
        }
        transfer.id = Some(id);
        transfer.total_size = offer.total_size();
        transfer.paths = offer
            .entries()
            .iter()
            .map(|e| (e.entry_id, e.path.clone()))
            .collect();
        transfer.directories = offer
            .entries()
            .iter()
            .filter(|e| offer_kind(e) == Kind::Directory)
            .map(|e| e.entry_id)
            .collect();
        transfer.visible = true;
        transfer.meter = ProgressMeter::new(Instant::now());
        if trust == TrustState::Trusted {
            if let Some(handle) = &transfer.handle {
                handle.respond(Decision::Accept);
            }
            self.emit(Event::OfferAutoAccepted {
                transfer: id,
                offer: summary,
            });
        } else {
            transfer.prompt_pending = true;
            self.emit(Event::IncomingOffer {
                transfer: id,
                offer: summary,
            });
        }
    }

    fn session_finished(&mut self, key: u64, outcome: Outcome) {
        let Some(transfer) = self.transfers.get(&key) else {
            return;
        };
        let id = transfer.id.unwrap_or_default();
        if let Outcome::Declined { reason, .. } = &outcome {
            // The prompt timed out, or the peer declined our offer.
            if transfer.prompt_pending || transfer.direction == Direction::Sending {
                self.emit(Event::OfferResolved {
                    transfer: id,
                    accepted: false,
                    reason: Some(*reason),
                });
            }
        }
        let outcome = match outcome {
            // The protocol counts every entry, folders too; the user is told
            // about files. Every entry has a result by now.
            Outcome::Completed { .. } => TransferOutcome::Completed {
                succeeded: transfer.files_succeeded,
                failed: transfer.files_failed,
            },
            Outcome::Declined {
                status: OfferStatus::InvalidOffer,
                ..
            }
            | Outcome::InvalidOffer(_) => TransferOutcome::Failed(TransferError::InvalidOffer),
            Outcome::Declined { status, reason } => TransferOutcome::Declined { status, reason },
            Outcome::Cancelled { by, .. } => TransferOutcome::Cancelled {
                by_peer: by == Side::Peer,
            },
            Outcome::TimedOut => TransferOutcome::Failed(TransferError::TimedOut),
            Outcome::ProtocolViolation(reason) => {
                TransferOutcome::Failed(TransferError::ProtocolViolation(reason))
            }
            Outcome::ConnectionLost => TransferOutcome::Failed(TransferError::ConnectionLost),
        };
        self.finish_without_session(key, outcome);
    }

    /// Removes a transfer and tells the UI how it ended, if it knew about
    /// it.
    fn finish_without_session(&mut self, key: u64, outcome: TransferOutcome) {
        let Some(mut transfer) = self.transfers.remove(&key) else {
            return;
        };
        if let Some(prep) = transfer.prep.take() {
            prep.abort();
        }
        if !transfer.visible {
            return;
        }
        let id = transfer.id.unwrap_or_default();
        if let Some(handle) = &transfer.handle {
            let bytes = handle.bytes_transferred();
            if let Some((bytes_done, bytes_per_sec)) = transfer.meter.sample(bytes, Instant::now())
            {
                self.emit(Event::TransferProgress {
                    transfer: id,
                    bytes_done,
                    bytes_total: transfer.total_size,
                    bytes_per_sec,
                });
            }
        }
        let _ = self.trust.seen(&transfer.device, &transfer.device_name);
        self.emit(Event::TransferFinished {
            transfer: id,
            direction: transfer.direction,
            outcome,
        });
    }

    fn progress(&mut self) {
        let now = Instant::now();
        let mut events = Vec::new();
        for transfer in self.transfers.values_mut() {
            if !transfer.visible || transfer.prompt_pending {
                continue;
            }
            let Some(handle) = &transfer.handle else {
                continue;
            };
            if let Some((bytes_done, bytes_per_sec)) =
                transfer.meter.sample(handle.bytes_transferred(), now)
            {
                events.push(Event::TransferProgress {
                    transfer: transfer.id.unwrap_or_default(),
                    bytes_done,
                    bytes_total: transfer.total_size,
                    bytes_per_sec,
                });
            }
        }
        for event in events {
            self.emit(event);
        }
    }
}

fn summarize(sender: Fingerprint, sender_name: String, offer: &ValidatedOffer) -> OfferSummary {
    let mut names = Vec::new();
    let mut seen = HashSet::new();
    for entry in offer.entries() {
        let top = entry.path.split('/').next().unwrap_or_default();
        if seen.insert(top.to_owned()) {
            names.push(top.to_owned());
            if names.len() == SUMMARY_NAMES {
                break;
            }
        }
    }
    OfferSummary {
        sender,
        sender_name,
        file_count: offer.file_count() as u64,
        total_size: offer.total_size(),
        names,
    }
}

/// The addresses to put in the QR code: the endpoint's own address, or
/// every interface's when it listens on all of them.
fn pairing_addresses(local: SocketAddr) -> Vec<SocketAddr> {
    let port = local.port();
    if !local.ip().is_unspecified() {
        return vec![local];
    }
    let Ok(interfaces) = if_addrs::get_if_addrs() else {
        return Vec::new();
    };
    let mut addresses: Vec<SocketAddr> = interfaces
        .into_iter()
        .filter(|i| !i.is_loopback())
        .filter(|i| local.is_ipv6() || matches!(i.ip(), IpAddr::V4(_)))
        .map(|i| match i.ip() {
            IpAddr::V6(ip) if ip.is_unicast_link_local() => {
                SocketAddr::V6(SocketAddrV6::new(ip, port, 0, i.index.unwrap_or_default()))
            }
            ip => SocketAddr::new(ip, port),
        })
        .collect();
    // IPv4 first: it's what most networks route.
    addresses.sort_by_key(|a| (a.is_ipv6(), *a));
    addresses.dedup();
    addresses
}

/// The folder the built-in storage saves into: the user's choice, else the
/// app's default.
fn receive_folder(settings: &Settings, config: &CoreConfig) -> Option<std::path::PathBuf> {
    settings
        .receive_folder
        .clone()
        .or_else(|| config.default_receive_folder.clone())
}

/// How long a blocked device waits for its decline: 2 to 6 seconds, like a
/// person reading the offer and saying no.
fn blocked_decline_delay() -> Duration {
    use ring::rand::{SecureRandom, SystemRandom};
    let mut byte = [0u8; 1];
    let _ = SystemRandom::new().fill(&mut byte);
    BLOCKED_DECLINE_MIN + (BLOCKED_DECLINE_SPREAD * u32::from(byte[0])) / 255
}

const BLOCKED_DECLINE_MIN: Duration = Duration::from_secs(2);
const BLOCKED_DECLINE_SPREAD: Duration = Duration::from_secs(4);
