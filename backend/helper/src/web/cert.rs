//! The page's own certificate: self-signed (ECDSA P-256), made on the
//! first start and kept in `tls/` in the data folder. A browser warns
//! about it; its fingerprint, in the log at every start, is how the
//! customer tells it is this helper's.

use crate::state::{self, StateError};
use rustls::ServerConfig;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The folder in the data folder the certificate is kept in.
pub const TLS_DIR: &str = "tls";
/// The certificate's file in it.
pub const CERT_FILE: &str = "cert.pem";
/// Its private key's file, for the helper's own user only.
pub const KEY_FILE: &str = "key.pem";

/// Why the page's certificate couldn't be had.
#[derive(Debug, thiserror::Error)]
pub enum CertError {
    #[error(transparent)]
    State(#[from] StateError),
    #[error(
        "{} isn't a certificate or key this helper can read. Delete {} to have the helper make a new certificate.",
        path.display(),
        dir.display()
    )]
    Unreadable { path: PathBuf, dir: PathBuf },
    #[error(
        "{} is missing, but {} is there. Delete {} to have the helper make a new certificate.",
        missing.display(),
        there.display(),
        dir.display()
    )]
    Half {
        missing: PathBuf,
        there: PathBuf,
        dir: PathBuf,
    },
    #[error("the page's certificate couldn't be made: {0}")]
    Make(String),
}

/// The page's TLS set-up and the certificate's SHA-256 fingerprint
/// (`AB:CD:…`), from the certificate in `dir/tls`, made there first when
/// there is none.
pub fn load_or_make(dir: &Path) -> Result<(Arc<ServerConfig>, String), CertError> {
    let tls = dir.join(TLS_DIR);
    std::fs::create_dir_all(&tls).map_err(|source| StateError::Io {
        path: tls.clone(),
        action: "made",
        source,
    })?;
    state::sweep(&tls, &[CERT_FILE, KEY_FILE]);
    let (cert_path, key_path) = (tls.join(CERT_FILE), tls.join(KEY_FILE));
    let (cert, key) = match (read(&cert_path)?, read(&key_path)?) {
        (None, None) => make(&cert_path, &key_path)?,
        (Some(cert), Some(key)) => {
            let unreadable = |path: &Path| CertError::Unreadable {
                path: path.to_owned(),
                dir: tls.clone(),
            };
            let cert = CertificateDer::from_pem_slice(&cert).map_err(|_| unreadable(&cert_path))?;
            let key = PrivateKeyDer::from_pem_slice(&key).map_err(|_| unreadable(&key_path))?;
            (cert, key)
        }
        (Some(_), None) => return Err(half(&key_path, &cert_path, &tls)),
        (None, Some(_)) => return Err(half(&cert_path, &key_path, &tls)),
    };
    let print = fingerprint(&cert);
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|error| CertError::Make(error.to_string()))?
        .with_no_client_auth()
        .with_single_cert(vec![cert], key)
        // A key that isn't the certificate's.
        .map_err(|_| CertError::Unreadable {
            path: key_path,
            dir: tls.clone(),
        })?;
    let mut config = config;
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok((Arc::new(config), print))
}

fn half(missing: &Path, there: &Path, dir: &Path) -> CertError {
    CertError::Half {
        missing: missing.to_owned(),
        there: there.to_owned(),
        dir: dir.to_owned(),
    }
}

fn read(path: &Path) -> Result<Option<Vec<u8>>, CertError> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(StateError::Io {
            path: path.to_owned(),
            action: "read",
            source,
        }
        .into()),
    }
}

