//! Downloads a file from a printer's storage over implicit FTPS (TLS from
//! the start, port 990), as Bambu Lab printers serve it. Data connections
//! are protected too, and must resume the control connection's own TLS
//! session: the printer answers `522 SSL connection failed: session reuse
//! required` otherwise.

use super::{
    dial::{Control, Dial},
    tls,
};
use crate::tunnel::mux::BoxIo;
use rustls::{
    ClientConfig, NamedGroup,
    client::{ClientSessionStore, Resumption, Tls12ClientSessionValue, Tls13ClientSessionValue},
    pki_types::ServerName,
};
use std::{
    collections::VecDeque,
    io,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    time::timeout,
};
use tokio_rustls::client::TlsStream;

/// The biggest file fetched; a print's 3MF is usually a few megabytes. It's
/// held in memory while it's read, so this is also what one download can
/// take (see `bambu::fetch_print` for how many run at once).
const MAX_FILE: usize = 256 * 1024 * 1024;
const STEP: Duration = Duration::from_secs(20);

pub struct Ftps {
    control: BufReader<TlsStream<BoxIo>>,
    /// Opens the data connections beside the control connection: to the
    /// same address, the same way.
    beside: Control,
    /// This login's TLS settings, with `session` as their session store.
    config: Arc<ClientConfig>,
    session: Arc<ControlSession>,
    /// What a new login needs.
    login: Login,
    /// Why the last command that sends data was refused, for the log.
    last_refusal: Option<String>,
}

#[derive(Clone)]
struct Login {
    config: Arc<ClientConfig>,
    host: String,
    port: u16,
    user: String,
    password: String,
    /// How the connections are opened; the data connections go the same
    /// way, and where they go is checked too.
    dial: Dial,
}

/// One FTPS login's TLS session store. It keeps only what the control
/// connection got: its TLS 1.2 session, or its TLS 1.3 tickets. Data
/// connections get tickets of their own, but resuming one of those isn't
/// resuming the control session, so they're dropped once the login is done
/// (`freeze`). rustls uses each TLS 1.3 ticket once, so a login has as many
/// data connections as the printer sent tickets; then `Ftps` logs in again.
#[derive(Debug, Default)]
struct ControlSession(Mutex<SessionState>);

#[derive(Debug, Default)]
struct SessionState {
    frozen: bool,
    /// Whether the control connection left anything to resume.
    resumable: bool,
    kx: Option<NamedGroup>,
    tls12: Option<Tls12ClientSessionValue>,
    tls13: VecDeque<Tls13ClientSessionValue>,
}

/// More than a printer sends; a bound in case it sends a lot.
const MAX_TICKETS: usize = 8;

impl ControlSession {
    fn state(&self) -> std::sync::MutexGuard<'_, SessionState> {
        self.0.lock().expect("FTPS session lock")
    }

    /// Stops taking sessions: everything from here on is a data connection.
    fn freeze(&self) {
        let mut s = self.state();
        s.frozen = true;
        s.resumable = s.tls12.is_some() || !s.tls13.is_empty();
    }

    /// Whether the control session's tickets are all used, so the next data
    /// connection can't resume it.
    fn used_up(&self) -> bool {
        let s = self.state();
        s.resumable && s.tls12.is_none() && s.tls13.is_empty()
    }
}

impl ClientSessionStore for ControlSession {
    fn set_kx_hint(&self, _: ServerName<'static>, group: NamedGroup) {
        self.state().kx = Some(group);
    }

    fn kx_hint(&self, _: &ServerName<'_>) -> Option<NamedGroup> {
        self.state().kx
    }

    fn set_tls12_session(&self, _: ServerName<'static>, value: Tls12ClientSessionValue) {
        let mut s = self.state();
        if !s.frozen {
            s.tls12 = Some(value);
        }
    }

    fn tls12_session(&self, _: &ServerName<'_>) -> Option<Tls12ClientSessionValue> {
        self.state().tls12.clone()
    }

    fn remove_tls12_session(&self, _: &ServerName<'static>) {
        self.state().tls12 = None;
    }

    fn insert_tls13_ticket(&self, _: ServerName<'static>, value: Tls13ClientSessionValue) {
        let mut s = self.state();
        if !s.frozen && s.tls13.len() < MAX_TICKETS {
            s.tls13.push_back(value);
        }
    }

