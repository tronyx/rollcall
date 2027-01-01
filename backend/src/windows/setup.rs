//! Installing the service, updating it and removing it. All of it needs an
//! administrator, and each failure is one sentence for the installer.

use super::{NAME, acl, firewall, settings, wide};
use anyhow::{Context, Result, anyhow, bail, ensure};
use std::ffi::OsStr;
use std::io::{self, Read, Seek, SeekFrom};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;
use windows_service::service::{
    Service, ServiceAccess, ServiceAction, ServiceActionType, ServiceErrorControl, ServiceExitCode,
    ServiceFailureActions, ServiceFailureResetPeriod, ServiceInfo, ServiceStartType, ServiceState,
    ServiceStatus, ServiceType,
};
use windows_service::service_manager::{ServiceManager, ServiceManagerAccess};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, ERROR_SERVICE_ALREADY_RUNNING,
    ERROR_SERVICE_CANNOT_ACCEPT_CTRL, ERROR_SERVICE_DOES_NOT_EXIST,
    ERROR_SERVICE_MARKED_FOR_DELETE, ERROR_SERVICE_NOT_ACTIVE,
};
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::Services::{
    ChangeServiceConfig2W, SERVICE_CONFIG_REQUIRED_PRIVILEGES_INFO,
    SERVICE_REQUIRED_PRIVILEGES_INFOW,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
};
use windows_sys::Win32::UI::Shell::{FOLDERID_ProgramData, SHGetKnownFolderPath};

/// The first port a new install tries, and how many after it.
const FIRST_PORT: u16 = 8080;
const PORTS: u16 = 20;
/// How long Rollcall has to answer once it is started. An update can change
/// the database first.
const START_WAIT: Duration = Duration::from_secs(60);
const STOP_WAIT: Duration = Duration::from_secs(60);
/// A backup of many photos and model files takes a while, and longer when it
/// is copied to remote storage.
const BACKUP_WAIT: Duration = Duration::from_secs(60 * 60);
const POLL: Duration = Duration::from_millis(200);

/// `install`: a new install, or an update of the one that is there. `phone`
/// is for a new one; an update keeps what was chosen.
pub fn install(phone: bool) -> Result<()> {
    let manager = manager()?;
    let program = std::env::current_exe()?;
    let programs = program.parent().context("Rollcall has no folder")?;
    ensure!(
        programs.join("static").join("index.html").is_file(),
        "Rollcall's web interface isn't in {}. Run the installer again.",
        programs.display()
    );
    let data = data_folder()?;
    let file = data.join(settings::FILE);
    // Before anything is changed.
    for path in [&data, &file] {
        if std::fs::symlink_metadata(path).is_ok() {
            acl::check(path)?;
        }
    }

    let mut undo = Undo::default();
    // The service first: its account, which the permissions name, comes with
    // it.
    let (service, new) = register(&manager, &program, &file)?;
    if new {
        undo.add(|| {
            if let Ok(Some(service)) = open(&self::manager()?) {
                delete(&service)?;
            }
            Ok(())
        });
    }
    let account = acl::account(&format!(r"NT SERVICE\{NAME}"))?;
    if acl::folder(&data, &acl::data(&account))? {
        let data = data.clone();
        undo.add(move || Ok(std::fs::remove_dir_all(data)?));
    }
    acl::folder(&data.join(settings::PUBLIC), &acl::public(&account))?;
    if !file.exists() {
        let port = free_port(FIRST_PORT).with_context(|| {
            format!(
                "Rollcall needs a port, and {FIRST_PORT} to {} are all used by other programs.",
                FIRST_PORT + PORTS - 1
            )
        })?;
        let text = settings::text(&data, programs, settings::address(phone, port));
        acl::file(&file, &acl::settings(&account), &text)?;
        let file = file.clone();
        undo.add(move || Ok(std::fs::remove_file(file)?));
    }
    let (bind, base) = settings::listens(&settings::read(&file)?)?;
    if new {
        undo.add(firewall::clear);
    }
    firewall::set(&program, open_port(bind))?;
    if new {
        // Before its files go.
        undo.add(|| match open(&self::manager()?)? {
            Some(service) => stop(&service),
            None => Ok(()),
        });
    }
    start(&service)?;
    wait_until_it_answers(&service, &data, bind, &base)?;
    undo.keep();
    Ok(())
}

