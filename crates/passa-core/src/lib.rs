//! The engine (architecture.md §3.7).
//!
//! [`PassaCore`] ties discovery, transport, storage and trust together
//! behind a synchronous API: commands return at once, and everything else
//! is reported as [`Event`]s to an [`EventListener`] on one dedicated
//! thread. The engine owns its own tokio runtime, so apps never see async
//! code. `passa-ffi` exposes this API to the platforms; `passa-cli` and the
//! tests use it directly.

mod api;
mod engine;
mod limits;
mod offer;
mod store;

use std::path::PathBuf;
use std::sync::mpsc as std_mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use passa_discovery::address::{ManualAddress, PairingUri};
use passa_identity::{Identity, SecretStore};
use passa_storage::{FsStorage, StorageProvider};
use ring::rand::{SecureRandom, SystemRandom};
use tokio::sync::{mpsc, oneshot};

pub use api::*;
pub use passa_discovery::{ExternalPeer, MdnsConfig, UdpConfig};
pub use passa_transport::BindOptions;

use engine::{Command, Engine, Parts, Shared};
use store::{Settings, TrustStore};

/// Version of the core library.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// How long dropping `PassaCore` waits for the engine to stop.
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(5);

/// The engine. Create one per app (or per iOS share extension).
pub struct PassaCore {
    runtime: Option<tokio::runtime::Runtime>,
    commands: mpsc::UnboundedSender<engine::Command>,
    shared: Arc<Mutex<Shared>>,
    event_thread: Option<thread::JoinHandle<()>>,
    random: SystemRandom,
}

impl std::fmt::Debug for PassaCore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PassaCore").finish_non_exhaustive()
    }
}

impl PassaCore {
    /// Loads (or creates) the identity, settings and trust store. Nothing
    /// touches the network until [`start`](Self::start).
    ///
    /// Without a `storage` provider, files are saved by the built-in
    /// `FsStorage` in the receive folder from the settings, or
    /// `config.default_receive_folder`.
    pub fn new(
        config: CoreConfig,
        listener: Arc<dyn EventListener>,
        storage: Option<Arc<dyn StorageProvider>>,
        secrets: Arc<dyn SecretStore>,
    ) -> Result<Self, CoreError> {
        std::fs::create_dir_all(&config.data_dir).map_err(|e| CoreError::Storage(e.to_string()))?;
        let identity =
            Identity::load_or_create(&*secrets).map_err(|e| CoreError::Identity(e.to_string()))?;
        let settings_path = config.data_dir.join("settings.json");
        let (settings, corrupt_settings) =
            Settings::load(&settings_path).map_err(|e| CoreError::Storage(e.to_string()))?;
        let (trust, corrupt_trust) = TrustStore::load(config.data_dir.join("trust.json"))
            .map_err(|e| CoreError::Storage(e.to_string()))?;

        let journal_path = config.data_dir.join("partial-files");
        let built_in_storage = storage.is_none();
        let storage: Arc<dyn StorageProvider> = match storage {
            Some(storage) => storage,
            None => {
                let folder = settings
                    .receive_folder
                    .clone()
                    .or_else(|| config.default_receive_folder.clone())
                    .ok_or_else(|| {
                        CoreError::InvalidArgument(
                            "no receive folder and no storage provider".into(),
                        )
                    })?;
                // Delete partial files left by a crash before creating new ones.
                FsStorage::recover_journal(&journal_path);
                Arc::new(FsStorage::new(folder).with_journal(&journal_path))
            }
        };

        let (event_tx, event_rx) = std_mpsc::channel::<Event>();
        let event_thread = thread::Builder::new()
            .name("passa-events".into())
            .spawn(move || {
                for event in event_rx {
                    listener.on_event(event);
                }
            })
            .map_err(|e| CoreError::Storage(e.to_string()))?;
        for moved in [corrupt_settings, corrupt_trust].into_iter().flatten() {
            let _ = event_tx.send(Event::Error {
                error: CoreError::Storage(format!(
                    "a settings file couldn't be read and was moved to {}",
                    moved.display()
                )),
            });
        }

        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("passa-core")
            .enable_all()
            .build()
            .map_err(|e| CoreError::Storage(e.to_string()))?;

        let name = settings
            .device_name
            .clone()
            .unwrap_or_else(|| passa_discovery::peer::clean_name(&config.default_device_name));
        let shared = Arc::new(Mutex::new(Engine::initial_shared(
            &identity,
            name,
            &config,
            &settings,
            &trust,
            built_in_storage,
        )));
        let (commands, commands_rx) = mpsc::unbounded_channel();
        let parts = Parts {
            config,
            identity,
            settings,
            settings_path,
            trust,
            storage,
            built_in_storage,
            journal_path,
            events: event_tx,
            shared: shared.clone(),
        };
        // The engine binds sockets, so it's created inside the runtime.
        runtime.spawn(async move { Engine::new(parts).run(commands_rx).await });

        Ok(Self {
            runtime: Some(runtime),
            commands,
            shared,
            event_thread: Some(event_thread),
            random: SystemRandom::new(),
        })
    }

    fn command(&self, command: Command) -> Result<(), CoreError> {
        self.commands.send(command).map_err(|_| CoreError::Stopped)
    }

