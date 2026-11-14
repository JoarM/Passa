//! Fingerprints and their display formats (protocol.md §2.2).

use std::fmt;

use data_encoding::BASE32_NOPAD;
use sha2::{Digest, Sha256};

/// DER prefix of an Ed25519 SubjectPublicKeyInfo (RFC 8410 §4): a SEQUENCE
/// holding the algorithm identifier 1.3.101.112 and a 33-byte BIT STRING.
/// The 32-byte public key follows.
const ED25519_SPKI_PREFIX: [u8; 12] = [
    0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
];

/// Number of fingerprint bytes shown to users: 15 bytes are exactly 24
/// Base32 characters, shown as 6 groups of 4.
const DISPLAY_BYTES: usize = 15;

/// Returns the DER-encoded SubjectPublicKeyInfo of an Ed25519 public key.
pub fn ed25519_spki_der(public_key: &[u8; 32]) -> [u8; 44] {
    let mut der = [0u8; 44];
    der[..12].copy_from_slice(&ED25519_SPKI_PREFIX);
    der[12..].copy_from_slice(public_key);
    der
}

/// A device's permanent identity: SHA-256 of its DER-encoded
/// SubjectPublicKeyInfo.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Fingerprint([u8; 32]);

impl Fingerprint {
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// Fingerprint of a DER-encoded SubjectPublicKeyInfo, e.g. the one in a
    /// peer's certificate.
    pub fn from_spki_der(spki_der: &[u8]) -> Self {
        Self(Sha256::digest(spki_der).into())
    }

    /// Fingerprint of a raw Ed25519 public key.
    pub fn from_ed25519_public_key(public_key: &[u8; 32]) -> Self {
        Self::from_spki_der(&ed25519_spki_der(public_key))
    }

    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    pub const fn to_bytes(self) -> [u8; 32] {
        self.0
    }

    /// The form shown to users: the first 15 bytes in Base32, in groups of
    /// 4, e.g. `MFRG-GZDF-MZTW-Q2LK-NNWG-23TP`.
    pub fn display(&self) -> String {
        let encoded = BASE32_NOPAD.encode(&self.0[..DISPLAY_BYTES]);
        let groups: Vec<&str> = encoded
            .as_bytes()
            .chunks(4)
            // Base32 output is ASCII, so every chunk is valid UTF-8.
            .map(|chunk| std::str::from_utf8(chunk).unwrap_or_default())
            .collect();
        groups.join("-")
    }

    /// The short form shown in transfer prompts: the first group of
    /// [`display`](Self::display).
    pub fn short(&self) -> String {
        let mut display = self.display();
        display.truncate(4);
        display
    }

    /// The device ID used in discovery: the full fingerprint in unpadded,
    /// lowercase Base32 (52 characters).
    pub fn device_id(&self) -> String {
        BASE32_NOPAD.encode(&self.0).to_ascii_lowercase()
    }

    /// Parses a device ID. Upper and lower case are both accepted, but the
    /// encoding must otherwise be canonical.
    pub fn parse_device_id(device_id: &str) -> Result<Self, ParseDeviceIdError> {
        let bytes = BASE32_NOPAD
            .decode(device_id.to_ascii_uppercase().as_bytes())
            .map_err(|_| ParseDeviceIdError)?;
        let bytes: [u8; 32] = bytes.try_into().map_err(|_| ParseDeviceIdError)?;
        Ok(Self(bytes))
    }
}

impl fmt::Debug for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Fingerprint({})", self.display())
    }
}

impl fmt::Display for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.display())
    }
}

impl From<[u8; 32]> for Fingerprint {
    fn from(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }
}

/// The string is not a valid device ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParseDeviceIdError;

impl fmt::Display for ParseDeviceIdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("not a valid device ID")
    }
}

impl std::error::Error for ParseDeviceIdError {}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn display_matches_spec_example() {
        // protocol.md §2.2: these bytes display as MFRG-GZDF-MZTW-Q2LK-NNWG-23TP.
        let mut bytes = [0u8; 32];
        bytes[..15].copy_from_slice(b"abcdefghijklmno");
        let fingerprint = Fingerprint::from_bytes(bytes);
        assert_eq!(fingerprint.display(), "MFRG-GZDF-MZTW-Q2LK-NNWG-23TP");
        assert_eq!(fingerprint.short(), "MFRG");
    }

    #[test]
    fn rfc8032_key_fingerprint() {
        // Public key from RFC 8032 §7.1, test 1. The expected fingerprint was
        // computed separately with .NET's SHA256 over the 44-byte SPKI.
        let public_key: [u8; 32] =
            hex("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a")
                .try_into()
                .unwrap();
        let spki = ed25519_spki_der(&public_key);
        assert_eq!(
            spki[..12],
            hex("302a300506032b6570032100")[..],
            "SPKI prefix"
        );
        let fingerprint = Fingerprint::from_ed25519_public_key(&public_key);
        assert_eq!(
            fingerprint.as_bytes()[..],
            hex(FINGERPRINT_RFC8032_TEST1)[..]
        );
    }

    const FINGERPRINT_RFC8032_TEST1: &str =
        "06e3fd8fda29bb60ab59557de61edb0aecdb231134be30e75b455f8e1b792fa9";

    #[test]
    fn device_id_round_trip() {
        let fingerprint = Fingerprint::from_bytes([0xa5; 32]);
        let id = fingerprint.device_id();
        assert_eq!(id.len(), 52);
        assert_eq!(id, id.to_ascii_lowercase());
        assert_eq!(Fingerprint::parse_device_id(&id), Ok(fingerprint));
        assert_eq!(
            Fingerprint::parse_device_id(&id.to_ascii_uppercase()),
            Ok(fingerprint)
        );
    }

    #[test]
    fn device_id_rejects_bad_input() {
        let id = Fingerprint::from_bytes([7; 32]).device_id();
        for bad in [
            "",
            "abc",
            &id[..51],
            &format!("{id}a"),
            &format!("{}1", &id[..51]),
            &format!("{id}===="),
        ] {
            assert_eq!(
                Fingerprint::parse_device_id(bad),
                Err(ParseDeviceIdError),
                "{bad:?}"
            );
        }
        // A 52nd character with non-zero trailing bits isn't canonical.
        let mut last = id.clone();
        last.pop();
        last.push('b');
        if last != id {
            assert!(Fingerprint::parse_device_id(&last).is_err());
        }
    }
}
