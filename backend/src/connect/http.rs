//! What the printers Rollcall polls over HTTP share: the address, errors
//! in plain terms, and reading a print's grams from a downloaded file.

use crate::{
    gcode::{self, Comments, SlicedPrint},
    logging::mask,
    models::Tray,
    net::Reach,
};
use flate2::read::ZlibDecoder;
use std::{io::Read, time::Duration};

/// `http://{host}:{port}`, or the host's own port if it names one.
/// `default_port` of `None` leaves it to HTTP's own, 80.
pub fn base_url(host: &str, default_port: Option<u16>) -> String {
    let host = host.trim().trim_end_matches('/');
    let has_port = match host.rsplit_once(':') {
        // `[fe80::1]:80` has one, `fe80::1` doesn't.
        Some((h, p)) => p.parse::<u16>().is_ok() && (!h.contains(':') || h.ends_with(']')),
        None => false,
    };
    let host = if !has_port && host.contains(':') && !host.starts_with('[') {
        format!("[{host}]")
    } else {
        host.to_string()
    };
    match default_port {
        Some(port) if !has_port => format!("http://{host}:{port}"),
        _ => format!("http://{host}"),
    }
}

/// A client for a printer on the local network. With `public_only` (the
/// owner may not reach local addresses), it refuses names with a local
/// address and doesn't follow redirects. Without it, it is an admin's
/// reach: only tests ask for that by this way. (On a hosted Rollcall every
/// reach is public addresses only: `Reach::effective`.)
#[doc(hidden)]
pub fn client(public_only: bool) -> reqwest::Client {
    client_within(if public_only {
        Reach::Public
    } else {
        Reach::Anywhere
    })
}

/// A client for a printer whose owner may connect within `reach`. A
/// non-admin's never gets to the machine Rollcall runs on, whatever the
/// printer's name resolves to or redirects to.
pub fn client_within(reach: Reach) -> reqwest::Client {
    let builder = reqwest::Client::builder()
        // Printers are on the local network, never behind a proxy.
        .no_proxy()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(120));
    let builder = match reach {
        Reach::Public => crate::net::public_only_client(builder),
        reach => reach.client(builder),
    };
    builder.build().expect("a plain HTTP client")
}

/// Why a request failed, kept apart so the person gets a plain reason.
#[derive(Debug)]
pub enum Error {
    /// The printer wants a key or password, or refused the one given.
    Denied,
    /// The printer has no such API, or no such file.
    Missing,
    Unreachable(String),
    Other(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Denied => write!(f, "the printer refused the request"),
            Self::Missing => write!(f, "the printer doesn't have that"),
            Self::Unreachable(e) | Self::Other(e) => write!(f, "{e}"),
        }
    }
}

impl From<reqwest::Error> for Error {
    fn from(e: reqwest::Error) -> Self {
        if e.status()
            .is_some_and(|s| s.as_u16() == 401 || s.as_u16() == 403)
        {
            Self::Denied
        } else if e.status().is_some_and(|s| s.as_u16() == 404) {
            Self::Missing
        } else if e.is_connect() || e.is_timeout() {
            Self::Unreachable(e.to_string())
        } else {
            Self::Other(e.to_string())
        }
    }
}

/// One tray per tool. Slicer filament N runs on tool T(N-1), as with the
/// `T` commands, so the sliced print says what each tool has.
pub fn tool_trays(tools: usize, sliced: Option<&SlicedPrint>) -> Vec<Tray> {
    let count = tools
        .max(
            sliced
                .and_then(|p| p.slots.iter().map(|s| s.slot).max())
                .unwrap_or(0) as usize,
        )
        .max(1);
    (0..count)
        .map(|i| {
            let s = sliced.and_then(|p| p.slots.iter().find(|s| s.slot == i as i16 + 1));
            Tray {
                slot: i as i16,
                label: if count == 1 {
                    "Extruder".into()
                } else {
                    format!("Tool T{i}")
                },
                filament_type: s.and_then(|s| s.filament_type.clone()),
                color_hex: s.and_then(|s| s.color_hex.clone()),
                tag: None,
                name: s.and_then(|s| s.profile.clone()),
                ..Default::default()
            }
        })
        .collect()
}

