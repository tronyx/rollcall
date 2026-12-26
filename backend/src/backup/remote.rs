//! The remote place backups are copied to: one bucket on S3-compatible
//! storage (AWS S3, Backblaze B2, Cloudflare R2, Wasabi, MinIO, Garage...).
//!
//! Three requests are all it takes, so they are made here with the crates
//! Rollcall already has rather than an SDK: `PUT` an object, list a
//! prefix (`ListObjectsV2`), `DELETE` an object. Each is signed with AWS
//! Signature Version 4. A backup is sent as one `PUT`, read from the disk
//! as it goes, after one pass over the file for the SHA-256 the signature
//! covers; S3 takes up to 5 GB that way.

use crate::{
    db::{Db, now, q},
    error::{AppError, AppResult},
    jobs::Progress,
};
use anyhow::{Context, Result, anyhow, bail};
use chrono::{DateTime, Utc};
use futures_util::StreamExt;
use ring::hmac;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{path::Path, time::Duration};
use url::Url;

/// The most one `PUT` holds on S3.
const MAX_OBJECT_BYTES: u64 = 5 * 1024 * 1024 * 1024;
/// The most of an answer that is read: a listing page is far smaller.
const MAX_ANSWER_BYTES: usize = 8 * 1024 * 1024;
/// A listing is followed for this many pages (1000 objects each).
const MAX_PAGES: usize = 50;
const EMPTY_SHA256: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

/// The remote storage as the page shows it. The secret key never leaves
/// the server: `secret_key_set` says whether one is saved.
#[derive(Debug, Clone, Serialize, Default, utoipa::ToSchema)]
#[schema(as = BackupRemote)]
pub struct RemoteSettings {
    pub enabled: bool,
    pub endpoint: Option<String>,
    pub region: Option<String>,
    pub bucket: Option<String>,
    pub prefix: Option<String>,
    pub access_key: Option<String>,
    pub secret_key_set: bool,
    /// `https://endpoint/bucket/key` rather than `https://bucket.endpoint/key`.
    pub path_style: bool,
    /// The last copy that worked: when, and which backup.
    pub last_at: Option<DateTime<Utc>>,
    pub last_name: Option<String>,
    /// Why copying has been failing, and since when; None once one works.
    pub last_error: Option<String>,
    pub last_error_at: Option<DateTime<Utc>>,
}

/// `PUT /api/admin/backups/remote`. A secret key left out keeps the saved
/// one; empty removes it.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
#[schema(as = SaveBackupRemote)]
pub struct SaveRemote {
    #[serde(default)]
    pub enabled: bool,
    pub endpoint: Option<String>,
    pub region: Option<String>,
    pub bucket: Option<String>,
    pub prefix: Option<String>,
    pub access_key: Option<String>,
    pub secret_key: Option<String>,
    #[serde(default = "yes")]
    pub path_style: bool,
}

fn yes() -> bool {
    true
}

#[derive(sqlx::FromRow)]
struct Row {
    enabled: bool,
    endpoint: Option<String>,
    region: Option<String>,
    bucket: Option<String>,
    prefix: Option<String>,
    access_key: Option<String>,
    secret_key: Option<String>,
    path_style: bool,
    last_at: Option<DateTime<Utc>>,
    last_name: Option<String>,
    last_error: Option<String>,
    last_error_at: Option<DateTime<Utc>>,
}

async fn row(db: &Db) -> AppResult<Row> {
    Ok(db
        .one(q(
            "SELECT backup_remote_enabled AS enabled, backup_remote_endpoint AS endpoint, \
             backup_remote_region AS region, backup_remote_bucket AS bucket, \
             backup_remote_prefix AS prefix, backup_remote_access_key AS access_key, \
             backup_remote_secret_key AS secret_key, backup_remote_path_style AS path_style, \
             backup_remote_last_at AS last_at, backup_remote_last_name AS last_name, \
             backup_remote_last_error AS last_error, \
             backup_remote_last_error_at AS last_error_at FROM app_settings",
        ))
        .await?)
}

