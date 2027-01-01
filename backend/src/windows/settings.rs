//! The service's settings file: the same NAME=value lines as the settings of
//! other native installs.

use anyhow::{Context, Result};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::Path;

pub const FILE: &str = "rollcall.env";
/// The part of the data folder that every user can read.
pub const PUBLIC: &str = "public";
pub const STATUS_FILE: &str = "status.json";
pub const SETUP_CODE_FILE: &str = "setup-code.txt";
pub const LOGS: &str = "logs";

/// This computer alone, or every device that can reach it.
pub fn address(phone: bool, port: u16) -> SocketAddr {
    let ip = if phone {
        Ipv4Addr::UNSPECIFIED
    } else {
        Ipv4Addr::LOCALHOST
    };
    (ip, port).into()
}

/// What a new install's settings file says.
pub fn text(data: &Path, programs: &Path, bind: SocketAddr) -> String {
    let data = forward(data);
    // SQLite's address is a URL, where these have a meaning of their own.
    let database = data
        .replace('%', "%25")
        .replace('?', "%3F")
        .replace('#', "%23");
    let line = |name: &str, value: String| format!("{name}={}\n", quoted(&value));
    let at = |name: &str, file: &str| line(name, format!("{data}/{file}"));
    [
        "# Rollcall's settings. The installer writes this file once; an update\n\
         # leaves it as it is. The full list is in the documentation:\n\
         # https://docs.rollcallapp.dev/configuration/\n\
         #\n\
         # Restart Rollcall after a change. Write paths with / and not \\.\n\n"
            .to_string(),
        line("DATABASE_URL", format!("sqlite://{database}/rollcall.db")),
        "\n# 0.0.0.0 lets phones and other devices at home open Rollcall, and\n\
         # 127.0.0.1 only this PC. The firewall has to allow it too: this sets both:\n\
         #   rollcall service phone on\n"
            .to_string(),
        line("BIND_ADDR", bind.to_string()),
        "\n".to_string(),
        line("STATIC_DIR", format!("{}/static", forward(programs))),
        at("UPLOAD_DIR", "uploads"),
        at("BACKUP_DIR", "backups"),
        at("LIBRARY_DIR", "library"),
        at("LOG_DIR", LOGS),
        at("CATALOG_CACHE", "catalog.json.gz"),
        at("SPOOLMANDB_CACHE", "spoolmandb.json"),
        at("ROLLCALLDB_CACHE", "rollcalldb.json"),
        at("OCR_MODELS_DIR", "ocr-models"),
        at("SECRET_KEY_AUTO", "secret.key"),
        "\n# For the installer, the icon and the pages.\n".to_string(),
        line("ROLLCALL_INSTALL", "windows".into()),
        at("SETUP_CODE_PATH", SETUP_CODE_FILE),
        at("STATUS_PATH", &format!("{PUBLIC}/{STATUS_FILE}")),
    ]
    .concat()
}

