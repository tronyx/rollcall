//! Downloads a file from a printer's storage over implicit FTPS (TLS from
//! the start, port 990), as Bambu Lab printers serve it. Data connections
//! are protected too, resuming the control connection's TLS session.

use super::tls;
use rustls::ClientConfig;
use std::{io, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpStream,
    time::timeout,
};
use tokio_rustls::client::TlsStream;

/// The biggest file fetched; a print's 3MF is usually a few megabytes.
const MAX_FILE: usize = 512 * 1024 * 1024;
const STEP: Duration = Duration::from_secs(20);

pub struct Ftps {
    control: BufReader<TlsStream<TcpStream>>,
    config: Arc<ClientConfig>,
    host: String,
    /// Checks the data connection's address too.
    public_only: bool,
}

fn err(msg: impl Into<String>) -> io::Error {
    io::Error::other(msg.into())
}

async fn step<T>(f: impl Future<Output = io::Result<T>>) -> io::Result<T> {
    timeout(STEP, f)
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "the printer stopped answering"))?
}

/// The port from a `227 Entering Passive Mode (h1,h2,h3,h4,p1,p2)` reply.
fn passive_port(reply: &str) -> Option<u16> {
    let inner = reply.split('(').nth(1)?.split(')').next()?;
    let n: Vec<u16> = inner
        .split(',')
        .filter_map(|x| x.trim().parse().ok())
        .collect();
    (n.len() == 6).then(|| n[4] * 256 + n[5])
}

impl Ftps {
    pub async fn login(
        config: Arc<ClientConfig>,
        host: &str,
        port: u16,
        user: &str,
        password: &str,
        public_only: bool,
    ) -> io::Result<Self> {
        let stream = step(tls::connect(&config, host, port, public_only)).await?;
        let mut c = Self {
            control: BufReader::new(stream),
            config,
            host: host.to_string(),
            public_only,
        };
        c.expect(&[220]).await?;
        c.command(&format!("USER {user}"), &[230, 331]).await?;
        let code = c
            .command(&format!("PASS {password}"), &[230, 202, 530])
            .await?;
        if code == 530 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "the printer refused the access code",
            ));
        }
        c.command("PBSZ 0", &[200]).await?;
        c.command("PROT P", &[200]).await?;
        c.command("TYPE I", &[200]).await?;
        Ok(c)
    }

    /// Reads one reply: its code and its text.
    async fn reply(&mut self) -> io::Result<(u16, String)> {
        let mut text = String::new();
        loop {
            let mut line = String::new();
            if step(self.control.read_line(&mut line)).await? == 0 {
                return Err(err("the printer closed the FTP connection"));
            }
            text.push_str(&line);
            let b = line.as_bytes();
            if b.len() >= 4 && b[..3].iter().all(u8::is_ascii_digit) && b[3] == b' ' {
                let code = line[..3].parse().unwrap_or(0);
                return Ok((code, text));
            }
        }
    }

    async fn expect(&mut self, codes: &[u16]) -> io::Result<(u16, String)> {
        let (code, text) = self.reply().await?;
        if codes.contains(&code) {
            Ok((code, text))
        } else {
            Err(err(format!("unexpected FTP reply: {}", text.trim())))
        }
    }

    async fn command(&mut self, cmd: &str, codes: &[u16]) -> io::Result<u16> {
        let w = self.control.get_mut();
        step(async {
            w.write_all(cmd.as_bytes()).await?;
            w.write_all(b"\r\n").await?;
            w.flush().await
        })
        .await?;
        Ok(self.expect(codes).await?.0)
    }

    /// The file at `path`, or None if the printer doesn't have it.
    pub async fn get(&mut self, path: &str) -> io::Result<Option<Vec<u8>>> {
        self.transfer(&format!("RETR {path}")).await
    }

    /// The names in a folder, without the folder; empty if there's no such folder.
    pub async fn list(&mut self, dir: &str) -> io::Result<Vec<String>> {
        let Some(bytes) = self.transfer(&format!("NLST {dir}")).await? else {
            return Ok(Vec::new());
        };
        Ok(String::from_utf8_lossy(&bytes)
            .lines()
            .map(|l| l.trim().rsplit('/').next().unwrap_or("").to_string())
            .filter(|n| !n.is_empty() && n != "." && n != "..")
            .collect())
    }

    /// When a file was last changed, as `YYYYMMDDHHMMSS`; None if unknown.
    pub async fn modified(&mut self, path: &str) -> io::Result<Option<String>> {
        let w = self.control.get_mut();
        step(async {
            w.write_all(format!("MDTM {path}\r\n").as_bytes()).await?;
            w.flush().await
        })
        .await?;
        let (code, text) = self.reply().await?;
        Ok((code == 213)
            .then(|| text.get(4..).unwrap_or("").trim().to_string())
            .filter(|t| t.len() >= 14))
    }

    /// Runs a command that sends data back on a passive connection.
    async fn transfer(&mut self, cmd: &str) -> io::Result<Option<Vec<u8>>> {
        let w = self.control.get_mut();
        step(async {
            w.write_all(b"PASV\r\n").await?;
            w.flush().await
        })
        .await?;
        let (_, text) = self.expect(&[227]).await?;
        let port = passive_port(&text).ok_or_else(|| err("bad PASV reply"))?;
        // The printer's own address, whatever PASV says: it may be behind NAT.
        let tcp = step(crate::net::tcp_connect(&self.host, port, self.public_only)).await?;
        let w = self.control.get_mut();
        step(async {
            w.write_all(cmd.as_bytes()).await?;
            w.write_all(b"\r\n").await?;
            w.flush().await
        })
        .await?;
        // No such file, or a command the printer doesn't know: nothing.
        let (code, text) = self.reply().await?;
        if code >= 400 {
            return Ok(None);
        }
        if code != 125 && code != 150 {
            return Err(err(format!("unexpected FTP reply: {}", text.trim())));
        }
        let mut data = step(tls::wrap(&self.config, &self.host, tcp)).await?;
        let mut out = Vec::new();
        let mut chunk = vec![0u8; 64 * 1024];
        loop {
            let n = match step(async { data.read(&mut chunk).await }).await {
                Ok(0) => break,
                Ok(n) => n,
                // Some servers close without a TLS goodbye; the 226 reply
                // below still says whether the whole file came.
                Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => break,
                Err(e) => return Err(e),
            };
            if out.len() + n > MAX_FILE {
                return Err(err("the print file is too big"));
            }
            out.extend_from_slice(&chunk[..n]);
        }
        let _ = data.shutdown().await;
        self.expect(&[226, 250]).await?;
        Ok(Some(out))
    }

    pub async fn quit(mut self) {
        let _ = self.command("QUIT", &[221]).await;
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn passive_ports() {
        assert_eq!(
            super::passive_port("227 Entering Passive Mode (192,168,1,20,195,80).\r\n"),
            Some(50000)
        );
        assert_eq!(super::passive_port("227 nope"), None);
    }
}
