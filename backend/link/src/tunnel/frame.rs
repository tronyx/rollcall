//! The frames of the tunnel protocol, version 1.
//!
//! One frame is one binary WebSocket message, so nothing here says how long a
//! frame is: the message does. The first byte is the frame's type; numbers
//! are big-endian; text is a two-byte length and then that many bytes of
//! UTF-8.
//!
//! | Type | Frame   | Sent by | After the type byte                              |
//! |------|---------|---------|--------------------------------------------------|
//! | 1    | Hello   | connector  | protocol `u16`, name, platform, version (texts)  |
//! | 2    | Welcome | server  | protocol `u16`                                   |
//! | 3    | List    | connector  | count `u8`, then that many entries (below)       |
//! | 4    | Open    | server  | id `u32`, port `u16`, host (text)                |
//! | 5    | Opened  | connector  | id `u32`                                         |
//! | 6    | Refused | connector  | id `u32`, code `u8` (below), reason (text)       |
//! | 7    | Data    | both    | id `u32`, then the bytes, to the end of the frame |
//! | 8    | Window  | both    | id `u32`, credit `u32`                           |
//! | 9    | Close   | both    | id `u32`                                         |
//!
//! A list entry is kind, host, name, serial, model (texts; an empty name,
//! serial or model means there is none), a port count `u8`, and that many
//! ports (`u16` each).
//!
//! A refusal's code says what kind of reason it is, for the server to act
//! on; the text is for the log. 1: the address isn't on the connector's list.
//! 2: the printer couldn't be reached. 3: the connector has too many
//! connections open. 0: anything else. A code this version doesn't know is
//! read as 0, so a later connector can say more without a new protocol.
//!
//! The first three bytes of `Hello` and of `Welcome` (the type and the
//! protocol) are the same in every protocol version, whatever follows them
//! in a later one: [`protocol_of`] reads them, so a side that speaks another
//! version can be told so and not that its frame is wrong.
//!
//! Everything read here comes from the other side of the tunnel and is not
//! trusted: a frame that is too long, cut short, of an unknown type or with
//! bytes left over is an error, never a panic, and every text is made safe to
//! show (no control characters) and cut to its limit.

use std::fmt;

/// The protocol version these frames are.
pub const PROTOCOL: u16 = 1;
/// The longest frame, type byte included: 64 KiB.
pub const MAX_FRAME: usize = 64 * 1024;
/// The most bytes one `Data` frame carries: a frame less its type and id.
pub const MAX_DATA: usize = MAX_FRAME - 5;
/// How many bytes each side may send on a new stream before it is given
/// more with `Window`: 256 KiB.
pub const INITIAL_CREDIT: u32 = 256 * 1024;
/// The most streams open through one connector at a time.
pub const MAX_STREAMS: usize = 32;
/// The most printers in a connector's list.
pub const MAX_LIST: usize = 64;
/// The longest name, model, serial number, kind, platform or version, in
/// characters: the same limit printer discovery keeps.
pub const MAX_TEXT: usize = 64;
/// The longest address, in characters: the longest a DNS name can be. One
/// limit for a list entry's address and for the address a stream is opened
/// to, since the second is taken from the first.
pub const MAX_HOST: usize = 253;
/// The longest reason a connector gives for refusing, in characters.
pub const MAX_REASON: usize = 256;
/// The most ports one list entry names.
pub const MAX_PORTS: usize = 8;

/// What kind of reason a connector has for refusing a stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefusalCode {
    /// None of the others.
    Other,
    /// The address isn't on the connector's list.
    NotListed,
    /// The printer didn't answer, or didn't take the connection.
    Unreachable,
    /// The connector has as many connections open as it may.
    TooMany,
}

impl RefusalCode {
    /// The code's byte in a frame.
    pub fn byte(self) -> u8 {
        match self {
            Self::Other => 0,
            Self::NotListed => 1,
            Self::Unreachable => 2,
            Self::TooMany => 3,
        }
    }

    /// The code a byte means. One that isn't known is [`RefusalCode::Other`].
    pub fn of(byte: u8) -> Self {
        match byte {
            1 => Self::NotListed,
            2 => Self::Unreachable,
            3 => Self::TooMany,
            _ => Self::Other,
        }
    }
}

