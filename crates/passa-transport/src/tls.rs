//! TLS and QUIC configuration (protocol.md §2.3, §4.1).
//!
//! Normal CA validation doesn't apply. Both sides present a self-signed
//! Ed25519 certificate, and the verifier only checks that:
//!
//! 1. the certificate parses and its key is Ed25519, and
//! 2. the TLS 1.3 `CertificateVerify` signature proves the peer holds that
//!    key.
//!
//! Issuer, validity dates, names and extensions are ignored. The peer's
//! fingerprint is computed after the handshake ([`peer_fingerprint`]) and
//! trust decisions are left to the application.

use std::sync::Arc;

use passa_identity::{Fingerprint, Identity, ed25519_spki_der};
use passa_protocol::limits::{ALPN, QUIC_IDLE_TIMEOUT, QUIC_KEEP_ALIVE};
use quinn::crypto::rustls::{QuicClientConfig, QuicServerConfig};
use quinn::{IdleTimeout, TransportConfig, VarInt};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, WebPkiSupportedAlgorithms, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::{CertificateError, DigitallySignedStruct, DistinguishedName, SignatureScheme};

use crate::TransportError;

/// The only signature algorithm peers may use.
static ED25519_ONLY: WebPkiSupportedAlgorithms = WebPkiSupportedAlgorithms {
    all: &[webpki::ring::ED25519],
    mapping: &[(SignatureScheme::ED25519, &[webpki::ring::ED25519])],
};

/// Flow-control windows. QUIC's defaults are tuned for the internet; on a
/// LAN larger windows are needed to fill the link. To be measured in
/// Milestone 11.
const STREAM_RECEIVE_WINDOW: u32 = 8 * 1024 * 1024;
const CONNECTION_RECEIVE_WINDOW: u32 = 32 * 1024 * 1024;
const SEND_WINDOW: u64 = 32 * 1024 * 1024;

/// Unidirectional streams a receiver allows at once: file streams (§4.1).
const MAX_FILE_STREAMS: u32 = 8;

/// Computes the fingerprint of a peer certificate, checking that it parses
/// and holds an Ed25519 key.
pub fn peer_fingerprint(certificate: &CertificateDer<'_>) -> Result<Fingerprint, rustls::Error> {
    let parsed = webpki::EndEntityCert::try_from(certificate)
        .map_err(|_| rustls::Error::InvalidCertificate(CertificateError::BadEncoding))?;
    let spki = parsed.subject_public_key_info();
    let spki: &[u8] = spki.as_ref();
    let public_key: &[u8; 32] = spki
        .get(12..)
        .and_then(|key| key.try_into().ok())
        .ok_or_else(not_ed25519)?;
    if spki != ed25519_spki_der(public_key) {
        return Err(not_ed25519());
    }
    Ok(Fingerprint::from_spki_der(spki))
}

fn not_ed25519() -> rustls::Error {
    rustls::Error::InvalidCertificate(CertificateError::Other(rustls::OtherError(Arc::new(
        NotEd25519,
    ))))
}

#[derive(Debug)]
struct NotEd25519;

impl std::fmt::Display for NotEd25519 {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the certificate's key is not Ed25519")
    }
}

impl std::error::Error for NotEd25519 {}

/// Verifies peer certificates on both sides (§2.3).
#[derive(Debug)]
struct PeerVerifier;

impl PeerVerifier {
    fn verify(&self, end_entity: &CertificateDer<'_>) -> Result<(), rustls::Error> {
        peer_fingerprint(end_entity).map(|_| ())
    }

    fn tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(message, cert, dss, &ED25519_ONLY)
    }
}

impl ServerCertVerifier for PeerVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        self.verify(end_entity)?;
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::General("TLS 1.2 is not supported".into()))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.tls13_signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![SignatureScheme::ED25519]
    }
}

impl ClientCertVerifier for PeerVerifier {
    fn offer_client_auth(&self) -> bool {
        true
    }

    fn client_auth_mandatory(&self) -> bool {
        true
    }

    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }

    fn verify_client_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _now: UnixTime,
    ) -> Result<ClientCertVerified, rustls::Error> {
        self.verify(end_entity)?;
        Ok(ClientCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::General("TLS 1.2 is not supported".into()))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.tls13_signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![SignatureScheme::ED25519]
    }
}

/// ring with TLS 1.3 cipher suites only.
fn crypto_provider() -> Arc<CryptoProvider> {
    let mut provider = rustls::crypto::ring::default_provider();
    provider
        .cipher_suites
        .retain(|suite| suite.version() == &rustls::version::TLS13);
    Arc::new(provider)
}