/// `phone on|off`: whether other devices can open Rollcall. If it doesn't
/// start that way, it goes back to how it was.
pub fn phone(on: bool) -> Result<()> {
    let service = open(&manager()?)?.context(NOT_INSTALLED)?;
    let program = std::env::current_exe()?;
    let (data, file) = trusted()?;
    let before = std::fs::read_to_string(&file)
        .with_context(|| format!("reading the settings file {}", file.display()))?;
    let (old, base) = settings::listens(&settings::read(&file)?)?;
    let set = |text: &str, bind: SocketAddr| -> Result<()> {
        // Written over and not replaced: it keeps its permissions.
        std::fs::write(&file, text)
            .with_context(|| format!("writing the settings file {}", file.display()))?;
        firewall::set(&program, open_port(bind))?;
        stop(&service)?;
        start(&service)?;
        wait_until_it_answers(&service, &data, bind, &base)
    };
    let new = settings::address(on, old.port());
    set(&settings::with_address(&before, new), new).map_err(|e| match set(&before, old) {
        Ok(()) => e,
        Err(_) => e.context("Rollcall couldn't be changed, nor set back to how it was"),
    })
}

/// `start`, `stop` and `restart`.
pub fn turn(off: bool, on: bool) -> Result<()> {
    let service = open(&manager()?)?.context(NOT_INSTALLED)?;
    if off {
        stop(&service)?;
    }
    if !on {
        return Ok(());
    }
    let (data, file) = trusted()?;
    let (bind, base) = settings::listens(&settings::read(&file)?)?;
    start(&service)?;
    wait_until_it_answers(&service, &data, bind, &base)
}

/// `setup-code`: the code that creating the first account asks for.
pub fn setup_code() -> Result<String> {
    // Says who may do this, where the file would only say no.
    manager()?;
    let (data, _) = trusted()?;
    match std::fs::read_to_string(data.join(settings::SETUP_CODE_FILE)) {
        Ok(code) => Ok(code.trim().to_string()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            bail!("There is no setup code: Rollcall has an account already, or hasn't started yet.")
        }
        Err(e) => Err(e).context("The setup code can't be read"),
    }
}

/// `prepare-update`: stops the service, so that its files can be replaced,
/// and makes a backup. When that fails, the version that is there runs again.
pub fn prepare_update() -> Result<()> {
    let Some(service) = open(&manager()?)? else {
        return Ok(());
    };
    let was_running = service.query_status()?.current_state != ServiceState::Stopped;
    stop(&service)?;
    let Err(e) = backup(&service) else {
        return Ok(());
    };
    if was_running {
        start(&service)?;
    }
    Err(e.context("The backup before the update failed, so nothing was changed"))
}

/// The service makes the backup, as its own account: an administrator would
/// follow whatever the service's folder leads to.
fn backup(service: &Service) -> Result<()> {
    service.start(&["backup"])?;
    let done = wait_for(service, BACKUP_WAIT, |s| {
        s.current_state == ServiceState::Stopped
    })?
    .context("it took more than an hour")?;
    if done.exit_code != ServiceExitCode::NO_ERROR {
        bail!("{}", why(&data_folder()?));
    }
    Ok(())
}

/// `remove`: the service and the firewall's rules, and with `forget` the
/// data. What is gone already is fine.
pub fn remove(forget: bool) -> Result<()> {
    if let Some(service) = open(&manager()?)? {
        delete(&service)?;
    }
    firewall::clear()?;
    let data = data_folder()?;
    if !forget || std::fs::symlink_metadata(&data).is_err() {
        return Ok(());
    }
    acl::check(&data)?;
    // Something may still have a file open for a moment.
    let started = Instant::now();
    while let Err(e) = std::fs::remove_dir_all(&data) {
        if e.kind() == io::ErrorKind::NotFound {
            break;
        }
        if started.elapsed() > Duration::from_secs(10) {
            return Err(e).with_context(|| format!("deleting {}", data.display()));
        }
        std::thread::sleep(POLL);
    }
    Ok(())
}

const NOT_INSTALLED: &str = "Rollcall isn't installed as a service on this PC.";

