//! The icon on Windows, and the copy of it that runs as an administrator.

mod network;
mod service;
mod tray;

use crate::text::NAME;
use rollcall_windows_app::{App, elevation, instance, shell, startup};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};

const APP: App = App {
    name: NAME,
    id: "Rollcall-Icon",
};
/// Has the icon that is running quit, for the installer.
const QUIT: &str = "--quit";
/// Runs one of `rollcall service`'s commands as an administrator and says
/// when it fails: `--service stop`.
const SERVICE: &str = "--service";
/// Shows the setup code, as an administrator.
const SETUP_CODE: &str = "--setup-code";
/// Without a console window (CREATE_NO_WINDOW).
const NO_WINDOW: u32 = 0x0800_0000;

pub fn run() -> ExitCode {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let done = match args.as_slice() {
        [QUIT] => instance::quit_running(&APP),
        [SERVICE, command @ ..] if may_ask(command) => match rollcall(command) {
            Ok(_) => true,
            Err(why) => {
                shell::message(&APP, &why);
                false
            }
        },
        [SETUP_CODE] => match rollcall(&["setup-code"]) {
            Ok(code) => {
                shell::tell(
                    &APP,
                    &format!(
                        "The setup code is {code}\n\nOpen Rollcall and enter it to create the first account, which is the admin."
                    ),
                );
                true
            }
            Err(why) => {
                shell::message(&APP, &why);
                false
            }
        },
        // Setup that was itself started as an administrator starts it as one.
        // Nothing the icon does needs that, nor does the browser it opens.
        _ if elevation::is_raised() => std::env::current_exe()
            .and_then(|exe| elevation::run_as_the_user(&exe, &args))
            .is_ok(),
        _ => return icon(!args.contains(&startup::BACKGROUND)),
    };
    if done {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// The commands this program runs as an administrator, and no others.
fn may_ask(command: &[&str]) -> bool {
    matches!(command, ["start" | "stop" | "restart"] | ["phone", "on"])
}

/// Shows the icon until it is told to quit. `open` opens Rollcall too, also
/// when the icon is there already.
fn icon(open: bool) -> ExitCode {
    let shown = match instance::First::claim(&APP) {
        Ok(Some(first)) => tray::run(&first, open),
        Ok(None) => return ExitCode::SUCCESS,
        Err(error) => Err(error.into()),
    };
    match shown {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            shell::message(&APP, &format!("Rollcall's icon can't be shown. {error}"));
            ExitCode::FAILURE
        }
    }
}

/// Runs `rollcall service COMMAND` and gives what it said, or why it failed.
/// The program is the one beside this one.
fn rollcall(command: &[&str]) -> Result<String, String> {
    let missing = |_| "Rollcall's program isn't there. Run its installer again.".to_string();
    let program = std::env::current_exe()
        .map_err(missing)?
        .with_file_name("rollcall.exe");
    let done = Command::new(program)
        .arg("service")
        .args(command)
        .stdin(Stdio::null())
        .creation_flags(NO_WINDOW)
        .output()
        .map_err(missing)?;
    let said = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim().to_string();
    if done.status.success() {
        return Ok(said(&done.stdout));
    }
    Err(match said(&done.stderr) {
        why if why.is_empty() => "That didn't work, and Rollcall didn't say why.".into(),
        why => why,
    })
}

/// What the service writes for every user to read.
fn status_file() -> Option<PathBuf> {
    let data = std::env::var_os("ProgramData").filter(|dir| !dir.is_empty())?;
    Some(PathBuf::from(data).join(r"Rollcall\public\status.json"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The installer (packaging/windows/rollcall.iss) and icons that are
    /// already running go by these.
    #[test]
    fn the_names_windows_knows_the_icon_by_stay_the_same() {
        assert_eq!(APP.name, "Rollcall");
        assert_eq!(
            instance::names(&APP),
            [
                r"Local\Rollcall-Icon-running",
                r"Local\Rollcall-Icon-open",
                r"Local\Rollcall-Icon-quit",
                r"Local\Rollcall-Icon-opened",
            ]
        );
        assert_eq!((QUIT, startup::BACKGROUND), ("--quit", "--background"));
    }

    #[test]
    fn it_runs_only_its_own_commands_as_an_administrator() {
        for fine in [&["start"][..], &["stop"], &["restart"], &["phone", "on"]] {
            assert!(may_ask(fine));
        }
        for not in [
            &[][..],
            &["remove", "--forget"],
            &["start", "x"],
            &["phone"],
        ] {
            assert!(!may_ask(not));
        }
    }
}
