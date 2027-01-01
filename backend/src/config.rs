use anyhow::{Context, Result};
use std::{
    env,
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Debug, Clone)]
pub struct Config {
    pub database_url: String,
    /// The most database connections Rollcall keeps open
    /// (`DATABASE_MAX_CONNECTIONS`; see [`crate::db::default_max_connections`]).
    pub database_max_connections: Option<u32>,
    pub bind_addr: String,
    /// Directory holding the built SvelteKit app. When set, the backend serves it.
    pub static_dir: Option<PathBuf>,
    /// Where uploaded photos are stored. Created at startup if missing.
    pub upload_dir: PathBuf,
    /// Where backups are written. Created when the first one is.
    pub backup_dir: PathBuf,
    /// Your folder of model files, read by the library's Scan
    /// (`LIBRARY_DIR`, `library` unless set). Rollcall never changes it.
    pub library_dir: PathBuf,
    /// Extra allowed CORS origin, e.g. the Vite dev server.
    pub cors_origin: Option<String>,
    /// The reverse proxies whose `X-Forwarded-*` headers are believed
    /// (`TRUSTED_PROXIES`). None unless set.
    pub trusted_proxies: crate::site::TrustedProxies,
    /// The path Rollcall is served under behind a reverse proxy, like
    /// `/rollcall`. Empty when it's served at the root.
    pub base_path: String,
    /// The address people reach Rollcall at, like https://rollcall.example.com,
    /// for links in notifications.
    pub public_url: Option<String>,
    /// Look on GitHub once a day for a newer build (`UPDATE_CHECK`, on
    /// unless set to false).
    pub update_check: bool,
    /// This Rollcall is run by a hosting provider for other people
    /// (`ROLLCALL_HOSTED`, off unless set): it then connects only to
    /// public addresses, for every account, and nothing in Rollcall can
    /// change that (see [`crate::net::hosted`]).
    pub hosted: bool,
    /// Where the daily exchange rates are fetched from
    /// (`EXCHANGE_RATES_URL`, Frankfurter's latest European Central Bank
    /// rates unless set). Settings › Exchange rates turns the fetch off.
    pub exchange_rates_url: String,
    /// The pages allowed to show Rollcall in a frame, as a CSP
    /// `frame-ancestors` list (`FRAME_ANCESTORS`, `'self'` unless set).
    pub frame_ancestors: String,
    pub scraper: ScraperConfig,
    pub llm: Option<LlmConfig>,
    pub catalog: CatalogConfig,
    pub ocr: OcrConfig,
    /// A file the setup code is written to while there is no account
    /// (`SETUP_CODE_PATH`), for an installer to show it.
    pub setup_code_path: Option<PathBuf>,
    /// A file that says where Rollcall listens, written once it does
    /// (`STATUS_PATH`): see [`crate::status_file`].
    pub status_path: Option<PathBuf>,
}

/// Where the text-reading (OCR) model files come from and are kept.
#[derive(Debug, Clone)]
pub struct OcrConfig {
    /// The folder the two model files are downloaded from: an address
    /// (`OCR_MODELS_URL`) or a local folder.
    pub models_url: String,
    /// Where the downloaded files are kept (`OCR_MODELS_DIR`, `ocr-models`
    /// next to `CATALOG_CACHE` unless set).
    pub models_dir: PathBuf,
}

/// The dated folder of model files on the Rollcall Filament Database's
/// GitHub Pages site that this release reads.
pub const OCR_MODELS_URL: &str = "https://tronyx.github.io/rollcalldb/ocr/2026-12-15/";

impl Default for OcrConfig {
    fn default() -> Self {
        Self {
            models_url: OCR_MODELS_URL.into(),
            models_dir: CatalogConfig::default().cache.with_file_name("ocr-models"),
        }
    }
}

