//! Tells admins when a newer Rollcall is out.
//!
//! `main` is the release and `develop` the preview, and CI moves a tag
//! (`latest`, `develop-build`) to each tested build. A build made by CI knows
//! its commit and branch, and once a day (or when an admin asks, under
//! **Settings › About**) the server asks GitHub how many commits that tag is
//! ahead of it, and which version the newest release is.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::sync::{OnceLock, RwLock};
use std::time::Duration;

/// The commit this build was made from, set by CI.
pub fn commit() -> Option<&'static str> {
    option_env!("ROLLCALL_COMMIT").filter(|c| !c.trim().is_empty())
}

/// The branch this build was made from, set by CI.
pub fn branch() -> Option<&'static str> {
    option_env!("ROLLCALL_BRANCH").filter(|b| !b.trim().is_empty())
}

/// This build's version, from Cargo.toml.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub const REPO: &str = "tronyx/rollcall";
/// How often to look.
const EVERY: Duration = Duration::from_secs(24 * 60 * 60);
/// The first look waits a little, so a restart loop doesn't hammer GitHub.
const FIRST: Duration = Duration::from_secs(60);
/// **Check for updates** asks GitHub again only after this long.
const AGAIN: Duration = Duration::from_secs(60);

/// What an admin sees about updates.
#[derive(Debug, Clone, Default, Serialize, utoipa::ToSchema)]
pub struct UpdateStatus {
    /// This build's version, such as `0.2.0`.
    pub version: String,
    /// This build's commit, shortened; None for a build made by hand.
    pub commit: Option<String>,
    /// `main` (releases) or `develop` (previews).
    pub channel: Option<String>,
    /// False when the check is off (`UPDATE_CHECK=false`).
    pub checking: bool,
    pub checked_at: Option<DateTime<Utc>>,
    /// Why the last look failed, when it did.
    pub error: Option<String>,
    /// Set when a newer build of this build's channel is out.
    pub newer: Option<Newer>,
    /// The newest release on GitHub, once known.
    pub latest_release: Option<Release>,
    /// True when that release has a higher version than this build.
    pub release_newer: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, utoipa::ToSchema)]
pub struct Newer {
    /// The newer build's commit, shortened.
    pub commit: String,
    /// How many changes it has that this build doesn't.
    pub changes: u32,
    pub published_at: Option<DateTime<Utc>>,
    /// The changes on GitHub.
    pub url: String,
}

/// A release on GitHub.
#[derive(Debug, Clone, Serialize, PartialEq, utoipa::ToSchema)]
pub struct Release {
    /// Its version, without the `v`: `0.2.0`.
    pub version: String,
    pub published_at: Option<DateTime<Utc>>,
    /// Its page, with the changes as notes.
    pub url: String,
}

fn state() -> &'static RwLock<UpdateStatus> {
    static STATE: OnceLock<RwLock<UpdateStatus>> = OnceLock::new();
    STATE.get_or_init(|| {
        RwLock::new(UpdateStatus {
            version: VERSION.to_string(),
            ..UpdateStatus::default()
        })
    })
}

/// Whether the check is on, set once at startup.
static ENABLED: OnceLock<bool> = OnceLock::new();

/// One look at a time, whether daily or asked for.
fn looking() -> &'static tokio::sync::Mutex<()> {
    static LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

/// The tag CI moves to each tested build of a branch.
fn tag(branch: &str) -> Option<&'static str> {
    match branch {
        "main" => Some("latest"),
        "develop" => Some("develop-build"),
        _ => None,
    }
}

/// This build's branch, when it is one CI tags.
fn channel() -> Option<&'static str> {
    branch().filter(|b| tag(b).is_some())
}

fn short(sha: &str) -> String {
    sha.chars().take(7).collect()
}

/// What's known now.
pub fn status() -> UpdateStatus {
    state().read().map(|s| s.clone()).unwrap_or_default()
}

