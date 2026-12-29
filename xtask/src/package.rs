//! `cargo xtask package` makes the archive that users download, for the system it runs on.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

use serde_json::Value;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const VERSION: &str = env!("CARGO_PKG_VERSION");

const TARGET: &str = if cfg!(windows) {
    "x86_64-pc-windows-msvc"
} else {
    // Static, so that one program runs on every distribution.
    "x86_64-unknown-linux-musl"
};

const DOCUMENTS: [&str; 3] = ["README.md", "CHANGELOG.md", "LICENSE"];
/// The PawnIO modules inside the Windows program have a licence of their own.
const PAWNIO_DOCUMENTS: [&str; 2] = ["README.md", "COPYING.LGPL-2.1"];

pub fn run() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .ok_or("xtask is not in the workspace")?;
    call(Command::new("rustup").args(["target", "add", TARGET]))?;
    let build = [
        "build",
        "--release",
        "--locked",
        "--package",
        "dimmglow",
        "--target",
        TARGET,
    ];
    call(Command::new("cargo").args(build).current_dir(root))?;

    let program = format!("dimmglow{}", env::consts::EXE_SUFFIX);
    let built = root
        .join("target")
        .join(TARGET)
        .join("release")
        .join(&program);
    check(&built)?;

    let name = format!("dimmglow-{VERSION}-{}-x86_64", env::consts::OS);
    let dist = root.join("target/dist");
    let folder = dist.join(&name);
    if folder.exists() {
        fs::remove_dir_all(&folder)?;
    }
    fs::create_dir_all(&folder)?;
    fs::copy(&built, folder.join(&program))?;
    for document in DOCUMENTS {
        fs::copy(root.join(document), folder.join(document))?;
    }
    fs::write(folder.join("LIBRARIES.txt"), notices(&libraries(root)?)?)?;
    let sysroot = output(
        Command::new("rustc")
            .args(["--print", "sysroot"])
            .current_dir(root),
    )?;
    fs::copy(
        Path::new(sysroot.trim()).join("share/doc/rust/COPYRIGHT-library.html"),
        folder.join("RUST-LIBRARY.html"),
    )?;
    if cfg!(windows) {
        let modules = root.join("crates/dimmglow-windows/modules");
        fs::create_dir(folder.join("pawnio"))?;
        for document in PAWNIO_DOCUMENTS {
            fs::copy(modules.join(document), folder.join("pawnio").join(document))?;
        }
    }
    println!("made {}", archive(&dist, &name)?.display());
    Ok(())
}

/// Starts the program, and refuses one that would not start everywhere.
fn check(program: &Path) -> Result<()> {
    if let Some(missing) = missing_on_some_systems(&fs::read(program)?) {
        return Err(format!("the program needs {missing}").into());
    }
    let version = output(Command::new(program).arg("--version"))?;
    if version.trim() != format!("dimmglow {VERSION}") {
        return Err(format!("the program says that it is `{}`", version.trim()).into());
    }
    Ok(())
}

fn archive(dist: &Path, name: &str) -> Result<PathBuf> {
    let mut tar;
    let file;
    if cfg!(windows) {
        // The tar of Windows also writes zip files. Another one often comes first in the path.
        let system = env::var_os("SystemRoot").ok_or("SystemRoot is not set")?;
        tar = Command::new(Path::new(&system).join("System32/tar.exe"));
        file = format!("{name}.zip");
        tar.args(["-a", "-c", "-f"]);
    } else {
        tar = Command::new("tar");
        file = format!("{name}.tar.gz");
        tar.args([
            "--sort=name",
            "--owner=0",
            "--group=0",
            "--numeric-owner",
            "-czf",
        ]);
    }
    call(tar.args([&file, name]).current_dir(dist))?;
    Ok(dist.join(file))
}

/// The libraries inside the program, without those that only help to build it.
fn libraries(root: &Path) -> Result<Vec<Library>> {
    let tree = [
        "tree",
        "--locked",
        "--package",
        "dimmglow",
        "--target",
        TARGET,
        "--edges",
        "normal,no-proc-macro",
        "--prefix",
        "none",
        "--no-dedupe",
        "--format",
        "{p}",
    ];
    let tree = output(Command::new("cargo").args(tree).current_dir(root))?;
    let used: BTreeSet<&str> = tree.lines().map(str::trim).collect();

    let metadata = ["metadata", "--locked", "--format-version", "1"];
    let metadata = output(Command::new("cargo").args(metadata).current_dir(root))?;
    let metadata: Value = serde_json::from_str(&metadata)?;
    let packages = metadata["packages"]
        .as_array()
        .ok_or("no packages in the metadata")?;
    let mut libraries = Vec::new();
    for package in packages {
        let field = |name: &str| package[name].as_str().unwrap_or_default();
        // The packages of this repository have no source.
        let title = format!("{} v{}", field("name"), field("version"));
        if package["source"].is_null() || !used.contains(title.as_str()) {
            continue;
        }
        let folder = Path::new(field("manifest_path"))
            .parent()
            .ok_or("no package folder")?;
        libraries.push(Library {
            title: format!("{title} ({})", field("license")),
            texts: licence_texts(folder)?,
        });
    }
    if libraries.is_empty() {
        return Err("no library found".into());
    }
    Ok(libraries)
}