/// Where the community filament catalog comes from.
#[derive(Debug, Clone)]
pub struct CatalogConfig {
    /// Addresses (or local files) of the Open Filament Database's
    /// `all.json.gz`, tried in order. Empty turns the catalog off.
    pub urls: Vec<String>,
    /// Where the last download is kept, so a restart doesn't need the network.
    pub cache: PathBuf,
    /// Addresses (or local files) of SpoolmanDB's compiled `filaments.json`,
    /// tried in order. Empty leaves SpoolmanDB out.
    pub spoolmandb_urls: Vec<String>,
    /// Where the last SpoolmanDB download is kept.
    pub spoolmandb_cache: PathBuf,
    /// Addresses (or local files) of the Rollcall Filament Database's
    /// `filaments.json`, tried in order. Empty leaves it out.
    pub rollcalldb_urls: Vec<String>,
    /// Where the last Rollcall Filament Database download is kept.
    pub rollcalldb_cache: PathBuf,
    /// Addresses (or local files) of the Rollcall Filament Database's
    /// `links.json`, the makers' product pages, tried in order. Empty leaves
    /// them out.
    pub links_urls: Vec<String>,
    /// Where the last download of those is kept.
    pub links_cache: PathBuf,
    /// The GitHub repository "Share this filament" and "Suggest a
    /// correction" open their forms in, like
    /// `https://github.com/tronyx/rollcalldb` (`ROLLCALLDB_SHARE_REPO`).
    /// None hides the two.
    pub share_url: Option<String>,
}

/// The Open Filament Database's daily build, and the same file attached to
/// its GitHub releases.
pub const CATALOG_URLS: &[&str] = &[
    "https://api.openfilamentdatabase.org/json/all.json.gz",
    "https://github.com/OpenFilamentCollective/open-filament-database/releases/latest/download/all.json.gz",
];

/// SpoolmanDB's build on GitHub Pages.
pub const SPOOLMANDB_URLS: &[&str] = &["https://donkie.github.io/SpoolmanDB/filaments.json"];

/// The Rollcall Filament Database's build on GitHub Pages.
pub const ROLLCALLDB_URLS: &[&str] = &["https://tronyx.github.io/rollcalldb/filaments.json"];

/// The makers' product pages, from the same build.
pub const ROLLCALLDB_LINKS_URLS: &[&str] = &["https://tronyx.github.io/rollcalldb/links.json"];

/// The Rollcall Filament Database's repository, whose issue forms take new
/// filaments and corrections.
pub const ROLLCALLDB_SHARE_REPO: &str = "tronyx/rollcalldb";

impl Default for CatalogConfig {
    fn default() -> Self {
        Self {
            urls: CATALOG_URLS.iter().map(|u| u.to_string()).collect(),
            cache: PathBuf::from("catalog.json.gz"),
            spoolmandb_urls: SPOOLMANDB_URLS.iter().map(|u| u.to_string()).collect(),
            spoolmandb_cache: PathBuf::from("spoolmandb.json"),
            rollcalldb_urls: ROLLCALLDB_URLS.iter().map(|u| u.to_string()).collect(),
            rollcalldb_cache: PathBuf::from("rollcalldb.json"),
            links_urls: url_list(None, ROLLCALLDB_LINKS_URLS),
            links_cache: PathBuf::from("rollcalldb-links.json"),
            share_url: Some(format!("https://github.com/{ROLLCALLDB_SHARE_REPO}")),
        }
    }
}

/// `ROLLCALLDB_LINKS_URLS`: unset, they're left out with the database they
/// belong to, so turning that off downloads nothing from it.
fn links_urls(raw: Option<&str>, rollcalldb_urls: &[String]) -> Vec<String> {
    let set = raw.is_some_and(|r| !r.trim().is_empty());
    if !set && rollcalldb_urls.is_empty() {
        return Vec::new();
    }
    url_list(raw, ROLLCALLDB_LINKS_URLS)
}

