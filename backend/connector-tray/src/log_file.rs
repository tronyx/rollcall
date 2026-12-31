//! The log, in a file that can't grow for good: at [`MOST`] bytes it
//! becomes the old one, in place of the one before it.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub const FILE: &str = "connector.log";
pub const OLD_FILE: &str = "connector.old.log";
const MOST: u64 = 1024 * 1024;

pub struct LogFile {
    dir: PathBuf,
    file: File,
    length: u64,
    most: u64,
}

impl LogFile {
    /// The log in `dir`, which is made when it isn't there. What an
    /// earlier start wrote is kept.
    pub fn open(dir: &Path) -> io::Result<LogFile> {
        LogFile::open_with(dir, MOST)
    }

    fn open_with(dir: &Path, most: u64) -> io::Result<LogFile> {
        std::fs::create_dir_all(dir)?;
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join(FILE))?;
        Ok(LogFile {
            dir: dir.to_owned(),
            length: file.metadata()?.len(),
            file,
            most,
        })
    }

    /// Starts a new file. When the old one can't be moved (something has
    /// it open), it is emptied instead: the limit counts for more.
    fn turn(&mut self) -> io::Result<()> {
        let path = self.dir.join(FILE);
        if std::fs::rename(&path, self.dir.join(OLD_FILE)).is_ok() {
            self.file = OpenOptions::new().create(true).append(true).open(&path)?;
        } else {
            self.file.set_len(0)?;
        }
        self.length = 0;
        Ok(())
    }
}

impl Write for LogFile {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.length > 0 && self.length + bytes.len() as u64 > self.most {
            self.turn()?;
        }
        let n = self.file.write(bytes)?;
        self.length += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_stays_small_and_keeps_one_old_file() {
        let dir = std::env::temp_dir().join(format!("rollcall-tray-log-{}", std::process::id()));
        let read = |name| std::fs::read_to_string(dir.join(name)).unwrap();
        let mut log = LogFile::open_with(&dir, 10).unwrap();
        log.write_all(b"one 1\n").unwrap();
        drop(log);
        // A restart goes on in the same file.
        let mut log = LogFile::open_with(&dir, 10).unwrap();
        log.write_all(b"2\n").unwrap();
        assert_eq!(read(FILE), "one 1\n2\n");
        log.write_all(b"three\n").unwrap();
        assert_eq!(
            (read(OLD_FILE), read(FILE)),
            ("one 1\n2\n".into(), "three\n".into())
        );
        // A line longer than the limit is still written whole.
        log.write_all(b"a line of its own\n").unwrap();
        assert_eq!(read(FILE), "a line of its own\n");
        assert_eq!(read(OLD_FILE), "three\n");
        drop(log);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