    fn take_tls13_ticket(&self, _: &ServerName<'static>) -> Option<Tls13ClientSessionValue> {
        self.state().tls13.pop_front()
    }
}

/// The data connection didn't resume the control session.
const NOT_RESUMED: &str = "the printer wants the TLS session reused, and this one wasn't";

fn err(msg: impl Into<String>) -> io::Error {
    io::Error::other(msg.into())
}

async fn step<T>(f: impl Future<Output = io::Result<T>>) -> io::Result<T> {
    timeout(STEP, f)
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "the printer stopped answering"))?
}

/// Names from an `NLST` reply, which may name each file with its folder.
fn nlst_names(bytes: &[u8]) -> Vec<String> {
    String::from_utf8_lossy(bytes)
        .lines()
        .map(|l| l.trim().rsplit('/').next().unwrap_or("").to_string())
        .filter(|n| !n.is_empty() && n != "." && n != "..")
        .collect()
}

/// Names from a Unix-style `LIST` reply (`-rw-r--r-- 1 root root 1234 Dec 01
/// 12:00 My print.gcode.3mf`), keeping spaces in the names.
fn list_names(bytes: &[u8]) -> Vec<String> {
    String::from_utf8_lossy(bytes)
        .lines()
        .filter_map(|l| {
            let mut rest = l.trim();
            for _ in 0..8 {
                let (_, after) = rest.split_once(char::is_whitespace)?;
                rest = after.trim_start();
            }
            Some(rest.rsplit('/').next().unwrap_or("").to_string())
        })
        .filter(|n| !n.is_empty() && n != "." && n != "..")
        .collect()
}

/// The port from a `227 Entering Passive Mode (h1,h2,h3,h4,p1,p2)` reply.
fn passive_port(reply: &str) -> Option<u16> {
    let inner = reply.split('(').nth(1)?.split(')').next()?;
    // Six numbers, each a byte: a part that isn't one is no port.
    let n: Vec<u8> = inner
        .split(',')
        .map(|x| x.trim().parse())
        .collect::<Result<_, _>>()
        .ok()?;
    (n.len() == 6).then(|| u16::from(n[4]) * 256 + u16::from(n[5]))
}

impl Ftps {
    pub async fn login(
        config: Arc<ClientConfig>,
        host: &str,
        port: u16,
        user: &str,
        password: &str,
        dial: &Dial,
    ) -> io::Result<Self> {
        Self::open(Login {
            config,
            host: host.to_string(),
            port,
            user: user.to_string(),
            password: password.to_string(),
            dial: dial.clone(),
        })
        .await
    }

    async fn open(login: Login) -> io::Result<Self> {
        let session = Arc::new(ControlSession::default());
        let mut config = (*login.config).clone();
        config.resumption = Resumption::store(session.clone());
        let config = Arc::new(config);
        let (stream, beside) = step(async {
            let (tcp, beside) = login.dial.control(&login.host, login.port).await?;
            Ok((tls::wrap(&config, &login.host, tcp).await?, beside))
        })
        .await?;
        let mut c = Self {
            control: BufReader::new(stream),
            beside,
            config,
            session,
            login: login.clone(),
            last_refusal: None,
        };
        c.expect(&[220]).await?;
        c.command(&format!("USER {}", login.user), &[230, 331])
            .await?;
        let code = c
            .command(&format!("PASS {}", login.password), &[230, 202, 530])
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
        // The control connection's tickets came with the replies above.
        c.session.freeze();
        Ok(c)
    }

    /// Logs in again, for a fresh control session to resume.
    async fn reconnect(&mut self) -> io::Result<()> {
        let fresh = Self::open(self.login.clone()).await?;
        let old = std::mem::replace(self, fresh);
        old.quit().await;
        Ok(())
    }

