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
    /// it open), it is emptied instead: the limit counts for more. When it
    /// can't be emptied either, the next line tries again.
    fn turn(&mut self) {
        let path = self.dir.join(FILE);
        // Emptied through a handle of its own: one that only appends isn't
        // allowed to on Windows.
        let moved = std::fs::rename(&path, self.dir.join(OLD_FILE)).is_ok();
        if !moved && File::create(&path).is_err() {
            return;
        }
        if let Ok(file) = OpenOptions::new().create(true).append(true).open(&path) {
            self.file = file;
            self.length = 0;
        }
    }
}

impl Write for LogFile {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.length > 0 && self.length + bytes.len() as u64 > self.most {
            self.turn();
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

    #[test]
    #[cfg(windows)]
    fn it_goes_on_while_something_has_the_file_open() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = std::env::temp_dir().join(format!("rollcall-tray-held-{}", std::process::id()));
        let mut log = LogFile::open_with(&dir, 10).unwrap();
        log.write_all(b"one one\n").unwrap();
        // Others may read and write it, but not move it (FILE_SHARE_READ
        // and FILE_SHARE_WRITE).
        let held = OpenOptions::new()
            .read(true)
            .share_mode(1 | 2)
            .open(dir.join(FILE))
            .unwrap();
        log.write_all(b"two two\n").unwrap();
        log.write_all(b"three\n").unwrap();
        assert_eq!(std::fs::read_to_string(dir.join(FILE)).unwrap(), "three\n");
        drop((held, log));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
