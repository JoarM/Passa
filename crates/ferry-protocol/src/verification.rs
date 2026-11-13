//! The 6-digit verification code shown when marking a device as trusted
//! (protocol.md §7.3).

use sha2::{Digest, Sha256};

/// A device's identity: SHA-256 of its certificate's SubjectPublicKeyInfo
/// (protocol.md §2.2).
pub type Fingerprint = [u8; 32];

const DOMAIN: &[u8] = b"ferry-sas-v1";

/// ```text
/// code = uint32_be( SHA-256( "ferry-sas-v1" ‖ min(fp_a, fp_b) ‖ max(fp_a, fp_b) )[0..4] ) mod 1 000 000
/// ```
///
/// Both devices get the same code, whichever order the fingerprints are given
/// in. Returned as 6 digits with leading zeros.
pub fn verification_code(a: &Fingerprint, b: &Fingerprint) -> String {
    let (low, high) = if a <= b { (a, b) } else { (b, a) };
    let digest = Sha256::new()
        .chain_update(DOMAIN)
        .chain_update(low)
        .chain_update(high)
        .finalize();
    let prefix = u32::from_be_bytes([digest[0], digest[1], digest[2], digest[3]]);
    format!("{:06}", prefix % 1_000_000)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Test vectors for other implementations. Each was checked against an
    // independent SHA-256 implementation (.NET System.Security.Cryptography).
    const VECTORS: [(Fingerprint, Fingerprint, &str); 3] = [
        ([0x00; 32], [0xff; 32], "848154"),
        ([0x01; 32], [0x02; 32], "775757"),
        (
            *b"0123456789abcdef0123456789abcdef",
            *b"fedcba9876543210fedcba9876543210",
            "071608", // leading zero kept
        ),
    ];

    #[test]
    fn matches_test_vectors() {
        for (a, b, expected) in VECTORS {
            assert_eq!(verification_code(&a, &b), expected);
        }
    }

    #[test]
    fn is_symmetric() {
        for (a, b, _) in VECTORS {
            assert_eq!(verification_code(&a, &b), verification_code(&b, &a));
        }
    }

    #[test]
    fn is_six_digits() {
        let code = verification_code(&[0x00; 32], &[0xff; 32]);
        assert_eq!(code.len(), 6);
        assert!(code.bytes().all(|b| b.is_ascii_digit()));
    }
}
