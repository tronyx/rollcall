//! Password-protected backups: the whole zip, encrypted so that the file is
//! of no use without the password, wherever it is copied to.
//!
//! The construction is the usual one for encrypting a large file with a
//! password, and nothing in it is Rollcall's own invention:
//!
//! - The key: Argon2id (RFC 9106; 64 MiB, 3 passes, 4 lanes, its second
//!   recommended setting) over the password and a random 16-byte salt, to
//!   32 bytes. The settings are written in the file, so they can be raised
//!   later and old files still open.
//! - The cipher: ChaCha20-Poly1305 (RFC 8439) over chunks of 64 KiB, each
//!   with its own nonce, in the STREAM construction (Hoang, Reyhanitabar,
//!   Rogaway, Vizár 2015; what `age` and Tink use): the nonce is a random
//!   7-byte prefix, the chunk's number as 4 bytes big-endian, and one last
//!   byte that is 1 for the final chunk and 0 otherwise. So chunks can't be
//!   reordered, dropped or repeated, and a file cut short doesn't open.
//!   The header is each chunk's associated data, so it can't be changed
//!   either.
//!
//! The file, all numbers little-endian:
//!
//! ```text
//!  0   8  "RCBKENC1"
//!  8   1  key derivation: 1 = Argon2id v1.3
//!  9   4  Argon2 memory, in KiB
//! 13   4  Argon2 passes
//! 17   4  Argon2 lanes
//! 21  16  salt
//! 37   4  bytes of plain data in a chunk (65536)
//! 41   7  nonce prefix
//! 48  16  key check: the tag of an empty message, sealed with the nonce
//!         prefix, FF FF FF FF, 02 (a nonce no chunk has) and the 48
//!         bytes before it as associated data
//! 64      the chunks, each its encrypted bytes and a 16-byte tag; every
//!         chunk but the last is full, and the last is empty only when
//!         there is no data at all
//! ```
//!
//! The key check is what tells a wrong password (it doesn't match) from a
//! damaged file (it matches, and a chunk doesn't).
//!
//! Chunks decrypt on their own, so a backup is read in place (the zip
//! reader seeks) without the plain file ever being written to disk.

use argon2::{Algorithm, Argon2, Params, Version};
use ring::{
    aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey},
    rand::{SecureRandom, SystemRandom},
};
use std::{
    io::{self, Read, Seek, SeekFrom, Write},
    path::Path,
};

const MAGIC: &[u8; 8] = b"RCBKENC1";
const KDF_ARGON2ID: u8 = 1;
/// The settings, salt and nonce prefix: what every chunk is bound to.
const FIXED_LEN: usize = 48;
const TAG_LEN: usize = 16;
/// Everything before the first chunk.
pub const HEADER_LEN: usize = FIXED_LEN + TAG_LEN;
const SALT_LEN: usize = 16;
const PREFIX_LEN: usize = 7;

/// What new backups are written with.
const MEMORY_KIB: u32 = 64 * 1024;
const PASSES: u32 = 3;
const LANES: u32 = 4;
const CHUNK: u32 = 64 * 1024;

/// The most a file may ask of this server to open it: a header is read
/// before the password is known to be right.
const MAX_MEMORY_KIB: u32 = 1024 * 1024;
const MAX_PASSES: u32 = 64;
const MAX_LANES: u32 = 16;
const MAX_CHUNK: u32 = 4 * 1024 * 1024;

/// The shortest backup password taken.
pub const MIN_PASSWORD_CHARS: usize = 8;

/// Why a protected backup didn't open.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum Locked {
    #[error("This backup is protected with a password. Enter it to go on.")]
    NeedsPassword,
    #[error("That isn't this backup's password.")]
    WrongPassword,
    #[error("This protected backup is damaged or was cut short ({0}).")]
    Damaged(&'static str),
}

fn damaged(what: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, Locked::Damaged(what))
}

/// The key of one protected file, with the file's header.
#[derive(Clone)]
pub struct Key {
    key: LessSafeKey,
    header: [u8; FIXED_LEN],
    chunk: usize,
}

fn derive(password: &str, salt: &[u8], memory_kib: u32, passes: u32, lanes: u32) -> LessSafeKey {
    let params = Params::new(memory_kib, passes, lanes, Some(32)).expect("Argon2 settings");
    let mut bytes = [0u8; 32];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), salt, &mut bytes)
        .expect("Argon2");
    LessSafeKey::new(UnboundKey::new(&CHACHA20_POLY1305, &bytes).expect("a 32-byte key"))
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().expect("4 bytes"))
}

