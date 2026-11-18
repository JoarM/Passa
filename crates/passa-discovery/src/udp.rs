//! UDP multicast and broadcast announcements (protocol.md §3.2).
//!
//! Two sockets:
//!
//! - The **listen socket** is bound to the announcement port (47471) with
//!   address reuse, so several apps can share it, and joins the multicast
//!   group on every interface.
//! - The **send socket** has its own random port. All our announcements go
//!   out from it, so unicast replies come back to it and not to the shared
//!   port, where another process could receive them.

use std::collections::HashMap;
use std::io;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::time::Duration;

use passa_identity::Fingerprint;
use passa_protocol::limits::{
    ANNOUNCE_EXPIRY, ANNOUNCE_INTERVAL, ANNOUNCE_MULTICAST_GROUP, ANNOUNCE_PORT,
};
use socket2::{Domain, Protocol, SockRef, Socket, Type};
use tokio::net::UdpSocket;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::announce::{self, Announcement};
use crate::peer::{Sighting, Source};
use crate::{LocalDevice, SourceEvent};

/// How long stopping waits for the goodbye to go out.
const GOODBYE_TIMEOUT: Duration = Duration::from_secs(1);

/// Replies to one device's `reply_requested` at most this often.
const MIN_REPLY_INTERVAL: Duration = Duration::from_secs(1);

/// Settings for the UDP announcement source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UdpConfig {
    /// Port announcements are sent to and received on.
    pub port: u16,
    pub group: Ipv4Addr,
    /// Send to the multicast group on every interface.
    pub multicast: bool,
    /// Also send to each interface's broadcast address.
    pub broadcast: bool,
    /// Extra unicast destinations, e.g. for tests on one machine.
    pub targets: Vec<SocketAddr>,
    pub interval: Duration,
    pub expiry: Duration,
}

impl Default for UdpConfig {
    fn default() -> Self {
        let [a, b, c, d] = ANNOUNCE_MULTICAST_GROUP;
        Self {
            port: ANNOUNCE_PORT,
            group: Ipv4Addr::new(a, b, c, d),
            multicast: true,
            broadcast: true,
            targets: Vec::new(),
            interval: ANNOUNCE_INTERVAL,
            expiry: ANNOUNCE_EXPIRY,
        }
    }
}

#[derive(Debug)]
pub(crate) enum UdpCommand {
    SetLocal(LocalDevice),
    SetAdvertising(bool),
    NetworkChanged,
    /// Says goodbye if advertising, then ends the task.
    Stop(oneshot::Sender<()>),
}

/// A running UDP source.
#[derive(Debug)]
pub(crate) struct UdpSource {
    commands: mpsc::UnboundedSender<UdpCommand>,
    task: JoinHandle<()>,
}

impl UdpSource {
    pub(crate) fn start(
        config: UdpConfig,
        local: LocalDevice,
        advertising: bool,
        events: mpsc::UnboundedSender<SourceEvent>,
    ) -> io::Result<Self> {
        let interfaces = ipv4_interfaces();
        let listen = listen_socket(&config, &interfaces)?;
        let send = send_socket()?;
        let state = State {
            config,
            local,
            advertising,
            interfaces,
            listen,
            send,
            events,
            last_reply: HashMap::new(),
        };
        let (commands, commands_rx) = mpsc::unbounded_channel();
        let task = tokio::spawn(state.run(commands_rx));
        Ok(Self { commands, task })
    }

    pub(crate) fn send(&self, command: UdpCommand) {
        let _ = self.commands.send(command);
    }

    /// Says goodbye (so peers drop us at once, protocol.md §3.2) and stops.
    pub(crate) async fn stop(self) {
        let (tx, rx) = oneshot::channel();
        if self.commands.send(UdpCommand::Stop(tx)).is_ok() {
            let _ = tokio::time::timeout(GOODBYE_TIMEOUT, rx).await;
        }
        self.task.abort();
    }
}

