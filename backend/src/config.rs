use anyhow::{Context, Result};
use std::{env, path::PathBuf, time::Duration};

#[derive(Debug, Clone)]
pub struct Config {
    pub database_url: String,
    pub bind_addr: String,
    /// Directory holding the built SvelteKit app. When set, the backend serves it.
    pub static_dir: Option<PathBuf>,
    /// Where uploaded photos are stored. Created at startup if missing.
    pub upload_dir: PathBuf,
    /// Where backups are written. Created when the first one is.
    pub backup_dir: PathBuf,
    /// Extra allowed CORS origin, e.g. the Vite dev server.
    pub cors_origin: Option<String>,
    /// The path Rollcall is served under behind a reverse proxy, like
    /// `/rollcall`. Empty when it's served at the root.
    pub base_path: String,
    pub scraper: ScraperConfig,
    pub llm: Option<LlmConfig>,
    pub catalog: CatalogConfig,
}

/// Where the community filament catalog comes from.
#[derive(Debug, Clone)]
pub struct CatalogConfig {
    /// Addresses (or local files) of the Open Filament Database's
    /// `all.json.gz`, tried in order. Empty turns the catalog off.
    pub urls: Vec<String>,
    /// Where the last download is kept, so a restart doesn't need the network.
    pub cache: PathBuf,
}

/// The Open Filament Database's daily build, and the same file attached to
/// its GitHub releases.
pub const CATALOG_URLS: &[&str] = &[
    "https://api.openfilamentdatabase.org/json/all.json.gz",
    "https://github.com/OpenFilamentCollective/open-filament-database/releases/latest/download/all.json.gz",
];

impl Default for CatalogConfig {
    fn default() -> Self {
        Self {
            urls: CATALOG_URLS.iter().map(|u| u.to_string()).collect(),
            cache: PathBuf::from("catalog.json.gz"),
        }
    }
}

/// `CATALOG_URLS`: unset for the defaults, `off` for none, or a list
/// separated by commas or spaces.
pub fn catalog_urls(raw: Option<&str>) -> Vec<String> {
    match raw.map(str::trim) {
        None | Some("") => CatalogConfig::default().urls,
        Some(v) if v.eq_ignore_ascii_case("off") => Vec::new(),
        Some(v) => v
            .split([',', ' ', '\n'])
            .map(str::trim)
            .filter(|u| !u.is_empty())
            .map(String::from)
            .collect(),
    }
}

#[derive(Debug, Clone)]
pub struct ScraperConfig {
    pub user_agent: String,
    pub timeout: Duration,
    pub max_body_bytes: usize,
    /// Allow fetching private/loopback addresses. Off by default to prevent SSRF.
    pub allow_private_hosts: bool,
    /// Where barcodes the catalog doesn't know are looked up: an address in
    /// UPCitemdb's format with `{code}` where the barcode goes. `None` turns
    /// it off.
    pub barcode_lookup: Option<String>,
}

/// UPCitemdb's free lookup, which needs no key and answers about 100 a day.
pub const BARCODE_LOOKUP_URL: &str = "https://api.upcitemdb.com/prod/trial/lookup?upc={code}";

/// `BARCODE_LOOKUP_URL`: unset for UPCitemdb, `off` for none, or another
/// address with `{code}` in it.
pub fn barcode_lookup(raw: Option<&str>) -> Result<Option<String>> {
    match raw.map(str::trim) {
        None | Some("") => Ok(Some(BARCODE_LOOKUP_URL.into())),
        Some(v) if v.eq_ignore_ascii_case("off") => Ok(None),
        Some(v) => {
            anyhow::ensure!(
                (v.starts_with("https://") || v.starts_with("http://")) && v.contains("{code}"),
                "BARCODE_LOOKUP_URL must be an http(s) address with {{code}} in it, or off"
            );
            Ok(Some(v.into()))
        }
    }
}

impl Default for ScraperConfig {
    fn default() -> Self {
        Self {
            user_agent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
                         (KHTML, like Gecko) Chrome/130.0 Safari/537.36 Rollcall/0.1"
                .into(),
            timeout: Duration::from_secs(12),
            max_body_bytes: 4 * 1024 * 1024,
            allow_private_hosts: false,
            barcode_lookup: None,
        }
    }
}

/// Optional LLM-assisted extraction. Enabled only when `ANTHROPIC_API_KEY` is set.
#[derive(Debug, Clone)]
pub struct LlmConfig {
    pub api_key: String,
    pub model: String,
    pub base_url: String,
}

