//! The device key pair and certificate (protocol.md §2.1).

use std::fmt;

use rcgen::{CertificateParams, DistinguishedName, DnType, KeyPair, PKCS_ED25519};
use ring::rand::{SecureRandom, SystemRandom};
use ring::signature::{Ed25519KeyPair, KeyPair as _};
use time::{Duration, OffsetDateTime};
use zeroize::Zeroizing;

use crate::fingerprint::{Fingerprint, ed25519_spki_der};
use crate::secret_store::{SecretStore, SecretStoreError};

/// Name of the device key in the [`SecretStore`]. The value is the 32-byte
/// Ed25519 seed (RFC 8032 private key).
pub const DEVICE_KEY_NAME: &str = "device-key";

/// Subject common name of every device certificate. The device name is not
/// included because it can change.
const CERTIFICATE_COMMON_NAME: &str = "passa-device";

/// Certificates are valid for 100 years. Peers don't check the dates.
const CERTIFICATE_VALIDITY_YEARS: i32 = 100;

/// PKCS#8 v1 prefix for an Ed25519 private key (RFC 8410 §7); the 32-byte
/// seed follows.
const ED25519_PKCS8_PREFIX: [u8; 16] = [
    0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04, 0x20,
];

/// This device's Ed25519 key pair.
///
/// The seed stays in memory while the app runs (rustls needs it to sign) and
/// is wiped when the `Identity` is dropped.
pub struct Identity {
    seed: Zeroizing<[u8; 32]>,
    public_key: [u8; 32],
    fingerprint: Fingerprint,
}

impl Identity {
    /// Creates a new random key pair.
    pub fn generate() -> Result<Self, IdentityError> {
        let mut seed = Zeroizing::new([0u8; 32]);
        SystemRandom::new()
            .fill(seed.as_mut())
            .map_err(|_| IdentityError::Random)?;
        Self::from_seed(&seed)
    }

    /// Restores a key pair from its 32-byte seed.
    pub fn from_seed(seed: &[u8; 32]) -> Result<Self, IdentityError> {
        let key_pair =
            Ed25519KeyPair::from_seed_unchecked(seed).map_err(|_| IdentityError::InvalidKey)?;
        let public_key: [u8; 32] = key_pair
            .public_key()
            .as_ref()
            .try_into()
            .map_err(|_| IdentityError::InvalidKey)?;
        Ok(Self {
            seed: Zeroizing::new(*seed),
            public_key,
            fingerprint: Fingerprint::from_ed25519_public_key(&public_key),
        })
    }

    /// Loads the device key from `store`, or creates and saves a new one on
    /// first launch.
    ///
    /// A stored value of the wrong length is reported as
    /// [`IdentityError::CorruptKey`] instead of being replaced, because
    /// replacing it would silently change the device's identity and break
    /// every trust relationship.
    pub fn load_or_create(store: &dyn SecretStore) -> Result<Self, IdentityError> {
        if let Some(stored) = store.get(DEVICE_KEY_NAME)? {
            let stored = Zeroizing::new(stored);
            let seed: &[u8; 32] = stored
                .as_slice()
                .try_into()
                .map_err(|_| IdentityError::CorruptKey { len: stored.len() })?;
            return Self::from_seed(seed);
        }
        let identity = Self::generate()?;
        store.set(DEVICE_KEY_NAME, identity.seed.as_ref())?;
        Ok(identity)
    }

    pub fn fingerprint(&self) -> Fingerprint {
        self.fingerprint
    }

    pub fn public_key(&self) -> &[u8; 32] {
        &self.public_key
    }

    /// The DER-encoded SubjectPublicKeyInfo that the fingerprint is computed
    /// from.
    pub fn spki_der(&self) -> [u8; 44] {
        ed25519_spki_der(&self.public_key)
    }

    /// The private key as PKCS#8 v1 DER, the format rustls loads.
    pub fn private_key_pkcs8_der(&self) -> Zeroizing<Vec<u8>> {
        let mut der = Zeroizing::new(Vec::with_capacity(48));
        der.extend_from_slice(&ED25519_PKCS8_PREFIX);
        der.extend_from_slice(self.seed.as_ref());
        der
    }

    /// Creates a new self-signed certificate (DER) valid from now for 100
    /// years. It can be called at any time; the identity stays the same
    /// because the key does.
    pub fn certificate_der(&self) -> Result<Vec<u8>, IdentityError> {
        self.certificate_der_at(OffsetDateTime::now_utc())
    }

    fn certificate_der_at(&self, now: OffsetDateTime) -> Result<Vec<u8>, IdentityError> {
        let pkcs8 = self.private_key_pkcs8_der();
        let key_pair =
            KeyPair::from_pkcs8_der_and_sign_algo(&pkcs8.as_slice().into(), &PKCS_ED25519)
                .map_err(|e| IdentityError::Certificate(e.to_string()))?;

        let mut params = CertificateParams::default();
        let mut name = DistinguishedName::new();
        name.push(DnType::CommonName, CERTIFICATE_COMMON_NAME);
        params.distinguished_name = name;
        params.not_before = now;
        params.not_after = now
            .replace_year(now.year() + CERTIFICATE_VALIDITY_YEARS)
            // Only fails for 29 February in a year that isn't a leap year.
            .unwrap_or(now + Duration::days(36_525));

        let certificate = params
            .self_signed(&key_pair)
            .map_err(|e| IdentityError::Certificate(e.to_string()))?;
        Ok(certificate.der().to_vec())
    }
}