    /// Why the last listing or download was refused, if it was.
    pub fn last_refusal(&self) -> Option<&str> {
        self.last_refusal.as_deref()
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

    /// The names in a folder, without the folder; empty if there's no such
    /// folder. Asks with `NLST`, then `LIST` for printers that only know that.
    pub async fn list(&mut self, dir: &str) -> io::Result<Vec<String>> {
        self.last_refusal = None;
        if let Some(bytes) = self.transfer(&format!("NLST {dir}")).await? {
            return Ok(nlst_names(&bytes));
        }
        match self.transfer(&format!("LIST {dir}")).await? {
            Some(bytes) => {
                self.last_refusal = None;
                Ok(list_names(&bytes))
            }
            None => Ok(Vec::new()),
        }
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

    /// Runs a command that sends data back on a passive connection. Logs in
    /// again first when this login has no session left to resume, and once
    /// more if the printer still says the session wasn't reused.
    async fn transfer(&mut self, cmd: &str) -> io::Result<Option<Vec<u8>>> {
        if self.session.used_up() {
            self.reconnect().await?;
        }
        match self.transfer_once(cmd).await {
            Err(e) if e.to_string() == NOT_RESUMED => {
                self.reconnect().await?;
                self.transfer_once(cmd).await
            }
            other => other,
        }
    }

    async fn transfer_once(&mut self, cmd: &str) -> io::Result<Option<Vec<u8>>> {
        let w = self.control.get_mut();
        step(async {
            w.write_all(b"PASV\r\n").await?;
            w.flush().await
        })
        .await?;
        let (_, text) = self.expect(&[227]).await?;
        let port = passive_port(&text).ok_or_else(|| err("bad PASV reply"))?;
        // The printer's own address, whatever PASV says: it may be behind NAT.
        let tcp = step(async { Ok(self.beside.data(port).await?) }).await?;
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
            self.last_refusal = Some(format!("{cmd}: {}", text.trim()));
            return Ok(None);
        }
        if code != 125 && code != 150 {
            return Err(err(format!("unexpected FTP reply: {}", text.trim())));
        }
        let mut data = match step(tls::wrap(&self.config, &self.login.host, tcp)).await {
            Ok(d) => d,
            // The printer may drop a data connection that didn't resume the
            // session, and say so on the control connection.
            Err(e) => {
                return match self.reply().await {
                    Ok((522, _)) => Err(err(NOT_RESUMED)),
                    _ => Err(e),
                };
            }
        };
        let mut out = Vec::new();
        let mut chunk = vec![0u8; 64 * 1024];
        let mut failed = None;
        loop {
            let n = match step(async { data.read(&mut chunk).await }).await {
                Ok(0) => break,
                Ok(n) => n,
                // Some servers close without a TLS goodbye; the 226 reply
                // below still says whether the whole file came.
                Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => break,
                // The reply below may say why (522), so read it first.
                Err(e) => {
                    failed = Some(e);
                    break;
                }
            };
            if out.len() + n > MAX_FILE {
                return Err(err("the print file is too big"));
            }
            out.extend_from_slice(&chunk[..n]);
        }
        let _ = data.shutdown().await;
        match (self.reply().await?, failed) {
            ((522, _), _) => Err(err(NOT_RESUMED)),
            (_, Some(e)) => Err(e),
            ((226 | 250, _), None) => Ok(Some(out)),
            ((_, text), None) => Err(err(format!("unexpected FTP reply: {}", text.trim()))),
        }
    }

    pub async fn quit(mut self) {
        let _ = self.command("QUIT", &[221]).await;
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn listing_names() {
        let nlst = b"/cache/a.3mf\r\nb c.gcode.3mf\r\n.\r\n";
        assert_eq!(super::nlst_names(nlst), ["a.3mf", "b c.gcode.3mf"]);
        let list = b"-rw-r--r-- 1 root root 1234 Dec 01 12:00 Max plate 1.gcode.3mf\r\n\
                     drwxr-xr-x 2 root root 4096 Dec 01 12:00 cache\r\ntotal 8\r\n";
        assert_eq!(super::list_names(list), ["Max plate 1.gcode.3mf", "cache"]);
    }

    #[test]
    fn passive_ports() {
        assert_eq!(
            super::passive_port("227 Entering Passive Mode (192,168,1,20,195,80).\r\n"),
            Some(50000)
        );
        assert_eq!(super::passive_port("227 nope"), None);
        assert_eq!(
            super::passive_port("227 Entering Passive Mode (10,0,0,9,255,255)"),
            Some(65535)
        );
        // Numbers that aren't bytes, too few of them or too many: no port,
        // and nothing overflows.
        for bad in [
            "(1,1,1,1,300,0)",
            "(1,1,1,1,255,256)",
            "(1,1,1,1,65535,65535)",
            "(1,1,1,1,-1,0)",
            "(1,1,1,1,4)",
            "(1,1,1,1,4,5,6)",
            "(1,1,1,x,4,5)",
        ] {
            assert_eq!(super::passive_port(&format!("227 {bad}")), None, "{bad}");
        }
    }
}
