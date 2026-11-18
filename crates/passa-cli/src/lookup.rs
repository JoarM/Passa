//! Finding a device from what the user typed.

use std::net::{IpAddr, SocketAddr, ToSocketAddrs};

use passa_core::{Device, DeviceId, TrustedDevice};

/// What kind of device the user named.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// A `passa://` pairing link.
    Uri(String),
    /// An IP address, with or without a port.
    Address(String),
    /// A name, short fingerprint or device ID to look up. If nothing is
    /// found, it's tried as a host name.
    Query(String),
}

pub fn classify(text: &str) -> Target {
    let text = text.trim();
    if text.len() >= 8 && text[..8].eq_ignore_ascii_case("passa://") {
        return Target::Uri(text.to_owned());
    }
    let is_address = text.parse::<SocketAddr>().is_ok()
        || text.parse::<IpAddr>().is_ok()
        || (text.starts_with('[') && text.contains(']'));
    if is_address {
        Target::Address(text.to_owned())
    } else {
        Target::Query(text.to_owned())
    }
}

/// Passa's default QUIC port, for an address typed without one.
const DEFAULT_PORT: u16 = 47470;

/// The socket addresses a typed `host[:port]` stands for, for recognizing
/// the device found there. Empty if it doesn't resolve.
pub fn addresses_of(text: &str) -> Vec<SocketAddr> {
    let text = text.trim();
    if let Ok(address) = text.parse::<SocketAddr>() {
        return vec![address];
    }
    let bare = text.trim_start_matches('[').trim_end_matches(']');
    let bare = bare.split('%').next().unwrap_or(bare);
    if let Ok(ip) = bare.parse::<IpAddr>() {
        return vec![SocketAddr::new(ip, DEFAULT_PORT)];
    }
    let with_port = if text.contains(':') {
        text.to_owned()
    } else {
        format!("{text}:{DEFAULT_PORT}")
    };
    with_port
        .to_socket_addrs()
        .map(Iterator::collect)
        .unwrap_or_default()
}

/// Whether `device` was reached at one of `wanted` (an IPv6 scope aside).
/// Other devices can be found at the same moment, so the first one found
/// isn't necessarily the one at the typed address.
pub fn is_at(device: &Device, wanted: &[SocketAddr]) -> bool {
    device.addresses.iter().any(|address| {
        wanted
            .iter()
            .any(|w| w.ip() == address.ip() && w.port() == address.port())
    })
}

/// Whether `query` could be a host name to resolve, e.g. `laptop.local` or
/// `my-pc:47470`.
pub fn looks_like_host(query: &str) -> bool {
    query.contains('.') || query.contains(':')
}

/// Whether `query` names `id`: the full device ID, or at least the first 4
/// characters of the fingerprint as shown (dashes optional).
fn id_matches(id: &DeviceId, query: &str) -> bool {
    if id.device_id().eq_ignore_ascii_case(query) {
        return true;
    }
    let shown: String = id.display().chars().filter(|c| *c != '-').collect();
    let typed: String = query
        .chars()
        .filter(|c| *c != '-')
        .collect::<String>()
        .to_ascii_uppercase();
    typed.len() >= 4 && shown.starts_with(&typed)
}

/// Devices matching `query`. An exact name (ignoring case) wins over
/// fingerprint matches.
pub fn find<'a>(devices: &'a [Device], query: &str) -> Vec<&'a Device> {
    let query = query.trim();
    let by_name: Vec<&Device> = devices
        .iter()
        .filter(|d| d.name.eq_ignore_ascii_case(query))
        .collect();
    if !by_name.is_empty() {
        return by_name;
    }
    devices
        .iter()
        .filter(|d| id_matches(&d.id, query))
        .collect()
}

/// The same for the trust store.
pub fn find_trusted<'a>(devices: &'a [TrustedDevice], query: &str) -> Vec<&'a TrustedDevice> {
    let query = query.trim();
    let by_name: Vec<&TrustedDevice> = devices
        .iter()
        .filter(|d| d.name.eq_ignore_ascii_case(query))
        .collect();
    if !by_name.is_empty() {
        return by_name;
    }
    devices
        .iter()
        .filter(|d| id_matches(&d.id, query))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use passa_core::{DeviceType, Fingerprint, TrustState};

    fn device(byte: u8, name: &str) -> Device {
        Device {
            id: Fingerprint::from_bytes([byte; 32]),
            name: name.into(),
            device_type: DeviceType::Laptop,
            addresses: vec![],
            trust: TrustState::Unknown,
        }
    }

    #[test]
    fn the_device_at_an_address_is_recognized() {
        let wanted = addresses_of("127.0.0.1:47490");
        assert_eq!(wanted, [SocketAddr::from(([127, 0, 0, 1], 47490))]);
        assert_eq!(
            addresses_of("10.0.0.2"),
            [SocketAddr::from(([10, 0, 0, 2], 47470))]
        );

        let mut here = device(1, "Phone");
        here.addresses = vec!["10.0.2.15:47490".parse().unwrap(), wanted[0]];
        let mut elsewhere = device(2, "Laptop");
        elsewhere.addresses = vec!["192.168.0.91:47490".parse().unwrap()];
        assert!(is_at(&here, &wanted));
        assert!(!is_at(&elsewhere, &wanted));
    }

    #[test]
    fn classifying() {
        assert_eq!(
            classify("passa://connect?v=1"),
            Target::Uri("passa://connect?v=1".into())
        );
        assert_eq!(classify("PASSA://x"), Target::Uri("PASSA://x".into()));
        for address in ["10.0.0.2", "10.0.0.2:47470", "fe80::1", "[fe80::1%3]:5"] {
            assert_eq!(classify(address), Target::Address(address.into()));
        }
        assert_eq!(classify("Laptop"), Target::Query("Laptop".into()));
        assert_eq!(
            classify("laptop.local"),
            Target::Query("laptop.local".into())
        );
        assert!(looks_like_host("laptop.local"));
        assert!(looks_like_host("pc:47470"));
        assert!(!looks_like_host("Laptop"));
    }

    #[test]
    fn finding_devices() {
        let devices = vec![device(1, "Laptop"), device(2, "Desk"), device(3, "laptop")];
        // Names ignore case, so both laptops match.
        assert_eq!(find(&devices, "LAPTOP").len(), 2);
        assert_eq!(find(&devices, "Desk")[0].id, devices[1].id);
        assert!(find(&devices, "Nope").is_empty());

        // Fingerprints: at least 4 characters, dashes optional.
        let desk = &devices[1].id;
        let shown = desk.display();
        assert_eq!(find(&devices, &shown[..4])[0].id, *desk);
        assert_eq!(
            find(&devices, &shown[..9].to_ascii_lowercase())[0].id,
            *desk
        );
        assert_eq!(find(&devices, &shown.replace('-', ""))[0].id, *desk);
        assert!(find(&devices, &shown[..3]).is_empty());
        assert_eq!(find(&devices, &desk.device_id())[0].id, *desk);
    }
}