fn manager() -> Result<ServiceManager> {
    ServiceManager::local_computer(
        None::<&str>,
        ServiceManagerAccess::CONNECT | ServiceManagerAccess::CREATE_SERVICE,
    )
    .map_err(|e| {
        if code(&e) == Some(ERROR_ACCESS_DENIED) {
            anyhow!("Only an administrator can do this. Start it with \"Run as administrator\".")
        } else {
            anyhow!(e).context("Windows' services can't be reached")
        }
    })
}

fn code(error: &windows_service::Error) -> Option<u32> {
    match error {
        windows_service::Error::Winapi(e) => e.raw_os_error().map(|code| code as u32),
        _ => None,
    }
}

fn open(manager: &ServiceManager) -> Result<Option<Service>> {
    match manager.open_service(NAME, ServiceAccess::ALL_ACCESS) {
        Ok(service) => Ok(Some(service)),
        Err(e) if code(&e) == Some(ERROR_SERVICE_DOES_NOT_EXIST) => Ok(None),
        Err(e) => Err(e).context("The Rollcall service can't be opened"),
    }
}

/// Makes the service, or has the one that is there fit this version. True
/// when it is new.
fn register(manager: &ServiceManager, program: &Path, file: &Path) -> Result<(Service, bool)> {
    let mut info = ServiceInfo {
        name: NAME.into(),
        display_name: NAME.into(),
        service_type: ServiceType::OWN_PROCESS,
        start_type: ServiceStartType::AutoStart,
        error_control: ServiceErrorControl::Normal,
        executable_path: program.to_owned(),
        launch_arguments: vec!["service".into(), "run".into(), file.into()],
        dependencies: Vec::new(),
        // An account of its own that Windows makes for it, with few rights
        // and no password. Never SYSTEM.
        account_name: Some(format!(r"NT SERVICE\{NAME}").into()),
        account_password: None,
    };
    let (service, new) = match open(manager)? {
        Some(service) => {
            stop(&service)?;
            // Someone may have it start by hand.
            if service.query_config()?.start_type == ServiceStartType::OnDemand {
                info.start_type = ServiceStartType::OnDemand;
            }
            service
                .change_config(&info)
                .context("The Rollcall service can't be changed")?;
            (service, false)
        }
        None => (create(manager, &info)?, true),
    };
    let restart = |seconds| ServiceAction {
        action_type: ServiceActionType::Restart,
        delay: Duration::from_secs(seconds),
    };
    service.set_description("Keeps track of your 3D printer filament. Phones and other devices can open it while nobody is signed in to this PC.")?;
    // The last one counts for every failure after it.
    service.update_failure_actions(ServiceFailureActions {
        reset_period: ServiceFailureResetPeriod::After(Duration::from_secs(24 * 60 * 60)),
        reboot_msg: None,
        command: None,
        actions: Some(vec![restart(5), restart(5), restart(60)]),
    })?;
    // Also when it stops by itself and says so.
    service.set_failure_actions_on_non_crash_failures(true)?;
    limit_rights(&service)?;
    Ok((service, new))
}

fn create(manager: &ServiceManager, info: &ServiceInfo) -> Result<Service> {
    let started = Instant::now();
    loop {
        match manager.create_service(info, ServiceAccess::ALL_ACCESS) {
            Ok(service) => return Ok(service),
            // One that was just removed is there until everything that looks
            // at it, such as the Services app, lets go.
            Err(e) if code(&e) == Some(ERROR_SERVICE_MARKED_FOR_DELETE) => ensure!(
                started.elapsed() < Duration::from_secs(10),
                "Windows is still removing the earlier Rollcall. Close the Services app, or restart the PC, and try again."
            ),
            Err(e) => return Err(e).context("The Rollcall service can't be made"),
        }
        std::thread::sleep(POLL);
    }
}

/// Of the rights Windows gives a service's account, Rollcall needs only the
/// one every program has. Without this it could act as another program that
/// connects to it, which is a way to become SYSTEM.
fn limit_rights(service: &Service) -> Result<()> {
    // A list, so it ends in two zeros.
    let mut rights = wide("SeChangeNotifyPrivilege");
    rights.push(0);
    let info = SERVICE_REQUIRED_PRIVILEGES_INFOW {
        pmszRequiredPrivileges: rights.as_mut_ptr(),
    };
    // SAFETY: the service is open, and `info` is what this kind of change
    // takes.
    let done = unsafe {
        ChangeServiceConfig2W(
            service.raw_handle(),
            SERVICE_CONFIG_REQUIRED_PRIVILEGES_INFO,
            (&raw const info).cast(),
        )
    };
    if done == 0 {
        return Err(io::Error::last_os_error()).context("The service's rights can't be limited");
    }
    Ok(())
}

