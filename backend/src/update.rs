//! Tells admins when a newer Rollcall is out.
//!
//! Rollcall has no version numbers: `main` is the release and `develop` the
//! preview, and CI moves a tag (`latest`, `develop-build`) to each tested
//! build. A build made by CI knows its commit and branch, and once a day the
//! server asks GitHub how many commits that tag is ahead of it.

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

const REPO: &str = "tronyx/rollcall";
/// How often to look.
const EVERY: Duration = Duration::from_secs(24 * 60 * 60);
/// The first look waits a little, so a restart loop doesn't hammer GitHub.
const FIRST: Duration = Duration::from_secs(60);

/// What an admin sees about updates.
#[derive(Debug, Clone, Default, Serialize, utoipa::ToSchema)]
pub struct UpdateStatus {
    /// This build's commit, shortened; None for a build made by hand.
    pub commit: Option<String>,
    /// `main` (releases) or `develop` (previews).
    pub channel: Option<String>,
    /// False when the check is off (`UPDATE_CHECK=false`) or this build
    /// doesn't know where it came from.
    pub checking: bool,
    pub checked_at: Option<DateTime<Utc>>,
    /// Set when a newer build is out.
    pub newer: Option<Newer>,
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

fn state() -> &'static RwLock<UpdateStatus> {
    static STATE: OnceLock<RwLock<UpdateStatus>> = OnceLock::new();
    STATE.get_or_init(|| RwLock::new(UpdateStatus::default()))
}

/// The tag CI moves to each tested build of a branch.
fn tag(branch: &str) -> Option<&'static str> {
    match branch {
        "main" => Some("latest"),
        "develop" => Some("develop-build"),
        _ => None,
    }
}

fn short(sha: &str) -> String {
    sha.chars().take(7).collect()
}

/// What's known now.
pub fn status() -> UpdateStatus {
    state().read().map(|s| s.clone()).unwrap_or_default()
}

/// Starts the daily check, unless it's off or this build can't tell. It
/// stops when the server shuts down.
pub fn spawn(enabled: bool, events: &crate::events::Events) {
    let channel = branch().filter(|b| tag(b).is_some());
    {
        let mut s = state().write().expect("update state");
        s.commit = commit().map(short);
        s.channel = channel.map(str::to_string);
        s.checking = enabled && commit().is_some() && channel.is_some();
    }
    let (Some(commit), Some(branch), true) = (commit(), channel, enabled) else {
        return;
    };
    events.spawn(async move {
        let http = match reqwest::Client::builder()
            .user_agent(concat!("Rollcall/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(30))
            .build()
        {
            Ok(c) => c,
            Err(e) => {
                tracing::warn!("update check off: {e}");
                return;
            }
        };
        tokio::time::sleep(FIRST).await;
        loop {
            let checked = check(&http, commit, branch).await;
            crate::metrics::task("update_check", checked.is_ok());
            match checked {
                Ok(newer) => {
                    if let Some(n) = &newer {
                        tracing::info!("a newer Rollcall is out: {} changes", n.changes);
                    }
                    if let Ok(mut s) = state().write() {
                        s.newer = newer;
                        s.checked_at = Some(Utc::now());
                    }
                }
                Err(e) => tracing::debug!("update check failed: {e}"),
            }
            tokio::time::sleep(EVERY).await;
        }
    });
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

async fn check(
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
}