/// A path with forward slashes, which Windows takes too: a backslash is an
/// escape in this file.
fn forward(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn quoted(value: &str) -> String {
    let mut out = String::from("\"");
    for c in value.chars() {
        if matches!(c, '"' | '\\' | '$') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    out
}

/// What the file says, as the server reads it.
pub fn read(file: &Path) -> Result<HashMap<String, String>> {
    dotenvy::from_path_iter(file)
        .and_then(Iterator::collect)
        .map_err(|e| rollcall::config::settings_error(file, e))
}

/// Where Rollcall listens by these settings, and its `BASE_PATH`.
pub fn listens(settings: &HashMap<String, String>) -> Result<(SocketAddr, String)> {
    let bind = settings
        .get("BIND_ADDR")
        .map_or("0.0.0.0:8080", String::as_str);
    let bind = bind.parse().with_context(|| {
        format!("BIND_ADDR in the settings is {bind}, which isn't an address and port")
    })?;
    let base = settings.get("BASE_PATH").map_or("", String::as_str);
    Ok((bind, rollcall::config::base_path(base)?))
}

/// The address this computer itself reaches it at.
pub fn local(bind: SocketAddr) -> SocketAddr {
    match bind.ip() {
        IpAddr::V4(ip) if ip.is_unspecified() => (Ipv4Addr::LOCALHOST, bind.port()).into(),
        IpAddr::V6(ip) if ip.is_unspecified() => {
            (std::net::Ipv6Addr::LOCALHOST, bind.port()).into()
        }
        _ => bind,
    }
}

/// `text` with another `BIND_ADDR`, and everything else as it was.
pub fn with_address(text: &str, bind: SocketAddr) -> String {
    let new = format!("BIND_ADDR={}", quoted(&bind.to_string()));
    let mut found = false;
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let end = &line[line.trim_end_matches(['\r', '\n']).len()..];
        let name = line.split('=').next().unwrap_or_default().trim();
        let name = name.strip_prefix("export ").unwrap_or(name).trim();
        if line.contains('=') && name == "BIND_ADDR" {
            found = true;
            out.push_str(&new);
            out.push_str(end);
        } else {
            out.push_str(line);
        }
    }
    if !found {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(&new);
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder() -> std::path::PathBuf {
        let name = format!("Rollcall 100% test's $HOME {}", uuid::Uuid::new_v4());
        let dir = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[tokio::test]
    async fn the_settings_are_read_back_as_they_were_meant() {
        let dir = folder();
        let file = dir.join(FILE);
        let programs = Path::new(r"C:\Program Files\Rollcall");
        std::fs::write(&file, text(&dir, programs, address(true, 8081))).unwrap();
        let settings = read(&file).unwrap();
        let at = |name: &str| dir.join(name).to_string_lossy().replace('\\', "/");
        for (name, value) in [
            ("BIND_ADDR", "0.0.0.0:8081".to_string()),
            ("STATIC_DIR", "C:/Program Files/Rollcall/static".to_string()),
            ("UPLOAD_DIR", at("uploads")),
            ("BACKUP_DIR", at("backups")),
            ("LIBRARY_DIR", at("library")),
            ("LOG_DIR", at("logs")),
            ("CATALOG_CACHE", at("catalog.json.gz")),
            ("SPOOLMANDB_CACHE", at("spoolmandb.json")),
            ("ROLLCALLDB_CACHE", at("rollcalldb.json")),
            ("OCR_MODELS_DIR", at("ocr-models")),
            ("SECRET_KEY_AUTO", at("secret.key")),
            ("ROLLCALL_INSTALL", "windows".to_string()),
            ("SETUP_CODE_PATH", at("setup-code.txt")),
            ("STATUS_PATH", at("public/status.json")),
        ] {
            assert_eq!(settings.get(name), Some(&value), "{name}");
        }
        assert_eq!(settings.len(), 15, "each of them is checked: {settings:?}");

        // The database is made where the address says.
        let pool = rollcall::db::connect_sized(&settings["DATABASE_URL"], None)
            .await
            .unwrap();
        assert!(dir.join("rollcall.db").exists());
        match pool {
            rollcall::db::Db::Sqlite(pool) => pool.close().await,
            _ => panic!("not SQLite"),
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn only_the_address_changes() {
        let on = address(true, 8080);
        assert_eq!(
            with_address(
                "# BIND_ADDR=no\r\nA=1\r\nBIND_ADDR=\"127.0.0.1:8080\"\r\n\r\nB='x=y'",
                on
            ),
            "# BIND_ADDR=no\r\nA=1\r\nBIND_ADDR=\"0.0.0.0:8080\"\r\n\r\nB='x=y'"
        );
        assert_eq!(with_address("A=1", on), "A=1\nBIND_ADDR=\"0.0.0.0:8080\"\n");
    }

    #[test]
    fn where_it_listens() {
        let read = |bind: &str, base: &str| {
            listens(&HashMap::from([
                ("BIND_ADDR".to_string(), bind.to_string()),
                ("BASE_PATH".to_string(), base.to_string()),
            ]))
        };
        let (bind, base) = read("0.0.0.0:8081", "rollcall/").unwrap();
        assert_eq!(local(bind), address(false, 8081));
        assert_eq!(base, "/rollcall");
        assert!(read("8080", "").is_err());
    }
}