/// Starts it, if it isn't running.
fn start(service: &Service) -> Result<()> {
    match service.start::<&OsStr>(&[]) {
        Err(e) if code(&e) != Some(ERROR_SERVICE_ALREADY_RUNNING) => {
            Err(e).context("Windows can't start the Rollcall service")
        }
        _ => Ok(()),
    }
}

/// Stops it, if it is running, and waits until its program has ended: until
/// then its file can't be replaced.
fn stop(service: &Service) -> Result<()> {
    let process = service.query_status()?.process_id.and_then(Process::open);
    let started = Instant::now();
    loop {
        match service.stop() {
            Ok(_) => break,
            Err(e) if code(&e) == Some(ERROR_SERVICE_NOT_ACTIVE) => break,
            // While it starts, it doesn't listen; and when it is stopping
            // already, all there is to do is to wait.
            Err(e) if code(&e) == Some(ERROR_SERVICE_CANNOT_ACCEPT_CTRL) => {}
            Err(e) => return Err(e).context("Windows can't stop the Rollcall service"),
        }
        if service.query_status()?.current_state == ServiceState::Stopped {
            break;
        }
        ensure!(started.elapsed() < STOP_WAIT, STILL_RUNNING);
        std::thread::sleep(POLL);
    }
    wait_for(service, STOP_WAIT, |s| {
        s.current_state == ServiceState::Stopped
    })?
    .context(STILL_RUNNING)?;
    if let Some(process) = process {
        ensure!(process.ended(STOP_WAIT), STILL_RUNNING);
    }
    Ok(())
}

const STILL_RUNNING: &str = "The Rollcall service doesn't stop. Restart the PC and try again.";

/// A program that is running.
struct Process(windows_sys::Win32::Foundation::HANDLE);

impl Process {
    fn open(id: u32) -> Option<Process> {
        // SAFETY: it has no condition.
        let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, id) };
        (id != 0 && !handle.is_null()).then_some(Process(handle))
    }

    fn ended(&self, within: Duration) -> bool {
        // SAFETY: the handle is open.
        unsafe { WaitForSingleObject(self.0, within.as_millis() as u32) == 0 }
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        // SAFETY: it is this one's own.
        unsafe { CloseHandle(self.0) };
    }
}

fn delete(service: &Service) -> Result<()> {
    stop(service)?;
    match service.delete() {
        Err(e) if code(&e) != Some(ERROR_SERVICE_MARKED_FOR_DELETE) => {
            Err(e).context("The Rollcall service can't be removed")
        }
        _ => Ok(()),
    }
}

/// Waits until `is` says so. None when it doesn't in time.
fn wait_for(
    service: &Service,
    within: Duration,
    is: impl Fn(&ServiceStatus) -> bool,
) -> Result<Option<ServiceStatus>> {
    let started = Instant::now();
    loop {
        let status = service.query_status()?;
        if is(&status) {
            return Ok(Some(status));
        }
        if started.elapsed() > within {
            return Ok(None);
        }
        std::thread::sleep(POLL);
    }
}

fn wait_until_it_answers(
    service: &Service,
    data: &Path,
    bind: SocketAddr,
    base: &str,
) -> Result<()> {
    let answers = health(format!("http://{}{base}/api/health", settings::local(bind)))?;
    let started = Instant::now();
    while started.elapsed() < START_WAIT {
        // Asked only once the service says it listens: until then another
        // program could answer at that port.
        match service.query_status()?.current_state {
            ServiceState::Running => {
                if answers() {
                    return Ok(());
                }
            }
            ServiceState::Stopped => bail!("Rollcall stopped while it was starting: {}", why(data)),
            _ => {}
        }
        std::thread::sleep(POLL);
    }
    bail!(
        "Rollcall didn't answer within {} seconds. Its log is in {}.",
        START_WAIT.as_secs(),
        data.join(settings::LOGS).display()
    )
}