/// `ROLLCALLDB_SHARE_REPO`: unset for the Rollcall Filament Database, `off`
/// for none, or another GitHub repository as `owner/name` with the same
/// issue forms. Gives the repository's address.
pub fn share_url(raw: Option<&str>) -> Result<Option<String>> {
    let repo = match raw.map(str::trim) {
        None | Some("") => ROLLCALLDB_SHARE_REPO,
        Some(v) if v.eq_ignore_ascii_case("off") => return Ok(None),
        Some(v) => v
            .trim_start_matches("https://github.com/")
            .trim_matches('/'),
    };
    let part = |p: &str| {
        !p.is_empty()
            && p != "."
            && p != ".."
            && p.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    anyhow::ensure!(
        matches!(repo.split('/').collect::<Vec<_>>()[..], [owner, name] if part(owner) && part(name)),
        "ROLLCALLDB_SHARE_REPO should be a GitHub repository as owner/name, like tronyx/rollcalldb, or off"
    );
    Ok(Some(format!("https://github.com/{repo}")))
}

/// `CATALOG_URLS`: unset for the defaults, `off` for none, or a list
/// separated by commas or spaces.
pub fn catalog_urls(raw: Option<&str>) -> Vec<String> {
    url_list(raw, CATALOG_URLS)
}

/// A list of addresses: unset for `defaults`, `off` for none, or a list
/// separated by commas or spaces.
pub fn url_list(raw: Option<&str>, defaults: &[&str]) -> Vec<String> {
    match raw.map(str::trim) {
        None | Some("") => defaults.iter().map(|u| u.to_string()).collect(),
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
    /// Read it with [`ScraperConfig::allows_private_hosts`]: a hosted
    /// Rollcall doesn't follow it.
    pub allow_private_hosts: bool,
}

impl ScraperConfig {
    /// Whether the parser may fetch private and loopback addresses:
    /// `SCRAPER_ALLOW_PRIVATE_HOSTS`, and never on a hosted Rollcall
    /// ([`crate::net::hosted`]), where those are the hosting's network.
    pub fn allows_private_hosts(&self) -> bool {
        self.allow_private_hosts && !crate::net::hosted()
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
            timeout: number("SCRAPER_TIMEOUT_SECS", var("SCRAPER_TIMEOUT_SECS")?)
                .map(Duration::from_secs)
                .unwrap_or(defaults.timeout),
            max_body_bytes: defaults.max_body_bytes,
            allow_private_hosts: env_flag("SCRAPER_ALLOW_PRIVATE_HOSTS")?,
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
        let catalog_cache = var("CATALOG_CACHE")?
            .map(PathBuf::from)
            .unwrap_or_else(|| CatalogConfig::default().cache);

        let path = |name: &str| -> Result<Option<PathBuf>> {
            Ok(var(name)?
                .filter(|p| !p.trim().is_empty())
                .map(PathBuf::from))
        };

        Ok(Self {
            setup_code_path: path("SETUP_CODE_PATH")?,
            status_path: path("STATUS_PATH")?,
            database_url,
            database_max_connections: number(
                "DATABASE_MAX_CONNECTIONS",
                var("DATABASE_MAX_CONNECTIONS")?,
            )
            .filter(|&n: &u32| {
                let ok = n > 0;
                if !ok {
                    tracing::warn!(
                        "DATABASE_MAX_CONNECTIONS must be at least 1; using the default"
                    );
                }
                ok
            }),
            bind_addr: var("BIND_ADDR")?.unwrap_or_else(|| "0.0.0.0:8080".into()),
            static_dir: var("STATIC_DIR")?.map(PathBuf::from),
            upload_dir: var("UPLOAD_DIR")?
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("uploads")),
            backup_dir: var("BACKUP_DIR")?
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("backups")),
            library_dir: var("LIBRARY_DIR")?
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("library")),
            cors_origin: var("CORS_ORIGIN")?,
            trusted_proxies: crate::site::TrustedProxies::parse(
                var("TRUSTED_PROXIES")?.as_deref(),
            )?,
            base_path: base_path(var("BASE_PATH")?.as_deref().unwrap_or(""))?,
            public_url: var("PUBLIC_URL")?
                .map(|u| u.trim().trim_end_matches('/').to_string())
                .filter(|u| u.starts_with("http://") || u.starts_with("https://")),
            update_check: !matches!(
                var("UPDATE_CHECK")?
                    .map(|v| v.trim().to_ascii_lowercase())
                    .as_deref(),
                Some("0" | "false" | "no" | "off")
            ),
            hosted: hosted_flag(var("ROLLCALL_HOSTED")?.as_deref())?,
            exchange_rates_url: exchange_rates_url(var("EXCHANGE_RATES_URL")?.as_deref())?,
            frame_ancestors: frame_ancestors(var("FRAME_ANCESTORS")?.as_deref())?,
            scraper,
            llm,
            ocr: OcrConfig {
                models_url: var("OCR_MODELS_URL")?
                    .map(|u| u.trim().to_string())
                    .filter(|u| !u.is_empty())
                    .unwrap_or_else(|| OCR_MODELS_URL.into()),
                // Next to the catalog unless set.
                models_dir: var("OCR_MODELS_DIR")?
                    .map(PathBuf::from)
                    .unwrap_or_else(|| catalog_cache.with_file_name("ocr-models")),
            },
            catalog: {
                let cache = catalog_cache;
                let rollcalldb_urls = url_list(var("ROLLCALLDB_URLS")?.as_deref(), ROLLCALLDB_URLS);
                CatalogConfig {
                    urls: catalog_urls(var("CATALOG_URLS")?.as_deref()),
                    spoolmandb_urls: url_list(var("SPOOLMANDB_URLS")?.as_deref(), SPOOLMANDB_URLS),
                    // Next to the other catalog unless set.
                    spoolmandb_cache: var("SPOOLMANDB_CACHE")?
                        .map(PathBuf::from)
                        .unwrap_or_else(|| cache.with_file_name("spoolmandb.json")),
                    links_urls: links_urls(
                        var("ROLLCALLDB_LINKS_URLS")?.as_deref(),
                        &rollcalldb_urls,
                    ),
                    links_cache: var("ROLLCALLDB_LINKS_CACHE")?
                        .map(PathBuf::from)
                        .unwrap_or_else(|| cache.with_file_name("rollcalldb-links.json")),
                    rollcalldb_urls,
                    rollcalldb_cache: var("ROLLCALLDB_CACHE")?
                        .map(PathBuf::from)
                        .unwrap_or_else(|| cache.with_file_name("rollcalldb.json")),
                    share_url: share_url(var("ROLLCALLDB_SHARE_REPO")?.as_deref())?,
                    cache,
                }
            },
        })
    }
}

