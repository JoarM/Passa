//! The peer table: every device found, merged across discovery sources.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::net::SocketAddr;
use std::time::Instant;

use passa_identity::Fingerprint;
use passa_protocol::proto::DeviceType;

/// Longest device name kept, in UTF-8 bytes (protocol.md §3.1).
pub const MAX_DEVICE_NAME_BYTES: usize = 63;

/// How a device was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Source {
    Mdns,
    Udp,
    /// Reported by the platform, e.g. Bonjour on iOS.
    External,
    /// Added by the user: a scanned QR code or a typed address.
    Manual,
}

/// One report of a device from one source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sighting {
    pub device_id: Fingerprint,
    pub name: String,
    pub device_type: DeviceType,
    pub addresses: Vec<SocketAddr>,
    pub source: Source,
    /// When this report stops counting, if the source doesn't say when the
    /// device is gone (UDP announcements expire after 90 s).
    pub expires: Option<Instant>,
}

/// A device as the app sees it: everything all sources know about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Peer {
    pub device_id: Fingerprint,
    pub name: String,
    pub device_type: DeviceType,
    /// Every address any source reported, sorted and without duplicates.
    pub addresses: Vec<SocketAddr>,
    pub sources: Vec<Source>,
}

/// A change to report to the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PeerChange {
    Found(Peer),
    /// Name, type, addresses or sources changed.
    Updated(Peer),
    Lost(Fingerprint),
}

#[derive(Debug)]
struct Record {
    addresses: Vec<SocketAddr>,
    expires: Option<Instant>,
}

#[derive(Debug)]
struct Entry {
    name: String,
    device_type: DeviceType,
    records: BTreeMap<Source, Record>,
}

impl Entry {
    fn peer(&self, device_id: Fingerprint) -> Peer {
        let addresses: BTreeSet<SocketAddr> = self
            .records
            .values()
            .flat_map(|r| r.addresses.iter().copied())
            .collect();
        Peer {
            device_id,
            name: self.name.clone(),
            device_type: self.device_type,
            addresses: addresses.into_iter().collect(),
            sources: self.records.keys().copied().collect(),
        }
    }
}

/// Merges sightings from all sources by device ID. It never does I/O;
/// callers pass in the time.
#[derive(Debug)]
pub struct PeerTable {
    local: Fingerprint,
    entries: HashMap<Fingerprint, Entry>,
}

impl PeerTable {
    /// `local` is this device's own ID, which is always ignored.
    pub fn new(local: Fingerprint) -> Self {
        Self {
            local,
            entries: HashMap::new(),
        }
    }

    /// Records a sighting. The newest sighting's name and type win.
    pub fn seen(&mut self, sighting: Sighting) -> Option<PeerChange> {
        if sighting.device_id == self.local {
            return None;
        }
        let id = sighting.device_id;
        let record = Record {
            addresses: sighting.addresses,
            expires: sighting.expires,
        };
        let name = clean_name(&sighting.name);
        match self.entries.get_mut(&id) {
            None => {
                let mut records = BTreeMap::new();
                records.insert(sighting.source, record);
                let entry = Entry {
                    name,
                    device_type: sighting.device_type,
                    records,
                };
                let peer = entry.peer(id);
                self.entries.insert(id, entry);
                Some(PeerChange::Found(peer))
            }
            Some(entry) => {
                let before = entry.peer(id);
                entry.name = name;
                entry.device_type = sighting.device_type;
                entry.records.insert(sighting.source, record);
                let after = entry.peer(id);
                (after != before).then_some(PeerChange::Updated(after))
            }
        }
    }

    /// A source says the device is gone.
    pub fn gone(&mut self, device_id: &Fingerprint, source: Source) -> Option<PeerChange> {
        let entry = self.entries.get_mut(device_id)?;
        entry.records.remove(&source)?;
        Some(self.after_removal(*device_id))
    }

    /// Removes everything one source reported, e.g. when it stops.
    pub fn clear_source(&mut self, source: Source) -> Vec<PeerChange> {
        let ids: Vec<Fingerprint> = self
            .entries
            .iter()
            .filter(|(_, e)| e.records.contains_key(&source))
            .map(|(id, _)| *id)
            .collect();
        ids.iter().filter_map(|id| self.gone(id, source)).collect()
    }

    /// Drops sightings that have expired.
    pub fn expire(&mut self, now: Instant) -> Vec<PeerChange> {
        let mut changed = Vec::new();
        for (id, entry) in &mut self.entries {
            let before = entry.records.len();
            entry
                .records
                .retain(|_, r| r.expires.is_none_or(|expires| expires > now));
            if entry.records.len() != before {
                changed.push(*id);
            }
        }
        changed
            .into_iter()
            .map(|id| self.after_removal(id))
            .collect()
    }