/// The last error in Rollcall's newest log, or where that log is.
fn why(data: &Path) -> String {
    let logs = data.join(settings::LOGS);
    last_error(&logs).unwrap_or_else(|| format!("its log is in {}.", logs.display()))
}

/// Asks `url` whether Rollcall is well, each time it is called.
fn health(url: String) -> Result<impl Fn() -> bool> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    // Straight to this PC, whatever proxy it uses.
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()?;
    Ok(move || {
        // The request is made inside the runtime too: its time limit needs one.
        let answer = runtime.block_on(async { client.get(&url).send().await });
        answer.is_ok_and(|a| a.status().is_success())
    })
}

/// How much of the log's end is looked at, and the most a message says of it.
const LOG_END: u64 = 64 * 1024;
const MOST_SAID: usize = 500;

fn last_error(logs: &Path) -> Option<String> {
    let newest = std::fs::read_dir(logs)
        .ok()?
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|e| e == "log"))
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok())?;
    // The service writes it, so it can be any size.
    let mut file = std::fs::File::open(newest.path()).ok()?;
    let from = file.metadata().ok()?.len().saturating_sub(LOG_END);
    file.seek(SeekFrom::Start(from)).ok()?;
    let mut text = Vec::new();
    file.take(LOG_END).read_to_end(&mut text).ok()?;
    let text = String::from_utf8_lossy(&text);
    let line = text.lines().rfind(|line| line.contains(" ERROR "))?;
    // After the time, the level and the part of the program.
    let (_, said) = line.split_once(" ERROR ")?;
    let said = said.split_once(": ").map_or(said, |(_, said)| said);
    Some(
        said.strip_prefix("Rollcall stopped: ")
            .unwrap_or(said)
            .trim()
            .chars()
            .take(MOST_SAID)
            .collect(),
    )
}

/// The port other devices may open.
fn open_port(bind: SocketAddr) -> Option<u16> {
    (!bind.ip().is_loopback()).then_some(bind.port())
}

/// The first port from `from` on that no other program uses, on any of this
/// PC's addresses.
fn free_port(from: u16) -> Option<u16> {
    // Windows lets one program have a port on 127.0.0.1 while another has it
    // on every address, so each is tried.
    let free = |port: u16| {
        let v4 = [Ipv4Addr::UNSPECIFIED, Ipv4Addr::LOCALHOST]
            .iter()
            .all(|&ip| TcpListener::bind((ip, port)).is_ok());
        let v6 = [Ipv6Addr::UNSPECIFIED, Ipv6Addr::LOCALHOST]
            .iter()
            .all(|&ip| {
                // A PC without IPv6 has no such address at all.
                TcpListener::bind((ip, port)).map_or_else(
                    |e| {
                        !matches!(
                            e.kind(),
                            io::ErrorKind::AddrInUse | io::ErrorKind::PermissionDenied
                        )
                    },
                    |_| true,
                )
            });
        v4 && v6
    };
    (from..from.saturating_add(PORTS)).find(|&port| free(port))
}

/// `%ProgramData%\Rollcall`, asked for from Windows and not from the
/// environment.
fn data_folder() -> Result<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    let mut path = std::ptr::null_mut();
    // SAFETY: `path` is somewhere to write to. What is written there ends in
    // a zero, and is freed after the copy, also when it fails.
    unsafe {
        let error = SHGetKnownFolderPath(&FOLDERID_ProgramData, 0, std::ptr::null_mut(), &mut path);
        let found = (error == 0).then(|| {
            let length = (0..).take_while(|&n| *path.add(n) != 0).count();
            std::ffi::OsString::from_wide(std::slice::from_raw_parts(path, length))
        });
        CoTaskMemFree(path.cast());
        found
            .map(|dir| PathBuf::from(dir).join(NAME))
            .context("Windows doesn't say where programs keep their data (ProgramData)")
    }
}

/// The data folder and the settings file, once it is sure that only
/// administrators decided what is in that file.
fn trusted() -> Result<(PathBuf, PathBuf)> {
    let data = data_folder()?;
    let file = data.join(settings::FILE);
    for path in [&data, &file] {
        ensure!(
            std::fs::symlink_metadata(path).is_ok(),
            "There is no {}. Is Rollcall installed?",
            path.display()
        );
        acl::check(path)?;
    }
    Ok((data, file))
}

