//! `cargo xtask package` makes what users download, for the system it runs on.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

use serde_json::Value;

use crate::linux;

pub type Result<T> = std::result::Result<T, Box<dyn Error>>;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const TARGET: &str = if cfg!(windows) {
    "x86_64-pc-windows-msvc"
} else {
    // Static, so that one program runs on every distribution.
    "x86_64-unknown-linux-musl"
};

/// What the archive contains. The window needs libraries of the Linux desktop, which a static
/// program cannot use: it is in the packages there.
const PROGRAMS: &[&str] = if cfg!(windows) {
    &["dimmglow", "dimmglow-ui", "dimmglow-live"]
} else {
    &["dimmglow", "dimmglow-live"]
};

const DOCUMENTS: [&str; 3] = ["README.md", "CHANGELOG.md", "LICENSE"];
/// The PawnIO modules inside the Windows program have a licence of their own.
const PAWNIO_DOCUMENTS: [&str; 2] = ["README.md", "COPYING.LGPL-2.1"];

pub fn run() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .ok_or("xtask is not in the workspace")?;
    call(Command::new("rustup").args(["target", "add", TARGET]))?;
    let build = ["build", "--release", "--locked", "--target", TARGET];
    let packages = PROGRAMS.iter().flat_map(|name| ["--package", name]);
    call(
        Command::new("cargo")
            .args(build)
            .args(packages)
            .current_dir(root),
    )?;

    let built = root.join("target").join(TARGET).join("release");
    let files: Vec<String> = PROGRAMS
        .iter()
        .map(|name| format!("{name}{}", env::consts::EXE_SUFFIX))
        .collect();
    for file in &files {
        check(&built.join(file))?;
    }
    check_version(&built.join(&files[0]))?;

    let name = format!("dimmglow-{VERSION}-{}-x86_64", env::consts::OS);
    let dist = root.join("target/dist");
    let folder = dist.join(&name);
    if folder.exists() {
        fs::remove_dir_all(&folder)?;
    }
    fs::create_dir_all(&folder)?;
    for file in &files {
        fs::copy(built.join(file), folder.join(file))?;
    }
    for document in DOCUMENTS {
        fs::copy(root.join(document), folder.join(document))?;
    }
    fs::write(
        folder.join("LIBRARIES.txt"),
        notices(&libraries(root, TARGET, PROGRAMS)?)?,
    )?;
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
    if cfg!(windows) {
        println!("made {}", installer(root, &dist, &name)?.display());
    } else {
        for package in linux::packages(root, &dist, &name)? {
            println!("made {}", package.display());
        }
    }
    Ok(())
}

/// Puts the content of the archive in an installer.
fn installer(root: &Path, dist: &Path, name: &str) -> Result<PathBuf> {
    let compiler = ["ProgramFiles(x86)", "LOCALAPPDATA"]
        .iter()
        .zip(["", "Programs"])
        .filter_map(|(variable, folder)| Some(Path::new(&env::var_os(variable)?).join(folder)))
        .map(|programs| programs.join(r"Inno Setup 6\ISCC.exe"))
        .find(|compiler| compiler.is_file())
        .ok_or("Inno Setup 6 is not installed")?;
    call(
        Command::new(compiler)
            .args(["/Q", &format!("/DVersion={VERSION}")])
            .arg(format!("/DFiles={}", dist.join(name).display()))
            .arg(format!("/DDist={}", dist.display()))
            .arg(root.join("packaging/windows/dimmglow.iss")),
    )?;
    Ok(dist.join(format!("{name}-setup.exe")))
}

/// Refuses a program that would not start everywhere.
fn check(program: &Path) -> Result<()> {
    if let Some(missing) = missing_on_some_systems(&fs::read(program)?) {
        return Err(format!("{} needs {missing}", program.display()).into());
    }
    Ok(())
}

