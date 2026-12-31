//! TLS to a printer on the local network. Printers present certificates
//! signed by their maker's own authority, for a name that isn't their
//! address, so who signed them isn't checked: [`printer_config`] encrypts
//! the connection without checking the certificate, and the access code or
//! API key is what keeps others out. Rollcall's own pinning of a Bambu Lab
//! printer's key is built on [`config`].

use rustls::{
    ClientConfig, DigitallySignedStruct, SignatureScheme,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::{CryptoProvider, WebPkiSupportedAlgorithms, ring},
    pki_types::{CertificateDer, ServerName, UnixTime},
};
use std::{io, sync::Arc};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_rustls::{TlsConnector, client::TlsStream};

#[derive(Debug)]
struct AnyCert(WebPkiSupportedAlgorithms);

impl ServerCertVerifier for AnyCert {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.0)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.0)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.supported_schemes()
    }
}

/// The crypto provider every TLS connection in Rollcall and the connector
/// uses: ring. rustls marks ring's provider deprecated because ring has no
/// post-quantum key exchange; moving to aws-lc-rs is a change of its own,
/// and this is the one place it happens.
#[allow(deprecated)]
pub fn provider() -> CryptoProvider {
    ring::default_provider()
}

/// A client config for printers that checks nothing about the certificate.
/// Keep one per printer: FTPS data connections must resume the control
/// connection's TLS session, which rustls does from the config's session
/// cache.
pub fn printer_config() -> Arc<ClientConfig> {
    config(|algorithms| Arc::new(AnyCert(algorithms)))
}

/// A client config for printers whose certificate is checked by `verifier`
/// alone, which is given the signature algorithms the config can check.
pub fn config(
    verifier: impl FnOnce(WebPkiSupportedAlgorithms) -> Arc<dyn ServerCertVerifier>,
) -> Arc<ClientConfig> {
    let provider: Arc<CryptoProvider> = Arc::new(provider());
    let algorithms = provider.signature_verification_algorithms;
    let config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("ring supports the default TLS versions")
        .dangerous()
        .with_custom_certificate_verifier(verifier(algorithms))
        .with_no_client_auth();
    Arc::new(config)
}

/// Starts TLS on a connection that's already open.
pub async fn wrap<S: AsyncRead + AsyncWrite + Unpin>(
    config: &Arc<ClientConfig>,
    host: &str,
    tcp: S,
) -> io::Result<TlsStream<S>> {
    let name = ServerName::try_from(host.to_string())
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
    TlsConnector::from(config.clone()).connect(name, tcp).await
}
