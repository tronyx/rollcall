//! A small WebSocket client (RFC 6455) for a printer's local API: text
//! messages over a plain connection, which is all Moonraker's `/websocket`
//! needs. Like the MQTT and FTPS clients next to it, it's written here so
//! the connection goes through a `Dial` and nothing is read unbounded.

use super::dial::Dial;
use crate::tunnel::mux::BoxIo;
use std::io;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    time::{Duration, timeout},
};

/// The longest message taken: a status or a history entry is a few
/// kilobytes.
const MAX_MESSAGE_BYTES: usize = 8 * 1024 * 1024;
/// The most of the server's answer to the opening request that's read.
const MAX_HANDSHAKE_BYTES: usize = 16 * 1024;
const GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

/// Why a socket didn't open.
#[derive(Debug)]
pub enum OpenError {
    /// The server answered, but not by opening a WebSocket: its status.
    Refused(u16),
    Io(io::Error),
}

impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused(status) => write!(f, "the server answered {status}"),
            Self::Io(e) => write!(f, "{e}"),
        }
    }
}

impl From<io::Error> for OpenError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

fn random<const N: usize>() -> [u8; N] {
    use rand_core::RngCore;
    let mut bytes = [0u8; N];
    rand_core::OsRng.fill_bytes(&mut bytes);
    bytes
}

/// What the server must answer for the key sent. Public for the tests'
/// simulated Moonraker.
#[doc(hidden)]
pub fn accept_for(key: &str) -> String {
    let digest = ring::digest::digest(
        &ring::digest::SHA1_FOR_LEGACY_USE_ONLY,
        format!("{key}{GUID}").as_bytes(),
    );
    crate::web::base64(digest.as_ref())
}

/// An open WebSocket.
pub struct Socket {
    stream: BoxIo,
    /// What's been read and not used yet.
    buf: Vec<u8>,
    /// A message that's arriving in pieces.
    partial: Vec<u8>,
}

/// What came from the server.
#[derive(Debug, PartialEq, Eq)]
pub enum Incoming {
    Text(String),
    /// The answer to a ping: the server is there, with nothing to say.
    Pong,
}

/// One frame from the server.
struct Frame {
    fin: bool,
    opcode: u8,
    payload: Vec<u8>,
}