pub async fn settings(db: &Db) -> AppResult<RemoteSettings> {
    let r = row(db).await?;
    Ok(RemoteSettings {
        enabled: r.enabled,
        endpoint: r.endpoint,
        region: r.region,
        bucket: r.bucket,
        prefix: r.prefix,
        access_key: r.access_key,
        secret_key_set: r.secret_key.is_some_and(|k| !k.is_empty()),
        path_style: r.path_style,
        last_at: r.last_at,
        last_name: r.last_name,
        last_error: r.last_error,
        last_error_at: r.last_error_at,
    })
}

fn text(v: Option<String>) -> Option<String> {
    v.map(|t| t.trim().to_string()).filter(|t| !t.is_empty())
}

/// The endpoint as it is saved: `https://host[:port][/path]`.
fn endpoint_url(raw: &str) -> AppResult<Url> {
    let bad = || {
        AppError::BadRequest(
            "give the storage's address as a URL, like https://s3.eu-central-1.amazonaws.com \
             or http://minio:9000"
                .into(),
        )
    };
    let url = Url::parse(raw).map_err(|_| bad())?;
    let plain = matches!(url.scheme(), "http" | "https")
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none();
    if !plain || raw.len() > 500 {
        return Err(bad());
    }
    Ok(url)
}

pub async fn save(db: &Db, input: SaveRemote) -> AppResult<RemoteSettings> {
    let old = row(db).await?;
    let endpoint = text(input.endpoint);
    if let Some(e) = &endpoint {
        endpoint_url(e)?;
    }
    let region = text(input.region);
    if region.as_deref().is_some_and(|r| {
        r.len() > 60
            || !r
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    }) {
        return Err(AppError::BadRequest(
            "a region is a short name like us-east-1 or auto".into(),
        ));
    }
    let bucket = text(input.bucket);
    if bucket.as_deref().is_some_and(|b| {
        b.len() > 255
            || !b
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_'))
    }) {
        return Err(AppError::BadRequest(
            "a bucket's name has letters, digits, dots and dashes only".into(),
        ));
    }
    // A folder in the bucket: `rollcall` and `rollcall/` are the same.
    let prefix = text(input.prefix)
        .map(|p| p.trim_matches('/').to_string())
        .filter(|p| !p.is_empty());
    if prefix.as_deref().is_some_and(|p| {
        p.len() > 200
            || p.split('/')
                .any(|part| part.is_empty() || part == "." || part == "..")
            || !p
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_' | '/'))
    }) {
        return Err(AppError::BadRequest(
            "a folder in the bucket has letters, digits, dots, dashes and slashes only".into(),
        ));
    }
    let access_key = text(input.access_key);
    if access_key
        .as_deref()
        .is_some_and(|k| k.len() > 200 || k.chars().any(|c| c.is_whitespace() || c.is_control()))
    {
        return Err(AppError::BadRequest(
            "that access key can't be right: it has spaces in it".into(),
        ));
    }
    let secret_key = match input.secret_key {
        None => crate::secrets::open_opt(old.secret_key.clone()),
        Some(k) => Some(k.trim().to_string()).filter(|k| !k.is_empty()),
    };
    if secret_key.as_deref().is_some_and(|k| k.len() > 500) {
        return Err(AppError::BadRequest("that secret key is too long".into()));
    }
    if input.enabled {
        let missing = [
            ("the storage's address", endpoint.is_none()),
            ("the bucket", bucket.is_none()),
            ("the access key", access_key.is_none()),
            ("the secret key", secret_key.is_none()),
        ]
        .iter()
        .filter(|(_, missing)| *missing)
        .map(|(what, _)| *what)
        .collect::<Vec<_>>();
        if !missing.is_empty() {
            return Err(AppError::BadRequest(format!(
                "to copy backups there, give {}",
                missing.join(", ")
            )));
        }
    }
    // Another place starts with a clean record.
    let moved = endpoint != old.endpoint || bucket != old.bucket || prefix != old.prefix;
    db.run(
        q(
            "UPDATE app_settings SET backup_remote_enabled = $1, backup_remote_endpoint = $2, \
           backup_remote_region = $3, backup_remote_bucket = $4, backup_remote_prefix = $5, \
           backup_remote_access_key = $6, backup_remote_secret_key = $7, \
           backup_remote_path_style = $8, updated_at = $9",
        )
        .bind(input.enabled)
        .bind(endpoint)
        .bind(region)
        .bind(bucket)
        .bind(prefix)
        .bind(access_key)
        .bind(crate::secrets::seal_opt(secret_key))
        .bind(input.path_style)
        .bind(now()),
    )
    .await?;
    if moved || !input.enabled {
        db.run(q(
            "UPDATE app_settings SET backup_remote_last_error = NULL, \
             backup_remote_last_error_at = NULL",
        ))
        .await?;
    }
    if moved {
        db.run(q(
            "UPDATE app_settings SET backup_remote_last_at = NULL, backup_remote_last_name = NULL",
        ))
        .await?;
    }
    settings(db).await
}

