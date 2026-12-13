//! Serves the built web interface from memory.
//!
//! The Docker image builds the interface with a placeholder base path. When
//! Rollcall starts, the placeholder is swapped for `BASE_PATH` (or removed),
//! so one image can be served at `/` or under a sub-path like `/rollcall`.

use anyhow::{Context, Result};
use axum::{
    body::Body,
    http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header},
    response::{IntoResponse, Response},
};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    path::Path,
    sync::Arc,
};

/// What the frontend build puts where the base path goes
/// (`ROLLCALL_BUILD_BASE` in the Dockerfile).
pub const BASE_PLACEHOLDER: &str = "/__rollcall_base__";

struct File {
    body: axum::body::Bytes,
    mime: HeaderValue,
    etag: HeaderValue,
    immutable: bool,
    /// A page's Content-Security-Policy, allowing its own inline scripts.
    csp: Option<HeaderValue>,
}

/// The policy for the app's pages, less `frame-ancestors`, which
/// `routes::security_headers` adds to every response. Product photos come
/// from any shop, so images can come from anywhere; scripts can't.
fn page_csp(html: &str) -> String {
    // The browser hashes a script's text with each CRLF or lone CR as LF,
    // so a page built from a Windows checkout matches too.
    let hashes: String = inline_scripts(html)
        .map(|s| s.replace("\r\n", "\n").replace('\r', "\n"))
        .map(|s| format!(" 'sha256-{}'", base64(&Sha256::digest(s.as_bytes()))))
        .collect();
    format!(
        "default-src 'self'; script-src 'self'{hashes}; style-src 'self' 'unsafe-inline'; \
         img-src * data: blob:; font-src 'self' data:; connect-src 'self'; \
         media-src 'self' blob:; worker-src 'self' blob:; manifest-src 'self'; \
         object-src 'none'; base-uri 'self'; form-action 'self'"
    )
}

/// The text of each `<script>` without a `src`.
fn inline_scripts(html: &str) -> impl Iterator<Item = &str> {
    static SCRIPT: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    SCRIPT
        .get_or_init(|| regex::Regex::new(r"(?is)<script\b([^>]*)>(.*?)</script>").expect("regex"))
        .captures_iter(html)
        .filter(|c| !c[1].to_ascii_lowercase().contains("src="))
        .filter_map(|c| c.get(2).map(|m| m.as_str()))
}

