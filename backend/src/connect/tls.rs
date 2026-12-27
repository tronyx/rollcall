//! TLS to a printer on the local network. Printers present certificates
//! signed by their maker's own authority, for a name that isn't their
//! address, so Rollcall doesn't check who signed them. A Bambu Lab
//! connection pins the printer's key instead (`pinned_config`): the first
//! key that proves itself in a handshake is the one it wants from then on,
//! and a different key stops the handshake before the access code is sent. The other printers
//! (`printer_config`) still encrypt the connection without checking the
//! certificate; the access code or API key is what keeps others out.

use super::dial::Dial;
use crate::tunnel::mux::BoxIo;
use rustls::{
    CertificateError, ClientConfig, DigitallySignedStruct, OtherError, SignatureScheme,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::{CryptoProvider, WebPkiSupportedAlgorithms, ring},
    pki_types::{CertificateDer, ServerName, UnixTime},
    server::ParsedCertificate,
};
use sha2::{Digest, Sha256};
use std::{
    error::Error as StdError,
    fmt, io,
    sync::{Arc, Mutex},
};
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

/// The pin of a certificate's key: the SHA-256 of its public key
/// (SubjectPublicKeyInfo, DER), in lower-case hex. A renewed certificate for
/// the same key keeps its pin. `None` if the certificate can't be read.
///
/// The key is found by the parser that checks the handshake's signature
/// (rustls's), so the key that's pinned is the key that's proven.
pub fn key_pin(cert: &CertificateDer<'_>) -> Option<String> {
    let key = ParsedCertificate::try_from(cert)
        .ok()?
        .subject_public_key_info();
    Some(crate::secrets::hex(&Sha256::digest(key.as_ref())))
}

/// The key one printer is expected to show, and the key it last showed.
/// Clones share both, so the connection's owner reads what the handshakes
/// of its config met.
#[derive(Clone, Debug, Default)]
pub struct Pin(Arc<Mutex<Keys>>);

#[derive(Debug, Default)]
struct Keys {
    expected: Option<String>,
    seen: Option<String>,
}

impl Pin {
    /// `expected` is the saved pin; `None` for a printer that has none yet,
    /// whose first key to finish a handshake is then learned.
    pub fn new(expected: Option<String>) -> Pin {
        Pin(Arc::new(Mutex::new(Keys {
            expected,
            seen: None,
        })))
    }

    /// The pin a certificate's key must have.
    pub fn expected(&self) -> Option<String> {
        self.keys().expected.clone()
    }

    /// The pin of the last certificate the printer showed, accepted or not.
    pub fn seen(&self) -> Option<String> {
        self.keys().seen.clone()
    }

    fn keys(&self) -> std::sync::MutexGuard<'_, Keys> {
        // Nothing panics while holding it; if something did, the keys are
        // still whole.
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Records the key of the certificate just shown (`None` if it can't be
    /// read), and says whether it may go on: any key while none is
    /// expected, the expected one after.
    fn shown(&self, key: Option<String>) -> Result<(), rustls::Error> {
        let mut keys = self.keys();
        keys.seen = key;
        match (&keys.seen, &keys.expected) {
            (None, _) => Err(rustls::Error::InvalidCertificate(
                CertificateError::BadEncoding,
            )),
            (Some(seen), Some(expected)) if seen != expected => Err(changed()),
            _ => Ok(()),
        }
    }

    /// For a key whose holder has just signed the handshake: it becomes the
    /// expected one if there's none yet. Another handshake may have set one
    /// since this key was shown, so this checks it again; a key refused here
    /// is the one seen, whatever another handshake showed meanwhile.
    fn proven(&self, key: Option<String>) -> Result<(), rustls::Error> {
        let key = key.ok_or(rustls::Error::InvalidCertificate(
            CertificateError::BadEncoding,
        ))?;
        let mut keys = self.keys();
        match &keys.expected {
            Some(expected) if *expected != key => {
                keys.seen = Some(key);
                Err(changed())
            }
            Some(_) => Ok(()),
            None => {
                keys.expected = Some(key);
                Ok(())
            }
        }
    }
}

/// Why a handshake was refused: the printer showed another key than the
/// pinned one.
#[derive(Debug)]
pub struct CertChanged;

impl fmt::Display for CertChanged {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the printer's certificate has changed")
    }
}

impl StdError for CertChanged {}

fn changed() -> rustls::Error {
    rustls::Error::InvalidCertificate(CertificateError::Other(OtherError(Arc::new(CertChanged))))
}