/// The most of a printer's JSON answer that's read. A status is a few
/// hundred bytes; a print history with every file's metadata, some
/// hundreds of kilobytes.
pub const MAX_JSON_BYTES: usize = 8 * 1024 * 1024;
/// The longest print file read through. Only the lines Rollcall reads are
/// kept, so this bounds the time spent on a file, not memory.
const MAX_GCODE_BYTES: u64 = 4 * 1024 * 1024 * 1024;
/// The most of a binary G-code file held to reach its metadata: it comes
/// before the G-code, after the thumbnails.
const MAX_BGCODE_HEAD_BYTES: usize = 32 * 1024 * 1024;
/// The most metadata a binary G-code file unpacks to.
const MAX_BGCODE_META_BYTES: usize = 4 * 1024 * 1024;

fn too_large(what: &str) -> Error {
    Error::Other(format!("{what} is too large to read"))
}

/// A printer's JSON answer, read up to [`MAX_JSON_BYTES`]: a host that
/// isn't a printer can't fill the memory with one.
pub async fn json(res: reqwest::Response) -> Result<serde_json::Value, Error> {
    json_within(res, MAX_JSON_BYTES).await
}

async fn json_within(mut res: reqwest::Response, max: usize) -> Result<serde_json::Value, Error> {
    let answer = || too_large("the printer's answer");
    let from = res.url().clone();
    let status = res.status();
    if res.content_length().is_some_and(|n| n > max as u64) {
        return Err(answer());
    }
    let mut body = Vec::new();
    while let Some(chunk) = res.chunk().await? {
        if body.len() + chunk.len() > max {
            return Err(answer());
        }
        body.extend_from_slice(&chunk);
    }
    tracing::trace!(
        "{} answered {status}: {}",
        mask::url(from.as_str()),
        shown_answer(&from, &body)
    );
    serde_json::from_slice(&body)
        .map_err(|e| Error::Other(format!("the printer's answer isn't JSON: {e}")))
}

/// A printer's answer for the log. Moonraker's one-time WebSocket token
/// is the whole answer there, under a name that isn't a secret's.
fn shown_answer(from: &reqwest::Url, body: &[u8]) -> String {
    if from.path().ends_with("/access/oneshot_token") {
        "(a one-time token, not shown)".into()
    } else {
        mask::bytes(body)
    }
}

/// Reads a print's grams from a G-code or binary G-code download, keeping
/// only what's needed: the comment lines of G-code that say what it uses,
/// and the metadata at the start of binary G-code, which stops the download
/// there. A file of any size, or one made to be endless, takes little memory.
pub async fn read_print(mut res: reqwest::Response) -> Result<Option<SlicedPrint>, Error> {
    let mut file = Download::default();
    while let Some(chunk) = res.chunk().await? {
        if let Some(meta) = file.push(&chunk)? {
            return Ok(parsed(meta).await);
        }
    }
    Ok(parsed(file.finish()?).await)
}

/// The print in the lines kept from a file. They're short by now, but
/// reading them is still kept off the threads that serve requests.
async fn parsed(text: String) -> Option<SlicedPrint> {
    let p = tokio::task::spawn_blocking(move || gcode::parse(&text))
        .await
        .ok()?;
    (!p.slots.is_empty()).then_some(p)
}

/// A print file as it downloads.
#[derive(Default)]
struct Download {
    /// The file so far, until it's known to be text; all of a binary file's
    /// start.
    head: Vec<u8>,
    text: Comments,
    binary: Option<bool>,
    total: u64,
    /// How long a binary file's start has to be before it's looked at again.
    look_at: usize,
}

