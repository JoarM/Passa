//! mDNS / DNS-SD advertising and browsing of `_ferry._udp` (protocol.md §3.1).

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr, SocketAddrV6};
use std::time::Duration;

use ferry_identity::Fingerprint;
use ferry_protocol::limits::MDNS_SERVICE_TYPE;
use mdns_sd::{ResolvedService, ScopedIp, ServiceDaemon, ServiceEvent, ServiceInfo};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use crate::peer::{
    MAX_DEVICE_NAME_BYTES, Sighting, Source, clean_name, device_type_name, parse_device_type,
};
use crate::{LocalDevice, SourceEvent};

/// The standard mDNS port.
pub const MDNS_PORT: u16 = 5353;

/// How long stopping waits for the "goodbye" announcement to go out.
const GOODBYE_TIMEOUT: Duration = Duration::from_secs(1);

/// Settings for the mDNS source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MdnsConfig {
    /// 5353 normally. Tests can use another port to stay off the real
    /// network service.
    pub port: u16,
}

impl Default for MdnsConfig {
    fn default() -> Self {
        Self { port: MDNS_PORT }
    }
}

/// A running mDNS source.
pub(crate) struct MdnsSource {
    daemon: ServiceDaemon,
    local: LocalDevice,
    events: mpsc::UnboundedSender<SourceEvent>,
    /// Full name of our registered service, while advertising.
    registered: Option<String>,
    browser: JoinHandle<()>,
}

impl std::fmt::Debug for MdnsSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MdnsSource")
            .field("registered", &self.registered)
            .finish_non_exhaustive()
    }
}

impl MdnsSource {
    pub(crate) fn start(
        config: &MdnsConfig,
        local: LocalDevice,
        advertising: bool,
        events: mpsc::UnboundedSender<SourceEvent>,
    ) -> Result<Self, mdns_sd::Error> {
        let daemon = if config.port == MDNS_PORT {
            ServiceDaemon::new()?
        } else {
            ServiceDaemon::new_with_port(config.port)?
        };
        let browser = browse(&daemon, local.device_id, events.clone())?;
        let mut source = Self {
            daemon,
            local,
            events,
            registered: None,
            browser,
        };
        if advertising {
            source.register()?;
        }
        Ok(source)
    }

    fn register(&mut self) -> Result<(), mdns_sd::Error> {
        self.unregister();
        let info = service_info(&self.local)?;
        let fullname = info.get_fullname().to_owned();
        self.daemon.register(info)?;
        self.registered = Some(fullname);
        Ok(())
    }

    fn unregister(&mut self) -> Option<mdns_sd::Receiver<mdns_sd::UnregisterStatus>> {
        let fullname = self.registered.take()?;
        self.daemon.unregister(&fullname).ok()
    }

    pub(crate) fn set_local(&mut self, local: LocalDevice) {
        self.local = local;
        if self.registered.is_some() {
            let _ = self.register();
        }
    }

    pub(crate) fn set_advertising(&mut self, advertising: bool) {
        match (advertising, self.registered.is_some()) {
            (true, false) => {
                let _ = self.register();
            }
            (false, true) => {
                self.unregister();
            }
            _ => {}
        }
    }

    /// Browses again, which sends fresh queries on the current interfaces.
    /// mdns-sd notices new interfaces by itself.
    pub(crate) fn network_changed(&mut self) {
        let _ = self.daemon.stop_browse(MDNS_SERVICE_TYPE);
        self.browser.abort();
        if let Ok(browser) = browse(&self.daemon, self.local.device_id, self.events.clone()) {
            self.browser = browser;
        }
    }

    /// Says goodbye (so peers drop us at once) and shuts the daemon down.
    pub(crate) async fn stop(mut self) {
        self.browser.abort();
        if let Some(status) = self.unregister() {
            let _ = tokio::time::timeout(GOODBYE_TIMEOUT, status.recv_async()).await;
        }
        let _ = self.daemon.shutdown();
    }
}

fn browse(
    daemon: &ServiceDaemon,
    local: Fingerprint,
    events: mpsc::UnboundedSender<SourceEvent>,
) -> Result<JoinHandle<()>, mdns_sd::Error> {
    let receiver = daemon.browse(MDNS_SERVICE_TYPE)?;
    Ok(tokio::spawn(async move {
        // Full service name → device ID, to handle removals.
        let mut names: HashMap<String, Fingerprint> = HashMap::new();
        while let Ok(event) = receiver.recv_async().await {
            match event {
                ServiceEvent::ServiceResolved(service) => {
                    let Some(sighting) = sighting(&service) else {
                        continue;
                    };
                    if sighting.device_id == local {
                        continue;
                    }
                    names.insert(service.fullname.clone(), sighting.device_id);
                    let _ = events.send(SourceEvent::Seen(sighting));
                }
                ServiceEvent::ServiceRemoved(_, fullname) => {
                    if let Some(device_id) = names.remove(&fullname) {
                        // Another instance name may still point at the same
                        // device (e.g. after a rename).
                        if !names.values().any(|id| *id == device_id) {
                            let _ = events.send(SourceEvent::Gone(device_id, Source::Mdns));
                        }
                    }
                }
                _ => {}
            }
        }
    }))
}

