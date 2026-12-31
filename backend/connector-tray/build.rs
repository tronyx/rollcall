//! Puts the connector's built page (`connector-ui/build`) and, on Windows, the
//! icons into the program.

use std::fmt::Write;
use std::path::{Path, PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=icons");
    if std::env::var("CARGO_CFG_WINDOWS").is_err() {
        return;
    }
    page();
    let mut resource = winresource::WindowsResource::new();
    resource
        // The numbers are the ones in src/windows/tray.rs.
        .set_icon_with_id("icons/connected.ico", "1")
        .set_icon_with_id("icons/not-connected.ico", "2")
        .set("ProductName", "Rollcall Connector")
        .set("FileDescription", "Rollcall Connector")
        .set("LegalCopyright", "AGPL-3.0-or-later")
        .set_manifest(MANIFEST);
    resource.compile().expect("the program's icons");
}

/// Never as an administrator, and sharp on every screen.
const MANIFEST: &str = r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security><requestedPrivileges>
      <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
    </requestedPrivileges></security>
  </trustInfo>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    </windowsSettings>
  </application>
</assembly>"#;

/// Writes `page.rs`: each of the page's files with its path. A release
/// needs the page; other builds go without when it isn't built.
fn page() {
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let dir = root.join("../../connector-ui/build");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut files = Vec::new();
    if dir.join("index.html").is_file() {
        find(&dir, &dir, &mut files);
        files.sort();
    } else if std::env::var("PROFILE").as_deref() == Ok("release") {
        panic!("build the Rollcall Connector's page first: npm run build in connector-ui");
    } else {
        println!("cargo:warning=connector-ui isn't built: this build has no page");
    }
    let mut out = String::from("&[\n");
    for (key, path) in files {
        writeln!(out, "    ({key:?}, include_bytes!({path:?}).as_slice()),").unwrap();
    }
    out.push(']');
    let to = Path::new(&std::env::var("OUT_DIR").unwrap()).join("page.rs");
    std::fs::write(to, out).unwrap();
}

fn find(root: &Path, dir: &Path, files: &mut Vec<(String, String)>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            find(root, &path, files);
            continue;
        }
        let key = path
            .strip_prefix(root)
            .unwrap()
            .components()
            .map(|c| c.as_os_str().to_str().expect("a plain name"))
            .collect::<Vec<_>>()
            .join("/");
        let full = path.canonicalize().unwrap();
        files.push((key, full.to_str().expect("a plain path").to_owned()));
    }
}
