//! Puts the icons, the version and the manifest into the program.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../connector-tray/icons");
    if std::env::var("CARGO_CFG_WINDOWS").is_err() {
        return;
    }
    winresource::WindowsResource::new()
        // The numbers are the ones in src/windows/tray.rs.
        .set_icon_with_id("../connector-tray/icons/connected.ico", "1")
        .set_icon_with_id("../connector-tray/icons/not-connected.ico", "2")
        .set("ProductName", "Rollcall")
        .set("FileDescription", "Rollcall")
        .set("LegalCopyright", "AGPL-3.0-or-later")
        .set_manifest(MANIFEST)
        .compile()
        .expect("the program's icons");
}

/// Not as an administrator unless it is asked to, and sharp on every screen.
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