impl Key {
    /// A key for a new file: a new salt and nonce prefix every time. Slow
    /// on purpose; call it off the async threads.
    pub fn new(password: &str) -> Self {
        Self::with_cost(password, MEMORY_KIB, PASSES, LANES)
    }

    fn with_cost(password: &str, memory_kib: u32, passes: u32, lanes: u32) -> Self {
        let mut header = [0u8; FIXED_LEN];
        header[..8].copy_from_slice(MAGIC);
        header[8] = KDF_ARGON2ID;
        header[9..13].copy_from_slice(&memory_kib.to_le_bytes());
        header[13..17].copy_from_slice(&passes.to_le_bytes());
        header[17..21].copy_from_slice(&lanes.to_le_bytes());
        SystemRandom::new()
            .fill(&mut header[21..21 + SALT_LEN])
            .expect("the system's random numbers");
        header[37..41].copy_from_slice(&CHUNK.to_le_bytes());
        SystemRandom::new()
            .fill(&mut header[41..])
            .expect("the system's random numbers");
        Self {
            key: derive(password, &header[21..37], memory_kib, passes, lanes),
            header,
            chunk: CHUNK as usize,
        }
    }

    /// The key of the file this header starts, from its password. Whether
    /// the password is right shows when the key check is compared
    /// ([`Reader::new`]).
    fn for_header(header: [u8; FIXED_LEN], password: &str) -> Result<Self, Locked> {
        if &header[..8] != MAGIC {
            return Err(Locked::Damaged("not a protected backup"));
        }
        if header[8] != KDF_ARGON2ID {
            return Err(Locked::Damaged("made by a newer version of Rollcall"));
        }
        let (memory, passes, lanes) =
            (u32_at(&header, 9), u32_at(&header, 13), u32_at(&header, 17));
        let chunk = u32_at(&header, 37);
        let sane = (8 * lanes..=MAX_MEMORY_KIB).contains(&memory)
            && (1..=MAX_PASSES).contains(&passes)
            && (1..=MAX_LANES).contains(&lanes)
            && (1..=MAX_CHUNK).contains(&chunk);
        if !sane {
            return Err(Locked::Damaged("its header makes no sense"));
        }
        Ok(Self {
            key: derive(password, &header[21..37], memory, passes, lanes),
            header,
            chunk: chunk as usize,
        })
    }

    /// The nonce of the key check, which no chunk has.
    fn check_nonce(&self) -> Nonce {
        let mut nonce = [0xFFu8; 12];
        nonce[..PREFIX_LEN].copy_from_slice(&self.header[41..]);
        nonce[11] = 2;
        Nonce::assume_unique_for_key(nonce)
    }

    /// What the header ends with: only the right key gives it.
    fn check_tag(&self) -> [u8; TAG_LEN] {
        let tag = self
            .key
            .seal_in_place_separate_tag(self.check_nonce(), Aad::from(&self.header), &mut [])
            .expect("sealing nothing");
        tag.as_ref().try_into().expect("a 16-byte tag")
    }

    /// Whether `tag` is this key's check: false for another password.
    fn fits(&self, tag: [u8; TAG_LEN]) -> bool {
        let mut tag = tag;
        self.key
            .open_in_place(self.check_nonce(), Aad::from(&self.header), &mut tag)
            .is_ok()
    }

    fn nonce(&self, index: u64, last: bool) -> io::Result<Nonce> {
        let index = u32::try_from(index).map_err(|_| damaged("too many chunks"))?;
        let mut nonce = [0u8; 12];
        nonce[..PREFIX_LEN].copy_from_slice(&self.header[41..]);
        nonce[PREFIX_LEN..11].copy_from_slice(&index.to_be_bytes());
        nonce[11] = u8::from(last);
        Ok(Nonce::assume_unique_for_key(nonce))
    }
}

/// Whether the file at `path` is a protected backup, by how it starts.
pub fn is_protected(path: &Path) -> io::Result<bool> {
    let mut start = [0u8; 8];
    let mut file = std::fs::File::open(path)?;
    let mut read = 0;
    while read < start.len() {
        match file.read(&mut start[read..])? {
            0 => return Ok(false),
            n => read += n,
        }
    }
    Ok(&start == MAGIC)
}