/// One bucket, and the keys to it.
#[derive(Clone)]
pub struct Target {
    endpoint: Url,
    region: String,
    bucket: String,
    /// Empty, or a folder ending in `/`.
    prefix: String,
    access_key: String,
    secret_key: String,
    path_style: bool,
}

impl std::fmt::Debug for Target {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never the secret key.
        write!(f, "{}", self.describe())
    }
}

/// Where backups are copied to, when that is set up and turned on; None
/// when it's off. A saved secret key that can't be read (another
/// `SECRET_KEY`) is an error, not "off".
pub async fn target(db: &Db) -> Result<Option<Target>> {
    let r = row(db).await.map_err(|e| anyhow!("{e}"))?;
    if !r.enabled {
        return Ok(None);
    }
    target_of(r).map(Some)
}

/// The saved storage, whether copying to it is turned on or not, for
/// trying it out.
pub async fn target_saved(db: &Db) -> Result<Target> {
    target_of(row(db).await.map_err(|e| anyhow!("{e}"))?)
}

fn target_of(r: Row) -> Result<Target> {
    let secret_key = match r.secret_key.filter(|k| !k.is_empty()) {
        Some(stored) => crate::secrets::open(&stored).context(
            "the remote storage's secret key can't be read with this server's SECRET_KEY; \
             enter it again under Settings › Backups",
        )?,
        None => bail!("the remote storage has no secret key; enter it under Settings › Backups"),
    };
    let need = |v: Option<String>, what: &str| {
        v.filter(|v| !v.is_empty())
            .with_context(|| format!("the remote storage has no {what}"))
    };
    Ok(Target {
        endpoint: endpoint_url(&need(r.endpoint, "address")?).map_err(|e| anyhow!("{e}"))?,
        region: r
            .region
            .filter(|r| !r.is_empty())
            .unwrap_or_else(|| "us-east-1".into()),
        bucket: need(r.bucket, "bucket")?,
        prefix: r.prefix.map(|p| format!("{p}/")).unwrap_or_default(),
        access_key: need(r.access_key, "access key")?,
        secret_key,
        path_style: r.path_style,
    })
}

/// Percent-encodes as Signature Version 4 wants it: everything but
/// letters, digits and `-._~`, and `/` too unless it separates a path.
fn uri_encode(s: &str, keep_slash: bool) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(b as char)
            }
            b'/' if keep_slash => out.push('/'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn hex(bytes: &[u8]) -> String {
    crate::secrets::hex(bytes)
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> Vec<u8> {
    hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, key), data)
        .as_ref()
        .to_vec()
}