    /// When [`expire`](Self::expire) next has work to do.
    pub fn next_expiry(&self) -> Option<Instant> {
        self.entries
            .values()
            .flat_map(|e| e.records.values())
            .filter_map(|r| r.expires)
            .min()
    }

    pub fn get(&self, device_id: &Fingerprint) -> Option<Peer> {
        self.entries.get(device_id).map(|e| e.peer(*device_id))
    }

    /// All known devices, sorted by name.
    pub fn peers(&self) -> Vec<Peer> {
        let mut peers: Vec<Peer> = self.entries.iter().map(|(id, e)| e.peer(*id)).collect();
        peers.sort_by(|a, b| a.name.cmp(&b.name).then(a.device_id.cmp(&b.device_id)));
        peers
    }

    fn after_removal(&mut self, id: Fingerprint) -> PeerChange {
        match self.entries.get(&id) {
            Some(entry) if !entry.records.is_empty() => PeerChange::Updated(entry.peer(id)),
            _ => {
                self.entries.remove(&id);
                PeerChange::Lost(id)
            }
        }
    }
}

/// Removes control characters and limits a name to 63 bytes, cut at a
/// character boundary. Names come from unauthenticated announcements.
pub fn clean_name(name: &str) -> String {
    let mut clean = String::with_capacity(name.len().min(MAX_DEVICE_NAME_BYTES));
    for c in name.chars().filter(|c| !c.is_control()) {
        if clean.len() + c.len_utf8() > MAX_DEVICE_NAME_BYTES {
            break;
        }
        clean.push(c);
    }
    clean.trim().to_owned()
}

/// The device type as written in the mDNS TXT record (protocol.md §3.1).
pub fn device_type_name(device_type: DeviceType) -> &'static str {
    match device_type {
        DeviceType::Desktop => "desktop",
        DeviceType::Laptop => "laptop",
        DeviceType::Phone => "phone",
        DeviceType::Tablet => "tablet",
        DeviceType::Unspecified => "",
    }
}

