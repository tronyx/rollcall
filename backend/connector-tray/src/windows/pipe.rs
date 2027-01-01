//! Slices from the slicer script on this computer, through a named pipe:
//! `\\.\pipe\Rollcall-Connector-slice-<the user's Windows id>`.
//!
//! No port and no code. Only the app's own Windows user can open it, no other
//! computer can, and a web page can't open one. The script writes the
//! slice as one line of JSON and is answered with another
//! ([`Taking::answer`]).

use rollcall_connector::web::{Taking, slices::MAX_BODY};
use std::ffi::c_void;
use std::io;
use std::ptr::null_mut;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, LocalFree};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{
    GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
    TokenUser,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

/// The pipe's name, before the user's Windows id. The script has it too.
const NAME: &str = r"\\.\pipe\Rollcall-Connector-slice-";
/// How many scripts are answered at once. Another tries again by itself.
const AT_ONCE: usize = 8;
/// How long a script may take to send its slice, and then to read the answer.
const PATIENCE: Duration = Duration::from_secs(5);
/// The wait before trying again when the pipe can't be made.
const RETRY: Duration = Duration::from_secs(30);

/// Takes slices until `shutdown`. Without the pipe the rest of the app works,
/// so a pipe that can't be made is logged and tried again.
pub async fn serve(taking: Arc<Taking>, shutdown: CancellationToken) {
    let mut told = false;
    loop {
        let served = async {
            let user = user_id()?;
            serve_at(&format!("{NAME}{user}"), &user, &taking).await
        };
        let error = tokio::select! {
            () = shutdown.cancelled() => return,
            served = served => match served {
                Ok(never) => match never {},
                Err(error) => error,
            },
        };
        if !told {
            tracing::warn!(%error, "slices can't be taken from the slicer script; trying again");
            told = true;
        }
        tokio::select! {
            () = shutdown.cancelled() => return,
            () = tokio::time::sleep(RETRY) => {}
        }
    }
}

async fn serve_at(
    name: &str,
    user: &str,
    taking: &Arc<Taking>,
) -> io::Result<std::convert::Infallible> {
    let only = Descriptor::only(user)?;
    // The first one of this name, or none: another program that made it
    // before would otherwise answer some of the scripts.
    let mut next = create(name, &only, true)?;
    let places = Arc::new(Semaphore::new(AT_ONCE));
    loop {
        next.connect().await?;
        let place = places.clone().acquire_owned().await;
        let script = std::mem::replace(&mut next, create(name, &only, false)?);
        let taking = taking.clone();
        tokio::spawn(async move {
            let _place = place;
            if let Err(error) = answer(script, &taking).await {
                tracing::debug!(%error, "a slicer script went away");
            }
        });
    }
}

async fn answer(script: NamedPipeServer, taking: &Taking) -> io::Result<()> {
    let late = |_| io::Error::from(io::ErrorKind::TimedOut);
    // One byte more than fits tells that it doesn't.
    let mut script = BufReader::new(script).take(MAX_BODY as u64 + 1);
    let mut line = Vec::new();
    tokio::time::timeout(PATIENCE, script.read_until(b'\n', &mut line))
        .await
        .map_err(late)??;
    let answer = taking.answer(&line);
    let mut script = script.into_inner();
    // Until the script has closed it: closed from here first, Windows can
    // throw away an answer that wasn't read yet. What it still had to send is
    // read and let go.
    let last = async {
        script.write_all(answer.as_bytes()).await?;
        tokio::io::copy(&mut script, &mut tokio::io::sink()).await
    };
    match tokio::time::timeout(PATIENCE, last).await.map_err(late)? {
        Err(error) if error.kind() != io::ErrorKind::BrokenPipe => Err(error),
        _ => Ok(()),
    }
}

fn create(name: &str, only: &Descriptor, first: bool) -> io::Result<NamedPipeServer> {
    let mut attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: only.0,
        bInheritHandle: 0,
    };
    let mut options = ServerOptions::new();
    options
        .first_pipe_instance(first)
        .reject_remote_clients(true);
    // SAFETY: the attributes and the descriptor they point at outlive the call.
    unsafe {
        options.create_with_security_attributes_raw(name, (&raw mut attributes).cast::<c_void>())
    }
}