/// One request, ready to sign: where it goes and what the signature covers.
struct Signed {
    url: Url,
    headers: Vec<(&'static str, String)>,
}

/// The `Authorization` header of AWS Signature Version 4 for one request.
/// `headers` are the ones to sign, lower-case, `host` among them.
#[allow(clippy::too_many_arguments)]
fn authorization(
    method: &str,
    path: &str,
    query: &[(&str, &str)],
    headers: &[(&str, &str)],
    payload_sha256: &str,
    region: &str,
    access_key: &str,
    secret_key: &str,
    at: DateTime<Utc>,
) -> String {
    let mut query: Vec<(String, String)> = query
        .iter()
        .map(|(k, v)| (uri_encode(k, false), uri_encode(v, false)))
        .collect();
    query.sort();
    let query = query
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("&");
    let mut headers: Vec<(String, String)> = headers
        .iter()
        .map(|(k, v)| (k.to_ascii_lowercase(), v.trim().to_string()))
        .collect();
    headers.sort();
    let canonical_headers: String = headers.iter().map(|(k, v)| format!("{k}:{v}\n")).collect();
    let signed_headers = headers
        .iter()
        .map(|(k, _)| k.as_str())
        .collect::<Vec<_>>()
        .join(";");
    let request = format!(
        "{method}\n{path}\n{query}\n{canonical_headers}\n{signed_headers}\n{payload_sha256}"
    );
    let day = at.format("%Y%m%d").to_string();
    let scope = format!("{day}/{region}/s3/aws4_request");
    let to_sign = format!(
        "AWS4-HMAC-SHA256\n{}\n{scope}\n{}",
        at.format("%Y%m%dT%H%M%SZ"),
        hex(&Sha256::digest(request.as_bytes()))
    );
    let mut key = hmac_sha256(format!("AWS4{secret_key}").as_bytes(), day.as_bytes());
    for part in [region, "s3", "aws4_request"] {
        key = hmac_sha256(&key, part.as_bytes());
    }
    format!(
        "AWS4-HMAC-SHA256 Credential={access_key}/{scope}, SignedHeaders={signed_headers}, \
         Signature={}",
        hex(&hmac_sha256(&key, to_sign.as_bytes()))
    )
}

impl Target {
    /// Where it is, for messages: never the keys.
    pub fn describe(&self) -> String {
        format!(
            "{}/{} at {}",
            self.bucket,
            self.prefix,
            self.endpoint.host_str().unwrap_or("?")
        )
    }

    /// The object's key for a backup file's name.
    pub fn key_for(&self, name: &str) -> String {
        format!("{}{name}", self.prefix)
    }

    /// The URL and signed headers for a request on `key` (the bucket
    /// itself with none).
    fn signed(
        &self,
        method: &str,
        key: Option<&str>,
        query: &[(&str, &str)],
        payload_sha256: &str,
        at: DateTime<Utc>,
    ) -> Result<Signed> {
        let host = self
            .endpoint
            .host_str()
            .context("the address has no host")?;
        let base = self.endpoint.path().trim_end_matches('/');
        let (host, mut path) = if self.path_style {
            (
                host.to_string(),
                format!("{base}/{}", uri_encode(&self.bucket, false)),
            )
        } else {
            (format!("{}.{host}", self.bucket), base.to_string())
        };
        match key {
            Some(key) => path.push_str(&format!("/{}", uri_encode(key, true))),
            None if path.is_empty() => path.push('/'),
            None => {}
        }
        let authority = match self.endpoint.port() {
            Some(port) => format!("{host}:{port}"),
            None => host,
        };
        let stamp = at.format("%Y%m%dT%H%M%SZ").to_string();
        let auth = authorization(
            method,
            &path,
            query,
            &[
                ("host", &authority),
                ("x-amz-content-sha256", payload_sha256),
                ("x-amz-date", &stamp),
            ],
            payload_sha256,
            &self.region,
            &self.access_key,
            &self.secret_key,
            at,
        );
        let mut url = format!("{}://{authority}{path}", self.endpoint.scheme());
        if !query.is_empty() {
            let pairs: Vec<String> = query
                .iter()
                .map(|(k, v)| format!("{}={}", uri_encode(k, false), uri_encode(v, false)))
                .collect();
            url.push('?');
            url.push_str(&pairs.join("&"));
        }
        Ok(Signed {
            url: Url::parse(&url).context("building the storage's URL")?,
            headers: vec![
                ("x-amz-content-sha256", payload_sha256.to_string()),
                ("x-amz-date", stamp),
                ("authorization", auth),
            ],
        })
    }