pub(crate) fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | u32::from(*b) << (16 - 8 * i));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ABC[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// The web interface's files, keyed by their path with no leading slash.
#[derive(Clone)]
pub struct WebApp {
    files: Arc<HashMap<String, File>>,
}

impl WebApp {
    /// Reads every file under `dir`, putting `base` in place of the placeholder.
    pub fn load(dir: &Path, base: &str) -> Result<Self> {
        let mut files = HashMap::new();
        let mut placeholder = false;
        read_dir(dir, dir, base, &mut files, &mut placeholder)?;
        anyhow::ensure!(
            files.contains_key("index.html"),
            "STATIC_DIR {} has no index.html",
            dir.display()
        );
        if !placeholder && !base.is_empty() {
            tracing::warn!(
                "BASE_PATH is {base}, but the web interface in {} was built without \
                 ROLLCALL_BUILD_BASE={BASE_PLACEHOLDER}, so its links point at /",
                dir.display()
            );
        }
        Ok(Self {
            files: Arc::new(files),
        })
    }

    /// The file for a request path (relative to the base path), or the app's
    /// `index.html` for its client-side routes.
    pub fn respond(&self, method: &Method, uri: &Uri, headers: &HeaderMap) -> Response {
        if method != Method::GET && method != Method::HEAD {
            return StatusCode::METHOD_NOT_ALLOWED.into_response();
        }
        let path = uri.path().trim_start_matches('/');
        let file = self
            .files
            .get(path)
            .or_else(|| {
                let dir = path.trim_end_matches('/');
                let index = if dir.is_empty() {
                    "index.html".to_string()
                } else {
                    format!("{dir}/index.html")
                };
                self.files.get(&index)
            })
            .or_else(|| {
                // A missing asset is a 404; anything else is a page of the app.
                if path.starts_with("_app/") {
                    None
                } else {
                    self.files.get("index.html")
                }
            });
        let Some(file) = file else {
            return StatusCode::NOT_FOUND.into_response();
        };

        let cache = if file.immutable {
            "public, max-age=31536000, immutable"
        } else {
            "no-cache"
        };
        let mut res = if headers
            .get(header::IF_NONE_MATCH)
            .is_some_and(|v| v == file.etag)
        {
            StatusCode::NOT_MODIFIED.into_response()
        } else if method == Method::HEAD {
            Response::new(Body::empty())
        } else {
            Response::new(Body::from(file.body.clone()))
        };
        let h = res.headers_mut();
        h.insert(header::CONTENT_TYPE, file.mime.clone());
        h.insert(header::ETAG, file.etag.clone());
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
        if let Some(csp) = &file.csp {
            h.insert(header::CONTENT_SECURITY_POLICY, csp.clone());
        }
        res
    }
}

fn read_dir(
    root: &Path,
    dir: &Path,
    base: &str,
    files: &mut HashMap<String, File>,
    placeholder: &mut bool,
) -> Result<()> {
    for entry in std::fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            read_dir(root, &path, base, files, placeholder)?;
            continue;
        }
        let key = path
            .strip_prefix(root)?
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        let mut body =
            std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
        let mime = mime_guess::from_path(&path).first_or_octet_stream();
        let text = matches!(
            path.extension().and_then(|e| e.to_str()),
            Some("html" | "js" | "css" | "json" | "webmanifest")
        );
        let mut rewritten = false;
        if text
            && let Ok(s) = std::str::from_utf8(&body)
            && s.contains(BASE_PLACEHOLDER)
        {
            *placeholder = true;
            rewritten = true;
            body = s.replace(BASE_PLACEHOLDER, base).into_bytes();
        }
        let csp = match path.extension().and_then(|e| e.to_str()) {
            Some("html") => Some(HeaderValue::from_str(&page_csp(&String::from_utf8_lossy(
                &body,
            )))?),
            _ => None,
        };
        let mut hasher = DefaultHasher::new();
        body.hash(&mut hasher);
        let etag = HeaderValue::from_str(&format!("\"{:016x}\"", hasher.finish()))?;
        let mime = if mime.type_() == mime_guess::mime::TEXT
            || mime.subtype() == mime_guess::mime::JAVASCRIPT
            || mime.subtype() == mime_guess::mime::JSON
        {
            format!("{mime}; charset=utf-8")
        } else {
            mime.to_string()
        };
        files.insert(
            key.clone(),
            File {
                body: body.into(),
                mime: HeaderValue::from_str(&mime)?,
                etag,
                // A file holding the base path changes when BASE_PATH does,
                // under the same name, so browsers must check it.
                immutable: key.starts_with("_app/immutable/") && !rewritten,
                csp,
            },
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_the_standard() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn hashes_only_inline_scripts() {
        let html = r#"<script src="/a.js"></script><script>alert(1)</script><SCRIPT type="module">x()</SCRIPT>"#;
        let found: Vec<&str> = inline_scripts(html).collect();
        assert_eq!(found, ["alert(1)", "x()"]);
        // echo -n 'alert(1)' | openssl dgst -sha256 -binary | base64
        assert!(page_csp(html).contains("'sha256-bhHHL3z2vDgxUt0W3dWQOrprscmda2Y5pLsLg4GF+pI='"));
    }

    #[test]
    fn hashes_a_script_with_its_newlines_as_the_browser_reads_them() {
        // A page built from a Windows checkout has CRLF (and maybe a lone
        // CR); the browser hashes the script with each one turned into LF.
        let html = "<script>a();\r\nb();\rc();</script>";
        // printf 'a();\nb();\nc();' | openssl dgst -sha256 -binary | base64
        assert!(page_csp(html).contains("'sha256-VdchsQXMF4B+6HyWonTG3jDVuro98k0jCZ1GcYTVXu4='"));
    }
}
