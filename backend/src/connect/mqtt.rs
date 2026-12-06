//! Just enough MQTT 3.1.1 to follow a printer: connect with a username and
//! password, subscribe, publish, ping, and read what the broker sends.

use std::io;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// The biggest packet accepted. A printer's full status report is tens of
/// kilobytes.
const MAX_PACKET: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub enum Packet {
    ConnAck {
        code: u8,
    },
    Publish {
        topic: String,
        payload: Vec<u8>,
    },
    SubAck,
    PingResp,
    /// Anything else, which a follower can ignore.
    Other(u8),
}

/// What the broker publishes for a client that goes away without saying
/// so: its last will.
#[derive(Debug, Clone, Copy)]
pub struct Will<'a> {
    pub topic: &'a str,
    pub payload: &'a [u8],
    pub retain: bool,
}

pub struct Client<S> {
    stream: S,
    buf: Vec<u8>,
    next_id: u16,
}

fn bad(msg: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg.into())
}

fn put_str(out: &mut Vec<u8>, s: &[u8]) {
    out.extend_from_slice(&(s.len() as u16).to_be_bytes());
    out.extend_from_slice(s);
}

fn packet(kind: u8, body: &[u8]) -> Vec<u8> {
    let mut out = vec![kind];
    let mut len = body.len();
    loop {
        let mut byte = (len % 128) as u8;
        len /= 128;
        if len > 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if len == 0 {
            break;
        }
    }
    out.extend_from_slice(body);
    out
}

/// One whole packet from the front of `buf`: its kind byte, its body, and
/// how many bytes it took. None until it has all arrived.
fn split(buf: &[u8]) -> io::Result<Option<(u8, &[u8], usize)>> {
    if buf.is_empty() {
        return Ok(None);
    }
    let (mut len, mut mult, mut i) = (0usize, 1usize, 1usize);
    loop {
        let Some(&b) = buf.get(i) else {
            return Ok(None);
        };
        len += (b & 0x7f) as usize * mult;
        i += 1;
        if b & 0x80 == 0 {
            break;
        }
        mult *= 128;
        if i > 4 {
            return Err(bad("MQTT length is too long"));
        }
    }
    if len > MAX_PACKET {
        return Err(bad("MQTT packet is too big"));
    }
    if buf.len() < i + len {
        return Ok(None);
    }
    Ok(Some((buf[0], &buf[i..i + len], i + len)))
}

fn decode(kind: u8, body: &[u8]) -> io::Result<(Packet, Option<u16>)> {
    Ok(match kind >> 4 {
        2 => (
            Packet::ConnAck {
                code: *body.get(1).ok_or_else(|| bad("short CONNACK"))?,
            },
            None,
        ),
        3 => {
            let qos = (kind >> 1) & 3;
            let n = u16::from_be_bytes([
                *body.first().ok_or_else(|| bad("short PUBLISH"))?,
                *body.get(1).ok_or_else(|| bad("short PUBLISH"))?,
            ]) as usize;
            let topic = body.get(2..2 + n).ok_or_else(|| bad("short PUBLISH"))?;
            let mut at = 2 + n;
            let mut ack = None;
            if qos > 0 {
                let id = body.get(at..at + 2).ok_or_else(|| bad("short PUBLISH"))?;
                ack = Some(u16::from_be_bytes([id[0], id[1]]));
                at += 2;
            }
            (
                Packet::Publish {
                    topic: String::from_utf8_lossy(topic).into_owned(),
                    payload: body[at..].to_vec(),
                },
                ack,
            )
        }
        9 => (Packet::SubAck, None),
        13 => (Packet::PingResp, None),
        k => (Packet::Other(k), None),
    })
}

impl<S: AsyncRead + AsyncWrite + Unpin> Client<S> {
    /// Sends CONNECT and waits for the broker's answer.
    pub async fn connect(
        stream: S,
        client_id: &str,
        username: &str,
        password: &str,
        keep_alive_secs: u16,
    ) -> io::Result<Self> {
        Self::connect_with_will(stream, client_id, username, password, keep_alive_secs, None).await
    }