/// Whether a connection failed because the printer's key isn't the pinned
/// one (`CertChanged`), however deep in `e` that is.
pub fn is_cert_changed(e: &io::Error) -> bool {
    let mut next: Option<&(dyn StdError + 'static)> = e.get_ref().map(|inner| inner as _);
    while let Some(err) = next {
        if err.is::<CertChanged>() {
            return true;
        }
        // rustls doesn't give the cause of its certificate errors as a
        // source, so look inside.
        if let Some(rustls::Error::InvalidCertificate(CertificateError::Other(OtherError(cause)))) =
            err.downcast_ref::<rustls::Error>()
        {
            next = Some(cause.as_ref());
            continue;
        }
        if let Some(io) = err.downcast_ref::<io::Error>()
            && is_cert_changed(io)
        {
            return true;
        }
        next = err.source();
    }
    false
}

/// Accepts the pinned key only, whoever signed the certificate.
#[derive(Debug)]
struct PinnedKey {
    pin: Pin,
    algorithms: WebPkiSupportedAlgorithms,
}

impl ServerCertVerifier for PinnedKey {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        self.pin.shown(key_pin(end_entity))?;
        Ok(ServerCertVerified::assertion())
    }

    // The handshake's signature proves the printer holds the private half
    // of the key that was shown. Only then is a first key learned: a copy
    // of someone else's certificate proves nothing.
    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        let valid = rustls::crypto::verify_tls12_signature(message, cert, dss, &self.algorithms)?;
        self.pin.proven(key_pin(cert))?;
        Ok(valid)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        let valid = rustls::crypto::verify_tls13_signature(message, cert, dss, &self.algorithms)?;
        self.pin.proven(key_pin(cert))?;
        Ok(valid)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }
}

/// A client config for printers that checks nothing about the certificate.
/// Keep one per printer: FTPS data connections must resume the control
/// connection's TLS session, which rustls does from the config's session
/// cache.
pub fn printer_config() -> Arc<ClientConfig> {
    config(|algorithms| Arc::new(AnyCert(algorithms)))
}

/// A client config for one Bambu Lab printer, which accepts only the key
/// `pin` expects. With no key expected yet it accepts the first one that
/// signs its handshake and expects it from then on, so every later
/// handshake of this config (FTPS after MQTT) must show the same key. A different key fails the handshake
/// with `CertChanged` (see `is_cert_changed`). Keep one per printer, as
/// with `printer_config`.
pub fn pinned_config(pin: &Pin) -> Arc<ClientConfig> {
    config(|algorithms| {
        Arc::new(PinnedKey {
            pin: pin.clone(),
            algorithms,
        })
    })
}

fn config(
    verifier: impl FnOnce(WebPkiSupportedAlgorithms) -> Arc<dyn ServerCertVerifier>,
) -> Arc<ClientConfig> {
    let provider: Arc<CryptoProvider> = Arc::new(ring::default_provider());
    let algorithms = provider.signature_verification_algorithms;
    let config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("ring supports the default TLS versions")
        .dangerous()
        .with_custom_certificate_verifier(verifier(algorithms))
        .with_no_client_auth();
    Arc::new(config)
}

