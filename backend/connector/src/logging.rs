//! The connector's log: its own lines, and nobody else's.
//!
//! The connector's own lines never have a key, a code, a password or relayed
//! bytes in them. The libraries under it make no such promise: at its most
//! detailed level the WebSocket library writes out the request with its
//! `Authorization` header, and every frame that passes. Those libraries
//! log through the `log` crate, and the connector connects nothing to it, so
//! whatever level is asked for, their lines go nowhere.

use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::MakeWriter;

/// The level when nothing asks for another.
const DEFAULT: &str = "info";

/// Starts the log: to stderr, at the level `asked` names (`RUST_LOG`'s
/// form), or `info` when it names none that can be read.
pub fn init(asked: Option<&str>) {
    use std::io::IsTerminal;
    // Colours only where someone is looking: not in a container's log.
    let colours = std::io::stderr().is_terminal();
    init_to(asked, std::io::stderr, colours);
}

/// Starts the log of a connector with nobody at its console: to `writer`, at
/// `info`.
pub fn init_to_file<W>(writer: W)
where
    W: for<'a> MakeWriter<'a> + Send + Sync + 'static,
{
    init_to(None, writer, false);
}

fn init_to<W>(asked: Option<&str>, writer: W, colours: bool)
where
    W: for<'a> MakeWriter<'a> + Send + Sync + 'static,
{
    let filter = asked
        .filter(|asked| !asked.trim().is_empty())
        .and_then(|asked| EnvFilter::try_new(asked).ok())
        .unwrap_or_else(|| EnvFilter::new(DEFAULT));
    let subscriber = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(writer)
        .with_ansi(colours)
        .finish();
    // Not the builder's `init()`: that also takes in what the libraries
    // write through the `log` crate (see above).
    let _ = tracing::subscriber::set_global_default(subscriber);
}

#[cfg(test)]
mod tests {
    #[test]
    fn what_the_libraries_log_goes_nowhere() {
        // To where a test's output goes, so that the other tests' lines
        // show only when one of them fails.
        super::init_to(None, tracing_subscriber::fmt::TestWriter::new(), false);
        // Nothing was connected to the `log` crate: it is as it starts,
        // with every level off, and a line written to it is dropped.
        assert_eq!(log::max_level(), log::LevelFilter::Off);
        assert!(!log::log_enabled!(target: "tungstenite::handshake::client", log::Level::Trace));
        assert!(!log::log_enabled!(target: "tungstenite::handshake::client", log::Level::Error));
    }
}