    fn shared(&self) -> Shared {
        self.shared
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    // Lifecycle

    /// Starts listening, discovery and advertising (if receiving is on).
    pub fn start(&self) {
        let _ = self.command(Command::Start);
    }

    /// Cancels transfers, stops discovery and closes the endpoint. Blocks
    /// until done (at most a few seconds). [`start`](Self::start) can be
    /// called again afterwards.
    pub fn stop(&self) {
        let (done_tx, done_rx) = std_mpsc::channel();
        if self.command(Command::Stop(done_tx)).is_ok() {
            let _ = done_rx.recv_timeout(SHUTDOWN_TIMEOUT);
        }
    }

    /// The network changed: look for devices again and re-announce.
    pub fn network_changed(&self) {
        let _ = self.command(Command::NetworkChanged);
    }

    // Settings

    /// Turns receiving on or off. Off stops advertising and refuses
    /// incoming connections; other devices are still found.
    pub fn set_receiving(&self, enabled: bool) {
        let _ = self.command(Command::SetReceiving(enabled));
    }

    /// Whether other devices are told about this one, for apps that can't
    /// receive while they're in the background (Android, unless it keeps
    /// receiving in the background). Off says goodbye, so other devices drop
    /// this one at once; on announces it again. Not saved, and on at start.
    /// Doesn't change the receiving setting, and devices are still found.
    pub fn set_visible(&self, visible: bool) {
        let _ = self.command(Command::SetVisible(visible));
    }

    pub fn set_device_name(&self, name: String) {
        let _ = self.command(Command::SetDeviceName(name));
    }

    /// Changes where the built-in storage saves files.
    pub fn set_receive_folder(&self, folder: PathBuf) {
        let _ = self.command(Command::SetReceiveFolder(folder));
    }

    // Devices

    /// Devices that can be sent to, sorted by name.
    pub fn devices(&self) -> Vec<Device> {
        self.shared().devices
    }

    pub fn this_device(&self) -> ThisDevice {
        self.shared().this_device
    }

    /// Trusted and blocked devices.
    pub fn trusted_devices(&self) -> Vec<TrustedDevice> {
        self.shared().trusted
    }

    /// The `passa://` link to show as a QR code, once started.
    pub fn pairing_uri(&self) -> Option<String> {
        self.shared().pairing.map(|p| p.to_uri())
    }

    /// Adds the device from a scanned QR code. With `trust`, it is trusted
    /// at once: the code was scanned in person (protocol.md §3.3).
    pub fn connect_uri(&self, uri: &str, trust: bool) -> Result<DeviceId, CoreError> {
        let uri = PairingUri::parse(uri).map_err(|e| CoreError::InvalidArgument(e.to_string()))?;
        if !self.shared().started {
            return Err(CoreError::Stopped);
        }
        let device = uri.device_id;
        self.command(Command::ConnectUri { uri, trust })?;
        Ok(device)
    }

    /// Connects to a typed `host[:port]` to find out which device it is.
    /// The device then appears with `DeviceFound`; failures arrive as
    /// `Event::Error`.
    pub fn connect_address(&self, address: &str) -> Result<(), CoreError> {
        let address =
            ManualAddress::parse(address).map_err(|e| CoreError::InvalidArgument(e.to_string()))?;
        self.command(Command::ConnectAddress(address))
    }

    // Transfers

    /// Starts sending. Progress and the result arrive as events.
    pub fn send(&self, device: DeviceId, items: Vec<SendItem>) -> Result<TransferId, CoreError> {
        if items.is_empty() {
            return Err(CoreError::InvalidArgument("nothing to send".into()));
        }
        if !self.shared().devices.iter().any(|d| d.id == device) {
            return Err(CoreError::UnknownDevice);
        }
        let mut id = [0u8; 16];
        self.random
            .fill(&mut id)
            .map_err(|_| CoreError::Identity("random number generator failed".into()))?;
        self.command(Command::Send { id, device, items })?;
        Ok(id)
    }

    /// Answers an `IncomingOffer`.
    pub fn respond_to_offer(&self, transfer: TransferId, accept: bool) {
        let _ = self.command(Command::Respond { transfer, accept });
    }

    pub fn cancel_transfer(&self, transfer: TransferId) {
        let _ = self.command(Command::Cancel(transfer));
    }

    // Trust

    /// Starts comparing verification codes with a device there is a
    /// transfer with (protocol.md §7.3). The device is trusted once the
    /// user confirms the codes match.
    pub fn trust_device(&self, device: DeviceId) -> Result<(), CoreError> {
        let (reply, answer) = oneshot::channel();
        self.command(Command::Trust { device, reply })?;
        answer.blocking_recv().map_err(|_| CoreError::Stopped)?
    }

    /// The user compared the codes after `VerificationCode` with
    /// `requested_by_peer: false`.
    pub fn confirm_verification(&self, device: DeviceId, matched: bool) {
        let _ = self.command(Command::ConfirmVerification { device, matched });
    }

    pub fn untrust_device(&self, device: DeviceId) {
        let _ = self.command(Command::SetTrust {
            device,
            state: TrustState::Unknown,
        });
    }

    pub fn block_device(&self, device: DeviceId) {
        let _ = self.command(Command::SetTrust {
            device,
            state: TrustState::Blocked,
        });
    }

    // External discovery (iOS)

    pub fn report_peer(&self, peer: ExternalPeer) {
        let _ = self.command(Command::ReportPeer(peer));
    }

    pub fn remove_peer(&self, device: DeviceId) {
        let _ = self.command(Command::RemovePeer(device));
    }
}

impl Drop for PassaCore {
    fn drop(&mut self) {
        self.stop();
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_timeout(Duration::from_secs(1));
        }
        // The engine is gone, so the event channel is closed and the thread
        // ends after delivering what's queued. Don't wait for it from inside
        // a listener callback.
        if let Some(thread) = self.event_thread.take()
            && thread.thread().id() != thread::current().id()
        {
            let _ = thread.join();
        }
    }
}
