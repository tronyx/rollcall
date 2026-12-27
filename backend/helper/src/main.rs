use rollcall_helper::state::Store;
use std::path::PathBuf;
use std::process::ExitCode;

/// Where the helper keeps its files when `HELPER_DATA` doesn't say.
const DEFAULT_DATA: &str = "/data";

fn main() -> ExitCode {
    let dir = std::env::var_os("HELPER_DATA")
        .filter(|dir| !dir.is_empty())
        .map_or_else(|| PathBuf::from(DEFAULT_DATA), PathBuf::from);
    match Store::open(&dir) {
        Ok(store) => {
            let paired = if store.key().is_some() {
                "paired"
            } else {
                "not paired"
            };
            println!("Rollcall Helper {}: {paired}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("Rollcall Helper can't start. {error}");
            ExitCode::FAILURE
        }
    }
}
