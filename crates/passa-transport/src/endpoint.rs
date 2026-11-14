//! The QUIC endpoint: listening, accepting and connecting (protocol.md §4).

use std::fmt;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use passa_identity::{Fingerprint, Identity};
use passa_protocol::codes::CloseCode;
use passa_protocol::limits::{DEFAULT_QUIC_PORT, QUIC_HANDSHAKE_TIMEOUT};
use quinn::VarInt;
use rustls::pki_types::CertificateDer;
use socket2::{Domain, Protocol, Socket, Type};
use tokio::task::JoinSet;

use crate::TransportError;
use crate::tls::{client_config, peer_fingerprint, server_config};

/// Name sent in the TLS handshake. Peers ignore it; QUIC just needs one.
const SERVER_NAME: &str = "passa";

/// Where to listen.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BindOptions {
    /// `None` listens on all IPv6 and IPv4 addresses.
    pub ip: Option<IpAddr>,
    /// `None` tries the default port 47470 and falls back to any free port
    /// if it's taken (§4.1). `Some(0)` always picks a free port.
    pub port: Option<u16>,
}

impl BindOptions {
    /// A free port on the loopback address. For tests.
    pub fn loopback() -> Self {
        Self {
            ip: Some(IpAddr::V4(Ipv4Addr::LOCALHOST)),
            port: Some(0),
        }
    }
}

/// A QUIC endpoint that both accepts connections (to receive) and makes
/// them (to send), on one UDP socket.
#[derive(Debug, Clone)]
pub struct Endpoint {
    inner: quinn::Endpoint,
    client: quinn::ClientConfig,
    fingerprint: Fingerprint,
}

impl Endpoint {
    /// Creates the endpoint and starts listening. Must be called inside a
    /// tokio runtime.
    pub fn bind(identity: &Identity, options: BindOptions) -> Result<Self, TransportError> {
        let server = server_config(identity)?;
        let client = client_config(identity)?;
        let socket = bind_socket(&options).map_err(TransportError::Bind)?;
        let runtime = quinn::default_runtime()
            .ok_or_else(|| TransportError::Bind(io::Error::other("no async runtime found")))?;
        let inner = quinn::Endpoint::new(
            quinn::EndpointConfig::default(),
            Some(server),
            socket,
            runtime,
        )
        .map_err(TransportError::Bind)?;
        Ok(Self {
            inner,
            client,
            fingerprint: identity.fingerprint(),
        })
    }

    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.inner.local_addr()
    }

    /// The port to advertise.
    pub fn port(&self) -> u16 {
        self.local_addr().map(|a| a.port()).unwrap_or(0)
    }

    pub fn fingerprint(&self) -> Fingerprint {
        self.fingerprint
    }

    /// Waits for the next incoming connection. `None` once the endpoint is
    /// closed.
    pub async fn accept(&self) -> Option<Incoming> {
        self.inner
            .accept()
            .await
            .map(|incoming| Incoming { incoming })
    }

    /// Connects to a device, trying all of its addresses at once and using
    /// the first that completes a handshake ("happy eyeballs", §4.1).
    ///
    /// If `expected` is given (the device ID from discovery), a peer with a
    /// different fingerprint is rejected with `IDENTITY_MISMATCH` (§2.3).
    pub async fn connect(
        &self,
        addresses: &[SocketAddr],
        expected: Option<Fingerprint>,
    ) -> Result<PeerConnection, ConnectError> {
        self.connect_with_timeout(addresses, expected, QUIC_HANDSHAKE_TIMEOUT)
            .await
    }

    /// [`connect`](Self::connect) with a custom handshake timeout.
    pub async fn connect_with_timeout(
        &self,
        addresses: &[SocketAddr],
        expected: Option<Fingerprint>,
        timeout: Duration,
    ) -> Result<PeerConnection, ConnectError> {
        if addresses.is_empty() {
            return Err(ConnectError::NoAddresses);
        }
        let mut attempts = JoinSet::new();
        for &address in addresses {
            let endpoint = self.inner.clone();
            let config = self.client.clone();
            attempts.spawn(async move { attempt(endpoint, config, address, expected).await });
        }

        let race = async {
            let mut last_error = None;
            while let Some(result) = attempts.join_next().await {
                match result {
                    Ok(Ok(connection)) => return Ok(connection),
                    Ok(Err(error)) => {
                        // An identity mismatch says more than a plain failure.
                        if !matches!(last_error, Some(ConnectError::IdentityMismatch)) {
                            last_error = Some(error);
                        }
                    }
                    Err(join_error) => {
                        last_error = Some(ConnectError::Failed(join_error.to_string()))
                    }
                }
            }
            Err(last_error.unwrap_or(ConnectError::Unreachable))
        };
        // Dropping `attempts` (when this returns) aborts the slower
        // attempts, which closes their connections.
        match tokio::time::timeout(timeout, race).await {
            Ok(result) => result,
            Err(_) => Err(ConnectError::Unreachable),
        }
    }

    /// Closes every connection and stops listening.
    pub fn close(&self) {
        self.inner
            .close(VarInt::from_u32(CloseCode::Ok.to_wire() as u32), b"");
    }

    /// Waits until closed connections have finished telling their peers.
    pub async fn wait_idle(&self) {
        self.inner.wait_idle().await;
    }
}