    fn request(
        &self,
        http: &reqwest::Client,
        method: reqwest::Method,
        key: Option<&str>,
        query: &[(&str, &str)],
        payload_sha256: &str,
    ) -> Result<reqwest::RequestBuilder> {
        // A hosted Rollcall's storage is on the internet. A name is checked
        // by the client as it connects; an address written out never gets
        // that far, as the storage's own or with the bucket's name on it.
        let reach = crate::net::Reach::for_settings();
        if reach.refuses_literal(&self.endpoint) {
            bail!(crate::net::HOSTED_ONLY);
        }
        let signed = self.signed(method.as_str(), key, query, payload_sha256, Utc::now())?;
        if reach.refuses_literal(&signed.url) {
            bail!(crate::net::HOSTED_ONLY);
        }
        let mut req = http.request(method, signed.url);
        for (name, value) in signed.headers {
            req = req.header(name, value);
        }
        Ok(req)
    }

    /// Sends the file at `path` as the object `key`, reading it from the
    /// disk as it goes.
    pub async fn put(
        &self,
        http: &reqwest::Client,
        key: &str,
        path: &Path,
        progress: &Progress,
    ) -> Result<()> {
        let size = tokio::fs::metadata(path).await?.len();
        if size > MAX_OBJECT_BYTES {
            bail!(
                "the backup is {} GB, more than the 5 GB S3 takes in one upload",
                size / (1 << 30)
            );
        }
        // The signature covers the SHA-256 of what is sent, so the file is
        // read once for that first.
        progress.phase("Getting the backup ready to copy", size);
        let sha256 = {
            let (path, progress) = (path.to_path_buf(), progress.clone());
            tokio::task::spawn_blocking(move || sha256_of(&path, &progress, size)).await??
        };
        progress.phase("Copying the backup to the remote storage", size);
        let file = tokio::fs::File::open(path).await?;
        let mut sent = 0u64;
        let told = progress.clone();
        let stream =
            tokio_util::io::ReaderStream::with_capacity(file, 256 * 1024).map(move |chunk| {
                if told.cancelled() {
                    return Err(std::io::Error::other("cancelled"));
                }
                let chunk = chunk?;
                sent += chunk.len() as u64;
                told.at(sent, size);
                Ok(http_body::Frame::data(chunk))
            });
        let body = reqwest::Body::wrap(http_body_util::StreamBody::new(stream));
        // Slow links are fine; a stalled one isn't waited on for ever.
        let patience = Duration::from_secs(600 + size / (32 * 1024));
        let res = self
            .request(http, reqwest::Method::PUT, Some(key), &[], &sha256)?
            .header(reqwest::header::CONTENT_LENGTH, size)
            .header(reqwest::header::CONTENT_TYPE, "application/octet-stream")
            .timeout(patience)
            .body(body)
            .send()
            .await
            .map_err(|e| anyhow!("{}", plain(&e)))?;
        answered(res).await.map(|_| ())
    }

    /// The backups under the prefix, as their keys, newest first.
    pub async fn list(&self, http: &reqwest::Client) -> Result<Vec<String>> {
        let mut keys = Vec::new();
        let mut token: Option<String> = None;
        for _ in 0..MAX_PAGES {
            let mut query = vec![("list-type", "2"), ("prefix", self.prefix.as_str())];
            if let Some(t) = &token {
                query.push(("continuation-token", t));
            }
            let res = self
                .request(http, reqwest::Method::GET, None, &query, EMPTY_SHA256)?
                .timeout(Duration::from_secs(60))
                .send()
                .await
                .map_err(|e| anyhow!("{}", plain(&e)))?;
            let page = answered(res).await?;
            keys.extend(tags(&page, "Key"));
            token = match tags(&page, "IsTruncated").first().map(String::as_str) {
                Some("true") => tags(&page, "NextContinuationToken").into_iter().next(),
                _ => None,
            };
            if token.is_none() {
                break;
            }
        }
        // Only what Rollcall put there: the bucket may hold other things.
        keys.retain(|k| {
            k.strip_prefix(self.prefix.as_str())
                .is_some_and(super::backup_name_ok)
        });
        keys.sort();
        keys.dedup();
        keys.sort_by_key(|k| std::cmp::Reverse(super::name_order(&k[self.prefix.len()..])));
        Ok(keys)
    }