impl fmt::Debug for Identity {
    // Never prints the seed.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Identity")
            .field("fingerprint", &self.fingerprint)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IdentityError {
    /// The secret store failed.
    Store(SecretStoreError),
    /// The stored device key has the wrong length.
    CorruptKey { len: usize },
    /// The system random number generator failed.
    Random,
    /// The key was rejected by the crypto library.
    InvalidKey,
    /// Creating the certificate failed.
    Certificate(String),
}

impl fmt::Display for IdentityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Store(e) => e.fmt(f),
            Self::CorruptKey { len } => {
                write!(f, "stored device key is {len} bytes, expected 32")
            }
            Self::Random => f.write_str("system random number generator failed"),
            Self::InvalidKey => f.write_str("invalid Ed25519 key"),
            Self::Certificate(e) => write!(f, "creating the certificate failed: {e}"),
        }
    }
}

impl std::error::Error for IdentityError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Store(e) => Some(e),
            _ => None,
        }
    }
}

impl From<SecretStoreError> for IdentityError {
    fn from(error: SecretStoreError) -> Self {
        Self::Store(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secret_store::MemorySecretStore;

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    fn contains(haystack: &[u8], needle: &[u8]) -> bool {
        haystack.windows(needle.len()).any(|w| w == needle)
    }

    #[test]
    fn rfc8032_seed_gives_expected_public_key() {
        // RFC 8032 §7.1, test 1.
        let seed: [u8; 32] =
            hex("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60")
                .try_into()
                .unwrap();
        let identity = Identity::from_seed(&seed).unwrap();
        assert_eq!(
            identity.public_key()[..],
            hex("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a")[..]
        );
        assert_eq!(
            identity.fingerprint().as_bytes()[..],
            hex("06e3fd8fda29bb60ab59557de61edb0aecdb231134be30e75b455f8e1b792fa9")[..]
        );
    }

    #[test]
    fn generated_keys_differ() {
        let a = Identity::generate().unwrap();
        let b = Identity::generate().unwrap();
        assert_ne!(a.fingerprint(), b.fingerprint());
    }

    #[test]
    fn load_or_create_keeps_the_identity() {
        let store = MemorySecretStore::new();
        let first = Identity::load_or_create(&store).unwrap();
        assert_eq!(store.get(DEVICE_KEY_NAME).unwrap().unwrap().len(), 32);
        let second = Identity::load_or_create(&store).unwrap();
        assert_eq!(first.fingerprint(), second.fingerprint());
    }

    #[test]
    fn corrupt_key_is_reported_not_replaced() {
        let store = MemorySecretStore::new();
        store.set(DEVICE_KEY_NAME, &[1; 31]).unwrap();
        assert_eq!(
            Identity::load_or_create(&store).unwrap_err(),
            IdentityError::CorruptKey { len: 31 }
        );
        assert_eq!(store.get(DEVICE_KEY_NAME).unwrap().unwrap(), vec![1; 31]);
    }

    #[test]
    fn store_errors_are_passed_on() {
        struct Failing;
        impl SecretStore for Failing {
            fn get(&self, _: &str) -> Result<Option<Vec<u8>>, SecretStoreError> {
                Err(SecretStoreError::new("locked"))
            }
            fn set(&self, _: &str, _: &[u8]) -> Result<(), SecretStoreError> {
                unreachable!()
            }
            fn delete(&self, _: &str) -> Result<(), SecretStoreError> {
                unreachable!()
            }
        }
        assert_eq!(
            Identity::load_or_create(&Failing).unwrap_err(),
            IdentityError::Store(SecretStoreError::new("locked"))
        );
    }

    #[test]
    fn pkcs8_matches_rcgen() {
        let identity = Identity::generate().unwrap();
        let pkcs8 = identity.private_key_pkcs8_der();
        assert_eq!(pkcs8.len(), 48);
        let key_pair =
            KeyPair::from_pkcs8_der_and_sign_algo(&pkcs8.as_slice().into(), &PKCS_ED25519).unwrap();
        // rcgen derives the same SubjectPublicKeyInfo that the fingerprint
        // uses.
        assert_eq!(
            rcgen::PublicKeyData::subject_public_key_info(&key_pair),
            identity.spki_der().to_vec()
        );
    }

    #[test]
    fn certificate_contains_the_key_and_name() {
        let identity = Identity::generate().unwrap();
        let der = identity.certificate_der().unwrap();
        assert_eq!(der[0], 0x30, "DER SEQUENCE");
        assert!(contains(&der, &identity.spki_der()));
        assert!(contains(&der, CERTIFICATE_COMMON_NAME.as_bytes()));
        // Ed25519 signature algorithm identifier (1.3.101.112).
        assert!(contains(&der, &[0x06, 0x03, 0x2b, 0x65, 0x70]));
    }

    #[test]
    fn certificate_is_valid_for_100_years() {
        let identity = Identity::generate().unwrap();
        let now = OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        let der = identity.certificate_der_at(now).unwrap();
        // 2027-01-15 08:00:00 UTC as UTCTime, and 100 years later as
        // GeneralizedTime (years after 2049 must use it).
        assert!(contains(&der, b"270115080000Z"));
        assert!(contains(&der, b"21270115080000Z"));
    }

    #[test]
    fn new_certificates_keep_the_fingerprint() {
        let identity = Identity::generate().unwrap();
        let a = identity.certificate_der().unwrap();
        let b = identity.certificate_der().unwrap();
        assert!(contains(&a, &identity.spki_der()));
        assert!(contains(&b, &identity.spki_der()));
    }

    #[test]
    fn debug_hides_the_seed() {
        let identity = Identity::from_seed(&[0x42; 32]).unwrap();
        let debug = format!("{identity:?}");
        assert_eq!(
            debug,
            format!(
                "Identity {{ fingerprint: {:?}, .. }}",
                identity.fingerprint()
            )
        );
    }
}
