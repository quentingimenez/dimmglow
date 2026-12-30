//! Tells Windows that the program needs administrator rights, which PawnIO refuses to work without,
//! and gives it its icon and its name. Windows shows neither when it asks for these rights, as long
//! as the program is not signed.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let target = |name: &str| std::env::var(format!("CARGO_CFG_TARGET_{name}"));
    if target("OS").as_deref() == Ok("windows") && target("ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg-bins=/MANIFESTUAC:level='requireAdministrator' uiAccess='false'"
        );
        resources();
    }
}

#[cfg(windows)]
fn resources() {
    const ICON: &str = "../../packaging/windows/dimmglow.ico";
    println!("cargo:rerun-if-changed={ICON}");
    let mut resources = winresource::WindowsResource::new();
    resources.set_icon(ICON);
    resources.set("FileDescription", "DimmGlow");
    resources.set("ProductName", "DimmGlow");
    resources.compile().expect("the Windows SDK has rc.exe");
}

/// The resource compiler only runs on Windows.
#[cfg(not(windows))]
fn resources() {}