    pub async fn delete(&self, http: &reqwest::Client, key: &str) -> Result<()> {
        let res = self
            .request(http, reqwest::Method::DELETE, Some(key), &[], EMPTY_SHA256)?
            .timeout(Duration::from_secs(60))
            .send()
            .await
            .map_err(|e| anyhow!("{}", plain(&e)))?;
        answered(res).await.map(|_| ())
    }
}

fn sha256_of(path: &Path, progress: &Progress, size: u64) -> Result<String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path)?;
    let mut hash = Sha256::new();
    let mut buf = vec![0u8; 1024 * 1024];
    let mut read = 0u64;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
        read += n as u64;
        progress.at(read, size);
        if progress.cancelled() {
            bail!("cancelled");
        }
    }
    Ok(hex(&hash.finalize()))
}

/// Why a request didn't get an answer, without the URL's query.
fn plain(e: &reqwest::Error) -> String {
    // Refused before anything connected: the reason is all there is.
    if crate::net::is_hosted_refusal(e) {
        return crate::net::HOSTED_ONLY.into();
    }
    let what = if e.is_timeout() {
        "the storage didn't answer in time"
    } else if e.is_connect() {
        "can't connect to the storage"
    } else {
        "the request to the storage failed"
    };
    let mut why = String::new();
    let mut source = std::error::Error::source(e);
    while let Some(s) = source {
        why = s.to_string();
        source = s.source();
    }
    if why.is_empty() {
        what.to_string()
    } else {
        format!("{what} ({why})")
    }
}

/// The answer's body, or the storage's own words for why it refused.
async fn answered(mut res: reqwest::Response) -> Result<String> {
    let status = res.status();
    let mut body = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(|e| anyhow!("{}", plain(&e)))? {
        if body.len() + chunk.len() > MAX_ANSWER_BYTES {
            bail!("the storage's answer is larger than Rollcall reads");
        }
        body.extend_from_slice(&chunk);
    }
    let body = String::from_utf8_lossy(&body).into_owned();
    tracing::trace!(
        "backup: the storage answered {status}: {}",
        crate::logging::mask::text(&body)
    );
    if status.is_success() {
        return Ok(body);
    }
    let said = |tag: &str| tags(&body, tag).into_iter().next();
    let hint = match status.as_u16() {
        301 | 307 | 308 => " (the bucket is in another region, or wants the other address style)",
        403 => " (check the keys, and that the server's clock is right)",
        404 => " (check the bucket's name and the address style)",
        _ => "",
    };
    match (said("Code"), said("Message")) {
        (Some(code), Some(message)) => bail!("the storage said {code}: {message}{hint}"),
        (Some(code), None) => bail!("the storage said {code}{hint}"),
        _ => bail!("the storage answered {status}{hint}"),
    }
}

/// The text of every `<tag>...</tag>` in an XML answer. S3's answers are
/// flat enough that this is all the reading they need.
fn tags(xml: &str, tag: &str) -> Vec<String> {
    let (open, close) = (format!("<{tag}>"), format!("</{tag}>"));
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find(&open) {
        let after = &rest[start + open.len()..];
        let Some(end) = after.find(&close) else { break };
        out.push(unescape(&after[..end]));
        rest = &after[end + close.len()..];
    }
    out
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// A client for the remote storage. An admin sets it up, so it may be
/// anywhere, a NAS on the local network or this machine included, as an
/// admin's printers and channels may; on a hosted Rollcall, where that
/// network is the hosting's, only on the internet, however its name
/// resolves. Redirects aren't followed, since a signed request is for one
/// address.
pub fn client() -> reqwest::Client {
    crate::net::Reach::for_settings()
        .client(reqwest::Client::builder())
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(15))
        .build()
        .expect("a plain HTTP client")
}