impl Download {
    /// Takes the next piece of the file. Returns a binary file's metadata,
    /// as G-code comments, once all of it has come.
    fn push(&mut self, chunk: &[u8]) -> Result<Option<String>, Error> {
        self.total += chunk.len() as u64;
        if self.total > MAX_GCODE_BYTES {
            return Err(too_large("the print file"));
        }
        if self.binary == Some(false) {
            return self.keep(chunk);
        }
        self.head.extend_from_slice(chunk);
        if self.binary.is_none() && self.head.len() >= 4 {
            self.binary = Some(self.head.starts_with(b"GCDE"));
        }
        match self.binary {
            Some(true) => {
                if self.head.len() > MAX_BGCODE_HEAD_BYTES {
                    return Err(too_large("the print file's start"));
                }
                // Looked at again only once a good deal more has come, so a
                // file in many small pieces isn't read over and over.
                if self.head.len() < self.look_at {
                    return Ok(None);
                }
                self.look_at = self.head.len() + (self.head.len() / 4).max(64 * 1024);
                bgcode_metadata(&self.head)
            }
            Some(false) => {
                let head = std::mem::take(&mut self.head);
                self.keep(&head)
            }
            None => Ok(None),
        }
    }

    fn keep(&mut self, chunk: &[u8]) -> Result<Option<String>, Error> {
        self.text
            .push(chunk)
            .map_err(|e| Error::Other(e.to_string()))?;
        Ok(None)
    }

    /// What there is to read once the file has ended.
    fn finish(mut self) -> Result<String, Error> {
        if self.binary == Some(true) {
            // It ended before its first G-code block: read what's there.
            return Ok(bgcode_metadata(&self.head)?.unwrap_or_default());
        }
        let head = std::mem::take(&mut self.head);
        self.keep(&head)?;
        self.text.finish().map_err(|e| Error::Other(e.to_string()))
    }
}

