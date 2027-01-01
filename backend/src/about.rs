//! What **Settings › About** shows: this build, where it runs, and what it
//! is made of.

use crate::{db::Db, update};
use chrono::{DateTime, Utc};
use serde::Serialize;
use std::sync::OnceLock;

/// Where Rollcall's source, changes and documentation are.
pub const REPOSITORY: &str = "https://github.com/tronyx/rollcall";
/// The documentation site, built from docs/ (mkdocs.yml).
pub const DOCS_SITE: &str = "https://docs.rollcallapp.dev/";

/// When this process started.
static STARTED: OnceLock<DateTime<Utc>> = OnceLock::new();

/// Notes the start time; call once when the server starts.
pub fn started() {
    let _ = STARTED.set(Utc::now());
}

/// What every signed-in account sees about this Rollcall.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct About {
    /// This build's version, such as `0.2.0`.
    pub version: String,
    /// The commit it was built from, shortened; None for a build made by hand.
    pub commit: Option<String>,
    /// The commit on GitHub.
    pub commit_url: Option<String>,
    /// `release` (built from `main`), `preview` (from `develop`), or None
    /// for a build made another way.
    pub channel: Option<String>,
    /// The Docker image tags builds of this channel are published under.
    /// One image carries several, so which one was pulled can't be known.
    pub image_tags: Vec<String>,
    /// Links: the repository, the changes and the documentation.
    pub repository_url: String,
    pub changelog_url: String,
    pub docs_url: String,
    pub license: String,
    /// Whether this Rollcall is hosted (`ROLLCALL_HOSTED`). A hosted one
    /// connects only to internet addresses, to no printer itself, and
    /// doesn't look for printers, so the pages leave those out. Rollcall's
    /// own pages read this from the sign-in status (`AuthStatus.hosted`),
    /// which they have before anyone signs in; it is here for other
    /// clients of the API.
    pub hosted: bool,
    /// What it runs on and with: shown to admins only.
    pub details: Option<AboutDetails>,
}

/// The server side of About, for admins.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct AboutDetails {
    /// `docker`, `windows` (the service its installer makes) or `native`,
    /// as far as Rollcall can tell.
    pub install: String,
    /// The operating system and processor: `linux x86_64`.
    pub platform: String,
    pub started_at: Option<DateTime<Utc>>,
    /// The database: its kind and the server's own version.
    pub database: String,
    pub database_version: Option<String>,
    /// The Rust compiler and main libraries this build was made with.
    pub software: Vec<Component>,
}

/// A piece of software and its version.
#[derive(Debug, Clone, Serialize, PartialEq, utoipa::ToSchema)]
pub struct Component {
    pub name: String,
    pub version: String,
}

/// What signed-in accounts see; `admin` adds the details.
pub async fn about(pool: &Db, admin: bool) -> About {
    let commit = update::commit();
    let channel = update::branch().and_then(|b| match b {
        "main" => Some("release"),
        "develop" => Some("preview"),
        _ => None,
    });
    let image_tags = match channel {
        Some("release") => vec!["latest".to_string(), update::VERSION.to_string()],
        Some("preview") => vec!["develop".to_string()],
        _ => Vec::new(),
    };
    let details = if admin {
        Some(AboutDetails {
            install: install().into(),
            platform: format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
            started_at: STARTED.get().copied(),
            database: pool.backend().name().into(),
            database_version: crate::repo::database_version(pool).await,
            software: software(),
        })
    } else {
        None
    };
    About {
        version: update::VERSION.to_string(),
        commit: commit.map(|c| c.chars().take(7).collect()),
        commit_url: commit.map(|c| format!("{REPOSITORY}/commit/{c}")),
        channel: channel.map(str::to_string),
        image_tags,
        repository_url: REPOSITORY.into(),
        changelog_url: format!("{REPOSITORY}/blob/main/CHANGELOG.md"),
        docs_url: DOCS_SITE.into(),
        license: env!("CARGO_PKG_LICENSE").into(),
        hosted: crate::net::hosted(),
        details,
    }
}

/// Docker leaves `/.dockerenv` in every container; the image also sets
/// `ROLLCALL_INSTALL`, as the installer for Windows does in its settings.
pub fn install() -> &'static str {
    match std::env::var("ROLLCALL_INSTALL").ok().as_deref() {
        Some("docker") => "docker",
        Some("windows") => "windows",
        Some("native") => "native",
        _ if std::path::Path::new("/.dockerenv").exists() => "docker",
        _ => "native",
    }
}

/// The compiler, then the libraries, as the build script found them.
fn software() -> Vec<Component> {
    let mut list = Vec::new();
    let rustc = env!("ROLLCALL_RUSTC");
    if let Some(v) = rustc.strip_prefix("rustc ") {
        list.push(Component {
            name: "Rust".into(),
            version: v.split_whitespace().next().unwrap_or(v).into(),
        });
    }
    list.extend(crates(env!("ROLLCALL_CRATES")));
    list
}

fn crates(listed: &str) -> Vec<Component> {
    listed
        .split(',')
        .filter_map(|pair| {
            let (name, version) = pair.split_once('=')?;
            Some(Component {
                name: name.into(),
                version: version.into(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_build_names_its_compiler_and_libraries() {
        let names: Vec<String> = software().into_iter().map(|c| c.name).collect();
        assert_eq!(names.first().map(String::as_str), Some("Rust"));
        for name in ["axum", "tokio", "sqlx"] {
            assert!(names.iter().any(|n| n == name), "{names:?}");
        }
    }

    #[test]
    fn crate_lists_are_read_in_order() {
        assert_eq!(
            crates("axum=0.8.9,sqlx=0.9.1,broken"),
            vec![
                Component {
                    name: "axum".into(),
                    version: "0.8.9".into()
                },
                Component {
                    name: "sqlx".into(),
                    version: "0.9.1".into()
                },
            ]
        );
        assert!(crates("").is_empty());
    }
}