impl Config {
    pub fn from_env() -> Result<Self> {
        let database_url = var("DATABASE_URL")?.context("DATABASE_URL must be set")?;
        let defaults = ScraperConfig::default();
        let scraper = ScraperConfig {
            user_agent: var("SCRAPER_USER_AGENT")?.unwrap_or(defaults.user_agent),
            timeout: var("SCRAPER_TIMEOUT_SECS")?
                .and_then(|v| v.parse().ok())
                .map(Duration::from_secs)
                .unwrap_or(defaults.timeout),
            max_body_bytes: defaults.max_body_bytes,
            allow_private_hosts: env_flag("SCRAPER_ALLOW_PRIVATE_HOSTS")?,
            barcode_lookup: barcode_lookup(var("BARCODE_LOOKUP_URL")?.as_deref())?,
        };
        let llm = match var("ANTHROPIC_API_KEY")?.filter(|k| !k.trim().is_empty()) {
            Some(api_key) => Some(LlmConfig {
                api_key,
                model: var("LLM_MODEL")?.unwrap_or_else(|| "claude-opus-5-5".into()),
                base_url: var("ANTHROPIC_BASE_URL")?
                    .unwrap_or_else(|| "https://api.anthropic.com".into()),
            }),
            None => None,
        };

        Ok(Self {
            database_url,
            bind_addr: var("BIND_ADDR")?.unwrap_or_else(|| "0.0.0.0:8080".into()),
            static_dir: var("STATIC_DIR")?.map(PathBuf::from),
            upload_dir: var("UPLOAD_DIR")?
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("uploads")),
            backup_dir: var("BACKUP_DIR")?
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("backups")),
            cors_origin: var("CORS_ORIGIN")?,
            base_path: base_path(var("BASE_PATH")?.as_deref().unwrap_or(""))?,
            scraper,
            llm,
            catalog: CatalogConfig {
                urls: catalog_urls(var("CATALOG_URLS")?.as_deref()),
                cache: var("CATALOG_CACHE")?
                    .map(PathBuf::from)
                    .unwrap_or_else(|| CatalogConfig::default().cache),
            },
        })
    }
}

/// An environment variable, or the contents of the file that `NAME_FILE`
/// names (for Docker secrets). The file's trailing newline is dropped.
pub fn var(name: &str) -> Result<Option<String>> {
    if let Some(path) = env::var_os(format!("{name}_FILE")).filter(|p| !p.is_empty()) {
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("reading {name}_FILE ({})", PathBuf::from(&path).display()))?;
        return Ok(Some(text.trim_end_matches(['\n', '\r']).to_string()));
    }
    Ok(env::var(name).ok())
}

/// Cleans up `BASE_PATH`: `rollcall/`, `/rollcall` and `/rollcall/` all
/// become `/rollcall`, and `/` or nothing becomes empty.
pub fn base_path(raw: &str) -> Result<String> {
    let trimmed = raw.trim().trim_matches('/');
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    let ok = trimmed.split('/').all(|seg| {
        !seg.is_empty()
            && seg != "."
            && seg != ".."
            && seg
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "-._~".contains(c))
    });
    anyhow::ensure!(
        ok,
        "BASE_PATH must look like /rollcall: letters, digits, - . _ ~ and slashes"
    );
    Ok(format!("/{trimmed}"))
}

fn env_flag(name: &str) -> Result<bool> {
    Ok(matches!(
        var(name)?.map(|v| v.to_ascii_lowercase()).as_deref(),
        Some("1" | "true" | "yes")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_urls_are_read() {
        assert_eq!(catalog_urls(None).len(), CATALOG_URLS.len());
        assert_eq!(catalog_urls(Some(" ")).len(), CATALOG_URLS.len());
        assert!(catalog_urls(Some("OFF")).is_empty());
        assert_eq!(
            catalog_urls(Some("https://a.example/x.gz, /data/all.json")),
            ["https://a.example/x.gz", "/data/all.json"]
        );
    }

    #[test]
    fn barcode_lookup_is_read() {
        assert_eq!(
            barcode_lookup(None).unwrap().as_deref(),
            Some(BARCODE_LOOKUP_URL)
        );
        assert_eq!(barcode_lookup(Some("off")).unwrap(), None);
        assert_eq!(
            barcode_lookup(Some("https://upc.example/q?c={code}"))
                .unwrap()
                .as_deref(),
            Some("https://upc.example/q?c={code}")
        );
        assert!(barcode_lookup(Some("https://upc.example/q")).is_err());
        assert!(barcode_lookup(Some("ftp://x/{code}")).is_err());
    }

    #[test]
    fn base_path_is_normalized() {
        assert_eq!(base_path("").unwrap(), "");
        assert_eq!(base_path("/").unwrap(), "");
        assert_eq!(base_path("rollcall").unwrap(), "/rollcall");
        assert_eq!(base_path("/rollcall/").unwrap(), "/rollcall");
        assert_eq!(base_path("/apps/rollcall").unwrap(), "/apps/rollcall");
        assert!(base_path("/a b").is_err());
        assert!(base_path("/a/../b").is_err());
        assert!(base_path("//x").is_ok());
        assert!(base_path("/a//b").is_err());
    }

    #[test]
    fn file_variables_are_read() {
        let dir = std::env::temp_dir().join(format!("rc-file-var-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("secret");
        std::fs::write(&file, "s3cret\n").unwrap();
        // SAFETY: this test is the only one that touches this variable.
        unsafe { env::set_var("RC_TEST_SECRET_FILE", &file) };
        assert_eq!(var("RC_TEST_SECRET").unwrap().as_deref(), Some("s3cret"));
        unsafe { env::set_var("RC_TEST_SECRET_FILE", dir.join("missing")) };
        assert!(var("RC_TEST_SECRET").is_err());
        unsafe { env::remove_var("RC_TEST_SECRET_FILE") };
        assert_eq!(var("RC_TEST_SECRET").unwrap(), None);
        std::fs::remove_dir_all(dir).ok();
    }
}