/// `cli`: one of Rollcall's own commands, with the service's settings.
pub fn cli(command: &[&str]) -> Result<()> {
    ensure!(
        matches!(command, ["reset-password" | "backup" | "restore", ..]),
        "Use one of: reset-password USERNAME, backup, restore FILE"
    );
    // Says who may do this, where the folder would only say no.
    manager()?;
    let (_, file) = trusted()?;
    super::guard::forget_the_environment();
    let command: Vec<String> = command.iter().map(|&arg| arg.into()).collect();
    let runtime = crate::runtime()?;
    let result = runtime.block_on(crate::run(
        &command,
        Some(&file),
        CancellationToken::new(),
        || {},
    ));
    runtime.shutdown_timeout(crate::EXIT_WAIT);
    result
}

/// What to do to take back a new install that fails, last thing first.
#[derive(Default)]
struct Undo(Vec<Box<dyn FnOnce() -> Result<()>>>);

impl Undo {
    fn add(&mut self, step: impl FnOnce() -> Result<()> + 'static) {
        self.0.push(Box::new(step));
    }

    /// It went well.
    fn keep(mut self) {
        self.0.clear();
    }
}

impl Drop for Undo {
    fn drop(&mut self) {
        for step in std::mem::take(&mut self.0).into_iter().rev() {
            if let Err(e) = step() {
                eprintln!("(also: {e:#})");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_asks_whether_rollcall_is_well() {
        use std::io::Write;
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let answers = health(format!("http://{}/", server.local_addr().unwrap())).unwrap();
        let serve = std::thread::spawn(move || {
            for said in ["200 OK", "503 Service Unavailable"] {
                let (mut stream, _) = server.accept().unwrap();
                let mut asked = [0; 1024];
                assert!(stream.read(&mut asked).unwrap() > 0);
                write!(
                    stream,
                    "HTTP/1.1 {said}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                )
                .unwrap();
            }
        });
        assert!(answers());
        assert!(!answers());
        serve.join().unwrap();
        // Nobody listens any more.
        assert!(!answers());
    }

    #[test]
    fn a_port_in_use_is_passed_over() {
        // On one address only, which Windows would let another program join.
        let held = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = held.local_addr().unwrap().port();
        if port > u16::MAX - PORTS {
            return;
        }
        assert!(free_port(port).unwrap() > port);
        drop(held);
        assert_eq!(free_port(port), Some(port));
    }

    #[test]
    fn the_logs_last_error_says_why() {
        let logs = std::env::temp_dir().join(format!("rollcall-logs-{}", uuid::Uuid::new_v4()));
        assert_eq!(last_error(&logs), None);
        std::fs::create_dir(&logs).unwrap();
        std::fs::write(
            logs.join("rollcall.2026-12-31.log"),
            "2026-12-31T10:00:00.0Z ERROR rollcall: Rollcall stopped: old\n\
             2026-12-31T10:00:01.0Z  INFO rollcall: using SQLite\n\
             2026-12-31T10:00:02.0Z ERROR rollcall: Rollcall stopped: binding 0.0.0.0:8080: in use\n\
             2026-12-31T10:00:03.0Z  INFO rollcall: bye\n",
        )
        .unwrap();
        assert_eq!(last_error(&logs).unwrap(), "binding 0.0.0.0:8080: in use");
        std::fs::remove_dir_all(&logs).unwrap();
    }

    #[test]
    fn a_failure_takes_back_the_last_thing_first() {
        use std::cell::RefCell;
        use std::rc::Rc;
        let done = Rc::new(RefCell::new(Vec::new()));
        let steps = |undo: &mut Undo| {
            for n in [1, 2] {
                let done = done.clone();
                undo.add(move || {
                    done.borrow_mut().push(n);
                    Ok(())
                });
            }
        };
        let mut undo = Undo::default();
        steps(&mut undo);
        undo.keep();
        assert!(done.borrow().is_empty());
        let mut undo = Undo::default();
        steps(&mut undo);
        drop(undo);
        assert_eq!(*done.borrow(), [2, 1]);
    }
}
