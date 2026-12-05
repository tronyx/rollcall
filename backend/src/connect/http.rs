//! What the printers Rollcall polls over HTTP share: the address, errors
//! in plain terms, and reading a print's grams from a downloaded file.

use crate::{
    gcode::{self, SlicedPrint, keep_line},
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
/// address and doesn't follow redirects.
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
            }
        })
        .collect()
}

/// Reads a print's grams from a G-code or binary G-code download, keeping
/// only what's needed: the comment lines of G-code, and the metadata at
/// the start of binary G-code, which stops the download there.
pub async fn read_print(mut res: reqwest::Response) -> Result<Option<SlicedPrint>, Error> {
    let mut buf = Vec::<u8>::new();
    let mut text = Lines::default();
    let mut binary = None;
    while let Some(chunk) = res.chunk().await? {
        buf.extend_from_slice(&chunk);
        if binary.is_none() && buf.len() >= 4 {
            binary = Some(buf.starts_with(b"GCDE"));
        }
        match binary {
            Some(true) => {
                if let Some(meta) = bgcode_metadata(&buf)? {
                    return Ok(parsed(&meta));
                }
            }
            Some(false) => {
                while let Some(i) = buf.iter().position(|b| *b == b'\n') {
                    let line: Vec<u8> = buf.drain(..=i).collect();
                    text.push(&line[..line.len() - 1]);
                }
            }
            None => {}
        }
    }
    if binary == Some(true) {
        // It ended before its first G-code block: read what's there.
        return Ok(bgcode_metadata(&buf)?.and_then(|m| parsed(&m)));
    }
    text.push(&buf);
    Ok(parsed(&text.text))
}

fn parsed(text: &str) -> Option<SlicedPrint> {
    let p = gcode::parse(text);
    (!p.slots.is_empty()).then_some(p)
}

/// The comment lines Rollcall reads, as the slicer script keeps them.
#[derive(Default)]
struct Lines {
    text: String,
    in_block: bool,
}

impl Lines {
    fn push(&mut self, line: &[u8]) {
        let line = String::from_utf8_lossy(line);
        let line = line.trim_end_matches('\r');
        // PrusaSlicer writes its settings between
        // `; prusaslicer_config = begin` and `= end`.
        if line.ends_with("_BLOCK_START") || line == "; prusaslicer_config = begin" {
            self.in_block = true;
        }
        if keep_line(line, self.in_block) {
            self.text.push_str(line);
            self.text.push('\n');
        }
        if line.ends_with("_BLOCK_END") || line == "; prusaslicer_config = end" {
            self.in_block = false;
        }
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
        if matches!(kind, 0 | 2 | 3 | 4) {
            let data = match compression {
                0 => b[start..end].to_vec(),
                1 => {
                    let mut d = Vec::with_capacity(size as usize);
                    ZlibDecoder::new(&b[start..end])
                        .read_to_end(&mut d)
                        .map_err(|e| bad(&e.to_string()))?;
                    d
                }
                // Heatshrink: PrusaSlicer only uses it for G-code blocks.
                _ => Vec::new(),
            };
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
    fn one_tray_per_tool() {
        let t = tool_trays(1, None);
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].label, "Extruder");
        assert_eq!(tool_trays(5, None)[4].label, "Tool T4");
    }
}