fn client() -> Result<reqwest::Client, reqwest::Error> {
    reqwest::Client::builder()
        .user_agent(concat!("Rollcall/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(30))
        .build()
}

/// Starts the daily check, unless it's off. It stops when the server shuts
/// down.
pub fn spawn(enabled: bool, events: &crate::events::Events) {
    let _ = ENABLED.set(enabled);
    {
        let mut s = state().write().expect("update state");
        s.commit = commit().map(short);
        s.channel = channel().map(str::to_string);
        s.checking = enabled;
    }
    if !enabled {
        return;
    }
    events.spawn(async move {
        tokio::time::sleep(FIRST).await;
        loop {
            look().await;
            tokio::time::sleep(EVERY).await;
        }
    });
}

/// Looks now, for **Check for updates**, unless the check is off or the
/// last look was under a minute ago. Answers what's known after it.
pub async fn check_now() -> UpdateStatus {
    if !ENABLED.get().copied().unwrap_or(false) {
        return status();
    }
    let recent = status()
        .checked_at
        .is_some_and(|t| Utc::now() - t < chrono::Duration::from_std(AGAIN).unwrap_or_default());
    if !recent {
        look().await;
    }
    status()
}

/// Asks GitHub and keeps the answer.
async fn look() {
    let _one = looking().lock().await;
    let looked = async {
        let http = client()?;
        let newer = match (commit(), channel()) {
            (Some(commit), Some(branch)) => compare(&http, commit, branch).await?,
            _ => None,
        };
        let release = latest_release(&http).await?;
        Ok::<_, reqwest::Error>((newer, release))
    }
    .await;
    crate::metrics::task("update_check", looked.is_ok());
    let Ok(mut s) = state().write() else { return };
    s.checked_at = Some(Utc::now());
    match looked {
        Ok((newer, release)) => {
            if let Some(n) = &newer {
                tracing::info!("a newer Rollcall is out: {} changes", n.changes);
            }
            s.newer = newer;
            s.release_newer = release
                .as_ref()
                .is_some_and(|r| is_newer(&r.version, VERSION));
            s.latest_release = release;
            s.error = None;
        }
        Err(e) => {
            tracing::debug!("update check failed: {e}");
            s.error = Some("GitHub couldn't be reached. Rollcall tries again later.".into());
        }
    }
}

#[derive(Deserialize)]
struct Compare {
    status: String,
    ahead_by: u32,
    html_url: String,
    #[serde(default)]
    commits: Vec<CompareCommit>,
}

#[derive(Deserialize)]
struct CompareCommit {
    sha: String,
    commit: CommitInfo,
}

#[derive(Deserialize)]
struct CommitInfo {
    committer: Option<Person>,
}

#[derive(Deserialize)]
struct Person {
    date: Option<DateTime<Utc>>,
}

async fn compare(
    http: &reqwest::Client,
    commit: &str,
    branch: &str,
) -> Result<Option<Newer>, reqwest::Error> {
    let tag = tag(branch).unwrap_or("latest");
    let compare: Compare = http
        .get(format!(
            "https://api.github.com/repos/{REPO}/compare/{commit}...{tag}"
        ))
        .header("Accept", "application/vnd.github+json")
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(newer(compare))
}

/// A newer build, if the tag is ahead of this one.
fn newer(c: Compare) -> Option<Newer> {
    if c.ahead_by == 0 || !matches!(c.status.as_str(), "ahead" | "diverged") {
        return None;
    }
    let last = c.commits.last()?;
    Some(Newer {
        commit: short(&last.sha),
        changes: c.ahead_by,
        published_at: last.commit.committer.as_ref().and_then(|p| p.date),
        url: c.html_url,
    })
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    draft: bool,
    published_at: Option<DateTime<Utc>>,
}

/// The newest versioned release (`v1.2.3`), prereleases included: every
/// release before 1.0 is one. The rolling `latest` and `develop-build`
/// releases aren't versions.
async fn latest_release(http: &reqwest::Client) -> Result<Option<Release>, reqwest::Error> {
    let list: Vec<GhRelease> = http
        .get(format!(
            "https://api.github.com/repos/{REPO}/releases?per_page=20"
        ))
        .header("Accept", "application/vnd.github+json")
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(pick_release(list))
}

fn pick_release(list: Vec<GhRelease>) -> Option<Release> {
    list.into_iter()
        .filter(|r| !r.draft)
        .filter_map(|r| {
            let version = r.tag_name.strip_prefix('v')?.to_string();
            parts(&version).map(|_| Release {
                version,
                published_at: r.published_at,
                url: r.html_url,
            })
        })
        .max_by(|a, b| parts(&a.version).cmp(&parts(&b.version)))
}

/// `1.2.3` as numbers; None for anything else.
fn parts(version: &str) -> Option<(u64, u64, u64)> {
    let core = version.split(['-', '+']).next()?;
    let mut it = core.split('.').map(|p| p.parse::<u64>().ok());
    let v = (it.next()??, it.next()??, it.next()??);
    it.next().is_none().then_some(v)
}

/// Whether `candidate` is a higher version than `current`.
fn is_newer(candidate: &str, current: &str) -> bool {
    match (parts(candidate), parts(current)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compare(status: &str, ahead_by: u32) -> Compare {
        serde_json::from_value(serde_json::json!({
            "status": status,
            "ahead_by": ahead_by,
            "html_url": "https://github.com/tronyx/rollcall/compare/abc...latest",
            "commits": [{
                "sha": "0123456789abcdef",
                "commit": { "committer": { "date": "2026-11-30T12:00:00Z" } }
            }]
        }))
        .unwrap()
    }

    #[test]
    fn newer_only_when_ahead() {
        let n = newer(compare("ahead", 3)).unwrap();
        assert_eq!(n.commit, "0123456");
        assert_eq!(n.changes, 3);
        assert!(n.published_at.is_some());
        assert!(newer(compare("identical", 0)).is_none());
        assert!(newer(compare("behind", 0)).is_none());
    }

    #[test]
    fn only_release_branches_have_a_tag() {
        assert_eq!(tag("main"), Some("latest"));
        assert_eq!(tag("develop"), Some("develop-build"));
        assert_eq!(tag("77/merge"), None);
    }

    #[test]
    fn versions_compare_by_number() {
        assert!(is_newer("0.10.0", "0.9.3"));
        assert!(is_newer("1.0.0", "0.2.0"));
        assert!(!is_newer("0.2.0", "0.2.0"));
        assert!(!is_newer("0.1.1", "0.2.0"));
        assert!(!is_newer("latest", "0.2.0"));
        assert_eq!(parts("0.2.0-beta.1"), Some((0, 2, 0)));
        assert_eq!(parts("0.2"), None);
    }

    #[test]
    fn the_newest_versioned_release_is_picked() {
        let list: Vec<GhRelease> = serde_json::from_value(serde_json::json!([
            { "tag_name": "latest", "html_url": "u0", "published_at": "2026-12-06T13:00:00Z" },
            { "tag_name": "v0.10.0", "html_url": "u3", "draft": true },
            { "tag_name": "v0.2.0", "html_url": "u2", "published_at": "2026-12-06T12:00:00Z" },
            { "tag_name": "develop-build", "html_url": "u1" },
            { "tag_name": "v0.1.1", "html_url": "u1" }
        ]))
        .unwrap();
        let r = pick_release(list).unwrap();
        assert_eq!((r.version.as_str(), r.url.as_str()), ("0.2.0", "u2"));
        assert!(r.published_at.is_some());
    }
}