/// Who may open the pipe.
struct Descriptor(PSECURITY_DESCRIPTOR);

// SAFETY: the memory is this value's own, and is only read until it is freed.
unsafe impl Send for Descriptor {}
unsafe impl Sync for Descriptor {}

impl Descriptor {
    /// The Windows user `user` and nobody else.
    fn only(user: &str) -> io::Result<Descriptor> {
        let text = rollcall_windows_app::wide(&format!("D:P(A;;GA;;;{user})"));
        let mut made: PSECURITY_DESCRIPTOR = null_mut();
        // SAFETY: the text ends in a zero, and `made` is written on success.
        let ok = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                text.as_ptr(),
                SDDL_REVISION_1,
                &mut made,
                null_mut(),
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Descriptor(made))
    }
}

impl Drop for Descriptor {
    fn drop(&mut self) {
        // SAFETY: Windows allocated it for this value, which frees it once.
        unsafe { LocalFree(self.0) };
    }
}

/// The Windows id (SID) of the app's user, such as `S-1-5-21-…-1001`.
fn user_id() -> io::Result<String> {
    struct Token(HANDLE);
    impl Drop for Token {
        fn drop(&mut self) {
            // SAFETY: opened below, and closed once.
            unsafe { CloseHandle(self.0) };
        }
    }
    let mut handle: HANDLE = null_mut();
    // SAFETY: the process's own handle, and `handle` is written on success.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut handle) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let token = Token(handle);
    // Room for the largest id, lined up for the pointers in it.
    let mut room = [0u64; 32];
    let mut size = 0;
    // SAFETY: `room` is as large as said.
    let ok = unsafe {
        GetTokenInformation(
            token.0,
            TokenUser,
            room.as_mut_ptr().cast(),
            size_of_val(&room) as u32,
            &mut size,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut text = null_mut();
    // SAFETY: on success `room` holds a TOKEN_USER whose id points into it.
    let ok = unsafe {
        ConvertSidToStringSidW((*room.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut text)
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a text that ends in a zero, which Windows allocated and this
    // frees once it is copied.
    unsafe {
        let length = (0..).take_while(|n| *text.add(*n) != 0).count();
        let id = String::from_utf16_lossy(std::slice::from_raw_parts(text, length));
        LocalFree(text.cast());
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rollcall_connector::slices::Slices;
    use rollcall_connector::state::Store;
    use tokio::net::windows::named_pipe::ClientOptions;

    struct Running {
        name: String,
        slices: Arc<Slices>,
        dir: std::path::PathBuf,
        task: tokio::task::JoinHandle<io::Result<std::convert::Infallible>>,
    }

    /// The pipe under a name of the test's own, for a connector that is
    /// paired with a Rollcall that isn't there.
    async fn running(test: &str, user: &str) -> Running {
        let name = format!("{NAME}test-{test}-{}-{user}", std::process::id());
        let dir = std::env::temp_dir().join(name.rsplit('\\').next().unwrap());
        // The key in a file: Credential Manager is for the app.
        let store = Arc::new(Store::open(&dir).unwrap());
        store
            .update(|s| s.address = Some("https://127.0.0.1:1".into()))
            .unwrap();
        let key = format!("rch_{}", "0".repeat(64));
        store.set_key(Some(&key)).unwrap();
        let slices = Slices::open(store.clone()).unwrap();
        let taking = Taking::local(store, slices.clone());
        let (at, user) = (name.clone(), user.to_owned());
        let task = tokio::spawn(async move { serve_at(&at, &user, &taking).await });
        tokio::task::yield_now().await;
        Running {
            name,
            slices,
            dir,
            task,
        }
    }

    impl Drop for Running {
        fn drop(&mut self) {
            self.task.abort();
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn slice(n: u32) -> String {
        format!(
            r#"{{"id":"018f4c1e-0000-4000-8000-{n:012}","name":"Plate {n}.gcode","sliced_at":"2027-01-01T10:00:00Z","gcode":"; filament used [g] = 1.5\n"}}"#
        )
    }

    /// Asks as the script does: again while every place is taken.
    async fn ask(name: &str, body: &str) -> String {
        let mut pipe = loop {
            match ClientOptions::new().open(name) {
                Ok(pipe) => break pipe,
                // ERROR_PIPE_BUSY
                Err(e) if e.raw_os_error() == Some(231) => {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
                Err(e) => panic!("{e}"),
            }
        };
        pipe.write_all(body.as_bytes()).await.unwrap();
        pipe.write_all(b"\n").await.unwrap();
        let mut line = String::new();
        BufReader::new(pipe).read_line(&mut line).await.unwrap();
        line
    }

    #[tokio::test]
    async fn a_script_hands_over_slices_many_at_once() {
        let pipe = running("many", &user_id().unwrap()).await;
        let asks = (1..=30).map(|n| {
            let (name, body) = (pipe.name.clone(), slice(n));
            tokio::spawn(async move { ask(&name, &body).await })
        });
        for asked in asks.collect::<Vec<_>>() {
            assert_eq!(asked.await.unwrap(), "{\"status\":202}\n");
        }
        assert_eq!(pipe.slices.status().waiting, 30);
        assert!(ask(&pipe.name, "{}").await.contains("400"));
    }

    #[tokio::test]
    async fn too_much_or_half_a_slice_keeps_nobody_waiting() {
        let pipe = running("much", &user_id().unwrap()).await;
        // Gone without a word, and gone halfway.
        drop(ClientOptions::new().open(&pipe.name).unwrap());
        assert!(ask(&pipe.name, &"x".repeat(MAX_BODY)).await.contains("413"));
        assert_eq!(ask(&pipe.name, &slice(1)).await, "{\"status\":202}\n");
    }

    /// The slicer script itself, with `--connector`, and the pipe under the
    /// test's name: the app may be running on this computer.
    #[tokio::test]
    async fn the_slicer_script_hands_over_a_slice() {
        let python = ["python", "python3"].into_iter().find(|name| {
            let asked = std::process::Command::new(name).arg("--version").output();
            // Windows has one that only opens the Store.
            asked.is_ok_and(|a| a.status.success() && a.stdout.starts_with(b"Python 3"))
        });
        let Some(python) = python else {
            assert!(std::env::var_os("CI").is_none(), "no Python 3");
            return;
        };
        let user = user_id().unwrap();
        let pipe = running("script", &user).await;
        let gcode = pipe.dir.join("Dragon.gcode");
        std::fs::write(&gcode, "G1 X1\n; filament used [g] = 1.5\n").unwrap();
        let run = async |at: &str| {
            let mut line = std::process::Command::new(python);
            line.args(["-B", "-c", LOADED, SCRIPT, at, "--connector"])
                .arg(&gcode);
            let done = tokio::task::spawn_blocking(move || line.output().unwrap());
            let done = done.await.unwrap();
            assert!(done.status.success());
            String::from_utf8_lossy(&[done.stdout, done.stderr].concat()).into_owned()
        };
        let said = run(pipe.name.strip_suffix(&user).unwrap()).await;
        assert!(said.contains("passes it on"), "{said}");
        assert_eq!(pipe.slices.status().waiting, 1);
        let said = run(&format!("{NAME}test-nobody-")).await;
        assert!(said.contains("isn't running"), "{said}");
    }

    const SCRIPT: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../frontend/static/rollcall-print.py"
    );
    /// Runs the script with another name for the pipe.
    const LOADED: &str = r"import sys, importlib.util as u
s = u.spec_from_file_location('script', sys.argv[1])
m = u.module_from_spec(s)
s.loader.exec_module(m)
assert m.PIPE == r'\\.\pipe\Rollcall-Connector-slice-'
m.PIPE = sys.argv[2]
del sys.argv[1:3]
sys.exit(m.main())";

    #[tokio::test]
    async fn another_windows_user_cant_open_it() {
        // The Guests group, which nobody who runs this test is in: to the
        // pipe, they are another user.
        let pipe = running("other", "S-1-5-32-546").await;
        let refused = ClientOptions::new().open(&pipe.name).err().unwrap();
        assert_eq!(refused.kind(), io::ErrorKind::PermissionDenied);
    }

    #[tokio::test]
    async fn a_name_that_is_taken_isnt_shared() {
        let user = user_id().unwrap();
        assert!(user.starts_with("S-1-"), "{user}");
        let pipe = running("taken", &user).await;
        let only = Descriptor::only(&user).unwrap();
        assert!(create(&pipe.name, &only, true).is_err());
    }
}