    /// `connect`, leaving a last will with the broker.
    pub async fn connect_with_will(
        stream: S,
        client_id: &str,
        username: &str,
        password: &str,
        keep_alive_secs: u16,
        will: Option<Will<'_>>,
    ) -> io::Result<Self> {
        let mut c = Self {
            stream,
            buf: Vec::with_capacity(16 * 1024),
            next_id: 1,
        };
        let mut body = Vec::new();
        put_str(&mut body, b"MQTT");
        body.push(4); // 3.1.1
        // Username and password when given (a broker may take neither), clean session.
        let mut flags = 0x02;
        if !username.is_empty() {
            flags |= 0x80;
            if !password.is_empty() {
                flags |= 0x40;
            }
        }
        if let Some(w) = &will {
            // A will at QoS 0, kept by the broker when it says so.
            flags |= 0x04;
            if w.retain {
                flags |= 0x20;
            }
        }
        body.push(flags);
        body.extend_from_slice(&keep_alive_secs.to_be_bytes());
        put_str(&mut body, client_id.as_bytes());
        if let Some(w) = &will {
            put_str(&mut body, w.topic.as_bytes());
            put_str(&mut body, w.payload);
        }
        if !username.is_empty() {
            put_str(&mut body, username.as_bytes());
            if !password.is_empty() {
                put_str(&mut body, password.as_bytes());
            }
        }
        c.send(&packet(0x10, &body)).await?;
        match c.next().await? {
            Packet::ConnAck { code: 0 } => Ok(c),
            Packet::ConnAck { code: 4 | 5 } => Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "the printer refused the access code",
            )),
            Packet::ConnAck { code } => {
                Err(bad(format!("the printer refused to connect ({code})")))
            }
            other => Err(bad(format!("expected CONNACK, got {other:?}"))),
        }
    }

    async fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.stream.write_all(bytes).await?;
        self.stream.flush().await
    }

    pub async fn subscribe(&mut self, topic: &str) -> io::Result<()> {
        let id = self.take_id();
        let mut body = id.to_be_bytes().to_vec();
        put_str(&mut body, topic.as_bytes());
        body.push(0); // QoS 0
        self.send(&packet(0x82, &body)).await
    }

    /// Publishes at QoS 0.
    pub async fn publish(&mut self, topic: &str, payload: &[u8]) -> io::Result<()> {
        let mut body = Vec::with_capacity(topic.len() + payload.len() + 2);
        put_str(&mut body, topic.as_bytes());
        body.extend_from_slice(payload);
        self.send(&packet(0x30, &body)).await
    }

    /// Publishes at QoS 0 with the retain flag, so the broker keeps the
    /// last one for whoever subscribes later. An empty payload clears it.
    pub async fn publish_retained(&mut self, topic: &str, payload: &[u8]) -> io::Result<()> {
        let mut body = Vec::with_capacity(topic.len() + payload.len() + 2);
        put_str(&mut body, topic.as_bytes());
        body.extend_from_slice(payload);
        self.send(&packet(0x31, &body)).await
    }

    pub async fn ping(&mut self) -> io::Result<()> {
        self.send(&[0xc0, 0]).await
    }

    /// Says goodbye, so the broker doesn't publish the will.
    pub async fn disconnect(&mut self) -> io::Result<()> {
        self.send(&[0xe0, 0]).await
    }

    fn take_id(&mut self) -> u16 {
        let id = self.next_id;
        self.next_id = self.next_id.checked_add(1).unwrap_or(1);
        id
    }

    /// The next packet from the broker. Safe to cancel, as in `select!`:
    /// a part-read packet stays in the buffer.
    pub async fn next(&mut self) -> io::Result<Packet> {
        loop {
            if let Some((kind, body, used)) = split(&self.buf)? {
                let (pkt, ack) = decode(kind, body)?;
                self.buf.drain(..used);
                if let Some(id) = ack {
                    let mut puback = vec![0x40, 2];
                    puback.extend_from_slice(&id.to_be_bytes());
                    self.send(&puback).await?;
                }
                return Ok(pkt);
            }
            let mut chunk = [0u8; 16 * 1024];
            let n = self.stream.read(&mut chunk).await?;
            if n == 0 {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "the printer closed the connection",
                ));
            }
            self.buf.extend_from_slice(&chunk[..n]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::duplex;

    #[test]
    fn lengths() {
        assert_eq!(packet(0xc0, &[]), vec![0xc0, 0]);
        let big = packet(0x30, &vec![0; 321]);
        assert_eq!(&big[..3], &[0x30, 0xc1, 0x02]);
        assert_eq!(split(&big).unwrap().unwrap().2, big.len());
        assert!(split(&big[..100]).unwrap().is_none());
    }

    #[tokio::test]
    async fn leaves_a_will() {
        let (client, mut broker) = duplex(64 * 1024);
        let server = tokio::spawn(async move {
            let mut buf = [0u8; 1024];
            let n = broker.read(&mut buf).await.unwrap();
            let (kind, body, _) = split(&buf[..n]).unwrap().unwrap();
            assert_eq!(kind, 0x10);
            // Protocol name and level, then the flags: username, password,
            // will retain, will, clean session.
            assert_eq!(body[7], 0x80 | 0x40 | 0x20 | 0x04 | 0x02);
            // Client id, then the will's topic and payload, then the sign-in.
            let rest = &body[10..];
            let mut fields = Vec::new();
            let mut i = 0;
            while i < rest.len() {
                let n = u16::from_be_bytes([rest[i], rest[i + 1]]) as usize;
                fields.push(String::from_utf8_lossy(&rest[i + 2..i + 2 + n]).into_owned());
                i += 2 + n;
            }
            assert_eq!(fields, ["id", "rollcall/status", "offline", "user", "pass"]);
            broker.write_all(&[0x20, 2, 0, 0]).await.unwrap();
            let n = broker.read(&mut buf).await.unwrap();
            assert_eq!(&buf[..n], &[0xe0, 0]);
        });
        let will = Will {
            topic: "rollcall/status",
            payload: b"offline",
            retain: true,
        };
        let mut c = Client::connect_with_will(client, "id", "user", "pass", 30, Some(will))
            .await
            .unwrap();
        c.disconnect().await.unwrap();
        server.await.unwrap();
    }

    #[tokio::test]
    async fn talks_to_a_broker() {
        let (client, mut broker) = duplex(64 * 1024);
        let server = tokio::spawn(async move {
            let mut buf = [0u8; 1024];
            let n = broker.read(&mut buf).await.unwrap();
            let (kind, body, _) = split(&buf[..n]).unwrap().unwrap();
            assert_eq!(kind, 0x10);
            assert!(body.windows(4).any(|w| w == b"bblp"));
            broker.write_all(&[0x20, 2, 0, 0]).await.unwrap();
            let n = broker.read(&mut buf).await.unwrap();
            assert_eq!(buf[0], 0x82);
            assert!(buf[..n].windows(13).any(|w| w == b"device/report"));
            // A QoS 1 publish, sent in two pieces.
            let mut body = Vec::new();
            put_str(&mut body, b"device/report");
            body.extend_from_slice(&7u16.to_be_bytes());
            body.extend_from_slice(br#"{"print":{}}"#);
            let p = packet(0x32, &body);
            broker.write_all(&p[..5]).await.unwrap();
            tokio::task::yield_now().await;
            broker.write_all(&p[5..]).await.unwrap();
            let n = broker.read(&mut buf).await.unwrap();
            assert_eq!(&buf[..n], &[0x40, 2, 0, 7]);
        });
        let mut c = Client::connect(client, "rollcall", "bblp", "code", 30)
            .await
            .unwrap();
        c.subscribe("device/report").await.unwrap();
        assert_eq!(
            c.next().await.unwrap(),
            Packet::Publish {
                topic: "device/report".into(),
                payload: br#"{"print":{}}"#.to_vec()
            }
        );
        server.await.unwrap();
    }
}
