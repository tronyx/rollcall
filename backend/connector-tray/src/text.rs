//! What the icon and its menu say.

use rollcall_connector::link::LinkStatus;

/// The app's name, wherever Windows shows one.
pub const NAME: &str = "Rollcall Connector";
/// The argument that has the app that is running quit, for the installer.
pub const QUIT: &str = "--quit";
/// The argument that has it quit, then deletes its key, its settings and its
/// log: for the uninstaller, when the user asks for that.
pub const FORGET: &str = "--forget";

/// How the connector is, in a few words.
pub fn status(status: &LinkStatus) -> &'static str {
    match status {
        LinkStatus::Unpaired => "Not paired with Rollcall",
        LinkStatus::Connecting => "Connecting to Rollcall",
        LinkStatus::Connected { .. } => "Connected to Rollcall",
        LinkStatus::Waiting { .. } => "Not connected to Rollcall",
        LinkStatus::Removed => "Removed from Rollcall: pair it again",
        LinkStatus::NeedsUpdate => "This Rollcall Connector needs an update",
    }
}

/// The icon's tooltip.
pub fn tooltip(now: &LinkStatus) -> String {
    format!("{NAME}: {}", status(now))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::SystemTime;

    #[test]
    fn a_tooltip_fits() {
        let all = [
            LinkStatus::Unpaired,
            LinkStatus::Connecting,
            LinkStatus::Connected {
                since: SystemTime::now(),
            },
            LinkStatus::Waiting {
                until: SystemTime::now(),
                reason: "Rollcall isn't answering.".into(),
            },
            LinkStatus::Removed,
            LinkStatus::NeedsUpdate,
        ];
        for one in &all {
            let tip = tooltip(one);
            assert!(tip.starts_with("Rollcall Connector: "), "{tip}");
            // Windows keeps 127 characters.
            assert!(tip.encode_utf16().count() < 128, "{tip}");
        }
    }
}