/// Why a stream wasn't opened: the kind of reason, and the reason in words,
/// for a log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub code: RefusalCode,
    pub reason: String,
}

impl Refusal {
    pub fn new(code: RefusalCode, reason: impl Into<String>) -> Self {
        Self {
            code,
            reason: reason.into(),
        }
    }

    /// The address isn't on the connector's list.
    pub fn not_listed(reason: impl Into<String>) -> Self {
        Self::new(RefusalCode::NotListed, reason)
    }

    /// The printer couldn't be reached.
    pub fn unreachable(reason: impl Into<String>) -> Self {
        Self::new(RefusalCode::Unreachable, reason)
    }

    /// Any other reason.
    pub fn other(reason: impl Into<String>) -> Self {
        Self::new(RefusalCode::Other, reason)
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.reason)
    }
}

/// The first frame: who the connector is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hello {
    /// The protocol version the connector speaks.
    pub protocol: u16,
    /// The name the connector has on its own machine.
    pub name: String,
    /// The system it runs on, for example `linux/aarch64`.
    pub platform: String,
    /// The connector program's version.
    pub version: String,
}

/// A printer on the connector's approved list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListEntry {
    /// The kind of connection (`bambu`, `moonraker`, ...). Text here: what
    /// kinds there are is for whoever reads the list to check.
    pub kind: String,
    /// The address as it goes in `Open`: an IP or a name, on the connector's
    /// network.
    pub host: String,
    pub name: Option<String>,
    pub serial: Option<String>,
    pub model: Option<String>,
    /// The ports the connector will connect to at that address.
    pub ports: Vec<u16>,
}

/// One message of the tunnel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Frame {
    /// Connector to server, first: who it is and the protocol it speaks.
    Hello(Hello),
    /// Server to connector: the protocol the tunnel will use.
    Welcome { protocol: u16 },
    /// Connector to server, on connect and on every change: its approved
    /// printers.
    List { entries: Vec<ListEntry> },
    /// Server to connector: connect to this address, as stream `id`.
    Open { id: u32, host: String, port: u16 },
    /// Connector to server: the stream is connected.
    Opened { id: u32 },
    /// Connector to server: the stream wasn't connected, and why.
    Refused {
        id: u32,
        code: RefusalCode,
        reason: String,
    },
    /// Bytes of a stream.
    Data { id: u32, bytes: Vec<u8> },
    /// The receiver of a stream has read `credit` bytes: that many more may be sent.
    Window { id: u32, credit: u32 },
    /// The stream is over, both ways.
    Close { id: u32 },
}

/// Why bytes aren't a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameError {
    /// No bytes at all.
    Empty,
    /// Longer than [`MAX_FRAME`].
    TooLarge,
    /// A type byte this version doesn't know.
    Unknown(u8),
    /// It ends before its fields do.
    Truncated,
    /// Bytes are left after its fields.
    Trailing,
    /// A text that isn't UTF-8.
    Text,
    /// An address to open that is empty, too long or has control characters.
    Host,
    /// A list with more entries, or an entry with more ports, than allowed.
    TooMany,
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => write!(f, "an empty frame"),
            Self::TooLarge => write!(f, "a frame longer than {MAX_FRAME} bytes"),
            Self::Unknown(kind) => write!(f, "a frame of unknown type {kind}"),
            Self::Truncated => write!(f, "a frame that is cut short"),
            Self::Trailing => write!(f, "a frame with bytes after its end"),
            Self::Text => write!(f, "a frame with text that isn't UTF-8"),
            Self::Host => write!(f, "a frame with an address that can't be used"),
            Self::TooMany => write!(f, "a list that is too long"),
        }
    }
}

impl std::error::Error for FrameError {}

const HELLO: u8 = 1;
const WELCOME: u8 = 2;
const LIST: u8 = 3;
const OPEN: u8 = 4;
const OPENED: u8 = 5;
const REFUSED: u8 = 6;
const DATA: u8 = 7;
const WINDOW: u8 = 8;
const CLOSE: u8 = 9;

