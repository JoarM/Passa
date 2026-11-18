//! UDP announcement datagrams (protocol.md §3.2).

use passa_identity::Fingerprint;
use passa_protocol::limits::{ANNOUNCE_MAGIC, ANNOUNCE_MAX_SIZE};
use passa_protocol::proto::{Announce, DeviceType};
use prost::Message;

use crate::peer::clean_name;

/// Major protocol version carried in announcements.
const MAJOR_VERSION: u32 = 1;

/// What a valid announcement says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Announcement {
    pub device_id: Fingerprint,
    pub name: String,
    pub device_type: DeviceType,
    pub port: u16,
    pub reply_requested: bool,
    /// The device stopped advertising: drop it now instead of after 90 s.
    pub leaving: bool,
}

/// Encodes an announcement: the magic number followed by the protobuf.
pub fn encode(announcement: &Announcement) -> Vec<u8> {
    let message = Announce {
        major_version: MAJOR_VERSION,
        device_id: announcement.device_id.as_bytes().to_vec(),
        device_name: clean_name(&announcement.name),
        device_type: announcement.device_type as i32,
        port: u32::from(announcement.port),
        reply_requested: announcement.reply_requested,
        leaving: announcement.leaving,
    };
    let mut datagram = Vec::with_capacity(ANNOUNCE_MAGIC.len() + message.encoded_len());
    datagram.extend_from_slice(ANNOUNCE_MAGIC);
    message
        .encode(&mut datagram)
        .expect("a Vec grows as needed");
    datagram
}

/// Decodes a datagram. Returns `None` for anything that isn't a valid
/// version 1 announcement: wrong magic, too large, undecodable, another
/// major version, a device ID that isn't 32 bytes, or port 0.
pub fn decode(datagram: &[u8]) -> Option<Announcement> {
    if datagram.len() > ANNOUNCE_MAX_SIZE {
        return None;
    }
    let body = datagram.strip_prefix(ANNOUNCE_MAGIC.as_slice())?;
    let message = Announce::decode(body).ok()?;
    if message.major_version != MAJOR_VERSION {
        return None;
    }
    let device_id: [u8; 32] = message.device_id.as_slice().try_into().ok()?;
    let port = u16::try_from(message.port).ok().filter(|&p| p != 0)?;
    Some(Announcement {
        device_id: Fingerprint::from_bytes(device_id),
        name: clean_name(&message.device_name),
        device_type: DeviceType::try_from(message.device_type).unwrap_or_default(),
        port,
        reply_requested: message.reply_requested,
        leaving: message.leaving,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn sample() -> Announcement {
        Announcement {
            device_id: Fingerprint::from_bytes([9; 32]),
            name: "Joar's MacBook".into(),
            device_type: DeviceType::Laptop,
            port: 47470,
            reply_requested: true,
            leaving: false,
        }
    }

    fn raw(message: &Announce) -> Vec<u8> {
        let mut datagram = ANNOUNCE_MAGIC.to_vec();
        message.encode(&mut datagram).unwrap();
        datagram
    }

    #[test]
    fn round_trip() {
        let datagram = encode(&sample());
        assert!(datagram.starts_with(b"PSA1"));
        assert_eq!(decode(&datagram), Some(sample()));

        let goodbye = Announcement {
            reply_requested: false,
            leaving: true,
            ..sample()
        };
        assert_eq!(decode(&encode(&goodbye)), Some(goodbye));
    }

    #[test]
    fn rejects_bad_datagrams() {
        let good = encode(&sample());
        assert_eq!(decode(&good[4..]), None, "no magic");
        let mut wrong_magic = good.clone();
        wrong_magic[3] = b'2';
        assert_eq!(decode(&wrong_magic), None);
        assert_eq!(decode(b"PSA1\xff\xff\xff"), None, "undecodable");
        assert_eq!(decode(b""), None);

        let message = Announce {
            major_version: 1,
            device_id: vec![9; 32],
            device_name: "x".into(),
            device_type: 2,
            port: 47470,
            reply_requested: false,
            leaving: false,
        };
        assert!(decode(&raw(&message)).is_some());
        for bad in [
            Announce {
                major_version: 2,
                ..message.clone()
            },
            Announce {
                device_id: vec![9; 31],
                ..message.clone()
            },
            Announce {
                port: 0,
                ..message.clone()
            },
            Announce {
                port: 70_000,
                ..message.clone()
            },
        ] {
            assert_eq!(decode(&raw(&bad)), None, "{bad:?}");
        }
    }

    #[test]
    fn rejects_oversized_datagrams() {
        let message = Announce {
            major_version: 1,
            device_id: vec![9; 32],
            device_name: "x".repeat(1_200),
            device_type: 2,
            port: 47470,
            reply_requested: false,
            leaving: false,
        };
        assert_eq!(decode(&raw(&message)), None);
    }

    #[test]
    fn long_names_are_cut_and_unknown_types_kept_as_unspecified() {
        let message = Announce {
            major_version: 1,
            device_id: vec![9; 32],
            device_name: "n".repeat(100),
            device_type: 42,
            port: 1,
            reply_requested: false,
            leaving: false,
        };
        let announcement = decode(&raw(&message)).unwrap();
        assert_eq!(announcement.name.len(), 63);
        assert_eq!(announcement.device_type, DeviceType::Unspecified);
        // Our own announcements are always small enough.
        let mut long = sample();
        long.name = "名".repeat(200);
        assert!(encode(&long).len() < ANNOUNCE_MAX_SIZE);
    }

    proptest! {
        #[test]
        fn decoding_never_panics(bytes in proptest::collection::vec(any::<u8>(), 0..1_500)) {
            let _ = decode(&bytes);
            let mut with_magic = b"PSA1".to_vec();
            with_magic.extend_from_slice(&bytes);
            let _ = decode(&with_magic);
        }
    }
}