/// Which announcement to send.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// On startup or a network change: asks peers to reply.
    Hello,
    /// The periodic one, and replies.
    Periodic,
    /// Advertising stopped: peers drop this device.
    Leaving,
}

/// An IPv4 interface to announce on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Interface {
    ip: Ipv4Addr,
    broadcast: Ipv4Addr,
}

struct State {
    config: UdpConfig,
    local: LocalDevice,
    advertising: bool,
    interfaces: Vec<Interface>,
    listen: UdpSocket,
    send: UdpSocket,
    events: mpsc::UnboundedSender<SourceEvent>,
    last_reply: HashMap<Fingerprint, Instant>,
}

impl State {
    async fn run(mut self, mut commands: mpsc::UnboundedReceiver<UdpCommand>) {
        if self.advertising {
            self.announce_everywhere(Kind::Hello).await;
        }
        let mut ticker =
            tokio::time::interval_at(Instant::now() + self.config.interval, self.config.interval);
        let mut listen_buffer = [0u8; 2048];
        let mut send_buffer = [0u8; 2048];
        loop {
            tokio::select! {
                command = commands.recv() => match command {
                    Some(UdpCommand::Stop(done)) => {
                        if self.advertising {
                            self.announce_everywhere(Kind::Leaving).await;
                        }
                        let _ = done.send(());
                        return;
                    }
                    Some(command) => self.handle(command).await,
                    None => return,
                },
                // Receive errors (e.g. Windows reporting an ICMP "port
                // unreachable" for an earlier send) only affect one datagram.
                Ok((len, from)) = self.listen.recv_from(&mut listen_buffer) => {
                    self.datagram(&listen_buffer[..len], from).await;
                }
                Ok((len, from)) = self.send.recv_from(&mut send_buffer) => {
                    self.datagram(&send_buffer[..len], from).await;
                }
                _ = ticker.tick() => if self.advertising {
                    self.announce_everywhere(Kind::Periodic).await;
                },
            }
        }
    }

    async fn handle(&mut self, command: UdpCommand) {
        match command {
            UdpCommand::SetLocal(local) => {
                self.local = local;
                if self.advertising {
                    self.announce_everywhere(Kind::Periodic).await;
                }
            }
            UdpCommand::SetAdvertising(advertising) => {
                if advertising && !self.advertising {
                    self.advertising = true;
                    self.announce_everywhere(Kind::Hello).await;
                } else if !advertising && self.advertising {
                    self.announce_everywhere(Kind::Leaving).await;
                    self.advertising = false;
                }
            }
            UdpCommand::NetworkChanged => {
                self.interfaces = ipv4_interfaces();
                join_groups(&self.listen, self.config.group, &self.interfaces);
                if self.advertising {
                    self.announce_everywhere(Kind::Hello).await;
                }
            }
            UdpCommand::Stop(_) => unreachable!("handled in run"),
        }
    }

    async fn datagram(&mut self, bytes: &[u8], from: SocketAddr) {
        let Some(announcement) = announce::decode(bytes) else {
            return;
        };
        if announcement.device_id == self.local.device_id {
            return;
        }
        if announcement.leaving {
            let _ = self
                .events
                .send(SourceEvent::Gone(announcement.device_id, Source::Udp));
            return;
        }
        let now = Instant::now();
        let _ = self.events.send(SourceEvent::Seen(Sighting {
            device_id: announcement.device_id,
            name: announcement.name,
            device_type: announcement.device_type,
            addresses: vec![SocketAddr::new(from.ip(), announcement.port)],
            source: Source::Udp,
            expires: Some((now + self.config.expiry).into_std()),
        }));

        if announcement.reply_requested
            && self.advertising
            && self.may_reply(announcement.device_id, now)
        {
            let reply = self.announcement(Kind::Periodic);
            let _ = self.send.send_to(&reply, from).await;
        }
    }

