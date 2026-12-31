//! Which certificates the connector takes as Rollcall's.
//!
//! The usual certificate authorities, always. Besides them, one PEM the
//! customer gave in the connector's page, for a Rollcall whose certificate no
//! public authority signed: an authority of their own, or the server's own
//! certificate. An authority is trusted as the public ones are. A
//! certificate in the PEM is also taken when the server shows exactly it,
//! byte for byte; its name and its dates are still checked.
//!
//! TLS 1.3 only, and there is no way to turn the checks off.

use rustls::client::WebPkiServerVerifier;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, WebPkiSupportedAlgorithms};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::server::ParsedCertificate;
use rustls::{
    CertificateError, ClientConfig, DigitallySignedStruct, RootCertStore, SignatureScheme,
};
use std::sync::Arc;
use x509_parser::prelude::{FromDer, X509Certificate};

/// Why a certificate the customer gave can't be used.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TrustError {
    #[error(
        "That isn't a certificate. Paste the whole text, from -----BEGIN CERTIFICATE----- to -----END CERTIFICATE-----."
    )]
    NoCertificate,
    #[error("That certificate can't be read. Export it again in PEM form.")]
    Unreadable,
}

/// The TLS settings for every connection to Rollcall: the tunnel and the
/// pairing request alike. `extra_pem` is what the customer gave, if
/// anything.
pub fn client_config(extra_pem: Option<&str>) -> Result<Arc<ClientConfig>, TrustError> {
    let mut roots = RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let mut pinned = Vec::new();
    if let Some(pem) = extra_pem.map(str::trim).filter(|pem| !pem.is_empty()) {
        let certs: Vec<CertificateDer<'static>> = CertificateDer::pem_slice_iter(pem.as_bytes())
            .collect::<Result<_, _>>()
            .map_err(|_| TrustError::Unreadable)?;
        if certs.is_empty() {
            return Err(TrustError::NoCertificate);
        }
        for cert in certs {
            let (_, parsed) =
                X509Certificate::from_der(cert.as_ref()).map_err(|_| TrustError::Unreadable)?;
            // An authority signs other certificates. One that can't be an
            // anchor is still taken when the server shows exactly it.
            if parsed.is_ca() {
                let _ = roots.add(cert.clone());
            }
            pinned.push(cert);
        }
    }

    let provider: Arc<CryptoProvider> = Arc::new(rollcall_link::tls::provider());
    let algorithms = provider.signature_verification_algorithms;
    let usual = WebPkiServerVerifier::builder_with_provider(Arc::new(roots), provider.clone())
        .build()
        // Only an empty set of roots is refused, and this one never is.
        .map_err(|_| TrustError::Unreadable)?;
    let config = ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .expect("ring supports TLS 1.3")
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Verifier {
            usual,
            pinned,
            algorithms,
        }))
        .with_no_client_auth();
    Ok(Arc::new(config))
}