/// The key of the protected backup at `path`, from its password. Slow on
/// purpose; call it off the async threads. A wrong password is told here.
pub fn unlock(path: &Path, password: &str) -> Result<Key, Locked> {
    let mut file = std::fs::File::open(path).map_err(|_| Locked::Damaged("it can't be read"))?;
    let mut header = [0u8; FIXED_LEN];
    file.read_exact(&mut header)
        .map_err(|_| Locked::Damaged("it ends inside its header"))?;
    let key = Key::for_header(header, password)?;
    Reader::new(file, key.clone())?;
    Ok(key)
}

impl Key {
    /// Reads the protected backup at `path`, which this is the key of.
    pub fn reader(&self, path: &Path) -> io::Result<Reader<std::fs::File>> {
        Reader::new(std::fs::File::open(path)?, self.clone())
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
    }
}

/// Encrypts what is written to it into `inner`. Call [`Writer::finish`]
/// at the end, or the file is cut short and won't open.
pub struct Writer<W: Write> {
    inner: W,
    key: Key,
    buf: Vec<u8>,
    index: u64,
    started: bool,
}

impl<W: Write> Writer<W> {
    pub fn new(inner: W, key: Key) -> Self {
        let buf = Vec::with_capacity(key.chunk + TAG_LEN);
        Self {
            inner,
            key,
            buf,
            index: 0,
            started: false,
        }
    }

    fn seal(&mut self, last: bool) -> io::Result<()> {
        if !self.started {
            self.inner.write_all(&self.key.header)?;
            self.inner.write_all(&self.key.check_tag())?;
            self.started = true;
        }
        let nonce = self.key.nonce(self.index, last)?;
        self.key
            .key
            .seal_in_place_append_tag(nonce, Aad::from(&self.key.header), &mut self.buf)
            .map_err(|_| io::Error::other("encrypting the backup"))?;
        self.inner.write_all(&self.buf)?;
        self.buf.clear();
        self.index += 1;
        Ok(())
    }

    /// Writes the last chunk and hands the file back.
    pub fn finish(mut self) -> io::Result<W> {
        self.seal(true)?;
        self.inner.flush()?;
        Ok(self.inner)
    }
}

impl<W: Write> Write for Writer<W> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if data.is_empty() {
            return Ok(0);
        }
        // A full chunk is only sealed once more data comes, so the chunk
        // that turns out to be the last is sealed as the last.
        if self.buf.len() == self.key.chunk {
            self.seal(false)?;
        }
        let room = self.key.chunk - self.buf.len();
        let take = room.min(data.len());
        self.buf.extend_from_slice(&data[..take]);
        Ok(take)
    }

    fn flush(&mut self) -> io::Result<()> {
        // What is buffered can't go out before it's known whether it is
        // the last chunk.
        Ok(())
    }
}

/// Reads a protected backup as the plain bytes it holds, a chunk at a time.
pub struct Reader<R: Read + Seek> {
    inner: R,
    key: Key,
    /// How many chunks the file has, and how long the plain data is.
    chunks: u64,
    len: u64,
    pos: u64,
    /// The chunk that was decrypted last.
    held: Option<(u64, Vec<u8>)>,
}

impl<R: Read + Seek> Reader<R> {
    /// `inner` is the whole file, header included. The key check is
    /// compared here, which is where a wrong password shows, and the first
    /// chunk is opened.
    pub fn new(mut inner: R, key: Key) -> Result<Self, Locked> {
        let unreadable = |_| Locked::Damaged("it can't be read");
        let mut tag = [0u8; TAG_LEN];
        inner
            .seek(SeekFrom::Start(FIXED_LEN as u64))
            .map_err(unreadable)?;
        inner
            .read_exact(&mut tag)
            .map_err(|_| Locked::Damaged("it ends inside its header"))?;
        if !key.fits(tag) {
            return Err(Locked::WrongPassword);
        }
        let total = inner.seek(SeekFrom::End(0)).map_err(unreadable)?;
        let body = total
            .checked_sub(HEADER_LEN as u64)
            .filter(|b| *b >= TAG_LEN as u64)
            .ok_or(Locked::Damaged("it ends before its first chunk"))?;
        let sealed = (key.chunk + TAG_LEN) as u64;
        let chunks = body.div_ceil(sealed);
        let last = body - (chunks - 1) * sealed;
        if last < TAG_LEN as u64 {
            return Err(Locked::Damaged("its last chunk is cut short"));
        }
        let mut reader = Self {
            inner,
            len: body - chunks * TAG_LEN as u64,
            chunks,
            key,
            pos: 0,
            held: None,
        };
        reader.load(0).map_err(|e| {
            if e.kind() == io::ErrorKind::InvalidData {
                Locked::Damaged("its first chunk doesn't match its key")
            } else {
                Locked::Damaged("it can't be read")
            }
        })?;
        Ok(reader)
    }

