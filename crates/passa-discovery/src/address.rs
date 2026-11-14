//! QR code pairing links and manually entered addresses (protocol.md §3.3).

use std::fmt;
use std::net::{IpAddr, Ipv6Addr, SocketAddr, SocketAddrV6};

use passa_identity::Fingerprint;
use passa_protocol::limits::DEFAULT_QUIC_PORT;

const URI_PREFIX: &str = "passa://connect?";

/// Links longer than this are rejected before parsing.
const MAX_URI_LEN: usize = 2_048;

/// The contents of a pairing link: who the receiver is and where to reach
/// it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairingUri {
    pub device_id: Fingerprint,
    /// All with the same port.
    pub addresses: Vec<SocketAddr>,
}

impl PairingUri {
    /// Formats the link, e.g.
    /// `passa://connect?v=1&h=192.168.1.20&h=fe80::1%253&p=47470&id=…`.
    /// The port is taken from the first address. IPv6 scopes are written as
    /// interface numbers.
    pub fn to_uri(&self) -> String {
        let port = self
            .addresses
            .first()
            .map_or(DEFAULT_QUIC_PORT, SocketAddr::port);
        let mut uri = format!("{URI_PREFIX}v=1");
        for address in &self.addresses {
            uri.push_str("&h=");
            match address {
                SocketAddr::V4(v4) => uri.push_str(&v4.ip().to_string()),
                SocketAddr::V6(v6) => {
                    uri.push_str(&v6.ip().to_string());
                    if v6.scope_id() != 0 {
                        uri.push_str(&format!("%25{}", v6.scope_id()));
                    }
                }
            }
        }
        uri.push_str(&format!("&p={port}&id={}", self.device_id.device_id()));
        uri
    }

    /// Parses a link from a QR code.
    ///
    /// Unknown parameters are ignored, so newer versions can add some.
    /// Addresses that can't be parsed are skipped, but at least one must
    /// work. IPv6 scopes may be interface numbers (`%253`) or, where the
    /// interface exists on this device, names (`%25en0`).
    pub fn parse(uri: &str) -> Result<Self, AddressError> {
        if uri.len() > MAX_URI_LEN {
            return Err(AddressError::InvalidUri("too long"));
        }
        let query = strip_prefix_ignore_case(uri.trim(), URI_PREFIX)
            .ok_or(AddressError::InvalidUri("not a passa://connect link"))?;

        let mut version = None;
        let mut hosts = Vec::new();
        let mut port = None;
        let mut device_id = None;
        for pair in query.split('&').filter(|p| !p.is_empty()) {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            let value = percent_decode(value).ok_or(AddressError::InvalidUri("bad % escape"))?;
            match key {
                "v" => version = Some(value),
                "h" => hosts.push(value),
                "p" => port = Some(value),
                "id" => device_id = Some(value),
                _ => {}
            }
        }

        match version.as_deref() {
            Some("1") => {}
            Some(_) => return Err(AddressError::UnsupportedVersion),
            None => return Err(AddressError::InvalidUri("missing v")),
        }
        let device_id = device_id
            .and_then(|id| Fingerprint::parse_device_id(&id).ok())
            .ok_or(AddressError::InvalidUri("missing or invalid id"))?;
        let port = port
            .and_then(|p| p.parse::<u16>().ok())
            .filter(|&p| p != 0)
            .ok_or(AddressError::InvalidUri("missing or invalid p"))?;
        let addresses: Vec<SocketAddr> = hosts
            .iter()
            .filter_map(|host| parse_ip(host))
            .map(|ip| with_port(ip, port))
            .collect();
        if addresses.is_empty() {
            return Err(AddressError::InvalidUri("no usable address"));
        }
        Ok(Self {
            device_id,
            addresses,
        })
    }
}

/// An address the user typed: `host[:port]` (protocol.md §3.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManualAddress {
    /// An IP address, with the default port if none was given.
    Socket(SocketAddr),
    /// A host name that still needs resolving, e.g. `laptop.local`.
    Host { host: String, port: u16 },
}

impl ManualAddress {
    /// Parses `192.168.1.20`, `192.168.1.20:5000`, `fe80::1`,
    /// `[fe80::1%3]:5000`, `laptop.local` or `laptop.local:5000`.
    pub fn parse(input: &str) -> Result<Self, AddressError> {
        let input = input.trim();
        if input.is_empty() {
            return Err(AddressError::InvalidAddress);
        }
        if let Ok(address) = input.parse::<SocketAddr>() {
            return check_port(address.port()).map(|_| Self::Socket(address));
        }
        // Bracketed IPv6 without a port, or with a named scope.
        if let Some(rest) = input.strip_prefix('[') {
            let (ip, after) = rest.split_once(']').ok_or(AddressError::InvalidAddress)?;
            let ip = parse_ip(ip).ok_or(AddressError::InvalidAddress)?;
            let port = match after {
                "" => DEFAULT_QUIC_PORT,
                _ => parse_port(
                    after
                        .strip_prefix(':')
                        .ok_or(AddressError::InvalidAddress)?,
                )?,
            };
            return Ok(Self::Socket(with_port(ip, port)));
        }
        if let Some(ip) = parse_ip(input) {
            return Ok(Self::Socket(with_port(ip, DEFAULT_QUIC_PORT)));
        }
        let (host, port) = match input.rsplit_once(':') {
            Some((host, port)) => (host, parse_port(port)?),
            None => (input, DEFAULT_QUIC_PORT),
        };
        if !is_host_name(host) {
            return Err(AddressError::InvalidAddress);
        }
        Ok(Self::Host {
            host: host.to_ascii_lowercase(),
            port,
        })
    }