/// Reads the settings into the environment: from `file`, or the one that
/// `ROLLCALL_SETTINGS` names, or else a `.env` in this folder or one above
/// it, if there is any.
///
/// A named file has to be readable, wins over what the environment already
/// has, and is the only one: a `.env` that happens to lie where a command is
/// run adds nothing to it.
pub fn load_settings(file: Option<&Path>) -> Result<()> {
    let named = env::var_os("ROLLCALL_SETTINGS").filter(|p| !p.is_empty());
    let Some(file) = file.or(named.as_deref().map(Path::new)) else {
        dotenvy::dotenv().ok();
        return Ok(());
    };
    let wrong = |e| settings_error(file, e);
    dotenvy::from_path_override(file).map_err(wrong)?;
    let mut names = Vec::new();
    for line in dotenvy::from_path_iter(file).map_err(wrong)? {
        names.push(line.map_err(wrong)?.0);
    }
    for name in &names {
        // `NAME_FILE` wins over `NAME`, so one from elsewhere would win over
        // this file.
        let from_a_file = format!("{name}_FILE");
        if !names.contains(&from_a_file) {
            // SAFETY: nothing else reads the environment yet, as for the
            // settings just put in it.
            unsafe { env::remove_var(from_a_file) };
        }
    }
    Ok(())
}

/// What is wrong with a settings file, without its values: a line can hold a
/// password, and what the error has of the line may be only its value.
pub fn settings_error(file: &Path, error: dotenvy::Error) -> anyhow::Error {
    let what = match error {
        dotenvy::Error::LineParse(part, _) => {
            let part = part.trim();
            let line = std::fs::read_to_string(file)
                .ok()
                .and_then(|text| text.lines().position(|l| l.trim().ends_with(part)));
            let which = line.map_or("a line in it".into(), |n| format!("line {}", n + 1));
            format!(
                "{which} can't be read. A line is NAME=value, and a value with spaces or \
                 special characters is in double quotes"
            )
        }
        other => other.to_string(),
    };
    anyhow::anyhow!("The settings file {}: {what}", file.display())
}

