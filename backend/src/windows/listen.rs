//! A port that is Rollcall's alone. Without asking for that, Windows lets
//! Rollcall listen on every address of the PC while another user's program
//! has the same port on 127.0.0.1, and then it's that program the browser
//! gives the password to.

use socket2::{Domain, Socket, Type};
use std::io;
use std::net::SocketAddr;
use std::time::{Duration, Instant};
use tokio::net::TcpListener;

/// How long the port can take to be free after a restart: Windows holds on
/// to one whose last connections are still closing.
const WAIT: Duration = Duration::from_secs(20);

/// Listens on `address`, as [`TcpListener::bind`] does.
pub async fn bind(address: &str) -> io::Result<TcpListener> {
    let started = Instant::now();
    loop {
        let mut failed = io::Error::new(io::ErrorKind::InvalidInput, "it has no address");
        for address in tokio::net::lookup_host(address).await? {
            match alone(address) {
                Ok(listener) => return Ok(listener),
                Err(e) => failed = e,
            }
        }
        // Windows says "denied" when another program has it for itself.
        let used = matches!(
            failed.kind(),
            io::ErrorKind::AddrInUse | io::ErrorKind::PermissionDenied
        );
        if !used || started.elapsed() > WAIT {
            return Err(failed);
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

fn alone(address: SocketAddr) -> io::Result<TcpListener> {
    let socket = Socket::new(Domain::for_address(address), Type::STREAM, None)?;
    socket.set_exclusive_address(true)?;
    socket.set_nonblocking(true)?;
    socket.bind(&address.into())?;
    socket.listen(1024)?;
    TcpListener::from_std(socket.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn no_other_program_has_its_port_too() {
        let other = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = other.local_addr().unwrap().port();
        // What a plain listener would be let to do.
        assert!(alone(([0, 0, 0, 0], port).into()).is_err());
        drop(other);
        let ours = bind(&format!("0.0.0.0:{port}")).await.unwrap();
        assert!(std::net::TcpListener::bind(("127.0.0.1", port)).is_err());

        // A page that was open doesn't keep it from starting again.
        let page = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        let (taken, _) = ours.accept().await.unwrap();
        drop((taken, ours, page));
        bind(&format!("0.0.0.0:{port}")).await.unwrap();
    }
}