/// Text made safe to show: no control or hidden characters, no more than
/// `limit` characters, no space around it. What printer discovery does to
/// the text a device sends ([`crate::discover::clean`]), with the limit as
/// a parameter: which characters are taken out is said there, once.
fn clean(text: &str, limit: usize) -> String {
    crate::discover::clean_to(text, limit)
}

/// Whether a stream can be opened to this address: something, no longer than
/// [`MAX_HOST`], nothing [`Frame::encode`] would have to change, and printable
/// ASCII alone: the joiners that a name may keep, like every other character
/// that can look like another or like nothing, are never part of an address.
pub fn valid_host(host: &str) -> bool {
    !host.is_empty()
        && host.bytes().all(|b| (b' '..=b'~').contains(&b))
        && clean(host, MAX_HOST) == host
}

/// Whether an address can be in a list: exactly when a stream can be opened
/// to it. An address is never cut to fit: a part of an address is another
/// address.
fn listed_host(host: &str) -> bool {
    valid_host(host)
}

/// The protocol version a `Hello` or a `Welcome` names, read from its first
/// three bytes alone, so it is known even when the rest is laid out as
/// this version doesn't know. `None` for anything else.
pub fn protocol_of(bytes: &[u8]) -> Option<u16> {
    match bytes {
        [HELLO | WELCOME, high, low, ..] => Some(u16::from_be_bytes([*high, *low])),
        _ => None,
    }
}

fn put_text(out: &mut Vec<u8>, text: &str, limit: usize) {
    // At most four bytes a character, and no limit is over 256 characters: the
    // length always fits in two bytes.
    let text = clean(text, limit);
    out.extend_from_slice(&(text.len() as u16).to_be_bytes());
    out.extend_from_slice(text.as_bytes());
}

fn put_entry(out: &mut Vec<u8>, entry: &ListEntry) {
    put_text(out, &entry.kind, MAX_TEXT);
    put_text(out, &entry.host, MAX_HOST);
    for text in [&entry.name, &entry.serial, &entry.model] {
        put_text(out, text.as_deref().unwrap_or(""), MAX_TEXT);
    }
    let ports = &entry.ports[..entry.ports.len().min(MAX_PORTS)];
    out.push(ports.len() as u8);
    for port in ports {
        out.extend_from_slice(&port.to_be_bytes());
    }
}

/// What is left of a frame being read.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, len: usize) -> Result<&'a [u8], FrameError> {
        if self.0.len() < len {
            return Err(FrameError::Truncated);
        }
        let (taken, rest) = self.0.split_at(len);
        self.0 = rest;
        Ok(taken)
    }

    fn u8(&mut self) -> Result<u8, FrameError> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16, FrameError> {
        let bytes = self.take(2)?;
        Ok(u16::from_be_bytes([bytes[0], bytes[1]]))
    }

    fn u32(&mut self) -> Result<u32, FrameError> {
        let bytes = self.take(4)?;
        Ok(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    /// A text as it was sent.
    fn raw_text(&mut self) -> Result<&'a str, FrameError> {
        let len = self.u16()? as usize;
        std::str::from_utf8(self.take(len)?).map_err(|_| FrameError::Text)
    }

    /// A text made safe to show and cut to `limit` characters.
    fn text(&mut self, limit: usize) -> Result<String, FrameError> {
        Ok(clean(self.raw_text()?, limit))
    }

    /// A text that may be missing: empty means it is.
    fn optional(&mut self) -> Result<Option<String>, FrameError> {
        let text = self.text(MAX_TEXT)?;
        Ok((!text.is_empty()).then_some(text))
    }

    /// One entry of a list; `None` for one whose address can't be used,
    /// which is left out of the list.
    fn entry(&mut self) -> Result<Option<ListEntry>, FrameError> {
        let kind = self.text(MAX_TEXT)?;
        let host = self.raw_text()?;
        let name = self.optional()?;
        let serial = self.optional()?;
        let model = self.optional()?;
        let count = self.u8()? as usize;
        if count > MAX_PORTS {
            return Err(FrameError::TooMany);
        }
        let mut ports = Vec::with_capacity(count);
        for _ in 0..count {
            ports.push(self.u16()?);
        }
        Ok(listed_host(host).then(|| ListEntry {
            kind,
            host: host.to_string(),
            name,
            serial,
            model,
            ports,
        }))
    }

    /// The frame has been read: nothing may be left.
    fn end(&self) -> Result<(), FrameError> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(FrameError::Trailing)
        }
    }
}