fn certificate(
    identity: &Identity,
) -> Result<(CertificateDer<'static>, PrivateKeyDer<'static>), TransportError> {
    let certificate = identity
        .certificate_der()
        .map_err(|e| TransportError::Tls(e.to_string()))?;
    let key = PrivatePkcs8KeyDer::from(identity.private_key_pkcs8_der().to_vec());
    Ok((CertificateDer::from(certificate), PrivateKeyDer::Pkcs8(key)))
}

fn tls_error(error: impl std::fmt::Display) -> TransportError {
    TransportError::Tls(error.to_string())
}

/// QUIC transport settings. `accepts_streams` is true for the side that
/// receives files: it lets the peer open the control stream and file
/// streams. The sending side accepts no streams.
fn transport_config(accepts_streams: bool) -> TransportConfig {
    let mut transport = TransportConfig::default();
    transport
        .max_idle_timeout(IdleTimeout::try_from(QUIC_IDLE_TIMEOUT).ok())
        .keep_alive_interval(Some(QUIC_KEEP_ALIVE))
        .stream_receive_window(VarInt::from_u32(STREAM_RECEIVE_WINDOW))
        .receive_window(VarInt::from_u32(CONNECTION_RECEIVE_WINDOW))
        .send_window(SEND_WINDOW);
    if accepts_streams {
        transport
            .max_concurrent_bidi_streams(VarInt::from_u32(1))
            .max_concurrent_uni_streams(VarInt::from_u32(MAX_FILE_STREAMS));
    } else {
        transport
            .max_concurrent_bidi_streams(VarInt::from_u32(0))
            .max_concurrent_uni_streams(VarInt::from_u32(0));
    }
    transport
}

/// The configuration for incoming connections: this device receives.
pub(crate) fn server_config(identity: &Identity) -> Result<quinn::ServerConfig, TransportError> {
    let (certificate, key) = certificate(identity)?;
    let mut tls = rustls::ServerConfig::builder_with_provider(crypto_provider())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(tls_error)?
        .with_client_cert_verifier(Arc::new(PeerVerifier))
        .with_single_cert(vec![certificate], key)
        .map_err(tls_error)?;
    tls.alpn_protocols = vec![ALPN.to_vec()];
    // 0-RTT data can be replayed (§4.1). 0 is rustls's default; set it
    // anyway so it stays off.
    tls.max_early_data_size = 0;

    let crypto = QuicServerConfig::try_from(tls).map_err(tls_error)?;
    let mut config = quinn::ServerConfig::with_crypto(Arc::new(crypto));
    config.transport_config(Arc::new(transport_config(true)));
    Ok(config)
}

/// The configuration for outgoing connections: this device sends.
pub(crate) fn client_config(identity: &Identity) -> Result<quinn::ClientConfig, TransportError> {
    let (certificate, key) = certificate(identity)?;
    let mut tls = rustls::ClientConfig::builder_with_provider(crypto_provider())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(tls_error)?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(PeerVerifier))
        .with_client_auth_cert(vec![certificate], key)
        .map_err(tls_error)?;
    tls.alpn_protocols = vec![ALPN.to_vec()];
    tls.enable_early_data = false;

    let crypto = QuicClientConfig::try_from(tls).map_err(tls_error)?;
    let mut config = quinn::ClientConfig::new(Arc::new(crypto));
    config.transport_config(Arc::new(transport_config(false)));
    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprint_of_our_own_certificate() {
        let identity = Identity::generate().unwrap();
        let der = CertificateDer::from(identity.certificate_der().unwrap());
        assert_eq!(peer_fingerprint(&der).unwrap(), identity.fingerprint());
    }

    #[test]
    fn rejects_other_key_types() {
        for algorithm in [
            &rcgen::PKCS_ECDSA_P256_SHA256,
            &rcgen::PKCS_ECDSA_P384_SHA384,
        ] {
            let key = rcgen::KeyPair::generate_for(algorithm).unwrap();
            let cert = rcgen::CertificateParams::new(vec!["x".into()])
                .unwrap()
                .self_signed(&key)
                .unwrap();
            let der = CertificateDer::from(cert.der().to_vec());
            assert!(peer_fingerprint(&der).is_err());
            assert!(PeerVerifier.verify(&der).is_err());
        }
    }

    #[test]
    fn rejects_garbage() {
        for bytes in [&b""[..], b"\x30\x00", b"not a certificate"] {
            let der = CertificateDer::from(bytes.to_vec());
            assert_eq!(
                peer_fingerprint(&der),
                Err(rustls::Error::InvalidCertificate(
                    CertificateError::BadEncoding
                ))
            );
        }
    }

    #[test]
    fn configs_build() {
        let identity = Identity::generate().unwrap();
        server_config(&identity).unwrap();
        client_config(&identity).unwrap();
    }
}
