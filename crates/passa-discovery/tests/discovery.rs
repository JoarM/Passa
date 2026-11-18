//! Discovery over real sockets, two `Discovery` instances in one process.

use std::net::{SocketAddr, UdpSocket};
use std::time::Duration;

use passa_discovery::{
    Discovery, DiscoveryConfig, ExternalPeer, LocalDevice, MdnsConfig, PeerChange, Source,
    UdpConfig,
};
use passa_identity::Fingerprint;
use passa_protocol::proto::DeviceType;
use tokio::sync::mpsc;

fn local(byte: u8, name: &str, port: u16) -> LocalDevice {
    LocalDevice {
        device_id: Fingerprint::from_bytes([byte; 32]),
        name: name.into(),
        device_type: DeviceType::Desktop,
        port,
    }
}

/// A UDP port that was free a moment ago.
fn free_port() -> u16 {
    UdpSocket::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// UDP announcements sent only to `target` on loopback, so the test doesn't
/// depend on multicast working on the machine.
fn udp_only(local: LocalDevice, listen_port: u16, target_port: u16) -> DiscoveryConfig {
    DiscoveryConfig {
        local,
        advertise: true,
        mdns: None,
        udp: Some(UdpConfig {
            port: listen_port,
            multicast: false,
            broadcast: false,
            targets: vec![SocketAddr::from(([127, 0, 0, 1], target_port))],
            interval: Duration::from_millis(200),
            expiry: Duration::from_secs(1),
            ..UdpConfig::default()
        }),
    }
}

/// Waits for the next change that matches `want`, skipping others.
async fn wait_for(
    events: &mut mpsc::UnboundedReceiver<PeerChange>,
    timeout: Duration,
    mut want: impl FnMut(&PeerChange) -> bool,
) -> PeerChange {
    tokio::time::timeout(timeout, async {
        loop {
            let change = events.recv().await.expect("discovery is running");
            if want(&change) {
                return change;
            }
        }
    })
    .await
    .expect("expected change in time")
}

fn is_found(id: Fingerprint) -> impl FnMut(&PeerChange) -> bool {
    move |c| matches!(c, PeerChange::Found(p) if p.device_id == id)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn udp_announcements_find_each_other_and_expire() {
    let (port_a, port_b) = (free_port(), free_port());
    let a = local(1, "Alpha", 40001);
    let b = local(2, "Bravo", 40002);
    let (tx_a, mut events_a) = mpsc::unbounded_channel();
    let (tx_b, mut events_b) = mpsc::unbounded_channel();
    let alpha = Discovery::start(udp_only(a.clone(), port_a, port_b), tx_a).unwrap();
    let bravo = Discovery::start(udp_only(b.clone(), port_b, port_a), tx_b).unwrap();

    let PeerChange::Found(seen_by_a) =
        wait_for(&mut events_a, Duration::from_secs(5), is_found(b.device_id)).await
    else {
        unreachable!()
    };
    assert_eq!(seen_by_a.name, "Bravo");
    assert_eq!(seen_by_a.device_type, DeviceType::Desktop);
    assert_eq!(seen_by_a.sources, [Source::Udp]);
    // The address is where the announcement came from, with the QUIC port
    // from the announcement.
    assert_eq!(
        seen_by_a.addresses,
        [SocketAddr::from(([127, 0, 0, 1], 40002))]
    );
    wait_for(&mut events_b, Duration::from_secs(5), is_found(a.device_id)).await;
    assert_eq!(alpha.peers().await.len(), 1);

    // A rename reaches the other side.
    bravo.set_local(LocalDevice {
        name: "Bravo 2".into(),
        ..b.clone()
    });
    wait_for(
        &mut events_a,
        Duration::from_secs(5),
        |c| matches!(c, PeerChange::Updated(p) if p.name == "Bravo 2"),
    )
    .await;

    // Once Bravo stops, its announcements expire after 1 s.
    bravo.stop().await;
    let lost = wait_for(&mut events_a, Duration::from_secs(5), |c| {
        matches!(c, PeerChange::Lost(_))
    })
    .await;
    assert_eq!(lost, PeerChange::Lost(b.device_id));
    assert!(alpha.peers().await.is_empty());
    alpha.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_late_starter_is_answered_at_once() {
    // Long interval: only the startup announcement and the reply to it can
    // explain finding each other quickly.
    let (port_a, port_b) = (free_port(), free_port());
    let slow = |local, listen, target| {
        let mut config = udp_only(local, listen, target);
        if let Some(udp) = &mut config.udp {
            udp.interval = Duration::from_secs(600);
            udp.expiry = Duration::from_secs(600);
        }
        config
    };
    let a = local(1, "Alpha", 40001);
    let b = local(2, "Bravo", 40002);
    let (tx_a, mut events_a) = mpsc::unbounded_channel();
    let (tx_b, mut events_b) = mpsc::unbounded_channel();
    // Alpha's startup announcement goes nowhere: Bravo isn't running yet.
    let alpha = Discovery::start(slow(a.clone(), port_a, port_b), tx_a).unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    let bravo = Discovery::start(slow(b.clone(), port_b, port_a), tx_b).unwrap();

    // Bravo's startup announcement asks for replies; Alpha answers.
    wait_for(&mut events_a, Duration::from_secs(3), is_found(b.device_id)).await;
    wait_for(&mut events_b, Duration::from_secs(3), is_found(a.device_id)).await;
    alpha.stop().await;
    bravo.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn not_advertising_stops_announcements() {
    let (port_a, port_b) = (free_port(), free_port());
    let a = local(1, "Alpha", 40001);
    let b = local(2, "Bravo", 40002);
    let (tx_a, mut events_a) = mpsc::unbounded_channel();
    let (tx_b, _events_b) = mpsc::unbounded_channel();
    let alpha = Discovery::start(udp_only(a, port_a, port_b), tx_a).unwrap();
    let bravo = Discovery::start(udp_only(b.clone(), port_b, port_a), tx_b).unwrap();
    wait_for(&mut events_a, Duration::from_secs(5), is_found(b.device_id)).await;

    // Receiving turned off on Bravo: Alpha drops it once it expires.
    bravo.set_advertising(false);
    let lost = wait_for(&mut events_a, Duration::from_secs(5), |c| {
        matches!(c, PeerChange::Lost(_))
    })
    .await;
    assert_eq!(lost, PeerChange::Lost(b.device_id));

    // And finds it again when it's turned back on.
    bravo.set_advertising(true);
    wait_for(&mut events_a, Duration::from_secs(5), is_found(b.device_id)).await;
    alpha.stop().await;
    bravo.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn goodbyes_drop_devices_at_once() {
    // Sightings that would last ten minutes: only a goodbye explains losing
    // the device quickly.
    let (port_a, port_b) = (free_port(), free_port());
    let lasting = |local, listen, target| {
        let mut config = udp_only(local, listen, target);
        if let Some(udp) = &mut config.udp {
            udp.expiry = Duration::from_secs(600);
        }
        config
    };
    let a = local(1, "Alpha", 40001);
    let b = local(2, "Bravo", 40002);
    let (tx_a, mut events_a) = mpsc::unbounded_channel();
    let (tx_b, _events_b) = mpsc::unbounded_channel();
    let alpha = Discovery::start(lasting(a, port_a, port_b), tx_a).unwrap();
    let bravo = Discovery::start(lasting(b.clone(), port_b, port_a), tx_b).unwrap();
    wait_for(&mut events_a, Duration::from_secs(5), is_found(b.device_id)).await;

    // Bravo stops advertising (receiving off, or the phone app left the screen).
    bravo.set_advertising(false);
    let lost = wait_for(&mut events_a, Duration::from_secs(2), |c| {
        matches!(c, PeerChange::Lost(_))
    })
    .await;
    assert_eq!(lost, PeerChange::Lost(b.device_id));

    // Back, then closed.
    bravo.set_advertising(true);
    wait_for(&mut events_a, Duration::from_secs(5), is_found(b.device_id)).await;
    bravo.stop().await;
    let lost = wait_for(&mut events_a, Duration::from_secs(2), |c| {
        matches!(c, PeerChange::Lost(_))
    })
    .await;
    assert_eq!(lost, PeerChange::Lost(b.device_id));
    alpha.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn external_peers() {
    let me = local(1, "Me", 1);
    let (tx, mut events) = mpsc::unbounded_channel();
    let discovery = Discovery::start(DiscoveryConfig::external_only(me.clone()), tx).unwrap();
    let other = Fingerprint::from_bytes([7; 32]);
    let peer = ExternalPeer {
        device_id: other,
        name: "iPhone".into(),
        device_type: DeviceType::Phone,
        addresses: vec!["192.168.1.30:47470".parse().unwrap()],
    };

    discovery.report_peer(peer.clone());
    let PeerChange::Found(found) = events.recv().await.unwrap() else {
        panic!("expected Found");
    };
    assert_eq!(found.name, "iPhone");
    assert_eq!(found.sources, [Source::External]);

    // Reporting the same thing again changes nothing; our own ID is ignored.
    discovery.report_peer(peer);
    discovery.report_peer(ExternalPeer {
        device_id: me.device_id,
        name: "Me".into(),
        device_type: DeviceType::Desktop,
        addresses: vec![],
    });
    assert_eq!(discovery.peers().await.len(), 1);

    discovery.remove_peer(other);
    assert_eq!(events.recv().await.unwrap(), PeerChange::Lost(other));
    assert!(discovery.peers().await.is_empty());
    assert!(events.try_recv().is_err());
    discovery.stop().await;
}

/// mDNS between two daemons in one process, on a non-standard port so it
/// stays off the real mDNS service. Needs a network interface with
/// multicast, which some CI machines lack, so it only runs when asked:
/// `cargo test -p passa-discovery -- --ignored`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs multicast on a real network interface"]
async fn mdns_finds_each_other() {
    let port = 15_353;
    let mdns_only = |local| DiscoveryConfig {
        local,
        advertise: true,
        mdns: Some(MdnsConfig { port }),
        udp: None,
    };
    let a = local(1, "Alpha", 40001);
    let b = local(2, "Bravo", 40002);
    let (tx_a, mut events_a) = mpsc::unbounded_channel();
    let (tx_b, mut events_b) = mpsc::unbounded_channel();
    let alpha = Discovery::start(mdns_only(a.clone()), tx_a).unwrap();
    let bravo = Discovery::start(mdns_only(b.clone()), tx_b).unwrap();

    let PeerChange::Found(seen_by_a) = wait_for(
        &mut events_a,
        Duration::from_secs(10),
        is_found(b.device_id),
    )
    .await
    else {
        unreachable!()
    };
    assert_eq!(seen_by_a.name, "Bravo");
    assert_eq!(seen_by_a.sources, [Source::Mdns]);
    assert!(!seen_by_a.addresses.is_empty());
    assert!(seen_by_a.addresses.iter().all(|a| a.port() == 40002));
    wait_for(
        &mut events_b,
        Duration::from_secs(10),
        is_found(a.device_id),
    )
    .await;

    // Stopping says goodbye, so Alpha drops Bravo without waiting for TTLs.
    bravo.stop().await;
    let lost = wait_for(&mut events_a, Duration::from_secs(10), |c| {
        matches!(c, PeerChange::Lost(_))
    })
    .await;
    assert_eq!(lost, PeerChange::Lost(b.device_id));
    alpha.stop().await;
}

/// Real multicast and broadcast on the default interfaces, on a
/// non-standard port. Like the mDNS test, it needs a real network.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs multicast on a real network interface"]
async fn udp_multicast_finds_each_other() {
    let port = free_port();
    let multicast = |local| DiscoveryConfig {
        local,
        advertise: true,
        mdns: None,
        udp: Some(UdpConfig {
            port,
            interval: Duration::from_millis(500),
            ..UdpConfig::default()
        }),
    };
    let a = local(1, "Alpha", 40001);
    let b = local(2, "Bravo", 40002);
    let (tx_a, mut events_a) = mpsc::unbounded_channel();
    let (tx_b, mut events_b) = mpsc::unbounded_channel();
    let alpha = Discovery::start(multicast(a.clone()), tx_a).unwrap();
    let bravo = Discovery::start(multicast(b.clone()), tx_b).unwrap();
    wait_for(&mut events_a, Duration::from_secs(5), is_found(b.device_id)).await;
    wait_for(&mut events_b, Duration::from_secs(5), is_found(a.device_id)).await;
    alpha.stop().await;
    bravo.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn manual_peers_are_separate_from_platform_peers() {
    let (tx, mut events) = mpsc::unbounded_channel();
    let discovery =
        Discovery::start(DiscoveryConfig::external_only(local(1, "Me", 1)), tx).unwrap();
    let other = Fingerprint::from_bytes([8; 32]);
    let peer = ExternalPeer {
        device_id: other,
        name: "Typed".into(),
        device_type: DeviceType::Unspecified,
        addresses: vec!["10.0.0.8:47470".parse().unwrap()],
    };
    discovery.add_manual_peer(peer.clone());
    let PeerChange::Found(found) = events.recv().await.unwrap() else {
        panic!("expected Found");
    };
    assert_eq!(found.sources, [Source::Manual]);
    // The platform removing its own report doesn't remove a manual one.
    discovery.report_peer(peer);
    events.recv().await.unwrap();
    discovery.remove_peer(other);
    let PeerChange::Updated(updated) = events.recv().await.unwrap() else {
        panic!("expected Updated");
    };
    assert_eq!(updated.sources, [Source::Manual]);
    discovery.remove_manual_peer(other);
    assert_eq!(events.recv().await.unwrap(), PeerChange::Lost(other));
    discovery.stop().await;
}
