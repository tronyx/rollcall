//! Serves the connector's built page (`connector-ui`) from memory: every file
//! under the folder is read at start, and each HTML page gets a
//! Content-Security-Policy that allows its own inline scripts by hash.

use axum::{
    Router,
    body::{Body, Bytes},
    http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header},
    response::{IntoResponse, Response},
};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    io,
    path::Path,
    sync::Arc,
};

/// Where the image puts the built page when `CONNECTOR_STATIC` doesn't say.
pub const DEFAULT_DIR: &str = "/app/ui";

struct File {
    body: Bytes,
    mime: HeaderValue,
    etag: HeaderValue,
    immutable: bool,
    /// A page's Content-Security-Policy, allowing its own inline scripts.
    csp: Option<HeaderValue>,
}

/// The policy for the page: nothing from anywhere but the connector itself,
/// and of inline scripts only those it was built with.
fn page_csp(html: &str) -> String {
    // The browser hashes a script's text with each CRLF or lone CR as LF,
    // so a page built from a Windows checkout matches too.
    let hashes: String = inline_scripts(html)
        .map(|s| s.replace("\r\n", "\n").replace('\r', "\n"))
        .map(|s| format!(" 'sha256-{}'", super::base64(&Sha256::digest(s.as_bytes()))))
        .collect();
    format!(
        "default-src 'self'; script-src 'self'{hashes}; style-src 'self' 'unsafe-inline'; \
         img-src 'self' data:; font-src 'self' data:; connect-src 'self'; \
         object-src 'none'; base-uri 'self'; form-action 'self'; frame-ancestors 'none'"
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

/// The page's files, keyed by their path with no leading slash.
#[derive(Clone)]
struct Files(Arc<HashMap<String, File>>);

/// The built page in `dir`, `index.html` for every path that is no file
/// (the page's own routes). A folder that can't be read is logged, and
/// every page is then a 404 saying so; the API still works.
pub fn router(dir: &Path) -> Router {
    let files = match load(dir) {
        Ok(files) if files.contains_key("index.html") => Some(Files(Arc::new(files))),
        Ok(_) => {
            tracing::warn!(dir = %dir.display(), "the Rollcall Connector's page has no index.html");
            None
        }
        Err(error) => {
            tracing::warn!(dir = %dir.display(), %error, "the Rollcall Connector's page couldn't be read");
            None
        }
    };
    serve(files)
}

/// [`router`], for a page built into the program: each file's path, with
/// `/` between folders, and what is in it.
pub fn embedded(files: &[(&str, &'static [u8])]) -> Router {
    let files: HashMap<String, File> = files
        .iter()
        .map(|(key, body)| {
            let file = File::new(key, Bytes::from_static(body)).expect("a built page's file");
            ((*key).to_owned(), file)
        })
        .collect();
    serve(
        files
            .contains_key("index.html")
            .then(|| Files(Arc::new(files))),
    )
}

fn serve(files: Option<Files>) -> Router {
    Router::new().fallback(move |method: Method, uri: Uri, headers: HeaderMap| {
        let files = files.clone();
        async move {
            match files {
                Some(files) => files.respond(&method, &uri, &headers),
                None => (
                    StatusCode::NOT_FOUND,
                    "This Rollcall Connector's page isn't in this build.",
                )
                    .into_response(),
            }
        }
    })
}

impl Files {
    fn respond(&self, method: &Method, uri: &Uri, headers: &HeaderMap) -> Response {
        if method != Method::GET && method != Method::HEAD {
            return StatusCode::METHOD_NOT_ALLOWED.into_response();
        }
        let path = uri.path().trim_start_matches('/');
        let file = self
            .0
            .get(path)
            .or_else(|| {
                let dir = path.trim_end_matches('/');
                let index = if dir.is_empty() {
                    "index.html".to_owned()
                } else {
                    format!("{dir}/index.html")
                };
                self.0.get(&index)
            })
            .or_else(|| {
                // A missing asset is a 404; anything else is a page of the
                // app.
                if path.starts_with("_app/") {
                    None
                } else {
                    self.0.get("index.html")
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

fn load(dir: &Path) -> io::Result<HashMap<String, File>> {
    let mut files = HashMap::new();
    read_dir(dir, dir, &mut files)?;
    Ok(files)
}

impl File {
    /// The file at `key`, a path with `/` between folders.
    fn new(key: &str, body: Bytes) -> Result<File, axum::http::header::InvalidHeaderValue> {
        let mime = mime_guess::from_path(key).first_or_octet_stream();
        let csp = if key.ends_with(".html") {
            let policy = page_csp(&String::from_utf8_lossy(&body));
            Some(HeaderValue::from_str(&policy)?)
        } else {
            None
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
        Ok(File {
            body,
            mime: HeaderValue::from_str(&mime)?,
            etag,
            immutable: key.starts_with("_app/immutable/"),
            csp,
        })
    }
}

fn read_dir(root: &Path, dir: &Path, files: &mut HashMap<String, File>) -> io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            read_dir(root, &path, files)?;
            continue;
        }
        let key = path
            .strip_prefix(root)
            .map_err(io::Error::other)?
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        let file = File::new(&key, std::fs::read(&path)?.into()).map_err(io::Error::other)?;
        files.insert(key, file);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let html = "<script>a();\r\nb();\rc();</script>";
        // printf 'a();\nb();\nc();' | openssl dgst -sha256 -binary | base64
        assert!(page_csp(html).contains("'sha256-VdchsQXMF4B+6HyWonTG3jDVuro98k0jCZ1GcYTVXu4='"));
    }

    #[test]
    fn base64_matches_the_standard() {
        use super::super::base64;
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[tokio::test]
    async fn a_page_built_in_is_served_as_one_from_a_folder() {
        use tower::ServiceExt;
        let page: &[u8] = b"<script>alert(1)</script>";
        let app = embedded(&[("index.html", page), ("_app/immutable/a.js", b"a()")]);
        let get = |path: &str| {
            let req = axum::http::Request::builder().uri(path);
            app.clone().oneshot(req.body(Body::empty()).unwrap())
        };
        let res = get("/").await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        assert_eq!(
            res.headers()[header::CONTENT_TYPE],
            "text/html; charset=utf-8"
        );
        let csp = res.headers()[header::CONTENT_SECURITY_POLICY]
            .to_str()
            .unwrap();
        assert!(csp.contains("'sha256-bhHHL3z2vDgxUt0W3dWQOrprscmda2Y5pLsLg4GF+pI='"));
        let res = get("/_app/immutable/a.js").await.unwrap();
        assert!(
            res.headers()[header::CACHE_CONTROL]
                .to_str()
                .unwrap()
                .ends_with("immutable")
        );
        let res = get("/_app/immutable/none.js").await.unwrap();
        assert_eq!(res.status(), StatusCode::NOT_FOUND);
    }

    #[test]
    fn a_missing_folder_is_no_page() {
        let dir = crate::state::tests::Dir::new();
        // Never made.
        let _ = router(&dir.0);
        assert!(load(&dir.0).is_err());
    }
}