/// A setting that is a number. One that isn't is left at its default, and
/// the log says so: a typo shouldn't pass for the value that was meant.
fn number<T: std::str::FromStr>(name: &str, value: Option<String>) -> Option<T> {
    let value = value?;
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    let parsed = value.parse().ok();
    if parsed.is_none() {
        tracing::warn!("{name}={value:?} isn't a number Rollcall can use; using the default");
    }
    parsed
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

/// Who may frame Rollcall, unless `FRAME_ANCESTORS` says otherwise.
pub const DEFAULT_FRAME_ANCESTORS: &str = "'self'";

/// `EXCHANGE_RATES_URL`, or Frankfurter's address unless set. It must be
/// an http or https address.
pub fn exchange_rates_url(raw: Option<&str>) -> Result<String> {
    match raw.map(str::trim).filter(|u| !u.is_empty()) {
        None => Ok(crate::repo::rates::DEFAULT_URL.into()),
        Some(u) if u.starts_with("http://") || u.starts_with("https://") => Ok(u.to_string()),
        Some(u) => {
            anyhow::bail!("EXCHANGE_RATES_URL must be an http:// or https:// address, not {u:?}")
        }
    }
}

/// Checks `FRAME_ANCESTORS`: space-separated sources, like
/// `'self' https://ha.example.com`, or `'none'`.
pub fn frame_ancestors(raw: Option<&str>) -> Result<String> {
    let value = raw
        .map(|v| v.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| DEFAULT_FRAME_ANCESTORS.to_string());
    anyhow::ensure!(
        value
            .chars()
            .all(|c| c == ' ' || (c.is_ascii_graphic() && !matches!(c, ';' | ','))),
        "FRAME_ANCESTORS should be sources separated by spaces, like 'self' https://ha.example.com"
    );
    Ok(value)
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

/// `ROLLCALL_HOSTED`: on for `true`, `1`, `yes` or `on`; off for `false`,
/// `0`, `no`, `off`, nothing, or when it isn't set. Anything else stops
/// Rollcall from starting: a mistyped value must not leave a hosted
/// Rollcall able to reach the hosting's own network without a word.
fn hosted_flag(value: Option<&str>) -> Result<bool> {
    match value.unwrap_or("").trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Ok(true),
        "" | "false" | "0" | "no" | "off" => Ok(false),
        other => anyhow::bail!("ROLLCALL_HOSTED must be true or false, not {other:?}"),
    }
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
    fn a_settings_file_that_cant_be_read_is_an_error_that_names_it() {
        let file = std::env::temp_dir().join(format!("rollcall-env-{}", uuid::Uuid::new_v4()));
        let why = |file: &Path| load_settings(Some(file)).unwrap_err().to_string();
        assert!(why(&file).contains(file.to_str().unwrap()));

        // And says where it is wrong without what the line has.
        for wrong in ["ROLLCALL_TEST_A=a secret=word", "a secret word"] {
            std::fs::write(&file, format!("ROLLCALL_TEST_B=\"fine\"\n{wrong}\n")).unwrap();
            let error = why(&file);
            assert!(error.contains("line 2 can't be read"), "{error}");
            assert!(!error.contains("secret"), "{error}");
        }
        std::fs::remove_file(&file).unwrap();
    }

    #[test]
    fn a_settings_file_wins_over_the_environment() {
        let file = std::env::temp_dir().join(format!("rollcall-env-{}", uuid::Uuid::new_v4()));
        std::fs::write(&file, "ROLLCALL_TEST_C=this\nROLLCALL_TEST_D_FILE=that\n").unwrap();
        // SAFETY: names of this test alone.
        unsafe {
            env::set_var("ROLLCALL_TEST_C", "other");
            env::set_var("ROLLCALL_TEST_C_FILE", "other");
        }
        load_settings(Some(&file)).unwrap();
        std::fs::remove_file(&file).unwrap();
        assert_eq!(env::var("ROLLCALL_TEST_C").unwrap(), "this");
        assert!(env::var_os("ROLLCALL_TEST_C_FILE").is_none());
        assert_eq!(env::var("ROLLCALL_TEST_D_FILE").unwrap(), "that");
    }

    #[test]
    fn rollcall_hosted_is_true_false_or_an_error() {
        for on in ["true", "1", "yes", "on", "TRUE", "On", " true ", "yes\n"] {
            assert!(hosted_flag(Some(on)).unwrap(), "{on:?}");
        }
        for off in [
            "false", "0", "no", "off", "False", "OFF", "", "  ", " false ",
        ] {
            assert!(!hosted_flag(Some(off)).unwrap(), "{off:?}");
        }
        assert!(!hosted_flag(None).unwrap());
        for wrong in ["enabled", "ture", "2", "hosted", "true false", "y"] {
            let e = hosted_flag(Some(wrong)).unwrap_err().to_string();
            assert!(e.contains("ROLLCALL_HOSTED"), "{wrong:?}: {e}");
        }
    }

    #[test]
    fn the_exchange_rates_address_is_http_or_https() {
        assert_eq!(
            exchange_rates_url(None).unwrap(),
            crate::repo::rates::DEFAULT_URL
        );
        assert_eq!(
            exchange_rates_url(Some("  ")).unwrap(),
            crate::repo::rates::DEFAULT_URL
        );
        assert_eq!(
            exchange_rates_url(Some(" http://rates.lan/latest ")).unwrap(),
            "http://rates.lan/latest"
        );
        assert!(exchange_rates_url(Some("api.frankfurter.dev/v1/latest")).is_err());
        assert!(exchange_rates_url(Some("file:///etc/passwd")).is_err());
    }

    #[test]
    fn numbers_that_are_not_numbers_fall_back() {
        assert_eq!(number::<u64>("X", Some("30".into())), Some(30));
        assert_eq!(number::<u64>("X", Some(" 30\n".into())), Some(30));
        // Left out or left empty is the default, quietly; a typo is too,
        // with a warning in the log.
        assert_eq!(number::<u64>("X", None), None);
        assert_eq!(number::<u64>("X", Some("  ".into())), None);
        assert_eq!(number::<u64>("X", Some("30s".into())), None);
        assert_eq!(number::<u64>("X", Some("-1".into())), None);
    }

    #[test]
    fn catalog_urls_are_read() {
        assert_eq!(catalog_urls(None).len(), CATALOG_URLS.len());
        assert_eq!(catalog_urls(Some(" ")).len(), CATALOG_URLS.len());
        assert!(catalog_urls(Some("OFF")).is_empty());
        assert_eq!(url_list(None, SPOOLMANDB_URLS), SPOOLMANDB_URLS);
        assert!(url_list(Some("off"), SPOOLMANDB_URLS).is_empty());
        assert_eq!(url_list(None, ROLLCALLDB_URLS), ROLLCALLDB_URLS);
        assert!(url_list(Some("off"), ROLLCALLDB_URLS).is_empty());
        let db = url_list(None, ROLLCALLDB_URLS);
        assert_eq!(links_urls(None, &db), ROLLCALLDB_LINKS_URLS);
        assert!(links_urls(Some("off"), &db).is_empty());
        assert!(links_urls(None, &[]).is_empty());
        assert_eq!(links_urls(Some("/links.json"), &[]), ["/links.json"]);
        assert_eq!(
            catalog_urls(Some("https://a.example/x.gz, /data/all.json")),
            ["https://a.example/x.gz", "/data/all.json"]
        );
    }

    #[test]
    fn share_repo_is_read() {
        let rollcalldb = Some("https://github.com/tronyx/rollcalldb".to_string());
        assert_eq!(share_url(None).unwrap(), rollcalldb);
        assert_eq!(share_url(Some(" ")).unwrap(), rollcalldb);
        assert_eq!(CatalogConfig::default().share_url, rollcalldb);
        assert_eq!(share_url(Some("Off")).unwrap(), None);
        assert_eq!(
            share_url(Some("me/my-filaments")).unwrap().as_deref(),
            Some("https://github.com/me/my-filaments")
        );
        assert_eq!(
            share_url(Some("https://github.com/me/db.v2/"))
                .unwrap()
                .as_deref(),
            Some("https://github.com/me/db.v2")
        );
        for bad in [
            "rollcalldb",
            "a/b/c",
            "me/..",
            "me/x?y=1",
            "https://gitlab.com/me/db",
        ] {
            assert!(share_url(Some(bad)).is_err(), "{bad}");
        }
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