/// Parses a TXT record device type. Unknown values (from newer versions)
/// become `Unspecified`.
pub fn parse_device_type(name: &str) -> DeviceType {
    match name {
        "desktop" => DeviceType::Desktop,
        "laptop" => DeviceType::Laptop,
        "phone" => DeviceType::Phone,
        "tablet" => DeviceType::Tablet,
        _ => DeviceType::Unspecified,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const ME: Fingerprint = Fingerprint::from_bytes([0; 32]);
    const A: Fingerprint = Fingerprint::from_bytes([1; 32]);
    const B: Fingerprint = Fingerprint::from_bytes([2; 32]);

    fn addr(s: &str) -> SocketAddr {
        s.parse().unwrap()
    }

    fn sighting(id: Fingerprint, name: &str, source: Source, addresses: &[&str]) -> Sighting {
        Sighting {
            device_id: id,
            name: name.into(),
            device_type: DeviceType::Laptop,
            addresses: addresses.iter().map(|a| addr(a)).collect(),
            source,
            expires: None,
        }
    }

    fn found(change: Option<PeerChange>) -> Peer {
        match change {
            Some(PeerChange::Found(peer)) => peer,
            other => panic!("expected Found, got {other:?}"),
        }
    }

    fn updated(change: Option<PeerChange>) -> Peer {
        match change {
            Some(PeerChange::Updated(peer)) => peer,
            other => panic!("expected Updated, got {other:?}"),
        }
    }

    #[test]
    fn found_then_unchanged_sightings_are_quiet() {
        let mut table = PeerTable::new(ME);
        let peer = found(table.seen(sighting(A, "Laptop", Source::Udp, &["10.0.0.2:47470"])));
        assert_eq!(peer.name, "Laptop");
        assert_eq!(peer.addresses, [addr("10.0.0.2:47470")]);
        assert_eq!(peer.sources, [Source::Udp]);
        // The periodic announcement repeats the same information.
        assert_eq!(
            table.seen(sighting(A, "Laptop", Source::Udp, &["10.0.0.2:47470"])),
            None
        );
    }

    #[test]
    fn own_device_is_ignored() {
        let mut table = PeerTable::new(ME);
        assert_eq!(
            table.seen(sighting(ME, "Me", Source::Mdns, &["10.0.0.1:1"])),
            None
        );
        assert!(table.peers().is_empty());
    }

    #[test]
    fn sources_are_merged_by_device_id() {
        let mut table = PeerTable::new(ME);
        found(table.seen(sighting(A, "Laptop", Source::Udp, &["10.0.0.2:47470"])));
        let peer = updated(table.seen(sighting(
            A,
            "Laptop",
            Source::Mdns,
            &["10.0.0.2:47470", "[fe80::2]:47470"],
        )));
        assert_eq!(
            peer.addresses,
            [addr("10.0.0.2:47470"), addr("[fe80::2]:47470")]
        );
        assert_eq!(peer.sources, [Source::Mdns, Source::Udp]);

        // mDNS says goodbye; the UDP sighting keeps the device.
        let peer = updated(table.gone(&A, Source::Mdns));
        assert_eq!(peer.addresses, [addr("10.0.0.2:47470")]);
        assert_eq!(table.gone(&A, Source::Udp), Some(PeerChange::Lost(A)));
        assert_eq!(table.gone(&A, Source::Udp), None);
    }

    #[test]
    fn newest_name_wins() {
        let mut table = PeerTable::new(ME);
        found(table.seen(sighting(A, "Old", Source::Udp, &["10.0.0.2:1"])));
        let peer = updated(table.seen(sighting(A, "New", Source::Mdns, &["10.0.0.2:1"])));
        assert_eq!(peer.name, "New");
    }

    #[test]
    fn sightings_expire() {
        let start = Instant::now();
        let mut table = PeerTable::new(ME);
        let mut udp = sighting(A, "A", Source::Udp, &["10.0.0.2:1"]);
        udp.expires = Some(start + Duration::from_secs(90));
        found(table.seen(udp.clone()));
        found(table.seen(sighting(B, "B", Source::Mdns, &["10.0.0.3:1"])));
        assert_eq!(table.next_expiry(), Some(start + Duration::from_secs(90)));

        assert!(table.expire(start + Duration::from_secs(89)).is_empty());
        // A new announcement pushes the expiry back.
        udp.expires = Some(start + Duration::from_secs(120));
        assert_eq!(table.seen(udp), None);
        assert!(table.expire(start + Duration::from_secs(100)).is_empty());

        assert_eq!(
            table.expire(start + Duration::from_secs(120)),
            [PeerChange::Lost(A)]
        );
        // mDNS sightings don't expire on their own.
        assert_eq!(table.next_expiry(), None);
        assert_eq!(table.peers().len(), 1);
    }

    #[test]
    fn expiring_one_source_keeps_the_others() {
        let start = Instant::now();
        let mut table = PeerTable::new(ME);
        let mut udp = sighting(A, "A", Source::Udp, &["10.0.0.2:1"]);
        udp.expires = Some(start);
        table.seen(udp);
        table.seen(sighting(A, "A", Source::External, &["10.0.0.9:1"]));
        let changes = table.expire(start);
        assert_eq!(changes.len(), 1);
        let PeerChange::Updated(peer) = &changes[0] else {
            panic!("{changes:?}");
        };
        assert_eq!(peer.addresses, [addr("10.0.0.9:1")]);
    }

    #[test]
    fn clearing_a_source() {
        let mut table = PeerTable::new(ME);
        table.seen(sighting(A, "A", Source::Mdns, &["10.0.0.2:1"]));
        table.seen(sighting(B, "B", Source::Mdns, &["10.0.0.3:1"]));
        table.seen(sighting(B, "B", Source::Udp, &["10.0.0.3:1"]));
        let mut changes = table.clear_source(Source::Mdns);
        changes.sort_by_key(|c| matches!(c, PeerChange::Lost(_)));
        assert!(matches!(&changes[0], PeerChange::Updated(p) if p.device_id == B));
        assert_eq!(changes[1], PeerChange::Lost(A));
    }

    #[test]
    fn peers_are_sorted_by_name() {
        let mut table = PeerTable::new(ME);
        table.seen(sighting(A, "Zed", Source::Mdns, &[]));
        table.seen(sighting(B, "Amy", Source::Mdns, &[]));
        let names: Vec<String> = table.peers().into_iter().map(|p| p.name).collect();
        assert_eq!(names, ["Amy", "Zed"]);
        assert_eq!(table.get(&A).unwrap().name, "Zed");
    }

    #[test]
    fn names_are_cleaned() {
        assert_eq!(clean_name("  Joar's\u{0} Mac\n "), "Joar's Mac");
        let long = "é".repeat(40);
        let cleaned = clean_name(&long);
        assert_eq!(cleaned.len(), 62);
        assert!(cleaned.chars().all(|c| c == 'é'));
    }

    #[test]
    fn device_type_names_round_trip() {
        for t in [
            DeviceType::Desktop,
            DeviceType::Laptop,
            DeviceType::Phone,
            DeviceType::Tablet,
        ] {
            assert_eq!(parse_device_type(device_type_name(t)), t);
        }
        assert_eq!(parse_device_type("fridge"), DeviceType::Unspecified);
    }
}