impl Socket {
    /// Opens `ws://host:port{path}`, connecting the way `dial` says.
    pub async fn open(dial: &Dial, host: &str, port: u16, path: &str) -> Result<Self, OpenError> {
        let bad =
            |m: &str| OpenError::Io(io::Error::new(io::ErrorKind::InvalidData, m.to_string()));
        let mut stream = timeout(Duration::from_secs(10), dial.tcp(host, port))
            .await
            .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "no answer"))?
            .map_err(io::Error::from)?;
        let key = crate::web::base64(&random::<16>());
        let request = format!(
            "GET {path} HTTP/1.1\r\nHost: {host}:{port}\r\nUpgrade: websocket\r\n\
             Connection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\
             User-Agent: Rollcall/{}\r\n\r\n",
            env!("CARGO_PKG_VERSION")
        );
        stream.write_all(request.as_bytes()).await?;
        let mut buf = Vec::new();
        let end = timeout(Duration::from_secs(10), async {
            loop {
                if let Some(at) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    return Ok(at + 4);
                }
                if buf.len() > MAX_HANDSHAKE_BYTES {
                    return Err(bad("the server's answer is too long"));
                }
                let mut chunk = [0u8; 2048];
                let n = stream.read(&mut chunk).await?;
                if n == 0 {
                    return Err(bad("the server closed the connection"));
                }
                buf.extend_from_slice(&chunk[..n]);
            }
        })
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "no answer"))??;
        let head = String::from_utf8_lossy(&buf[..end]).into_owned();
        let mut lines = head.split("\r\n");
        let status: u16 = lines
            .next()
            .and_then(|l| l.split(' ').nth(1))
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| bad("not an HTTP answer"))?;
        if status != 101 {
            return Err(OpenError::Refused(status));
        }
        let accepted = lines.any(|l| {
            l.split_once(':').is_some_and(|(k, v)| {
                k.trim().eq_ignore_ascii_case("sec-websocket-accept")
                    && v.trim() == accept_for(&key)
            })
        });
        if !accepted {
            return Err(bad("the server didn't accept the WebSocket key"));
        }
        Ok(Self {
            stream,
            buf: buf[end..].to_vec(),
            partial: Vec::new(),
        })
    }

    async fn send(&mut self, opcode: u8, payload: &[u8]) -> io::Result<()> {
        let mut frame = Vec::with_capacity(payload.len() + 14);
        frame.push(0x80 | opcode);
        // A client's frames are masked.
        match payload.len() {
            n if n < 126 => frame.push(0x80 | n as u8),
            n if n <= u16::MAX as usize => {
                frame.push(0x80 | 126);
                frame.extend_from_slice(&(n as u16).to_be_bytes());
            }
            n => {
                frame.push(0x80 | 127);
                frame.extend_from_slice(&(n as u64).to_be_bytes());
            }
        }
        let mask = random::<4>();
        frame.extend_from_slice(&mask);
        frame.extend(payload.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
        self.stream.write_all(&frame).await
    }

    pub async fn send_text(&mut self, text: &str) -> io::Result<()> {
        self.send(0x1, text.as_bytes()).await
    }

    /// Asks the server whether it's still there; it answers by itself.
    pub async fn ping(&mut self) -> io::Result<()> {
        self.send(0x9, b"rollcall").await
    }

    /// A whole frame from what's been read, if one is there.
    fn frame(&mut self) -> io::Result<Option<Frame>> {
        let b = &self.buf;
        if b.len() < 2 {
            return Ok(None);
        }
        let (fin, opcode) = (b[0] & 0x80 != 0, b[0] & 0x0F);
        let masked = b[1] & 0x80 != 0;
        let (len, mut at) = match b[1] & 0x7F {
            126 => {
                if b.len() < 4 {
                    return Ok(None);
                }
                (u64::from(u16::from_be_bytes([b[2], b[3]])), 4)
            }
            127 => {
                if b.len() < 10 {
                    return Ok(None);
                }
                let mut n = [0u8; 8];
                n.copy_from_slice(&b[2..10]);
                (u64::from_be_bytes(n), 10)
            }
            n => (u64::from(n), 2),
        };
        if len > MAX_MESSAGE_BYTES as u64 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "the message is too large to read",
            ));
        }
        let len = len as usize;
        let mask = if masked {
            if b.len() < at + 4 {
                return Ok(None);
            }
            at += 4;
            Some([b[at - 4], b[at - 3], b[at - 2], b[at - 1]])
        } else {
            None
        };
        if b.len() < at + len {
            return Ok(None);
        }
        let mut payload = b[at..at + len].to_vec();
        if let Some(mask) = mask {
            for (i, byte) in payload.iter_mut().enumerate() {
                *byte ^= mask[i % 4];
            }
        }
        self.buf.drain(..at + len);
        Ok(Some(Frame {
            fin,
            opcode,
            payload,
        }))
    }

    /// The next message. Pings are answered on the way. Dropping this
    /// while it waits loses nothing: what was read stays for the next call.
    pub async fn next(&mut self) -> io::Result<Incoming> {
        loop {
            while let Some(frame) = self.frame()? {
                match frame.opcode {
                    // A text or binary message, or more of one.
                    0x0..=0x2 => {
                        if self.partial.len() + frame.payload.len() > MAX_MESSAGE_BYTES {
                            return Err(io::Error::new(
                                io::ErrorKind::InvalidData,
                                "the message is too large to read",
                            ));
                        }
                        self.partial.extend_from_slice(&frame.payload);
                        if frame.fin {
                            let whole = std::mem::take(&mut self.partial);
                            return Ok(Incoming::Text(
                                String::from_utf8_lossy(&whole).into_owned(),
                            ));
                        }
                    }
                    0x8 => {
                        return Err(io::Error::new(
                            io::ErrorKind::ConnectionAborted,
                            "the server closed the WebSocket",
                        ));
                    }
                    0x9 => self.send(0xA, &frame.payload).await?,
                    0xA => return Ok(Incoming::Pong),
                    // Something newer than this client.
                    _ => {}
                }
            }
            let mut chunk = [0u8; 8192];
            let n = self.stream.read(&mut chunk).await?;
            if n == 0 {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "the server closed the connection",
                ));
            }
            self.buf.extend_from_slice(&chunk[..n]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::Reach;

    #[test]
    fn the_accept_key_matches_the_standard() {
        // The example in RFC 6455.
        assert_eq!(
            accept_for("dGhlIHNhbXBsZSBub25jZQ=="),
            "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
        );
    }

    /// A server that speaks just enough WebSocket: it accepts, sends a
    /// short message, one in two pieces around a ping, and a long one, then
    /// echoes what it's sent.
    async fn server() -> u16 {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut s, _) = listener.accept().await.unwrap();
            let mut head = Vec::new();
            while !head.ends_with(b"\r\n\r\n") {
                let mut b = [0u8; 1];
                s.read_exact(&mut b).await.unwrap();
                head.push(b[0]);
            }
            let head = String::from_utf8(head).unwrap();
            let key = head
                .lines()
                .find_map(|l| l.strip_prefix("Sec-WebSocket-Key: "))
                .unwrap()
                .trim();
            let answer = format!(
                "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n\
                 Connection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n",
                accept_for(key)
            );
            s.write_all(answer.as_bytes()).await.unwrap();
            s.write_all(&[0x81, 2, b'h', b'i']).await.unwrap();
            // "ab" then a ping, then "cd" ends the message.
            s.write_all(&[0x01, 2, b'a', b'b', 0x89, 1, b'?', 0x80, 2, b'c', b'd'])
                .await
                .unwrap();
            let long = vec![b'x'; 70_000];
            let mut frame = vec![0x81, 127];
            frame.extend_from_slice(&(long.len() as u64).to_be_bytes());
            frame.extend_from_slice(&long);
            s.write_all(&frame).await.unwrap();
            // The pong, then a masked text frame, sent back as it was.
            loop {
                let mut h = [0u8; 2];
                if s.read_exact(&mut h).await.is_err() {
                    return;
                }
                assert!(h[1] & 0x80 != 0, "a client's frames are masked");
                let len = (h[1] & 0x7F) as usize;
                let mut mask = [0u8; 4];
                s.read_exact(&mut mask).await.unwrap();
                let mut payload = vec![0u8; len];
                s.read_exact(&mut payload).await.unwrap();
                for (i, b) in payload.iter_mut().enumerate() {
                    *b ^= mask[i % 4];
                }
                if h[0] & 0x0F == 0x1 {
                    let mut out = vec![0x81, len as u8];
                    out.extend_from_slice(&payload);
                    s.write_all(&out).await.unwrap();
                }
            }
        });
        port
    }

    #[tokio::test]
    async fn messages_come_whole_and_pings_are_answered() {
        let port = server().await;
        let mut ws = Socket::open(&Reach::Anywhere.into(), "127.0.0.1", port, "/websocket")
            .await
            .unwrap();
        let text = |s: &str| Incoming::Text(s.to_string());
        assert_eq!(ws.next().await.unwrap(), text("hi"));
        assert_eq!(ws.next().await.unwrap(), text("abcd"));
        assert!(matches!(ws.next().await.unwrap(), Incoming::Text(t) if t.len() == 70_000));
        ws.send_text("{\"id\":1}").await.unwrap();
        assert_eq!(ws.next().await.unwrap(), text("{\"id\":1}"));
        // Waiting that's given up on loses nothing.
        assert!(timeout(Duration::from_millis(50), ws.next()).await.is_err());
        ws.send_text("again").await.unwrap();
        assert_eq!(ws.next().await.unwrap(), text("again"));
    }

    #[tokio::test]
    async fn a_server_that_is_not_a_websocket_is_told_apart() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut s, _) = listener.accept().await.unwrap();
            let mut b = [0u8; 1024];
            let _ = s.read(&mut b).await;
            s.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n")
                .await
                .unwrap();
        });
        let e = Socket::open(&Reach::Anywhere.into(), "127.0.0.1", port, "/websocket").await;
        assert!(matches!(e, Err(OpenError::Refused(404))));
        // And never the machine Rollcall runs on, for a non-admin's printer.
        let e = Socket::open(&Reach::Network.into(), "127.0.0.1", port, "/websocket").await;
        assert!(matches!(e, Err(OpenError::Io(_))));
    }
}