/// Connects to `host:port` the way `dial` says (see `Dial::tcp`) and
/// starts TLS.
pub async fn connect(
    config: &Arc<ClientConfig>,
    host: &str,
    port: u16,
    dial: &Dial,
) -> io::Result<TlsStream<BoxIo>> {
    let tcp = dial.tcp(host, port).await?;
    wrap(config, host, tcp).await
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

#[cfg(test)]
mod tests {
    use super::*;
    use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
    use std::net::Ipv4Addr;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::{TcpListener, TcpStream},
        task::JoinHandle,
    };

    const LOCAL: Ipv4Addr = Ipv4Addr::LOCALHOST;

    /// A certificate for `common_name`, signed by `key` itself.
    fn cert(key: &rcgen::KeyPair, common_name: &str) -> CertificateDer<'static> {
        let mut params = rcgen::CertificateParams::new(vec!["bambu-printer".into()]).unwrap();
        params.distinguished_name = rcgen::DistinguishedName::new();
        params
            .distinguished_name
            .push(rcgen::DnType::CommonName, common_name);
        CertificateDer::from(params.self_signed(key).unwrap().der().to_vec())
    }

    /// A TLS server on a free port of this machine, for one connection.
    struct Server {
        port: u16,
        /// The pin of the key it shows.
        pin: String,
        /// How many application bytes the client sent it; `None` if the
        /// handshake failed, so there was no session to send any in.
        read: JoinHandle<Option<usize>>,
    }

    async fn serve() -> Server {
        let key = rcgen::KeyPair::generate().unwrap();
        serve_with(cert(&key, "01P00A000000001"), &key, rustls::ALL_VERSIONS).await
    }

    /// The same, speaking TLS 1.2 only: the printer's firmware picks the
    /// version, and TLS 1.2 checks the key in its own step.
    async fn serve_tls12() -> Server {
        let key = rcgen::KeyPair::generate().unwrap();
        serve_with(cert(&key, "01P00A000000001"), &key, TLS12).await
    }

    const TLS12: &[&rustls::SupportedProtocolVersion] = &[&rustls::version::TLS12];

    /// A server that shows `der` and signs its handshake with `key`, which
    /// needn't be the certificate's.
    async fn serve_with(
        der: CertificateDer<'static>,
        key: &rcgen::KeyPair,
        versions: &[&'static rustls::SupportedProtocolVersion],
    ) -> Server {
        let pin = key_pin(&der).unwrap();
        let provider = Arc::new(ring::default_provider());
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.serialize_der()));
        let key = provider.key_provider.load_private_key(key).unwrap();
        let shown = rustls::sign::CertifiedKey::new(vec![der], key);
        let config = rustls::ServerConfig::builder_with_provider(provider)
            .with_protocol_versions(versions)
            .unwrap()
            .with_no_client_auth()
            .with_cert_resolver(Arc::new(rustls::sign::SingleCertAndKey::from(shown)));
        let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
        let listener = TcpListener::bind((LOCAL, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let read = tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let mut tls = acceptor.accept(socket).await.ok()?;
            let mut all = Vec::new();
            let _ = tls.read_to_end(&mut all).await;
            Some(all.len())
        });
        Server { port, pin, read }
    }

    /// Connects as a printer connection does, and sends one byte only once
    /// the handshake is over: a refused handshake can never send it.
    async fn try_connect(config: &Arc<ClientConfig>, port: u16) -> io::Result<()> {
        let tcp = TcpStream::connect((LOCAL, port)).await?;
        let mut tls = wrap(config, "127.0.0.1", tcp).await?;
        tls.write_all(b"x").await?;
        tls.shutdown().await
    }

    #[test]
    fn key_pin_is_the_public_key_hash() {
        let key = rcgen::KeyPair::generate().unwrap();
        let pin = key_pin(&cert(&key, "one")).unwrap();
        assert_eq!(key_pin(&cert(&key, "two")).unwrap(), pin);
        let other = rcgen::KeyPair::generate().unwrap();
        assert_ne!(key_pin(&cert(&other, "one")).unwrap(), pin);
        assert_eq!(pin.len(), 64);
        assert!(
            pin.chars()
                .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c)),
            "{pin}"
        );
        assert_eq!(key_pin(&CertificateDer::from(vec![1, 2, 3])), None);
    }

    /// An RSA certificate made with openssl, and what
    /// `openssl x509 -noout -pubkey | openssl pkey -pubin -outform der |
    /// openssl dgst -sha256` says of it.
    #[test]
    fn key_pin_is_what_openssl_gives() {
        use base64::Engine;
        let der = base64::engine::general_purpose::STANDARD
            .decode(RSA_CERT.replace('\n', ""))
            .unwrap();
        let der = CertificateDer::from(der);
        assert_eq!(
            key_pin(&der).as_deref(),
            Some("e527fe66c42c5bdd632610b84c60746457d757e5d93d53c02c080e65e72a8fba")
        );
        // The bytes hashed are the whole SubjectPublicKeyInfo, header
        // included, as another parser finds it.
        let (_, parsed) = x509_parser::parse_x509_certificate(der.as_ref()).unwrap();
        assert_eq!(
            key_pin(&der).unwrap(),
            crate::secrets::hex(&Sha256::digest(parsed.public_key().raw))
        );
    }

    const RSA_CERT: &str = "\
MIIDFTCCAf2gAwIBAgIUT5s0WMP9B4eVQzvl68w61ONKcs4wDQYJKoZIhvcNAQELBQAwGjEYMBYG
A1UEAwwPMDFQMDBBMDAwMDAwMDAxMB4XDTI2MTIyNjEzMTMyNloXDTM2MTIyMzEzMTMyNlowGjEY
MBYGA1UEAwwPMDFQMDBBMDAwMDAwMDAxMIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEA
qLIAdUMeDhXV589iga6/rMB1ckXkmX2bXkRj3rZx3Vo12LJeGlEe2JscBeuff4C47/krRGhrMhSo
lP4tBwqKlCnuiwb0XAsgS0QLJ6yzC0s7jCWL5fdYybD8tD7QFb5ZjRjnOa+tFFOlGwJPDH5Pw3WS
dN2/3Pgl04sXa1dy6cmgERaVwqA4hOzAdT6k3h3nKfyWJUIU0xPc8IXD+DUPc36gBN15MlkPpkVe
72+qgUBR+PeWLKdhvfTzPg/YxY3huqoBb3NxAp32orvvpa4FKony8uW3kEh8mp2E29nwpsl98clQ
A4zj6Jjd6hPEFQRaqTZ6ymuMtHg9gGGh1wZ0DwIDAQABo1MwUTAdBgNVHQ4EFgQUasGhquFvV0TQ
KeqlgZazWGl2B7MwHwYDVR0jBBgwFoAUasGhquFvV0TQKeqlgZazWGl2B7MwDwYDVR0TAQH/BAUw
AwEB/zANBgkqhkiG9w0BAQsFAAOCAQEAMQS34Zk7GktwhTE2DXtds8Js705rvUPUgYqXibXDeznD
O7sGzF+XuRtb/7bNo3nnIA40WzoPe3HBLIAyUFEKnsRi5qC/A98/K6f5IMofwsKEhnwErNx11lgj
c69cRKOdtQc/teabk5wEqnkBebd4r1tSoDxoO+RSNuvHyw7lkPniXaZm6ipdBadTNR5DaUrWsK0Y
uiaeNyxogMMOiijTPI6rEZOwG0+4XcBarbjHYXpUsfHSsrIBZ6Z5wQnOdyvndT7DJSreiCwTO3+7
8w+35h2oLfr47Eq3fF3kceEi5GBhJzJh/pn/W4s4LAmaRdC5PvaQvpkjHticFNmFSkNmOw==";

    #[tokio::test]
    async fn the_first_key_is_learned() {
        let server = serve().await;
        let pin = Pin::new(None);
        try_connect(&pinned_config(&pin), server.port)
            .await
            .unwrap();
        assert_eq!(pin.expected(), Some(server.pin.clone()));
        assert_eq!(pin.seen(), Some(server.pin));
        assert_eq!(server.read.await.unwrap(), Some(1));
    }

    #[tokio::test]
    async fn the_same_key_connects() {
        let server = serve().await;
        let pin = Pin::new(Some(server.pin.clone()));
        try_connect(&pinned_config(&pin), server.port)
            .await
            .unwrap();
        assert_eq!(pin.expected(), Some(server.pin.clone()));
        assert_eq!(pin.seen(), Some(server.pin));
        assert_eq!(server.read.await.unwrap(), Some(1));
    }

    #[tokio::test]
    async fn a_different_key_is_refused() {
        let server = serve().await;
        let other = key_pin(&cert(&rcgen::KeyPair::generate().unwrap(), "other")).unwrap();
        let pin = Pin::new(Some(other.clone()));
        let err = try_connect(&pinned_config(&pin), server.port)
            .await
            .unwrap_err();
        assert!(is_cert_changed(&err), "{err:?}");
        // Also when another error carries it.
        assert!(is_cert_changed(&io::Error::other(err)));
        assert_eq!(pin.seen(), Some(server.pin));
        assert_eq!(pin.expected(), Some(other));
        assert_eq!(server.read.await.unwrap(), None);
    }

    #[tokio::test]
    async fn a_learned_pin_holds_for_the_next_handshake() {
        let first = serve().await;
        let second = serve().await;
        let pin = Pin::new(None);
        let config = pinned_config(&pin);
        try_connect(&config, first.port).await.unwrap();
        let err = try_connect(&config, second.port).await.unwrap_err();
        assert!(is_cert_changed(&err), "{err:?}");
        assert_eq!(pin.expected(), Some(first.pin));
        assert_eq!(pin.seen(), Some(second.pin));
        assert_eq!(second.read.await.unwrap(), None);
    }

    /// A server that shows a certificate whose key it doesn't hold, such as
    /// a copy of another printer's, can't make that key the expected one.
    #[tokio::test]
    async fn a_key_that_is_not_proven_is_not_learned() {
        let shown = rcgen::KeyPair::generate().unwrap();
        let held = rcgen::KeyPair::generate().unwrap();
        let fake = serve_with(cert(&shown, "01P00A000000001"), &held, rustls::ALL_VERSIONS).await;
        let pin = Pin::new(None);
        let config = pinned_config(&pin);
        let err = try_connect(&config, fake.port).await.unwrap_err();
        assert!(!is_cert_changed(&err), "{err:?}");
        assert_eq!(pin.expected(), None);
        assert_eq!(pin.seen(), Some(fake.pin));
        assert_eq!(fake.read.await.unwrap(), None);
        // The printer itself is then met as the first key.
        let real = serve().await;
        try_connect(&config, real.port).await.unwrap();
        assert_eq!(pin.expected(), Some(real.pin));
        assert_eq!(real.read.await.unwrap(), Some(1));
    }

    #[tokio::test]
    async fn tls12_learns_the_first_key_and_holds_it() {
        let first = serve_tls12().await;
        let second = serve_tls12().await;
        let pin = Pin::new(None);
        let config = pinned_config(&pin);
        try_connect(&config, first.port).await.unwrap();
        assert_eq!(pin.expected(), Some(first.pin.clone()));
        assert_eq!(pin.seen(), Some(first.pin.clone()));
        assert_eq!(first.read.await.unwrap(), Some(1));
        let err = try_connect(&config, second.port).await.unwrap_err();
        assert!(is_cert_changed(&err), "{err:?}");
        assert_eq!(pin.expected(), Some(first.pin));
        assert_eq!(pin.seen(), Some(second.pin));
        assert_eq!(second.read.await.unwrap(), None);
    }

    #[tokio::test]
    async fn tls12_does_not_learn_a_key_that_is_not_proven() {
        let shown = rcgen::KeyPair::generate().unwrap();
        let held = rcgen::KeyPair::generate().unwrap();
        let fake = serve_with(cert(&shown, "01P00A000000001"), &held, TLS12).await;
        let pin = Pin::new(None);
        let err = try_connect(&pinned_config(&pin), fake.port)
            .await
            .unwrap_err();
        assert!(!is_cert_changed(&err), "{err:?}");
        assert_eq!(pin.expected(), None);
        assert_eq!(pin.seen(), Some(fake.pin));
        assert_eq!(fake.read.await.unwrap(), None);
    }

    /// Two first handshakes at once: both keys are shown before either is
    /// proven. The one refused is the one `seen` names, whichever was shown
    /// last.
    #[test]
    fn a_key_refused_once_proven_is_the_last_seen() {
        let a = key_pin(&cert(&rcgen::KeyPair::generate().unwrap(), "a"));
        let b = key_pin(&cert(&rcgen::KeyPair::generate().unwrap(), "b"));
        let pin = Pin::new(None);
        pin.shown(b.clone()).unwrap();
        pin.shown(a.clone()).unwrap();
        pin.proven(a.clone()).unwrap();
        let err = pin.proven(b.clone()).unwrap_err();
        assert!(
            is_cert_changed(&io::Error::new(io::ErrorKind::InvalidData, err)),
            "the loser is told the key changed"
        );
        assert_eq!(pin.expected(), a);
        assert_eq!(pin.seen(), b);
    }

    #[test]
    fn a_certificate_that_cannot_be_read_is_not_the_last_seen() {
        let pin = Pin::new(None);
        let verifier = PinnedKey {
            pin: pin.clone(),
            algorithms: ring::default_provider().signature_verification_algorithms,
        };
        let name = ServerName::try_from("127.0.0.1").unwrap();
        let show = |der: &CertificateDer<'_>| {
            verifier
                .verify_server_cert(der, &[], &name, &[], UnixTime::now())
                .map(|_| ())
        };
        let good = cert(&rcgen::KeyPair::generate().unwrap(), "one");
        show(&good).unwrap();
        assert_eq!(pin.seen(), key_pin(&good));
        assert_eq!(pin.expected(), None);
        let err = show(&CertificateDer::from(vec![1, 2, 3])).unwrap_err();
        assert!(
            matches!(err, rustls::Error::InvalidCertificate(_)),
            "{err:?}"
        );
        assert_eq!(pin.seen(), None);
    }

    #[tokio::test]
    async fn other_errors_are_not_cert_changed() {
        let listener = TcpListener::bind((LOCAL, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let err = try_connect(&pinned_config(&Pin::new(None)), port)
            .await
            .unwrap_err();
        assert!(!is_cert_changed(&err), "{err:?}");
    }
}