impl Frame {
    /// The frame as the bytes of one message.
    ///
    /// Texts are cleaned and cut to their limits as they are written; a list
    /// entry whose address can't be used (empty, longer than [`MAX_HOST`],
    /// with control characters) is left out, never cut; and a list is cut to
    /// the entries that fit (at most [`MAX_LIST`]), so what
    /// comes out is never longer than [`MAX_FRAME`] — but for `Data`, whose
    /// sender keeps to [`MAX_DATA`] bytes.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        match self {
            Self::Hello(hello) => {
                out.push(HELLO);
                out.extend_from_slice(&hello.protocol.to_be_bytes());
                put_text(&mut out, &hello.name, MAX_TEXT);
                put_text(&mut out, &hello.platform, MAX_TEXT);
                put_text(&mut out, &hello.version, MAX_TEXT);
            }
            Self::Welcome { protocol } => {
                out.push(WELCOME);
                out.extend_from_slice(&protocol.to_be_bytes());
            }
            Self::List { entries } => {
                out.extend_from_slice(&[LIST, 0]);
                let mut count = 0u8;
                let listed = entries.iter().filter(|entry| listed_host(&entry.host));
                for entry in listed.take(MAX_LIST) {
                    let before = out.len();
                    put_entry(&mut out, entry);
                    if out.len() > MAX_FRAME {
                        out.truncate(before);
                        break;
                    }
                    count += 1;
                }
                out[1] = count;
            }
            Self::Open { id, host, port } => {
                out.push(OPEN);
                out.extend_from_slice(&id.to_be_bytes());
                out.extend_from_slice(&port.to_be_bytes());
                put_text(&mut out, host, MAX_HOST);
            }
            Self::Opened { id } => {
                out.push(OPENED);
                out.extend_from_slice(&id.to_be_bytes());
            }
            Self::Refused { id, code, reason } => {
                out.push(REFUSED);
                out.extend_from_slice(&id.to_be_bytes());
                out.push(code.byte());
                put_text(&mut out, reason, MAX_REASON);
            }
            Self::Data { id, bytes } => {
                out.reserve_exact(5 + bytes.len());
                out.push(DATA);
                out.extend_from_slice(&id.to_be_bytes());
                out.extend_from_slice(bytes);
            }
            Self::Window { id, credit } => {
                out.push(WINDOW);
                out.extend_from_slice(&id.to_be_bytes());
                out.extend_from_slice(&credit.to_be_bytes());
            }
            Self::Close { id } => {
                out.push(CLOSE);
                out.extend_from_slice(&id.to_be_bytes());
            }
        }
        out
    }

    /// Reads one message as a frame.
    pub fn decode(bytes: &[u8]) -> Result<Frame, FrameError> {
        if bytes.len() > MAX_FRAME {
            return Err(FrameError::TooLarge);
        }
        let Some((&kind, rest)) = bytes.split_first() else {
            return Err(FrameError::Empty);
        };
        let mut r = Reader(rest);
        let frame = match kind {
            HELLO => Frame::Hello(Hello {
                protocol: r.u16()?,
                name: r.text(MAX_TEXT)?,
                platform: r.text(MAX_TEXT)?,
                version: r.text(MAX_TEXT)?,
            }),
            WELCOME => Frame::Welcome { protocol: r.u16()? },
            LIST => {
                let count = r.u8()? as usize;
                if count > MAX_LIST {
                    return Err(FrameError::TooMany);
                }
                let mut entries = Vec::with_capacity(count);
                for _ in 0..count {
                    entries.extend(r.entry()?);
                }
                Frame::List { entries }
            }
            OPEN => {
                let id = r.u32()?;
                let port = r.u16()?;
                let host = r.raw_text()?;
                if !valid_host(host) {
                    return Err(FrameError::Host);
                }
                Frame::Open {
                    id,
                    host: host.to_string(),
                    port,
                }
            }
            OPENED => Frame::Opened { id: r.u32()? },
            REFUSED => Frame::Refused {
                id: r.u32()?,
                code: RefusalCode::of(r.u8()?),
                reason: r.text(MAX_REASON)?,
            },
            DATA => {
                let id = r.u32()?;
                let bytes = r.0.to_vec();
                r.0 = &[];
                Frame::Data { id, bytes }
            }
            WINDOW => Frame::Window {
                id: r.u32()?,
                credit: r.u32()?,
            },
            CLOSE => Frame::Close { id: r.u32()? },
            other => return Err(FrameError::Unknown(other)),
        };
        r.end()?;
        Ok(frame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry() -> ListEntry {
        ListEntry {
            kind: "bambu".into(),
            host: "192.168.1.20".into(),
            name: Some("Garage X1C".into()),
            serial: Some("00M00A123456789".into()),
            model: None,
            ports: vec![8883, 990],
        }
    }

    fn every_frame() -> Vec<Frame> {
        vec![
            Frame::Hello(Hello {
                protocol: PROTOCOL,
                name: "Garage".into(),
                platform: "linux/aarch64".into(),
                version: "0.1.0".into(),
            }),
            Frame::Welcome { protocol: PROTOCOL },
            Frame::List { entries: vec![] },
            Frame::List {
                entries: vec![
                    entry(),
                    ListEntry {
                        kind: "moonraker".into(),
                        host: "voron.local:7125".into(),
                        name: None,
                        serial: None,
                        model: Some("Voron 2.4".into()),
                        ports: vec![7125],
                    },
                ],
            },
            Frame::Open {
                id: 7,
                host: "192.168.1.20".into(),
                port: 8883,
            },
            Frame::Opened { id: 7 },
            Frame::Refused {
                id: u32::MAX,
                code: RefusalCode::NotListed,
                reason: "That printer isn't on this Rollcall Connector's list.".into(),
            },
            Frame::Refused {
                id: 8,
                code: RefusalCode::Unreachable,
                reason: "connection refused".into(),
            },
            Frame::Refused {
                id: 9,
                code: RefusalCode::TooMany,
                reason: String::new(),
            },
            Frame::Refused {
                id: 10,
                code: RefusalCode::Other,
                reason: "no".into(),
            },
            Frame::Data {
                id: 7,
                bytes: vec![],
            },
            Frame::Data {
                id: 7,
                bytes: vec![0, 1, 2, 255],
            },
            Frame::Data {
                id: 7,
                bytes: vec![0xAB; MAX_DATA],
            },
            Frame::Window {
                id: 7,
                credit: INITIAL_CREDIT,
            },
            Frame::Close { id: 7 },
        ]
    }

    #[test]
    fn frames_round_trip() {
        for frame in every_frame() {
            let bytes = frame.encode();
            assert!(bytes.len() <= MAX_FRAME, "{frame:?} is too long");
            assert_eq!(Frame::decode(&bytes), Ok(frame));
        }
        // The first byte is the frame's type, and the biggest data frame is
        // exactly the biggest frame.
        assert_eq!(Frame::Close { id: 1 }.encode(), vec![9, 0, 0, 0, 1]);
        assert_eq!(
            Frame::Data {
                id: 1,
                bytes: vec![0; MAX_DATA]
            }
            .encode()
            .len(),
            MAX_FRAME
        );
    }

    #[test]
    fn oversized_and_unknown_frames_are_errors() {
        assert_eq!(Frame::decode(&[]), Err(FrameError::Empty));
        assert_eq!(Frame::decode(&[0]), Err(FrameError::Unknown(0)));
        assert_eq!(Frame::decode(&[10, 0, 0]), Err(FrameError::Unknown(10)));
        assert_eq!(Frame::decode(&[255]), Err(FrameError::Unknown(255)));

        // One byte past the limit, even for a frame that is otherwise fine.
        let mut long = Frame::Data {
            id: 1,
            bytes: vec![0; MAX_DATA],
        }
        .encode();
        long.push(0);
        assert_eq!(Frame::decode(&long), Err(FrameError::TooLarge));

        // Cut short, at every length.
        for frame in every_frame() {
            let bytes = frame.encode();
            let fixed = match frame {
                // Data takes whatever follows the id, so only the id can be cut.
                Frame::Data { .. } => 5,
                _ => bytes.len(),
            };
            for cut in 1..fixed.min(200) {
                assert_eq!(
                    Frame::decode(&bytes[..cut]),
                    Err(FrameError::Truncated),
                    "{frame:?} cut to {cut}"
                );
            }
        }

        // Bytes after the end.
        let mut extra = Frame::Close { id: 1 }.encode();
        extra.push(0);
        assert_eq!(Frame::decode(&extra), Err(FrameError::Trailing));

        // Text that isn't UTF-8.
        let mut bad = Frame::Refused {
            id: 1,
            code: RefusalCode::Other,
            reason: "no".into(),
        }
        .encode();
        let last = bad.len() - 1;
        bad[last] = 0xFF;
        assert_eq!(Frame::decode(&bad), Err(FrameError::Text));

        // An address with a control character in it, or none at all.
        let mut open = vec![4, 0, 0, 0, 1, 0x1F, 0x90, 0, 4];
        open.extend_from_slice(b"a\nb\n");
        assert_eq!(Frame::decode(&open), Err(FrameError::Host));
        assert_eq!(
            Frame::decode(&[4, 0, 0, 0, 1, 0x1F, 0x90, 0, 0]),
            Err(FrameError::Host)
        );

        // More entries, or more ports, than a list may have.
        let mut many = vec![3, (MAX_LIST + 1) as u8];
        many.extend(std::iter::repeat_n(0, 2000));
        assert_eq!(Frame::decode(&many), Err(FrameError::TooMany));
        let mut ports = Frame::List {
            entries: vec![ListEntry {
                ports: vec![],
                ..entry()
            }],
        }
        .encode();
        let last = ports.len() - 1;
        ports[last] = (MAX_PORTS + 1) as u8;
        ports.extend(std::iter::repeat_n(0, 2 * (MAX_PORTS + 1)));
        assert_eq!(Frame::decode(&ports), Err(FrameError::TooMany));
    }

    #[test]
    fn text_from_the_other_side_is_cleaned_and_cut() {
        let long = "x".repeat(500);
        let frame = Frame::Hello(Hello {
            protocol: 1,
            name: format!("Gar\u{7}age\n{long}"),
            platform: String::new(),
            version: "\u{1b}[31m1.0".into(),
        });
        let Ok(Frame::Hello(hello)) = Frame::decode(&frame.encode()) else {
            panic!("not a hello");
        };
        assert_eq!(hello.name.chars().count(), MAX_TEXT);
        assert!(hello.name.starts_with("Garagexxx"));
        assert_eq!(hello.platform, "");
        assert_eq!(hello.version, "[31m1.0");

        // The same for text that was never through `encode`: a list entry
        // written by hand with a long, dirty name.
        let name = format!("\u{0}{}", "é".repeat(300));
        let mut raw = vec![3, 1];
        for text in ["bambu", "10.0.0.5", name.as_str(), "", ""] {
            raw.extend_from_slice(&(text.len() as u16).to_be_bytes());
            raw.extend_from_slice(text.as_bytes());
        }
        raw.push(0);
        let Ok(Frame::List { entries }) = Frame::decode(&raw) else {
            panic!("not a list");
        };
        assert_eq!(entries[0].name, Some("é".repeat(MAX_TEXT)));
        assert_eq!(entries[0].serial, None);
        assert_eq!(entries[0].ports, Vec::<u16>::new());

        let Ok(Frame::Refused { reason, .. }) = Frame::decode(
            &Frame::Refused {
                id: 1,
                code: RefusalCode::Other,
                reason: "n".repeat(5000),
            }
            .encode(),
        ) else {
            panic!("not a refusal");
        };
        assert_eq!(reason.len(), MAX_REASON);
    }

    #[test]
    fn hidden_characters_are_taken_out() {
        // A name that would read backwards, or hide what it is.
        let frame = Frame::Refused {
            id: 1,
            code: RefusalCode::Other,
            reason: "evil\u{202E}gnp.exe\u{200B}\u{FEFF}\u{2066}!".into(),
        };
        let Ok(Frame::Refused { reason, .. }) = Frame::decode(&frame.encode()) else {
            panic!("not a refusal");
        };
        assert_eq!(reason, "evilgnp.exe!");
        // The joiners that scripts and emoji need stay, as they do in what
        // a printer announces: one rule for both.
        let frame = Frame::Refused {
            id: 1,
            code: RefusalCode::Other,
            reason: "a\u{200D}b\u{200C}c".into(),
        };
        let Ok(Frame::Refused { reason, .. }) = Frame::decode(&frame.encode()) else {
            panic!("not a refusal");
        };
        assert_eq!(reason, "a\u{200D}b\u{200C}c");
        // And never in an address.
        assert!(!valid_host("printer\u{200B}.local"));
        assert!(!valid_host("printer\u{200C}.local"));
        assert!(!valid_host("printer\u{200D}.local"));
        assert!(!valid_host("b\u{FC}cher.local"));
        assert!(!valid_host(" printer.local"));
        assert!(valid_host("printer.local:7125"));
    }

    #[test]
    fn a_list_address_is_never_cut() {
        // Longer than a name can be: cut, it would be the address of
        // something else, so the entry is left out. A long mDNS name (69
        // characters) is within the limit and stays whole.
        let long = "a".repeat(MAX_HOST + 1);
        let mdns = format!("{}.local", "m".repeat(63));
        let mut raw = vec![3, 4];
        for host in [long.as_str(), "10.0.0.5", "10.0\n.0.6", mdns.as_str()] {
            for text in ["moonraker", host, "", "", ""] {
                raw.extend_from_slice(&(text.len() as u16).to_be_bytes());
                raw.extend_from_slice(text.as_bytes());
            }
            raw.push(0);
        }
        let Ok(Frame::List { entries }) = Frame::decode(&raw) else {
            panic!("not a list");
        };
        let hosts: Vec<&str> = entries.iter().map(|e| e.host.as_str()).collect();
        assert_eq!(hosts, ["10.0.0.5", mdns.as_str()]);

        // The same on the way out.
        let entries = vec![
            ListEntry {
                host: long.clone(),
                ..entry()
            },
            entry(),
            ListEntry {
                host: String::new(),
                ..entry()
            },
        ];
        assert_eq!(
            Frame::decode(&Frame::List { entries }.encode()),
            Ok(Frame::List {
                entries: vec![entry()]
            })
        );
        // An address of exactly the limit stays.
        let most = "b".repeat(MAX_HOST);
        let entries = vec![ListEntry {
            host: most.clone(),
            ..entry()
        }];
        let Ok(Frame::List { entries }) = Frame::decode(&Frame::List { entries }.encode()) else {
            panic!("not a list");
        };
        assert_eq!(entries[0].host, most);
    }

    #[test]
    fn the_protocol_is_read_from_the_first_three_bytes() {
        assert_eq!(protocol_of(&[1, 0, 2]), Some(2));
        assert_eq!(protocol_of(&[2, 1, 0, 9, 9]), Some(256));
        assert_eq!(
            protocol_of(&Frame::Welcome { protocol: 1 }.encode()),
            Some(1)
        );
        for other in [&[][..], &[1], &[1, 0], &[9, 0, 0, 0, 1], &[0, 0, 1]] {
            assert_eq!(protocol_of(other), None);
        }
    }

    #[test]
    fn a_full_list_fits_a_frame() {
        // 64 entries of the longest text there can be don't fit in 64 KiB:
        // the list is cut to what does, never sent too long.
        let wide = "\u{1F600}".repeat(MAX_TEXT);
        // An address is ASCII, so its longest is its most bytes.
        let host = "a".repeat(MAX_HOST);
        let entries: Vec<ListEntry> = (0..MAX_LIST + 10)
            .map(|_| ListEntry {
                kind: wide.clone(),
                host: host.clone(),
                name: Some(wide.clone()),
                serial: Some(wide.clone()),
                model: Some(wide.clone()),
                ports: vec![1; MAX_PORTS + 3],
            })
            .collect();
        let bytes = Frame::List { entries }.encode();
        assert!(bytes.len() <= MAX_FRAME);
        let Ok(Frame::List { entries }) = Frame::decode(&bytes) else {
            panic!("not a list");
        };
        assert!(!entries.is_empty() && entries.len() <= MAX_LIST);
        assert_eq!(entries[0].ports.len(), MAX_PORTS);

        // Ordinary entries: all 64 arrive.
        let entries: Vec<ListEntry> = (0..MAX_LIST + 10).map(|_| entry()).collect();
        let Ok(Frame::List { entries }) = Frame::decode(&Frame::List { entries }.encode()) else {
            panic!("not a list");
        };
        assert_eq!(entries.len(), MAX_LIST);
    }

    /// A small fixed-seed generator (xorshift), so a failure repeats.
    struct Random(u64);

    impl Random {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }

        fn below(&mut self, n: usize) -> usize {
            (self.next() % n as u64) as usize
        }
    }

    /// A refusal's code is the byte after the id. A code a later connector
    /// might send is read as "other", not as a broken frame.
    #[test]
    fn a_refusal_carries_its_code() {
        let frame = |code| Frame::Refused {
            id: 7,
            code,
            reason: "no".into(),
        };
        for (code, byte) in [
            (RefusalCode::Other, 0),
            (RefusalCode::NotListed, 1),
            (RefusalCode::Unreachable, 2),
            (RefusalCode::TooMany, 3),
        ] {
            let bytes = frame(code).encode();
            assert_eq!(bytes, vec![6, 0, 0, 0, 7, byte, 0, 2, b'n', b'o']);
            assert_eq!(Frame::decode(&bytes), Ok(frame(code)));
            assert_eq!((code.byte(), RefusalCode::of(byte)), (byte, code));
        }
        for unknown in [4, 5, 99, 255] {
            let bytes = vec![6, 0, 0, 0, 7, unknown, 0, 2, b'n', b'o'];
            assert_eq!(Frame::decode(&bytes), Ok(frame(RefusalCode::Other)));
        }
        // The code can't be left out: this is the layout before it was there.
        let old = vec![6, 0, 0, 0, 7, 0, 2, b'n', b'o'];
        assert!(Frame::decode(&old).is_err());
        // Nor the reason.
        assert_eq!(
            Frame::decode(&[6, 0, 0, 0, 7, 1]),
            Err(FrameError::Truncated)
        );
    }

    /// Whatever decodes, encodes back to something that decodes to the same.
    fn check(bytes: &[u8]) {
        if let Ok(frame) = Frame::decode(bytes) {
            let again = frame.encode();
            assert!(again.len() <= MAX_FRAME);
            assert_eq!(Frame::decode(&again), Ok(frame));
        }
    }

    #[test]
    fn random_bytes_never_panic() {
        let mut random = Random(0x9E37_79B9_7F4A_7C15);
        // Noise, with the first byte mostly a real frame type.
        for _ in 0..40_000 {
            let len = random.below(120);
            let mut bytes: Vec<u8> = (0..len).map(|_| random.next() as u8).collect();
            if !bytes.is_empty() && random.below(8) != 0 {
                bytes[0] = random.below(11) as u8;
            }
            check(&bytes);
        }
        // Real frames, damaged: bytes changed, cut short, or with more after.
        let real: Vec<Vec<u8>> = every_frame()
            .iter()
            .map(Frame::encode)
            .filter(|bytes| bytes.len() < 1000)
            .collect();
        for _ in 0..40_000 {
            let mut bytes = real[random.below(real.len())].clone();
            for _ in 0..1 + random.below(4) {
                let at = random.below(bytes.len());
                bytes[at] = random.next() as u8;
            }
            match random.below(4) {
                0 => bytes.truncate(random.below(bytes.len() + 1)),
                1 => bytes.extend((0..random.below(40)).map(|_| random.next() as u8)),
                _ => {}
            }
            check(&bytes);
        }
        // Lengths around the limit.
        for len in [MAX_FRAME - 1, MAX_FRAME, MAX_FRAME + 1, 4 * MAX_FRAME] {
            for kind in 0..12u8 {
                let mut bytes = vec![0xFF; len];
                bytes[0] = kind;
                check(&bytes);
            }
        }
    }
}
