//! The UniFFI surface (architecture.md §3.8 and §4): the only crate the
//! platform apps link to.
//!
//! It wraps `passa_core::PassaCore` and converts its types to FFI-friendly
//! ones. Device and transfer IDs become strings, paths become strings, and
//! the platform interfaces (`EventListener`, `StorageProvider`,
//! `SecretStore`) are implemented by the apps.

mod platform;
mod types;

use std::sync::Arc;

use passa_core as pc;

pub use platform::{
    EventListener, OutputFile, PlatformFile, SecretStore, StorageError, StorageProvider,
};
pub use types::*;

use platform::{ListenerAdapter, SecretAdapter, StorageAdapter};

uniffi::setup_scaffolding!();

/// Version of the core library, so each platform can check it loaded the
/// library it was built against.
#[uniffi::export]
pub fn core_version() -> String {
    pc::VERSION.to_owned()
}

/// An English description of a transfer error, e.g. for logs or as a
/// fallback when the app has no translation.
#[uniffi::export]
pub fn transfer_error_message(error: TransferError) -> String {
    pc::TransferError::from(error).to_string()
}

/// The engine. Create one per app (or per iOS share extension). Dropping
/// the last reference stops it and waits up to a few seconds for the
/// engine to finish; don't drop it from a thread the event listener waits
/// for.
#[derive(uniffi::Object)]
pub struct PassaCore {
    inner: pc::PassaCore,
}

impl std::fmt::Debug for PassaCore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PassaCore").finish_non_exhaustive()
    }
}

fn transfer(id: &str) -> Result<pc::TransferId, CoreError> {
    types::parse_transfer_id(id).ok_or(CoreError::UnknownTransfer)
}

#[uniffi::export]
impl PassaCore {
    /// Creates the engine with the built-in storage, which saves received
    /// files in the receive folder (Windows, macOS). Loads or creates the
    /// identity, settings and trust store. Nothing touches the network
    /// until `start`.
    #[uniffi::constructor]
    pub fn new(
        config: CoreConfig,
        listener: Arc<dyn EventListener>,
        secrets: Arc<dyn SecretStore>,
    ) -> Result<Arc<Self>, CoreError> {
        Self::create(config, listener, None, secrets)
    }

    /// Creates the engine with a platform storage provider (Android, iOS).
    #[uniffi::constructor]
    pub fn with_storage(
        config: CoreConfig,
        listener: Arc<dyn EventListener>,
        storage: Arc<dyn StorageProvider>,
        secrets: Arc<dyn SecretStore>,
    ) -> Result<Arc<Self>, CoreError> {
        Self::create(config, listener, Some(storage), secrets)
    }

    // Lifecycle

    /// Starts listening, discovery and advertising (if receiving is on).
    pub fn start(&self) {
        self.inner.start();
    }

    /// Ends discovery and listening, and cancels transfers.
    pub fn stop(&self) {
        self.inner.stop();
    }

    /// Call when the network changes (Wi-Fi joined, address changed).
    pub fn network_changed(&self) {
        self.inner.network_changed();
    }

    // Settings

    pub fn set_receiving(&self, enabled: bool) {
        self.inner.set_receiving(enabled);
    }

    /// Off while the app can't receive (e.g. Android in the background):
    /// other devices drop this one at once. Not saved; on at start.
    pub fn set_visible(&self, visible: bool) {
        self.inner.set_visible(visible);
    }

    pub fn set_device_name(&self, name: String) {
        self.inner.set_device_name(name);
    }

    /// Where the built-in storage saves files.
    pub fn set_receive_folder(&self, path: String) {
        self.inner.set_receive_folder(path.into());
    }

    // Devices

    /// A snapshot of the devices that can be sent to.
    pub fn devices(&self) -> Vec<Device> {
        self.inner.devices().into_iter().map(Into::into).collect()
    }

    pub fn this_device(&self) -> ThisDevice {
        self.inner.this_device().into()
    }

    /// Trusted and blocked devices.
    pub fn trusted_devices(&self) -> Vec<TrustedDevice> {
        self.inner
            .trusted_devices()
            .into_iter()
            .map(Into::into)
            .collect()
    }

    /// The `passa://` link for the QR code. `None` until started.
    pub fn pairing_uri(&self) -> Option<String> {
        self.inner.pairing_uri()
    }

    /// Connects to the device in a `passa://` link and returns its ID. With
    /// `trust`, the link was scanned in person, so the device is trusted
    /// without comparing codes.
    pub fn connect_uri(&self, uri: String, trust: bool) -> Result<String, CoreError> {
        let id = self.inner.connect_uri(&uri, trust)?;
        Ok(types::device_id(&id))
    }

    /// Connects to an address ("192.168.1.20", "host.local:47470") to learn
    /// the device's identity. It then arrives as `DeviceFound`.
    pub fn connect_address(&self, address: String) -> Result<(), CoreError> {
        Ok(self.inner.connect_address(&address)?)
    }

    // Transfers

    /// Starts sending and returns the transfer ID. Progress and the result
    /// arrive as events.
    pub fn send(&self, device: String, items: Vec<SendItem>) -> Result<String, CoreError> {
        let device = types::parse_device_id(&device)?;
        let items = items.into_iter().map(Into::into).collect();
        let id = self.inner.send(device, items)?;
        Ok(types::transfer_id(&id))
    }

    pub fn respond_to_offer(&self, transfer_id: String, accept: bool) -> Result<(), CoreError> {
        self.inner.respond_to_offer(transfer(&transfer_id)?, accept);
        Ok(())
    }

    pub fn cancel_transfer(&self, transfer_id: String) -> Result<(), CoreError> {
        self.inner.cancel_transfer(transfer(&transfer_id)?);
        Ok(())
    }

    // Trust

    /// Starts comparing verification codes with a device the user can see
    /// in a transfer. Without one: `NotConnected`.
    pub fn trust_device(&self, device: String) -> Result<(), CoreError> {
        Ok(self.inner.trust_device(types::parse_device_id(&device)?)?)
    }

    /// The user's answer to "Does the other device show the same code?".
    pub fn confirm_verification(&self, device: String, matched: bool) -> Result<(), CoreError> {
        self.inner
            .confirm_verification(types::parse_device_id(&device)?, matched);
        Ok(())
    }

    pub fn untrust_device(&self, device: String) -> Result<(), CoreError> {
        self.inner.untrust_device(types::parse_device_id(&device)?);
        Ok(())
    }

    pub fn block_device(&self, device: String) -> Result<(), CoreError> {
        self.inner.block_device(types::parse_device_id(&device)?);
        Ok(())
    }

    // External discovery (iOS)

    pub fn report_peer(&self, peer: ExternalPeer) -> Result<(), CoreError> {
        self.inner.report_peer(peer.try_into()?);
        Ok(())
    }

    pub fn remove_peer(&self, device: String) -> Result<(), CoreError> {
        self.inner.remove_peer(types::parse_device_id(&device)?);
        Ok(())
    }
}

impl PassaCore {
    fn create(
        config: CoreConfig,
        listener: Arc<dyn EventListener>,
        storage: Option<Arc<dyn StorageProvider>>,
        secrets: Arc<dyn SecretStore>,
    ) -> Result<Arc<Self>, CoreError> {
        let storage =
            storage.map(|s| Arc::new(StorageAdapter(s)) as Arc<dyn passa_storage::StorageProvider>);
        let inner = pc::PassaCore::new(
            config.try_into()?,
            Arc::new(ListenerAdapter(listener)),
            storage,
            Arc::new(SecretAdapter(secrets)),
        )?;
        Ok(Arc::new(Self { inner }))
    }
}