/// Copies the backup `name` in `dir` to the remote storage and deletes
/// the oldest copies there beyond `keep`. Returns how many it deleted.
pub async fn copy(
    target: &Target,
    dir: &Path,
    name: &str,
    keep: usize,
    progress: &Progress,
) -> Result<usize> {
    let http = client();
    tracing::debug!("backup: copying {name} to {}", target.describe());
    target
        .put(&http, &target.key_for(name), &dir.join(name), progress)
        .await?;
    progress.phase("Tidying up the remote storage", 0);
    let mut removed = 0;
    // The one just sent always stays, whatever the clock or the names say.
    let sent = target.key_for(name);
    let old: Vec<String> = target
        .list(&http)
        .await
        .context("the backup was copied, but listing the older copies failed")?
        .into_iter()
        .skip(keep.max(1))
        .filter(|k| *k != sent)
        .collect();
    for key in old {
        target
            .delete(&http, &key)
            .await
            .with_context(|| format!("the backup was copied, but deleting {key} failed"))?;
        tracing::debug!("backup: deleted the remote copy {key}, beyond the {keep} kept");
        removed += 1;
    }
    Ok(removed)
}

/// Notes that a copy worked, or why it didn't. The time of a failure is
/// the first since one worked.
pub async fn record(db: &Db, name: &str, result: Result<(), &anyhow::Error>) {
    let done = match result {
        Ok(()) => {
            db.run(
                q("UPDATE app_settings SET backup_remote_last_at = $1, \
                   backup_remote_last_name = $2, backup_remote_last_error = NULL, \
                   backup_remote_last_error_at = NULL")
                .bind(now())
                .bind(name),
            )
            .await
        }
        Err(e) => {
            let why: String = format!("{e:#}").chars().take(500).collect();
            db.run(
                q("UPDATE app_settings SET backup_remote_last_error = $1, \
                   backup_remote_last_error_at = coalesce(backup_remote_last_error_at, $2)")
                .bind(why)
                .bind(now()),
            )
            .await
        }
    };
    if let Err(e) = done {
        tracing::warn!("could not note how copying the backup went: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    // The worked examples of the Amazon S3 API reference ("Signature
    // Calculations for the Authorization Header: Transferring Payload in a
    // Single Chunk"), which give the signature each request must get.
    const ACCESS: &str = "AKIAIOSFODNN7EXAMPLE";
    const SECRET: &str = "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY";

    fn at() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2013, 5, 24, 0, 0, 0).unwrap()
    }

    fn signature(auth: &str) -> &str {
        auth.rsplit_once("Signature=").unwrap().1
    }

    #[test]
    fn signs_like_the_s3_reference_get_object() {
        let auth = authorization(
            "GET",
            "/test.txt",
            &[],
            &[
                ("host", "examplebucket.s3.amazonaws.com"),
                ("range", "bytes=0-9"),
                ("x-amz-content-sha256", EMPTY_SHA256),
                ("x-amz-date", "20130524T000000Z"),
            ],
            EMPTY_SHA256,
            "us-east-1",
            ACCESS,
            SECRET,
            at(),
        );
        assert!(auth.starts_with(
            "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20130524/us-east-1/s3/aws4_request, \
             SignedHeaders=host;range;x-amz-content-sha256;x-amz-date, Signature="
        ));
        assert_eq!(
            signature(&auth),
            "f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41"
        );
    }

    #[test]
    fn signs_like_the_s3_reference_put_object() {
        // "Welcome to Amazon S3." under a key with a `$` in it.
        let body = hex(&Sha256::digest(b"Welcome to Amazon S3."));
        assert_eq!(
            body,
            "44ce7dd67c959e0d3524ffac1771dfbba87d2b6b4b4e99e42034a8b803f8b072"
        );
        let auth = authorization(
            "PUT",
            &format!("/{}", uri_encode("test$file.text", true)),
            &[],
            &[
                ("date", "Fri, 24 May 2013 00:00:00 GMT"),
                ("host", "examplebucket.s3.amazonaws.com"),
                ("x-amz-content-sha256", &body),
                ("x-amz-date", "20130524T000000Z"),
                ("x-amz-storage-class", "REDUCED_REDUNDANCY"),
            ],
            &body,
            "us-east-1",
            ACCESS,
            SECRET,
            at(),
        );
        assert_eq!(
            signature(&auth),
            "98ad721746da40c64f1a55b78f14c238d841ea1380cd77a1b5971af0ece108bd"
        );
    }

    #[test]
    fn signs_like_the_s3_reference_list_objects() {
        let auth = authorization(
            "GET",
            "/",
            &[("prefix", "J"), ("max-keys", "2")],
            &[
                ("host", "examplebucket.s3.amazonaws.com"),
                ("x-amz-content-sha256", EMPTY_SHA256),
                ("x-amz-date", "20130524T000000Z"),
            ],
            EMPTY_SHA256,
            "us-east-1",
            ACCESS,
            SECRET,
            at(),
        );
        assert_eq!(
            signature(&auth),
            "34b48302e7b5fa45bde8084f4b7868a86f0a534bc59db6670ed5711ef69dc6f7"
        );
    }

    fn target(endpoint: &str, path_style: bool, prefix: &str) -> Target {
        Target {
            endpoint: Url::parse(endpoint).unwrap(),
            region: "eu-central-1".into(),
            bucket: "backups".into(),
            prefix: prefix.into(),
            access_key: ACCESS.into(),
            secret_key: SECRET.into(),
            path_style,
        }
    }

    #[test]
    fn addresses_in_both_styles() {
        let t = target("http://minio:9000", true, "rollcall/");
        let key = t.key_for("rollcall-backup-20261201-030000.zip");
        let s = t
            .signed("PUT", Some(&key), &[], EMPTY_SHA256, at())
            .unwrap();
        assert_eq!(
            s.url.as_str(),
            "http://minio:9000/backups/rollcall/rollcall-backup-20261201-030000.zip"
        );
        let s = t
            .signed(
                "GET",
                None,
                &[("list-type", "2"), ("prefix", "rollcall/")],
                EMPTY_SHA256,
                at(),
            )
            .unwrap();
        assert_eq!(
            s.url.as_str(),
            "http://minio:9000/backups?list-type=2&prefix=rollcall%2F"
        );

        let t = target("https://s3.eu-central-1.amazonaws.com", false, "");
        let s = t
            .signed("PUT", Some("a b.zip"), &[], EMPTY_SHA256, at())
            .unwrap();
        assert_eq!(
            s.url.as_str(),
            "https://backups.s3.eu-central-1.amazonaws.com/a%20b.zip"
        );
        let s = t.signed("GET", None, &[], EMPTY_SHA256, at()).unwrap();
        assert_eq!(
            s.url.as_str(),
            "https://backups.s3.eu-central-1.amazonaws.com/"
        );
        // The secret key is in no header and no debug output.
        assert!(s.headers.iter().all(|(_, v)| !v.contains(SECRET)));
        assert!(!format!("{t:?}").contains(SECRET));
    }

    #[test]
    fn reads_a_listing() {
        let xml = "<?xml version=\"1.0\"?><ListBucketResult><IsTruncated>true</IsTruncated>\
                   <Contents><Key>r/rollcall-backup-20261201-030000.zip</Key><Size>5</Size></Contents>\
                   <Contents><Key>r/a&amp;b.txt</Key></Contents>\
                   <NextContinuationToken>1ueGcxLPRx1Tr/XYExHnhbYLgveDs2J/wm36Hy4vbOwM=</NextContinuationToken>\
                   </ListBucketResult>";
        assert_eq!(
            tags(xml, "Key"),
            ["r/rollcall-backup-20261201-030000.zip", "r/a&b.txt"]
        );
        assert_eq!(tags(xml, "IsTruncated"), ["true"]);
        assert_eq!(tags(xml, "NextContinuationToken").len(), 1);
        assert!(tags(xml, "Missing").is_empty());
    }

    #[test]
    fn encodes_as_the_signature_wants() {
        assert_eq!(uri_encode("a/b c+d=e~f", true), "a/b%20c%2Bd%3De~f");
        assert_eq!(uri_encode("a/b", false), "a%2Fb");
        assert_eq!(uri_encode("é", false), "%C3%A9");
    }
}