/// The metadata of a binary G-code file (PrusaSlicer's `.bgcode`) as
/// G-code comments, once the file has reached its first G-code block.
/// `None` while more is needed.
pub fn bgcode_metadata(b: &[u8]) -> Result<Option<String>, Error> {
    let bad = |m: &str| Error::Other(format!("not a binary G-code file: {m}"));
    let u16_at = |i: usize| b.get(i..i + 2).map(|s| u16::from_le_bytes([s[0], s[1]]));
    let u32_at = |i: usize| {
        b.get(i..i + 4)
            .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    };
    if b.len() < 10 {
        return Ok(None);
    }
    if &b[..4] != b"GCDE" {
        return Err(bad("no GCDE header"));
    }
    let checksum = match u16_at(8) {
        Some(0) => 0,
        Some(1) => 4,
        _ => return Err(bad("unknown checksum")),
    };
    let mut out = String::new();
    let mut at = 10;
    loop {
        let (Some(kind), Some(compression), Some(size)) =
            (u16_at(at), u16_at(at + 2), u32_at(at + 4))
        else {
            return Ok(None);
        };
        let (header, stored) = if compression == 0 {
            (8, size as usize)
        } else {
            let Some(c) = u32_at(at + 8) else {
                return Ok(None);
            };
            (12, c as usize)
        };
        // The thumbnail's parameters are 6 bytes, everyone else's 2.
        let params = if kind == 5 { 6 } else { 2 };
        if kind == 1 {
            return Ok(Some(out));
        }
        let start = at + header + params;
        let end = start + stored;
        if b.len() < end + checksum {
            return Ok(None);
        }
        if out.len() > MAX_BGCODE_META_BYTES {
            return Err(too_large("the print file's metadata"));
        }
        if matches!(kind, 0 | 2 | 3 | 4) {
            let data = match compression {
                0 => b[start..end].to_vec(),
                1 => {
                    // The size the file gives is only a hint: what it
                    // unpacks to is counted, and stops at the limit.
                    let mut d = Vec::with_capacity((size as usize).min(64 * 1024));
                    ZlibDecoder::new(&b[start..end])
                        .take(MAX_BGCODE_META_BYTES as u64 + 1)
                        .read_to_end(&mut d)
                        .map_err(|e| bad(&e.to_string()))?;
                    d
                }
                // Heatshrink: PrusaSlicer only uses it for G-code blocks.
                _ => Vec::new(),
            };
            if out.len() + data.len() > MAX_BGCODE_META_BYTES {
                return Err(too_large("the print file's metadata"));
            }
            for line in String::from_utf8_lossy(&data).lines() {
                let Some((k, v)) = line.split_once('=') else {
                    continue;
                };
                let (k, v) = (k.trim(), v.trim());
                if kind == 0 && k == "Producer" {
                    out.push_str(&format!("; generated by {v}\n"));
                } else {
                    out.push_str(&format!("; {k} = {v}\n"));
                }
            }
        }
        at = end + checksum;
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use flate2::{Compression, write::ZlibEncoder};
    use std::io::Write;

    #[test]
    fn a_one_time_token_stays_out_of_the_log() {
        let token = reqwest::Url::parse("http://k1.local:7125/access/oneshot_token").unwrap();
        let shown = shown_answer(&token, br#"{"result":"ABCDEF123"}"#);
        assert!(!shown.contains("ABCDEF123"), "{shown}");
        let status = reqwest::Url::parse("http://k1.local:7125/printer/info").unwrap();
        assert!(shown_answer(&status, br#"{"result":{"state":"ready"}}"#).contains("ready"));
    }

    /// A small binary G-code file, as PrusaSlicer writes one.
    pub(crate) fn bgcode(producer: &str, print: &str, slicer: &str) -> Vec<u8> {
        let mut f = b"GCDE".to_vec();
        f.extend(1u32.to_le_bytes());
        f.extend(1u16.to_le_bytes());
        let block = |f: &mut Vec<u8>, kind: u16, deflate: bool, params: &[u8], data: &[u8]| {
            f.extend(kind.to_le_bytes());
            if deflate {
                let mut z = ZlibEncoder::new(Vec::new(), Compression::default());
                z.write_all(data).unwrap();
                let z = z.finish().unwrap();
                f.extend(1u16.to_le_bytes());
                f.extend((data.len() as u32).to_le_bytes());
                f.extend((z.len() as u32).to_le_bytes());
                f.extend(params);
                f.extend(&z);
            } else {
                f.extend(0u16.to_le_bytes());
                f.extend((data.len() as u32).to_le_bytes());
                f.extend(params);
                f.extend(data);
            }
            f.extend([0, 0, 0, 0]);
        };
        block(
            &mut f,
            0,
            false,
            &[0, 0],
            format!("Producer={producer}\n").as_bytes(),
        );
        block(
            &mut f,
            3,
            true,
            &[0, 0],
            b"printer_model=MK4S\nfilament_type=PETG\n",
        );
        block(
            &mut f,
            5,
            false,
            &[0, 0, 16, 0, 16, 0],
            b"\x89PNG not really",
        );
        block(&mut f, 4, true, &[0, 0], print.as_bytes());
        block(&mut f, 2, true, &[0, 0], slicer.as_bytes());
        block(&mut f, 1, false, &[1, 0], b"G1 X1\n");
        f
    }

    #[test]
    fn addresses() {
        assert_eq!(
            base_url("192.168.1.9", Some(7125)),
            "http://192.168.1.9:7125"
        );
        assert_eq!(
            base_url("voron.local:80", Some(7125)),
            "http://voron.local:80"
        );
        assert_eq!(base_url("fe80::1", Some(7125)), "http://[fe80::1]:7125");
        assert_eq!(base_url("[fe80::1]:7125", Some(1)), "http://[fe80::1]:7125");
        assert_eq!(base_url("mk4.local", None), "http://mk4.local");
        assert_eq!(base_url("fe80::1", None), "http://[fe80::1]");
    }

    #[test]
    fn grams_from_binary_gcode() {
        let f = bgcode(
            "PrusaSlicer 2.8.1+linux",
            "filament used [mm]=1000.00, 200.00\nfilament used [g]=12.50, 2.40\n",
            "filament_settings_id=\"Prusament PETG\";\"Prusament PLA\"\nfilament_type=PETG;PLA\n\
             filament_colour=#FF8000;#000000\n",
        );
        // Not enough yet: the G-code block isn't reached.
        assert_eq!(bgcode_metadata(&f[..40]).unwrap(), None);
        let text = bgcode_metadata(&f).unwrap().unwrap();
        let p = gcode::parse(&text);
        assert_eq!(p.slicer.as_deref(), Some("PrusaSlicer 2.8.1+linux"));
        assert_eq!(p.slots.len(), 2);
        assert_eq!(p.slots[0].grams.to_string(), "12.50");
        assert_eq!(p.slots[0].profile.as_deref(), Some("Prusament PETG"));
        assert_eq!(p.slots[1].color_hex.as_deref(), Some("#000000"));
        assert!(bgcode_metadata(b"; G-code text").is_err());
    }

    #[test]
    fn a_huge_print_file_takes_little_memory() {
        // 64 MB of moves, then what the print used.
        let mut file = Download::default();
        let moves = b"G1 X10.000 Y10.000 E0.01234\n;TYPE:Outer wall\n".repeat(16 * 1024);
        for _ in 0..(64 * 1024 * 1024 / moves.len()) {
            assert!(file.push(&moves).unwrap().is_none());
            assert!(file.head.capacity() <= moves.len());
        }
        file.push(b"; filament used [g] = 12.5\n").unwrap();
        let text = file.finish().unwrap();
        assert_eq!(text, "; filament used [g] = 12.5\n");
        assert_eq!(gcode::parse(&text).slots[0].grams.to_string(), "12.5");
    }

    #[test]
    fn a_hostile_print_file_is_refused() {
        // One line that never ends: nothing is kept of it.
        let mut file = Download::default();
        for _ in 0..64 {
            file.push(&vec![b'x'; 1024 * 1024]).unwrap();
        }
        assert_eq!(file.finish().unwrap(), "");

        // Binary G-code that never reaches its G-code: stopped at the limit.
        let mut file = Download::default();
        let mut start = b"GCDE".to_vec();
        start.extend(1u32.to_le_bytes());
        start.extend(0u16.to_le_bytes());
        // A thumbnail block that says it is 4 GB long.
        start.extend(5u16.to_le_bytes());
        start.extend(0u16.to_le_bytes());
        start.extend(u32::MAX.to_le_bytes());
        assert!(file.push(&start).unwrap().is_none());
        let refused = (0..40).find_map(|_| file.push(&vec![0u8; 1024 * 1024]).err());
        assert!(
            refused.is_some_and(|e| e.to_string().contains("too large")),
            "an endless binary file is refused"
        );
        assert!(file.head.len() <= MAX_BGCODE_HEAD_BYTES + 2 * 1024 * 1024);

        // Metadata that unpacks to far more than it says: 64 MB from 64 KB.
        let mut bomb = b"GCDE".to_vec();
        bomb.extend(1u32.to_le_bytes());
        bomb.extend(0u16.to_le_bytes());
        let mut z = ZlibEncoder::new(Vec::new(), Compression::best());
        z.write_all(&vec![b'a'; 64 * 1024 * 1024]).unwrap();
        let z = z.finish().unwrap();
        bomb.extend(4u16.to_le_bytes());
        bomb.extend(1u16.to_le_bytes());
        bomb.extend(16u32.to_le_bytes());
        bomb.extend((z.len() as u32).to_le_bytes());
        bomb.extend([0, 0]);
        bomb.extend(&z);
        let e = bgcode_metadata(&bomb).unwrap_err();
        assert!(e.to_string().contains("too large"), "{e}");
    }

    #[tokio::test]
    async fn a_printers_answer_is_read_up_to_a_limit() {
        let answer = |body: Vec<u8>| reqwest::Response::from(axum::http::Response::new(body));
        let v = json_within(answer(br#"{"result": {"ok": true}}"#.to_vec()), 64)
            .await
            .unwrap();
        assert_eq!(v["result"]["ok"], true);
        let long = format!("[{}0]", "0,".repeat(1000)).into_bytes();
        let e = json_within(answer(long), 64).await.unwrap_err();
        assert!(e.to_string().contains("too large"), "{e}");
        let e = json(answer(b"<html>not a printer</html>".to_vec()))
            .await
            .unwrap_err();
        assert!(e.to_string().contains("isn't JSON"), "{e}");
    }

    #[test]
    fn one_tray_per_tool() {
        let t = tool_trays(1, None);
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].label, "Extruder");
        assert_eq!(tool_trays(5, None)[4].label, "Tool T4");
    }
}