    /// The length of the plain data.
    pub fn plain_len(&self) -> u64 {
        self.len
    }

    fn load(&mut self, index: u64) -> io::Result<()> {
        if self.held.as_ref().is_some_and(|(i, _)| *i == index) {
            return Ok(());
        }
        let sealed = (self.key.chunk + TAG_LEN) as u64;
        let last = index + 1 == self.chunks;
        let size = if last {
            self.len + self.chunks * TAG_LEN as u64 - index * sealed
        } else {
            sealed
        };
        let mut buf = vec![0u8; size as usize];
        self.inner
            .seek(SeekFrom::Start(HEADER_LEN as u64 + index * sealed))?;
        self.inner.read_exact(&mut buf)?;
        let nonce = self.key.nonce(index, last)?;
        let plain = self
            .key
            .key
            .open_in_place(nonce, Aad::from(&self.key.header), &mut buf)
            .map_err(|_| damaged("a chunk doesn't match its key"))?
            .len();
        buf.truncate(plain);
        self.held = Some((index, buf));
        Ok(())
    }
}

impl<R: Read + Seek> Read for Reader<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.pos >= self.len || out.is_empty() {
            return Ok(0);
        }
        let index = self.pos / self.key.chunk as u64;
        self.load(index)?;
        let chunk = &self.held.as_ref().expect("just loaded").1;
        let at = (self.pos % self.key.chunk as u64) as usize;
        let n = out.len().min(chunk.len().saturating_sub(at));
        out[..n].copy_from_slice(&chunk[at..at + n]);
        self.pos += n as u64;
        Ok(n)
    }
}