/// Starts the command line. The window would ask for administrator rights.
fn check_version(program: &Path) -> Result<()> {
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

/// The libraries inside the programs, without those that only help to build it.
pub fn libraries(root: &Path, target: &str, programs: &[&str]) -> Result<Vec<Library>> {
    let tree = [
        "tree",
        "--locked",
        "--target",
        target,
        "--edges",
        "normal,no-proc-macro",
        "--prefix",
        "none",
        "--no-dedupe",
        "--format",
        "{p}",
    ];
    let packages = programs.iter().flat_map(|name| ["--package", name]);
    let tree = output(
        Command::new("cargo")
            .args(tree)
            .args(packages)
            .current_dir(root),
    )?;
    let used: BTreeSet<&str> = tree.lines().map(str::trim).collect();

    let metadata = ["metadata", "--locked", "--format-version", "1"];
    let metadata = output(Command::new("cargo").args(metadata).current_dir(root))?;
    let metadata: Value = serde_json::from_str(&metadata)?;
    let packages = metadata["packages"]
        .as_array()
        .ok_or("no packages in the metadata")?;
    let mut libraries = Vec::new();
    // The text of this licence is the same for every library, unlike the one of MIT.
    let mut apache = None;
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
        let licence_file = folder.join("LICENSE-APACHE");
        if apache.is_none() && licence_file.is_file() {
            apache = Some(fs::read_to_string(licence_file)?);
        }
        libraries.push(Library {
            title: format!("{title} ({})", field("license")),
            texts: licence_texts(folder)?,
        });
    }
    if let Some(apache) = &apache {
        give_apache(&mut libraries, apache);
    }
    if libraries.is_empty() {
        return Err("no library found".into());
    }
    Ok(libraries)
}

/// The licence files of a package: the MIT one when there is a choice, else all of them. Those of
/// the letters that it contains are next to them.
fn licence_texts(folder: &Path) -> Result<Vec<String>> {
    let mut texts = library_texts(folder)?;
    let fonts = folder.join("fonts");
    if fonts.is_dir() {
        for entry in fs::read_dir(fonts)? {
            let path = entry?.path();
            if path.extension() == Some(OsStr::new("txt")) {
                texts.push(fs::read_to_string(path)?);
            }
        }
    }
    Ok(texts)
}

fn library_texts(folder: &Path) -> Result<Vec<String>> {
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
pub struct Library {
    /// Name, version and licence.
    pub title: String,
    /// The licence files that it comes with.
    texts: Vec<String>,
}

/// Gives the Apache licence to the libraries that offer it without its text. One with several
/// licences at once has to come with the others.
fn give_apache(libraries: &mut [Library], text: &str) {
    for library in libraries {
        let several = library.title.contains(" AND ");
        if library.title.contains("Apache-2.0") && library.texts.is_empty() != several {
            library.texts.push(text.to_owned());
        }
    }
}

/// The licences of the libraries, each text once.
pub fn notices(libraries: &[Library]) -> std::result::Result<String, String> {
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

pub fn call(command: &mut Command) -> Result<()> {
    if command.status()?.success() {
        Ok(())
    } else {
        Err(format!("failed: {command:?}").into())
    }
}

pub fn output(command: &mut Command) -> Result<String> {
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
    fn the_licences_of_the_letters_come_with_the_one_of_the_library() {
        let folder = env::temp_dir().join(format!("dimmglow-licences-{}", std::process::id()));
        fs::create_dir_all(folder.join("fonts")).unwrap();
        for (file, text) in [
            ("LICENSE-MIT", "MIT"),
            ("LICENSE-APACHE", "Apache"),
            ("README.md", "words"),
            ("fonts/OFL.txt", "letters"),
            ("fonts/font.ttf", "not a text"),
        ] {
            fs::write(folder.join(file), text).unwrap();
        }
        let texts = licence_texts(&folder);
        fs::remove_file(folder.join("LICENSE-MIT")).unwrap();
        let without_mit = licence_texts(&folder);
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(texts.unwrap(), ["MIT", "letters"]);
        assert_eq!(without_mit.unwrap(), ["Apache", "letters"]);
    }

    #[test]
    fn the_apache_licence_fills_in_for_a_missing_text() {
        let mut libraries = [
            library("a 1.0 (MIT OR Apache-2.0)", &[]),
            library("b 1.0 (MIT)", &[]),
            library("c 1.0 (MIT OR Apache-2.0)", &["Copyright C"]),
            library("d 1.0 (Apache-2.0 AND OFL-1.1)", &[]),
            library("e 1.0 (Apache-2.0 AND OFL-1.1)", &["Letters "]),
        ];
        give_apache(&mut libraries, "Apache");
        let texts = libraries.map(|library| library.texts.join(""));
        assert_eq!(texts, ["Apache", "", "Copyright C", "", "Letters Apache"]);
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