async fn attempt(
    endpoint: quinn::Endpoint,
    config: quinn::ClientConfig,
    address: SocketAddr,
    expected: Option<Fingerprint>,
) -> Result<PeerConnection, ConnectError> {
    let connecting = endpoint
        .connect_with(config, address, SERVER_NAME)
        .map_err(|e| ConnectError::Failed(e.to_string()))?;
    let connection = connecting
        .await
        .map_err(|e| ConnectError::Failed(e.to_string()))?;
    let peer = PeerConnection::new(connection).map_err(|e| ConnectError::Failed(e.to_string()))?;
    if expected.is_some_and(|expected| expected != peer.peer_fingerprint) {
        peer.close(CloseCode::IdentityMismatch);
        return Err(ConnectError::IdentityMismatch);
    }
    Ok(peer)
}

/// Binds the UDP socket. Listening on all addresses uses one dual-stack
/// IPv6 socket, or IPv4 only if IPv6 isn't available.
fn bind_socket(options: &BindOptions) -> io::Result<std::net::UdpSocket> {
    let ips = match options.ip {
        Some(ip) => vec![ip],
        None => vec![
            IpAddr::V6(Ipv6Addr::UNSPECIFIED),
            IpAddr::V4(Ipv4Addr::UNSPECIFIED),
        ],
    };
    let ports = match options.port {
        Some(port) => vec![port],
        None => vec![DEFAULT_QUIC_PORT, 0],
    };
    let mut last_error = io::Error::other("no address to bind");
    for ip in ips {
        for &port in &ports {
            match bind_one(SocketAddr::new(ip, port)) {
                Ok(socket) => return Ok(socket),
                Err(e) => last_error = e,
            }
        }
    }
    Err(last_error)
}

fn bind_one(address: SocketAddr) -> io::Result<std::net::UdpSocket> {
    let socket = Socket::new(
        Domain::for_address(address),
        Type::DGRAM,
        Some(Protocol::UDP),
    )?;
    if address.is_ipv6() && address.ip().is_unspecified() {
        // Also accept IPv4 on this socket. Windows defaults to IPv6 only.
        socket.set_only_v6(false)?;
    }
    socket.bind(&address.into())?;
    Ok(socket.into())
}

/// A connection attempt from another device. Complete the handshake with
/// [`accept`](Self::accept).
#[derive(Debug)]
pub struct Incoming {
    incoming: quinn::Incoming,
}

impl Incoming {
    pub fn remote_address(&self) -> SocketAddr {
        self.incoming.remote_address()
    }

    /// Finishes the handshake.
    pub async fn accept(self) -> Result<PeerConnection, TransportError> {
        let connecting = self
            .incoming
            .accept()
            .map_err(|e| TransportError::Handshake(e.to_string()))?;
        let connection = tokio::time::timeout(QUIC_HANDSHAKE_TIMEOUT, connecting)
            .await
            .map_err(|_| TransportError::Handshake("timed out".into()))?
            .map_err(|e| TransportError::Handshake(e.to_string()))?;
        PeerConnection::new(connection)
    }

    /// Rejects the connection without a handshake, e.g. when receiving is
    /// turned off.
    pub fn refuse(self) {
        self.incoming.refuse();
    }
}

/// An authenticated connection to a peer.
#[derive(Debug, Clone)]
pub struct PeerConnection {
    pub(crate) connection: quinn::Connection,
    peer_fingerprint: Fingerprint,
}

impl PeerConnection {
    fn new(connection: quinn::Connection) -> Result<Self, TransportError> {
        let certificates = connection
            .peer_identity()
            .and_then(|identity| identity.downcast::<Vec<CertificateDer<'static>>>().ok())
            .ok_or_else(|| TransportError::Handshake("peer sent no certificate".into()))?;
        let first = certificates
            .first()
            .ok_or_else(|| TransportError::Handshake("peer sent no certificate".into()))?;
        let peer_fingerprint =
            peer_fingerprint(first).map_err(|e| TransportError::Handshake(e.to_string()))?;
        Ok(Self {
            connection,
            peer_fingerprint,
        })
    }

    /// The peer's identity, from its certificate (§2.2).
    pub fn peer_fingerprint(&self) -> Fingerprint {
        self.peer_fingerprint
    }

    pub fn remote_address(&self) -> SocketAddr {
        self.connection.remote_address()
    }

    /// Closes the connection with a protocol close code (§9.1).
    pub fn close(&self, code: CloseCode) {
        self.connection
            .close(VarInt::from_u32(code.to_wire() as u32), b"");
    }

    /// Waits for the connection to close and returns the peer's close code,
    /// if the peer closed it with one.
    pub async fn closed(&self) -> Option<CloseCode> {
        match self.connection.closed().await {
            quinn::ConnectionError::ApplicationClosed(close) => {
                CloseCode::from_wire(close.error_code.into_inner())
            }
            _ => None,
        }
    }
}

/// Why connecting to a device failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectError {
    /// No addresses to try.
    NoAddresses,
    /// No address completed a handshake in time. A firewall may be
    /// blocking UDP (§4.2).
    Unreachable,
    /// The device at the address isn't the one that was discovered (§2.3).
    IdentityMismatch,
    /// The handshake failed, e.g. the peer rejected our certificate.
    Failed(String),
}

impl fmt::Display for ConnectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoAddresses => f.write_str("the device has no known addresses"),
            Self::Unreachable => {
                f.write_str("the device didn't answer; a firewall may be blocking UDP connections")
            }
            Self::IdentityMismatch => {
                f.write_str("a different device answered at the device's address")
            }
            Self::Failed(e) => write!(f, "connecting failed: {e}"),
        }
    }
}

impl std::error::Error for ConnectError {}
