//! Where Rollcall is: its service writes that to a file every user can read,
//! and everything else is asked of Rollcall itself.

use serde::Deserialize;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::Path;
use std::time::Duration;

/// `%ProgramData%\Rollcall\public\status.json` (`backend/src/status_file.rs`).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Place {
    port: u16,
    base_path: String,
    /// Whether other devices can open it.
    pub network: bool,
}

/// More than an answer or the file ever has.
const MOST: u64 = 64 * 1024;
const WAIT: Duration = Duration::from_secs(3);

impl Place {
    /// None when there is no such file, or it says nothing sensible.
    pub fn read(file: &Path) -> Option<Place> {
        let mut text = Vec::new();
        let file = std::fs::File::open(file).ok()?;
        file.take(MOST).read_to_end(&mut text).ok()?;
        let place: Place = serde_json::from_slice(&text).ok()?;
        // It goes into an address that is opened.
        let plain = |c: char| c.is_ascii_alphanumeric() || "/-._~".contains(c);
        let path = &place.base_path;
        ((path.is_empty() || path.starts_with('/')) && path.chars().all(plain)).then_some(place)
    }

    /// The address of one of its pages on this PC, such as `/settings#phone`.
    pub fn page(&self, page: &str) -> String {
        format!("http://127.0.0.1:{}{}{page}", self.port, self.base_path)
    }

    /// Whether there is no account yet. None when Rollcall doesn't say.
    pub fn needs_an_account(&self) -> Option<bool> {
        let at = SocketAddr::from((Ipv4Addr::LOCALHOST, self.port));
        let mut stream = TcpStream::connect_timeout(&at, WAIT).ok()?;
        stream.set_read_timeout(Some(WAIT)).ok()?;
        stream.set_write_timeout(Some(WAIT)).ok()?;
        // In one piece: written straight to the stream it goes out in bits.
        let ask = format!(
            "GET {}/api/auth/status HTTP/1.0\r\nHost: {at}\r\nConnection: close\r\n\r\n",
            self.base_path
        );
        stream.write_all(ask.as_bytes()).ok()?;
        let mut answer = Vec::new();
        stream.take(MOST).read_to_end(&mut answer).ok()?;
        needs_an_account(&String::from_utf8_lossy(&answer))
    }
}

fn needs_an_account(answer: &str) -> Option<bool> {
    let (head, body) = answer.split_once("\r\n\r\n")?;
    let ok = head.split_whitespace().nth(1) == Some("200");
    let body: serde_json::Value = serde_json::from_str(body).ok()?;
    body.get("setup_needed")?.as_bool().filter(|_| ok)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_says_where() {
        let file = std::env::temp_dir().join(format!("rollcall-place-{}", std::process::id()));
        let read = |text: &str| {
            std::fs::write(&file, text).unwrap();
            Place::read(&file)
        };
        let place = read(r#"{"port":8081,"base_path":"/rollcall","network":true}"#).unwrap();
        assert!(place.network);
        assert_eq!(
            place.page("/settings#phone"),
            "http://127.0.0.1:8081/rollcall/settings#phone"
        );
        for bad in [
            "",
            "{}",
            r#"{"port":8081,"base_path":"@example.com","network":true}"#,
            r#"{"port":8081,"base_path":"/a b","network":true}"#,
        ] {
            assert_eq!(read(bad), None, "{bad}");
        }
        std::fs::remove_file(&file).unwrap();
        assert_eq!(Place::read(&file), None);
    }

    #[test]
    fn whether_there_is_an_account() {
        let answer = |status: &str, body: &str| {
            needs_an_account(&format!("HTTP/1.0 {status}\r\nA: b\r\n\r\n{body}"))
        };
        assert_eq!(answer("200 OK", r#"{"setup_needed":true}"#), Some(true));
        assert_eq!(answer("200 OK", r#"{"setup_needed":false}"#), Some(false));
        assert_eq!(answer("500 No", r#"{"setup_needed":true}"#), None);
        assert_eq!(answer("200 OK", "<html>"), None);
    }

    #[test]
    fn it_asks_rollcall() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let place = Place {
            port: server.local_addr().unwrap().port(),
            base_path: "/r".into(),
            network: false,
        };
        let asked = std::thread::spawn(move || {
            let (mut stream, _) = server.accept().unwrap();
            let mut got = [0; 1024];
            let n = stream.read(&mut got).unwrap();
            stream
                .write_all(b"HTTP/1.0 200 OK\r\n\r\n{\"setup_needed\":true}")
                .unwrap();
            String::from_utf8_lossy(&got[..n]).into_owned()
        });
        assert_eq!(place.needs_an_account(), Some(true));
        assert!(asked.join().unwrap().starts_with("GET /r/api/auth/status "));
    }
}