    /// Resolves the address. Host names are looked up with the system
    /// resolver, which also handles `.local` names on most systems.
    pub async fn resolve(&self) -> Result<Vec<SocketAddr>, AddressError> {
        match self {
            Self::Socket(address) => Ok(vec![*address]),
            Self::Host { host, port } => {
                let addresses: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), *port))
                    .await
                    .map_err(|_| AddressError::NotFound)?
                    .collect();
                if addresses.is_empty() {
                    Err(AddressError::NotFound)
                } else {
                    Ok(addresses)
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddressError {
    /// Not a valid pairing link. The text says what's wrong.
    InvalidUri(&'static str),
    /// The link is from a newer, incompatible version.
    UnsupportedVersion,
    /// Not a valid `host[:port]`.
    InvalidAddress,
    /// The host name couldn't be resolved.
    NotFound,
}

impl fmt::Display for AddressError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidUri(reason) => write!(f, "invalid pairing link: {reason}"),
            Self::UnsupportedVersion => {
                f.write_str("the pairing link is from a newer version of the app")
            }
            Self::InvalidAddress => f.write_str("not a valid address"),
            Self::NotFound => f.write_str("the host name couldn't be found"),
        }
    }
}

impl std::error::Error for AddressError {}

fn check_port(port: u16) -> Result<u16, AddressError> {
    if port == 0 {
        Err(AddressError::InvalidAddress)
    } else {
        Ok(port)
    }
}

fn parse_port(port: &str) -> Result<u16, AddressError> {
    port.parse::<u16>()
        .map_err(|_| AddressError::InvalidAddress)
        .and_then(check_port)
}

/// An IP, or an IPv6 address with a `%scope` given as a number or an
/// interface name on this device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScopedIp {
    Plain(IpAddr),
    V6(Ipv6Addr, u32),
}

fn parse_ip(text: &str) -> Option<ScopedIp> {
    if let Ok(ip) = text.parse::<IpAddr>() {
        return Some(ScopedIp::Plain(ip));
    }
    let (ip, scope) = text.split_once('%')?;
    let ip: Ipv6Addr = ip.parse().ok()?;
    let scope = match scope.parse::<u32>() {
        Ok(index) => index,
        Err(_) => interface_index(scope)?,
    };
    Some(ScopedIp::V6(ip, scope))
}

fn interface_index(name: &str) -> Option<u32> {
    if_addrs::get_if_addrs()
        .ok()?
        .into_iter()
        .find(|interface| interface.name == name)
        .and_then(|interface| interface.index)
}

fn with_port(ip: ScopedIp, port: u16) -> SocketAddr {
    match ip {
        ScopedIp::Plain(ip) => SocketAddr::new(ip, port),
        ScopedIp::V6(ip, scope) => SocketAddr::V6(SocketAddrV6::new(ip, port, 0, scope)),
    }
}

/// Letters, digits, `-` and `.`, as in DNS names.
fn is_host_name(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 253
        && host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

fn strip_prefix_ignore_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &text[prefix.len()..])
}