    /// Rate-limits replies per device, so a flood of requests (possibly with
    /// spoofed sources) can't make us flood the network.
    fn may_reply(&mut self, device_id: Fingerprint, now: Instant) -> bool {
        if self.last_reply.len() > 1_000 {
            self.last_reply
                .retain(|_, at| now.duration_since(*at) < MIN_REPLY_INTERVAL);
        }
        match self.last_reply.get(&device_id) {
            Some(at) if now.duration_since(*at) < MIN_REPLY_INTERVAL => false,
            _ => {
                self.last_reply.insert(device_id, now);
                true
            }
        }
    }

    fn announcement(&self, kind: Kind) -> Vec<u8> {
        announce::encode(&Announcement {
            device_id: self.local.device_id,
            name: self.local.name.clone(),
            device_type: self.local.device_type,
            port: self.local.port,
            reply_requested: kind == Kind::Hello,
            leaving: kind == Kind::Leaving,
        })
    }

    /// Sends to the multicast group and broadcast address on every
    /// interface, and to the extra targets. Send errors are ignored: an
    /// interface may have gone away.
    async fn announce_everywhere(&self, kind: Kind) {
        let datagram = self.announcement(kind);
        let port = self.config.port;
        for interface in &self.interfaces {
            if self.config.multicast {
                let socket = SockRef::from(&self.send);
                if socket.set_multicast_if_v4(&interface.ip).is_ok() {
                    let group = SocketAddrV4::new(self.config.group, port);
                    let _ = self.send.send_to(&datagram, group).await;
                }
            }
            if self.config.broadcast {
                let broadcast = SocketAddrV4::new(interface.broadcast, port);
                let _ = self.send.send_to(&datagram, broadcast).await;
            }
        }
        for target in &self.config.targets {
            let _ = self.send.send_to(&datagram, target).await;
        }
    }
}

/// IPv4 interfaces that are up, excluding loopback.
fn ipv4_interfaces() -> Vec<Interface> {
    let Ok(interfaces) = if_addrs::get_if_addrs() else {
        return Vec::new();
    };
    let mut found: Vec<Interface> = interfaces
        .into_iter()
        .filter(|i| !i.is_loopback() && i.oper_status != if_addrs::IfOperStatus::Down)
        .filter_map(|i| match i.addr {
            if_addrs::IfAddr::V4(v4) => Some(Interface {
                ip: v4.ip,
                broadcast: v4
                    .broadcast
                    .unwrap_or_else(|| Ipv4Addr::from(u32::from(v4.ip) | !u32::from(v4.netmask))),
            }),
            if_addrs::IfAddr::V6(_) => None,
        })
        .collect();
    found.sort_by_key(|i| i.ip);
    found.dedup();
    found
}

fn listen_socket(config: &UdpConfig, interfaces: &[Interface]) -> io::Result<UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    socket.set_reuse_address(true)?;
    #[cfg(all(
        unix,
        not(any(target_os = "solaris", target_os = "illumos", target_os = "cygwin"))
    ))]
    socket.set_reuse_port(true)?;
    socket.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, config.port)).into())?;
    socket.set_nonblocking(true)?;
    let socket = UdpSocket::from_std(socket.into())?;
    join_groups(&socket, config.group, interfaces);
    Ok(socket)
}

/// Joins the multicast group on each interface, and on the default one.
/// Errors are ignored: joining twice fails harmlessly, and an interface
/// without multicast just won't receive any.
fn join_groups(socket: &UdpSocket, group: Ipv4Addr, interfaces: &[Interface]) {
    let _ = socket.join_multicast_v4(group, Ipv4Addr::UNSPECIFIED);
    for interface in interfaces {
        let _ = socket.join_multicast_v4(group, interface.ip);
    }
}

fn send_socket() -> io::Result<UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    socket.set_broadcast(true)?;
    // Announcements stay on the local network.
    socket.set_multicast_ttl_v4(1)?;
    socket.set_multicast_loop_v4(true)?;
    socket.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0)).into())?;
    socket.set_nonblocking(true)?;
    UdpSocket::from_std(socket.into())
}
