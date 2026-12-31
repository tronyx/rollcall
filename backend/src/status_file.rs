//! `STATUS_PATH`: a small file that says where Rollcall listens, for a
//! program beside it that has no other way to know, such as the icon of an
//! install on Windows. It holds nothing secret.

use serde::{Deserialize, Serialize};
use std::{io, net::SocketAddr, path::Path};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    pub port: u16,
    /// `BASE_PATH`, like `/rollcall`, or empty.
    pub base_path: String,
    /// Whether other devices can reach it, not only this computer.
    pub network: bool,
}

impl Status {
    pub fn new(listening: SocketAddr, base_path: &str) -> Status {
        Status {
            port: listening.port(),
            base_path: base_path.to_string(),
            network: !listening.ip().is_loopback(),
        }
    }

    /// Writes it whole: a reader sees the old one or this one.
    pub fn write(&self, file: &Path) -> io::Result<()> {
        let new = file.with_extension("new");
        std::fs::write(&new, serde_json::to_string(self)?)?;
        std::fs::rename(&new, file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_says_where_and_for_whom() {
        let file = std::env::temp_dir().join(format!("rollcall-{}.json", uuid::Uuid::new_v4()));
        Status::new("0.0.0.0:8080".parse().unwrap(), "")
            .write(&file)
            .unwrap();
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            r#"{"port":8080,"base_path":"","network":true}"#
        );
        // Over the one that is there.
        let mine = Status::new("127.0.0.1:8081".parse().unwrap(), "/rollcall");
        assert!(!mine.network);
        mine.write(&file).unwrap();
        let read = serde_json::from_slice::<Status>(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(read, mine);
        std::fs::remove_file(&file).unwrap();
    }
}