/// A new certificate and key, written to their files: the key first, so a
/// stop between the two leaves no certificate without its key.
fn make(
    cert_path: &Path,
    key_path: &Path,
) -> Result<(CertificateDer<'static>, PrivateKeyDer<'static>), CertError> {
    let fail = |error: rcgen::Error| CertError::Make(error.to_string());
    // ECDSA P-256 is what rcgen makes when asked for nothing else.
    let key = rcgen::KeyPair::generate().map_err(fail)?;
    let mut params = rcgen::CertificateParams::new(vec!["localhost".to_owned()]).map_err(fail)?;
    params
        .distinguished_name
        .push(rcgen::DnType::CommonName, "Rollcall Helper");
    let cert = params.self_signed(&key).map_err(fail)?;
    let key_der = key.serialize_der();
    state::write_atomic(key_path, pem("PRIVATE KEY", &key_der).as_bytes())?;
    state::write_atomic(cert_path, pem("CERTIFICATE", cert.der()).as_bytes())?;
    let key = PrivateKeyDer::try_from(key_der).map_err(|error| CertError::Make(error.into()))?;
    Ok((cert.der().clone(), key))
}

/// DER as PEM, 64 characters a line.
fn pem(label: &str, der: &[u8]) -> String {
    let text = crate::web::base64(der);
    let mut out = format!("-----BEGIN {label}-----\n");
    for line in text.as_bytes().chunks(64) {
        out.push_str(std::str::from_utf8(line).unwrap_or_default());
        out.push('\n');
    }
    out.push_str(&format!("-----END {label}-----\n"));
    out
}

/// A certificate's SHA-256, as browsers show it: upper-case hex pairs
/// between colons.
pub fn fingerprint(cert: &CertificateDer<'_>) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(cert.as_ref())
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(":")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::Dir;

    #[test]
    fn made_once_then_kept() {
        let dir = Dir::new();
        let (_, first) = load_or_make(&dir.0).unwrap();
        // 32 bytes: 32 pairs and 31 colons.
        assert_eq!(first.len(), 95, "{first}");
        assert!(
            first.split(':').all(|pair| pair.len() == 2
                && pair
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_lowercase())),
            "{first}"
        );
        let tls = dir.0.join(TLS_DIR);
        let pem = std::fs::read_to_string(tls.join(CERT_FILE)).unwrap();
        assert!(pem.starts_with("-----BEGIN CERTIFICATE-----\n"), "{pem}");
        let key = std::fs::read_to_string(tls.join(KEY_FILE)).unwrap();
        assert!(key.starts_with("-----BEGIN PRIVATE KEY-----\n"));
        // The same certificate at the next start.
        let (_, again) = load_or_make(&dir.0).unwrap();
        assert_eq!(again, first);
        let der = CertificateDer::from_pem_slice(pem.as_bytes()).unwrap();
        assert_eq!(fingerprint(&der), first);
        // ECDSA P-256.
        let (_, parsed) = x509_parser::parse_x509_certificate(&der).unwrap();
        assert_eq!(
            parsed.public_key().algorithm.algorithm,
            x509_parser::oid_registry::OID_KEY_TYPE_EC_PUBLIC_KEY
        );
    }

    #[test]
    fn a_broken_or_half_certificate_is_loud() {
        let dir = Dir::new();
        load_or_make(&dir.0).unwrap();
        let tls = dir.0.join(TLS_DIR);
        let key = std::fs::read(tls.join(KEY_FILE)).unwrap();
        std::fs::write(tls.join(CERT_FILE), "not a certificate").unwrap();
        let error = load_or_make(&dir.0).unwrap_err();
        assert!(matches!(error, CertError::Unreadable { .. }), "{error}");
        assert!(error.to_string().contains(CERT_FILE), "{error}");
        // Left as it was.
        assert_eq!(
            std::fs::read_to_string(tls.join(CERT_FILE)).unwrap(),
            "not a certificate"
        );
        std::fs::remove_file(tls.join(CERT_FILE)).unwrap();
        let error = load_or_make(&dir.0).unwrap_err();
        assert!(matches!(error, CertError::Half { .. }), "{error}");
        assert_eq!(std::fs::read(tls.join(KEY_FILE)).unwrap(), key);
        // Both gone: a new one.
        std::fs::remove_file(tls.join(KEY_FILE)).unwrap();
        load_or_make(&dir.0).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn the_key_is_for_the_helper_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = Dir::new();
        load_or_make(&dir.0).unwrap();
        let mode = std::fs::metadata(dir.0.join(TLS_DIR).join(KEY_FILE))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}