/// The licence files of a package: the MIT one when there is a choice, else all of them.
fn licence_texts(folder: &Path) -> Result<Vec<String>> {
    let mut files = Vec::new();
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        let name = path
            .file_name()
            .and_then(OsStr::to_str)
            .unwrap_or_default()
            .to_lowercase();
        if path.is_file()
            && ["license", "licence", "copying"]
                .iter()
                .any(|start| name.starts_with(start))
        {
            files.push((name, path));
        }
    }
    files.sort();
    if files.iter().any(|(name, _)| name.contains("mit")) {
        files.retain(|(name, _)| name.contains("mit"));
    }
    files
        .iter()
        .map(|(_, path)| Ok(fs::read_to_string(path)?))
        .collect()
}

/// A library that is part of the program.
struct Library {
    /// Name, version and licence.
    title: String,
    /// The licence files that it comes with.
    texts: Vec<String>,
}

/// The licences of the libraries, each text once.
fn notices(libraries: &[Library]) -> std::result::Result<String, String> {
    let mut titles: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for library in libraries {
        if library.texts.is_empty() {
            return Err(format!("{} comes without its licence text", library.title));
        }
        for text in &library.texts {
            let text = text.replace("\r\n", "\n").trim().to_owned();
            titles.entry(text).or_default().push(&library.title);
        }
    }
    let mut notices = "DimmGlow contains these libraries, under these licences.\n".to_owned();
    for (text, titles) in titles {
        notices += &format!(
            "\n{}\n\n- {}\n\n{text}\n",
            "=".repeat(80),
            titles.join("\n- ")
        );
    }
    Ok(notices)
}

/// A file that the program would need and that some systems do not have.
fn missing_on_some_systems(program: &[u8]) -> Option<&'static str> {
    const TRACES: [(&[u8], &str); 4] = [
        (b"VCRUNTIME", "the Visual C++ runtime"),
        (b"api-ms-win-crt-", "the Visual C++ runtime"),
        (b"/ld-linux", "the C library of the system"),
        (b"/ld-musl", "the C library of the system"),
    ];
    TRACES
        .iter()
        .find(|(trace, _)| program.windows(trace.len()).any(|bytes| bytes == *trace))
        .map(|&(_, missing)| missing)
}

fn call(command: &mut Command) -> Result<()> {
    if command.status()?.success() {
        Ok(())
    } else {
        Err(format!("failed: {command:?}").into())
    }
}

fn output(command: &mut Command) -> Result<String> {
    let output = command.output()?;
    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr);
        return Err(format!("failed: {command:?}: {error}").into());
    }
    Ok(String::from_utf8(output.stdout)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library(title: &str, texts: &[&str]) -> Library {
        Library {
            title: title.into(),
            texts: texts.iter().map(|&text| text.into()).collect(),
        }
    }

    #[test]
    fn libraries_with_the_same_licence_text_share_it() {
        let libraries = [
            library("a 1.0 (MIT)", &["Copyright A\n"]),
            library("b 2.0 (MIT)", &["Copyright B"]),
            library("c 3.0 (MIT)", &["Copyright A\r\n"]),
        ];
        let notices = notices(&libraries).unwrap();
        assert_eq!(notices.matches("Copyright A").count(), 1);
        assert_eq!(notices.matches("Copyright B").count(), 1);
        assert!(
            notices.contains("- a 1.0 (MIT)\n- c 3.0 (MIT)\n\nCopyright A\n"),
            "{notices}"
        );
    }

    #[test]
    fn a_library_without_a_licence_text_stops_the_package() {
        let error = notices(&[library("a 1.0 (MIT)", &["x"]), library("b 2.0 (MIT)", &[])]);
        assert_eq!(
            error,
            Err("b 2.0 (MIT) comes without its licence text".into())
        );
    }

    #[test]
    fn a_program_that_needs_more_than_the_system_is_noticed() {
        let missing = missing_on_some_systems;
        assert_eq!(
            missing(b"..VCRUNTIME140.dll.."),
            Some("the Visual C++ runtime")
        );
        assert_eq!(
            missing(b"..api-ms-win-crt-heap-l1-1-0.dll"),
            Some("the Visual C++ runtime")
        );
        assert_eq!(
            missing(b"/lib64/ld-linux-x86-64.so.2\0"),
            Some("the C library of the system")
        );
        assert_eq!(
            missing(b"/lib/ld-musl-x86_64.so.1\0"),
            Some("the C library of the system")
        );
        assert_eq!(missing(b"KERNEL32.dll"), None);
        assert_eq!(missing(b""), None);
    }
}
