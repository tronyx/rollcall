//! Records, for Settings › About, the Rust compiler and the versions of the
//! main libraries this build was made with (`ROLLCALL_RUSTC`,
//! `ROLLCALL_CRATES`). Nothing here changes how Rollcall runs.

use std::process::Command;

/// The libraries worth naming, in the order the page lists them.
const CRATES: &[&str] = &["axum", "tokio", "sqlx", "reqwest", "rustls", "utoipa"];

fn main() {
    println!("cargo:rerun-if-changed=Cargo.lock");
    println!("cargo:rerun-if-changed=build.rs");

    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".into());
    let version = Command::new(rustc)
        .arg("--version")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|v| v.trim().to_string())
        .unwrap_or_default();
    println!("cargo:rustc-env=ROLLCALL_RUSTC={version}");

    let lock = std::fs::read_to_string("Cargo.lock").unwrap_or_default();
    let found: Vec<String> = CRATES
        .iter()
        .filter_map(|name| locked(&lock, name).map(|v| format!("{name}={v}")))
        .collect();
    println!("cargo:rustc-env=ROLLCALL_CRATES={}", found.join(","));
}

/// The newest version of `name` in Cargo.lock.
fn locked(lock: &str, name: &str) -> Option<String> {
    let mut lines = lock.lines();
    let mut best: Option<Vec<u64>> = None;
    let mut text = None;
    while let Some(line) = lines.next() {
        if line.trim() != format!("name = \"{name}\"") {
            continue;
        }
        let Some(v) = lines
            .next()
            .and_then(|l| l.trim().strip_prefix("version = \""))
            .and_then(|l| l.strip_suffix('"'))
        else {
            continue;
        };
        let parts: Vec<u64> = v.split(['.', '-']).map_while(|p| p.parse().ok()).collect();
        if best.as_ref().is_none_or(|b| parts > *b) {
            best = Some(parts);
            text = Some(v.to_string());
        }
    }
    text
}
