//! What the icon and its menu say.

use rollcall_connector::link::LinkStatus;

/// The app's name, wherever Windows shows one.
pub const NAME: &str = "Rollcall Connector";
/// The argument Windows starts the app with when its user signs in: the
/// icon alone, without opening the page.
pub const BACKGROUND: &str = "--background";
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

/// What Windows runs when the user signs in, for the program at `exe`.
pub fn startup_command(exe: &str) -> String {
    format!("\"{exe}\" {BACKGROUND}")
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

    #[test]
    fn a_path_with_spaces_is_one_argument() {
        assert_eq!(
            startup_command(r"C:\Program Files\Rollcall Connector\connector.exe"),
            r#""C:\Program Files\Rollcall Connector\connector.exe" --background"#
        );
    }
}
