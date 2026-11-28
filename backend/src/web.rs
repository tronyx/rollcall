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
            },
        );
    }
    Ok(())
}