impl<R: Read + Seek> Seek for Reader<R> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let target = match to {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::End(n) => self.len.checked_add_signed(n),
            SeekFrom::Current(n) => self.pos.checked_add_signed(n),
        };
        self.pos = target
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "seek before the start"))?;
        Ok(self.pos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// Tests derive keys cheaply; the cost is in the header either way.
    fn key(password: &str) -> Key {
        Key::with_cost(password, 64, 1, 1)
    }

    fn sealed(key: &Key, plain: &[u8]) -> Vec<u8> {
        let mut w = Writer::new(Vec::new(), key.clone());
        // In uneven pieces, as a zip writer would.
        for piece in plain.chunks(7919) {
            w.write_all(piece).unwrap();
        }
        w.finish().unwrap()
    }

    fn opened(file: &[u8], password: &str) -> Result<Vec<u8>, Locked> {
        let header: [u8; FIXED_LEN] = file
            .get(..FIXED_LEN)
            .ok_or(Locked::Damaged("short"))?
            .try_into()
            .unwrap();
        let key = Key::for_header(header, password)?;
        let mut r = Reader::new(Cursor::new(file.to_vec()), key)?;
        let mut out = Vec::new();
        r.read_to_end(&mut out)
            .map_err(|_| Locked::Damaged("a chunk"))?;
        Ok(out)
    }

    fn data(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i * 31 % 251) as u8).collect()
    }

    #[test]
    fn what_goes_in_comes_out_at_every_size() {
        let k = key("correct horse battery");
        let chunk = CHUNK as usize;
        for len in [0, 1, chunk - 1, chunk, chunk + 1, 2 * chunk, 3 * chunk + 17] {
            let plain = data(len);
            let file = sealed(&k, &plain);
            let chunks = len.div_ceil(chunk).max(1);
            assert_eq!(file.len(), HEADER_LEN + len + chunks * TAG_LEN, "{len}");
            assert_eq!(opened(&file, "correct horse battery").unwrap(), plain);
            // Nothing of the plain data shows in the file.
            if len >= 64 {
                assert!(!file.windows(32).any(|w| w == &plain[..32]));
            }
        }
    }

    #[test]
    fn a_wrong_password_is_told_apart() {
        let file = sealed(&key("the right one"), &data(1000));
        assert_eq!(opened(&file, "the wrong one"), Err(Locked::WrongPassword));
        assert_eq!(opened(&file, "the right one").unwrap().len(), 1000);
    }

    #[test]
    fn a_changed_or_shortened_file_does_not_open() {
        let k = key("pw pw pw pw");
        let chunk = CHUNK as usize;
        let plain = data(2 * chunk + 100);
        let file = sealed(&k, &plain);
        let sealed_chunk = chunk + TAG_LEN;

        // A byte flipped in the second chunk: the first still reads.
        let mut flipped = file.clone();
        flipped[HEADER_LEN + sealed_chunk + 5] ^= 1;
        assert!(matches!(
            opened(&flipped, "pw pw pw pw"),
            Err(Locked::Damaged(_))
        ));

        // Cut after the second chunk: it was not sealed as the last one.
        let cut = &file[..HEADER_LEN + 2 * sealed_chunk];
        assert!(opened(cut, "pw pw pw pw").is_err());
        // Cut in the middle of a chunk.
        assert!(opened(&file[..file.len() - 40], "pw pw pw pw").is_err());
        // Cut inside the header, or to nothing but the header.
        assert!(opened(&file[..20], "pw pw pw pw").is_err());
        assert!(opened(&file[..FIXED_LEN + 3], "pw pw pw pw").is_err());
        assert!(opened(&file[..HEADER_LEN], "pw pw pw pw").is_err());
        // All of these are damage, with the right password: only a wrong
        // password is called one.
        assert!(matches!(
            opened(&file[..file.len() - 40], "pw pw pw pw"),
            Err(Locked::Damaged(_))
        ));
        let mut first = file.clone();
        first[HEADER_LEN + 9] ^= 1;
        assert!(matches!(
            opened(&first, "pw pw pw pw"),
            Err(Locked::Damaged(_))
        ));
        assert_eq!(opened(&file, "pw pw pw pW"), Err(Locked::WrongPassword));

        // The first two chunks swapped.
        let mut swapped = file.clone();
        let (a, b) = swapped[HEADER_LEN..].split_at_mut(sealed_chunk);
        a.swap_with_slice(&mut b[..sealed_chunk]);
        assert!(opened(&swapped, "pw pw pw pw").is_err());

        // A header that says something else (a cheaper key derivation,
        // another nonce prefix) no longer fits the key check.
        let mut header = file.clone();
        header[13] ^= 2;
        assert!(opened(&header, "pw pw pw pw").is_err());
        let mut prefix = file.clone();
        prefix[44] ^= 1;
        assert!(opened(&prefix, "pw pw pw pw").is_err());
    }

    #[test]
    fn it_reads_from_anywhere() {
        let k = key("seek seek seek");
        let chunk = CHUNK as usize;
        let plain = data(3 * chunk + 4321);
        let file = sealed(&k, &plain);
        let mut r = Reader::new(Cursor::new(file), k).unwrap();
        assert_eq!(r.plain_len(), plain.len() as u64);
        for (from, len) in [
            (0usize, 10usize),
            (chunk - 3, 10),
            (2 * chunk + 100, 5000),
            (plain.len() - 7, 7),
        ] {
            r.seek(SeekFrom::Start(from as u64)).unwrap();
            let mut got = vec![0u8; len];
            r.read_exact(&mut got).unwrap();
            assert_eq!(got, plain[from..from + len], "{from}");
        }
        assert_eq!(r.seek(SeekFrom::End(-4)).unwrap(), plain.len() as u64 - 4);
        let mut tail = Vec::new();
        r.read_to_end(&mut tail).unwrap();
        assert_eq!(tail, plain[plain.len() - 4..]);
        assert!(
            r.seek(SeekFrom::Current(-(plain.len() as i64) - 1))
                .is_err()
        );
    }

    #[test]
    fn two_files_with_one_password_share_nothing() {
        let a = sealed(&key("same password"), b"the same data");
        let b = sealed(&key("same password"), b"the same data");
        assert_ne!(a[21..37], b[21..37], "the salt");
        assert_ne!(a[HEADER_LEN..], b[HEADER_LEN..]);
    }

    #[test]
    fn new_files_use_the_documented_settings() {
        let k = Key::new("a real password");
        assert_eq!(&k.header[..8], MAGIC);
        assert_eq!(k.header[8], KDF_ARGON2ID);
        assert_eq!(u32_at(&k.header, 9), 64 * 1024);
        assert_eq!(u32_at(&k.header, 13), 3);
        assert_eq!(u32_at(&k.header, 17), 4);
        assert_eq!(u32_at(&k.header, 37), 65536);
        // And a header asking for more than this server gives is refused
        // before any work is done.
        let mut greedy = k.header;
        greedy[9..13].copy_from_slice(&(MAX_MEMORY_KIB + 1).to_le_bytes());
        assert!(matches!(
            Key::for_header(greedy, "a real password"),
            Err(Locked::Damaged(_))
        ));
    }
}
