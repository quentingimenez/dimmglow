//! Gives the program its icon, which it shows next to the clock, and its name in the lists of Windows.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let target = |name: &str| std::env::var(format!("CARGO_CFG_TARGET_{name}"));
    if target("OS").as_deref() == Ok("windows") && target("ENV").as_deref() == Ok("msvc") {
        resources();
    }
}

/// Windows would enlarge a menu and an icon made for a smaller screen.
#[cfg(windows)]
const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    </windowsSettings>
  </application>
</assembly>
"#;

#[cfg(windows)]
fn resources() {
    const ICON: &str = "../../packaging/windows/dimmglow.ico";
    println!("cargo:rerun-if-changed={ICON}");
    let mut resources = winresource::WindowsResource::new();
    resources.set_icon(ICON);
    resources.set_manifest(MANIFEST);
    resources.set("FileDescription", "DimmGlow");
    resources.set("ProductName", "DimmGlow");
    resources.compile().expect("the Windows SDK has rc.exe");
}

/// The resource compiler only runs on Windows.
#[cfg(not(windows))]
fn resources() {}