/// Whether `error` says the server's certificate wasn't one to trust:
/// rustls's own error, or the I/O errors a TLS stream and an HTTP client
/// wrap it in.
pub fn is_distrust(error: &(dyn std::error::Error + 'static)) -> bool {
    let mut error = error;
    // An I/O error holds what it was made from, and doesn't give it as
    // its source.
    while let Some(inner) = error
        .downcast_ref::<std::io::Error>()
        .and_then(|error| error.get_ref())
    {
        error = inner;
    }
    matches!(
        error.downcast_ref::<rustls::Error>(),
        Some(rustls::Error::InvalidCertificate(_))
    )
}

/// The usual check, and before it the customer's own certificates.
#[derive(Debug)]
struct Verifier {
    usual: Arc<WebPkiServerVerifier>,
    /// Taken when the server shows exactly one of these.
    pinned: Vec<CertificateDer<'static>>,
    algorithms: WebPkiSupportedAlgorithms,
}

impl ServerCertVerifier for Verifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if !self
            .pinned
            .iter()
            .any(|cert| cert.as_ref() == end_entity.as_ref())
        {
            return self.usual.verify_server_cert(
                end_entity,
                intermediates,
                server_name,
                ocsp_response,
                now,
            );
        }
        // The customer said this very certificate is Rollcall's. Who signed
        // it doesn't matter then; what it is for, and when, still does.
        let (_, cert) = X509Certificate::from_der(end_entity.as_ref())
            .map_err(|_| rustls::Error::InvalidCertificate(CertificateError::BadEncoding))?;
        let at = i64::try_from(now.as_secs()).unwrap_or(i64::MAX);
        let validity = cert.validity();
        if at < validity.not_before.timestamp() {
            return Err(rustls::Error::InvalidCertificate(
                CertificateError::NotValidYet,
            ));
        }
        if at > validity.not_after.timestamp() {
            return Err(rustls::Error::InvalidCertificate(CertificateError::Expired));
        }
        rustls::client::verify_server_name(&ParsedCertificate::try_from(end_entity)?, server_name)?;
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.algorithms)
    }

    /// That the server holds the certificate's key: checked for a pinned
    /// certificate as for any other.
    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use rcgen::{BasicConstraints, CertificateParams, IsCa, Issuer, KeyPair};
    use rustls::ServerConfig;
    use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
    use tokio_rustls::{TlsAcceptor, TlsConnector};

    /// A certificate and its key, as a server holds them.
    pub(crate) struct Made {
        pub(crate) pem: String,
        pub(crate) chain: Vec<CertificateDer<'static>>,
        pub(crate) key: PrivateKeyDer<'static>,
    }

    fn key_der(key: &KeyPair) -> PrivateKeyDer<'static> {
        PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.serialize_der()))
    }

    /// A certificate as text, the way a customer pastes one.
    fn pem(der: &CertificateDer<'_>) -> String {
        const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut text = String::new();
        for three in der.chunks(3) {
            let n = three
                .iter()
                .fold(0u32, |n, byte| (n << 8) | u32::from(*byte))
                << (8 * (3 - three.len()));
            for i in 0..4 {
                if i <= three.len() {
                    text.push(char::from(ABC[(n >> (18 - 6 * i)) as usize & 63]));
                } else {
                    text.push('=');
                }
            }
        }
        let lines: Vec<&str> = text
            .as_bytes()
            .chunks(64)
            .map(|line| std::str::from_utf8(line).unwrap())
            .collect();
        format!(
            "-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----\n",
            lines.join("\n")
        )
    }

    fn params(name: &str) -> CertificateParams {
        CertificateParams::new(vec![name.to_owned()]).unwrap()
    }

    /// A server's certificate that nobody else signed.
    pub(crate) fn self_signed(params: CertificateParams) -> Made {
        let key = KeyPair::generate().unwrap();
        let cert = params.self_signed(&key).unwrap();
        Made {
            pem: pem(cert.der()),
            chain: vec![cert.der().clone()],
            key: key_der(&key),
        }
    }

    /// An authority of the customer's own, and a server's certificate it
    /// signed: the authority's PEM, and what the server holds.
    fn private_ca(name: &str) -> (String, Made) {
        let ca_key = KeyPair::generate().unwrap();
        let mut ca = CertificateParams::new(Vec::<String>::new()).unwrap();
        ca.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        let ca_cert = ca.clone().self_signed(&ca_key).unwrap();
        let issuer = Issuer::new(ca, ca_key);
        let key = KeyPair::generate().unwrap();
        let leaf = params(name).signed_by(&key, &issuer).unwrap();
        let made = Made {
            pem: pem(leaf.der()),
            chain: vec![leaf.der().clone()],
            key: key_der(&key),
        };
        (pem(ca_cert.der()), made)
    }

    pub(crate) fn server_config(
        made: &Made,
        versions: &[&'static rustls::SupportedProtocolVersion],
    ) -> Arc<ServerConfig> {
        let config = ServerConfig::builder_with_provider(Arc::new(rollcall_link::tls::provider()))
            .with_protocol_versions(versions)
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(made.chain.clone(), made.key.clone_key())
            .unwrap();
        Arc::new(config)
    }

    /// A handshake between a server that shows `made` and a client that
    /// trusts `extra`, asking for `name`.
    async fn handshake_with(
        made: &Made,
        versions: &[&'static rustls::SupportedProtocolVersion],
        extra: Option<&str>,
        name: &str,
    ) -> Result<(), String> {
        let (near, far) = tokio::io::duplex(16 * 1024);
        let acceptor = TlsAcceptor::from(server_config(made, versions));
        let server = tokio::spawn(async move { acceptor.accept(far).await.map(drop) });
        let config = client_config(extra).unwrap();
        let name = ServerName::try_from(name.to_owned()).unwrap();
        let client = TlsConnector::from(config).connect(name, near).await;
        let _ = server.await;
        client.map(drop).map_err(|error| format!("{error:?}"))
    }

    async fn handshake(made: &Made, extra: Option<&str>, name: &str) -> Result<(), String> {
        handshake_with(made, &[&rustls::version::TLS13], extra, name).await
    }

    #[tokio::test]
    async fn trust_pins_a_self_signed_leaf_and_accepts_a_private_ca() {
        const NAME: &str = "rollcall.home.example";

        // An authority of the customer's own.
        let (ca_pem, signed) = private_ca(NAME);
        handshake(&signed, Some(&ca_pem), NAME).await.unwrap();
        // Not without it, and not for another name.
        assert!(handshake(&signed, None, NAME).await.is_err());
        let wrong = handshake(&signed, Some(&ca_pem), "other.example").await;
        assert!(wrong.unwrap_err().contains("NotValidForName"));
        // The server's certificate itself, signed by that authority, works
        // as well as the authority's.
        handshake(&signed, Some(&signed.pem), NAME).await.unwrap();

        // The server's own certificate, signed by nobody else.
        let own = self_signed(params(NAME));
        handshake(&own, Some(&own.pem), NAME).await.unwrap();
        assert!(handshake(&own, None, NAME).await.is_err());
        // Another certificate for the same name isn't it.
        let other = self_signed(params(NAME));
        let wrong = handshake(&other, Some(&own.pem), NAME).await;
        assert!(wrong.unwrap_err().contains("UnknownIssuer"));
        // Exactly it, but asked for under another name.
        let wrong = handshake(&own, Some(&own.pem), "other.example").await;
        assert!(wrong.unwrap_err().contains("NotValidForName"));
        // Exactly it, but its time is over, or hasn't come.
        let mut old = params(NAME);
        old.not_before = rcgen::date_time_ymd(2020, 1, 1);
        old.not_after = rcgen::date_time_ymd(2021, 1, 1);
        let old = self_signed(old);
        let wrong = handshake(&old, Some(&old.pem), NAME).await;
        assert!(wrong.unwrap_err().contains("Expired"));
        let mut early = params(NAME);
        early.not_before = rcgen::date_time_ymd(2999, 1, 1);
        early.not_after = rcgen::date_time_ymd(3000, 1, 1);
        let early = self_signed(early);
        let wrong = handshake(&early, Some(&early.pem), NAME).await;
        assert!(wrong.unwrap_err().contains("NotValidYet"));

        // One that says it is an authority, as many tools make a server's
        // own certificate: taken as the server's all the same.
        let mut both = params(NAME);
        both.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        let both = self_signed(both);
        handshake(&both, Some(&both.pem), NAME).await.unwrap();

        // Several certificates in one PEM, with text around them.
        let pem = format!("my certificates\n{}\n{}\n", own.pem, ca_pem);
        handshake(&own, Some(&pem), NAME).await.unwrap();
        handshake(&signed, Some(&pem), NAME).await.unwrap();
    }

    #[tokio::test]
    async fn only_tls_1_3() {
        const NAME: &str = "rollcall.home.example";
        let own = self_signed(params(NAME));
        let old = handshake_with(&own, &[&rustls::version::TLS12], Some(&own.pem), NAME).await;
        assert!(old.is_err());
        // The same server with both versions is fine: it is the version
        // that was refused.
        let both = [&rustls::version::TLS12, &rustls::version::TLS13];
        handshake_with(&own, &both, Some(&own.pem), NAME)
            .await
            .unwrap();
    }

    #[test]
    fn what_is_no_certificate_says_so() {
        // Nothing given is nothing more to trust.
        client_config(None).unwrap();
        client_config(Some("  \n")).unwrap();
        for text in [
            "hello",
            "-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----\n",
        ] {
            assert_eq!(
                client_config(Some(text)).unwrap_err(),
                TrustError::NoCertificate,
                "{text}"
            );
        }
        let cut = "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n";
        assert_eq!(
            client_config(Some(cut)).unwrap_err(),
            TrustError::Unreadable
        );
        let broken = "-----BEGIN CERTIFICATE-----\n!!!!\n-----END CERTIFICATE-----\n";
        assert_eq!(
            client_config(Some(broken)).unwrap_err(),
            TrustError::Unreadable
        );
    }
}