/// Decodes `%XX` escapes. Returns `None` for a broken escape or bytes that
/// aren't UTF-8.
fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = text.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id() -> Fingerprint {
        Fingerprint::from_bytes([0x5a; 32])
    }

    fn addr(s: &str) -> SocketAddr {
        s.parse().unwrap()
    }

    #[test]
    fn pairing_uri_round_trip() {
        let uri = PairingUri {
            device_id: id(),
            addresses: vec![addr("192.168.1.20:47470"), addr("[fe80::1%3]:47470")],
        };
        let text = uri.to_uri();
        assert_eq!(
            text,
            format!(
                "passa://connect?v=1&h=192.168.1.20&h=fe80::1%253&p=47470&id={}",
                id().device_id()
            )
        );
        assert_eq!(PairingUri::parse(&text), Ok(uri));
    }

    #[test]
    fn pairing_uri_from_the_spec() {
        let text = format!(
            "PASSA://connect?v=1&h=192.168.1.20&h=2001:db8::5&p=5000&id={}&future=x",
            id().device_id().to_ascii_uppercase()
        );
        let uri = PairingUri::parse(&text).unwrap();
        assert_eq!(uri.device_id, id());
        assert_eq!(
            uri.addresses,
            [addr("192.168.1.20:5000"), addr("[2001:db8::5]:5000")]
        );
    }

    #[test]
    fn pairing_uri_skips_unusable_addresses() {
        let text = format!(
            "passa://connect?v=1&h=not-an-ip&h=fe80::1%25no-such-interface-xyz&h=10.0.0.1&p=1&id={}",
            id().device_id()
        );
        assert_eq!(
            PairingUri::parse(&text).unwrap().addresses,
            [addr("10.0.0.1:1")]
        );
    }

    #[test]
    fn pairing_uri_errors() {
        let id = id().device_id();
        let cases = [
            (
                "https://example.com",
                AddressError::InvalidUri("not a passa://connect link"),
            ),
            (
                &format!("passa://connect?v=2&h=10.0.0.1&p=1&id={id}"),
                AddressError::UnsupportedVersion,
            ),
            (
                &format!("passa://connect?h=10.0.0.1&p=1&id={id}"),
                AddressError::InvalidUri("missing v"),
            ),
            (
                "passa://connect?v=1&h=10.0.0.1&p=1&id=abc",
                AddressError::InvalidUri("missing or invalid id"),
            ),
            (
                &format!("passa://connect?v=1&h=10.0.0.1&p=0&id={id}"),
                AddressError::InvalidUri("missing or invalid p"),
            ),
            (
                &format!("passa://connect?v=1&h=10.0.0.1&id={id}"),
                AddressError::InvalidUri("missing or invalid p"),
            ),
            (
                &format!("passa://connect?v=1&p=1&id={id}"),
                AddressError::InvalidUri("no usable address"),
            ),
            (
                &format!("passa://connect?v=1&h=10.0.0.1%2&p=1&id={id}"),
                AddressError::InvalidUri("bad % escape"),
            ),
        ];
        for (text, expected) in cases {
            assert_eq!(PairingUri::parse(text), Err(expected), "{text}");
        }
        let long = format!("passa://connect?v=1&p=1&id={id}&h={}", "1".repeat(3_000));
        assert_eq!(
            PairingUri::parse(&long),
            Err(AddressError::InvalidUri("too long"))
        );
    }

    #[test]
    fn manual_addresses() {
        let socket = |s: &str| ManualAddress::Socket(addr(s));
        let cases = [
            ("192.168.1.20", socket("192.168.1.20:47470")),
            (" 192.168.1.20:5000 ", socket("192.168.1.20:5000")),
            ("fe80::1", socket("[fe80::1]:47470")),
            ("[fe80::1]", socket("[fe80::1]:47470")),
            ("[2001:db8::1]:5000", socket("[2001:db8::1]:5000")),
            ("[fe80::1%3]:5000", socket("[fe80::1%3]:5000")),
            ("fe80::1%3", socket("[fe80::1%3]:47470")),
            (
                "Laptop.local",
                ManualAddress::Host {
                    host: "laptop.local".into(),
                    port: 47470,
                },
            ),
            (
                "my-pc:6000",
                ManualAddress::Host {
                    host: "my-pc".into(),
                    port: 6000,
                },
            ),
        ];
        for (input, expected) in cases {
            assert_eq!(ManualAddress::parse(input), Ok(expected), "{input}");
        }
    }

    #[test]
    fn invalid_manual_addresses() {
        for input in [
            "",
            "   ",
            "10.0.0.1:0",
            "10.0.0.1:99999",
            "host:port",
            "bad host",
            "under_score",
            "a..b",
            "[fe80::1",
            "[fe80::1]x",
            "[not-ip]:1",
            "http://x",
        ] {
            assert_eq!(
                ManualAddress::parse(input),
                Err(AddressError::InvalidAddress),
                "{input:?}"
            );
        }
    }

    #[tokio::test]
    async fn resolving() {
        let address = ManualAddress::parse("127.0.0.1:9").unwrap();
        assert_eq!(address.resolve().await.unwrap(), [addr("127.0.0.1:9")]);
        let localhost = ManualAddress::parse("localhost:9").unwrap();
        let resolved = localhost.resolve().await.unwrap();
        assert!(
            resolved
                .iter()
                .all(|a| a.ip().is_loopback() && a.port() == 9)
        );
        let missing = ManualAddress::parse("no-such-host.invalid").unwrap();
        assert_eq!(missing.resolve().await, Err(AddressError::NotFound));
    }

    #[test]
    fn percent_decoding() {
        assert_eq!(percent_decode("a%25b").as_deref(), Some("a%b"));
        assert_eq!(percent_decode("%e2%9c%93").as_deref(), Some("✓"));
        assert_eq!(percent_decode("%"), None);
        assert_eq!(percent_decode("%zz"), None);
        assert_eq!(percent_decode("%ff"), None);
    }
}