/// Our service: `<name> (<short id>)._ferry._udp.local.` with the TXT
/// record from protocol.md §3.1.
fn service_info(local: &LocalDevice) -> Result<ServiceInfo, mdns_sd::Error> {
    let device_id = local.device_id.device_id();
    let name = clean_name(&local.name);
    let instance = instance_name(&name, &local.device_id);
    let host = format!("ferry-{}.local.", &device_id[..16]);
    let properties: HashMap<String, String> = [
        ("v", "1".to_owned()),
        ("id", device_id.clone()),
        ("n", name),
        ("t", device_type_name(local.device_type).to_owned()),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v))
    .collect();
    Ok(ServiceInfo::new(
        MDNS_SERVICE_TYPE,
        &instance,
        &host,
        "",
        local.port,
        properties,
    )?
    .enable_addr_auto())
}

/// The device name plus the short fingerprint, so two devices with the same
/// name get different instance names. At most 63 bytes, a DNS label.
fn instance_name(name: &str, device_id: &Fingerprint) -> String {
    let suffix = format!(" ({})", device_id.short());
    let mut base = String::new();
    for c in name.chars() {
        if base.len() + c.len_utf8() + suffix.len() > MAX_DEVICE_NAME_BYTES {
            break;
        }
        base.push(c);
    }
    format!("{}{suffix}", base.trim_end())
}

/// Reads a resolved service. `None` if it isn't a valid version 1 record.
fn sighting(service: &ResolvedService) -> Option<Sighting> {
    let txt = &service.txt_properties;
    if txt.get_property_val_str("v") != Some("1") || service.port == 0 {
        return None;
    }
    let device_id = Fingerprint::parse_device_id(txt.get_property_val_str("id")?).ok()?;
    let name = txt.get_property_val_str("n").unwrap_or_default();
    let device_type = parse_device_type(txt.get_property_val_str("t").unwrap_or_default());
    let mut addresses: Vec<SocketAddr> = service
        .addresses
        .iter()
        .filter_map(|address| socket_address(address, service.port))
        .collect();
    addresses.sort();
    addresses.dedup();
    Some(Sighting {
        device_id,
        name: name.to_owned(),
        device_type,
        addresses,
        source: Source::Mdns,
        expires: None,
    })
}

fn socket_address(address: &ScopedIp, port: u16) -> Option<SocketAddr> {
    match address {
        ScopedIp::V4(v4) => Some(SocketAddr::new(IpAddr::V4(*v4.addr()), port)),
        ScopedIp::V6(v6) => {
            let ip = *v6.addr();
            // Link-local addresses only work with their interface.
            let scope = if ip.is_unicast_link_local() {
                v6.scope_id().index
            } else {
                0
            };
            Some(SocketAddr::V6(SocketAddrV6::new(ip, port, 0, scope)))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferry_protocol::proto::DeviceType;

    fn local(name: &str) -> LocalDevice {
        LocalDevice {
            device_id: Fingerprint::from_bytes([3; 32]),
            name: name.into(),
            device_type: DeviceType::Phone,
            port: 47470,
        }
    }

    #[test]
    fn instance_names_are_unique_and_short() {
        let id = Fingerprint::from_bytes([3; 32]);
        assert_eq!(
            instance_name("Joar's Phone", &id),
            format!("Joar's Phone ({})", id.short())
        );
        let long = instance_name(&"x".repeat(100), &id);
        assert_eq!(long.len(), 63);
        assert!(long.ends_with(&format!(" ({})", id.short())));
    }

    #[test]
    fn service_record() {
        let info = service_info(&local("Phone")).unwrap();
        let id = Fingerprint::from_bytes([3; 32]).device_id();
        assert_eq!(info.get_property_val_str("v"), Some("1"));
        assert_eq!(info.get_property_val_str("id"), Some(id.as_str()));
        assert_eq!(info.get_property_val_str("n"), Some("Phone"));
        assert_eq!(info.get_property_val_str("t"), Some("phone"));
        assert_eq!(info.get_port(), 47470);
        assert!(info.get_hostname().starts_with("ferry-"));
        assert!(info.get_fullname().ends_with("._ferry._udp.local."));
    }
}
