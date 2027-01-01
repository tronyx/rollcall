//! Rollcall as a Windows service: `rollcall service …`, which the installer
//! and the icon run. `service` is the service itself, `setup` installs and
//! removes it, `settings` is its settings file, `acl` says who may read its
//! folder and `firewall` who may reach it, `listen` keeps its port its own,
//! and `guard` is for the commands an administrator runs.

mod acl;
mod firewall;
mod guard;
pub mod listen;
mod service;
mod settings;
mod setup;

/// The service's name, and its account's: `NT SERVICE\Rollcall`.
const NAME: &str = "Rollcall";

const USAGE: &str = "Use one of:
  rollcall service install [--phone]    install the service, or update it
  rollcall service phone on|off         let other devices at home open Rollcall, or not
  rollcall service start|stop|restart   start or stop it
  rollcall service setup-code           show the code that the first account needs
  rollcall service prepare-update       stop the service and make a backup
  rollcall service remove [--forget]    remove the service, and with --forget its data
  rollcall service cli COMMAND          reset-password USERNAME, backup or restore FILE
All of them need an administrator.";

/// `rollcall service ARGS`. A failure is one line, for an installer to show.
pub fn command(args: &[String]) -> anyhow::Result<()> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    if let ["run", settings] = args.as_slice() {
        return finish(service::dispatch(settings.as_ref()));
    }
    finish(guard::follow_no_links().and_then(|()| administrate(&args)))
}

fn administrate(args: &[&str]) -> anyhow::Result<()> {
    match args {
        ["install"] => setup::install(false),
        ["install", "--phone"] => setup::install(true),
        ["phone", "on"] => setup::phone(true),
        ["phone", "off"] => setup::phone(false),
        ["start"] => setup::turn(false, true),
        ["stop"] => setup::turn(true, false),
        ["restart"] => setup::turn(true, true),
        ["setup-code"] => setup::setup_code().map(|code| println!("{code}")),
        ["prepare-update"] => setup::prepare_update(),
        ["remove"] => setup::remove(false),
        ["remove", "--forget"] => setup::remove(true),
        ["cli", command @ ..] => setup::cli(command),
        _ => Err(anyhow::anyhow!("{USAGE}")),
    }
}

fn finish(done: anyhow::Result<()>) -> anyhow::Result<()> {
    if let Err(e) = done {
        eprintln!("{e:#}");
        std::process::exit(1);
    }
    Ok(())
}

/// Text as Windows takes it.
fn wide(text: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    text.as_ref().encode_wide().chain([0]).collect()
}
