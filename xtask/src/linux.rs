//! The packages of the Linux desktops: `.deb`, `.rpm` and AppImage. All have the same files.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::package::{Result, VERSION, call, libraries, notices, output};

/// The window uses the C library and the graphics of the system.
const TARGET: &str = "x86_64-unknown-linux-gnu";
const WINDOW: &str = "dimmglow-ui";
/// The C library of the oldest system that the packages are for, Ubuntu 22.04.
const OLDEST_GLIBC: (u32, u32) = (2, 35);

/// The part of an AppImage that opens the rest.
const RUNTIME: &str =
    "https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64";
const RUNTIME_SHA256: &str = "2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d";

const ICON: &str = "usr/share/icons/hicolor/scalable/apps/dimmglow.svg";
const DESKTOP: &str = "usr/share/applications/dimmglow.desktop";

/// Makes the packages from the static programs and the documents of the archive `name`.
pub fn packages(root: &Path, dist: &Path, name: &str) -> Result<Vec<PathBuf>> {
    let build = ["build", "--release", "--locked", "--target", TARGET];
    let package = ["--package", WINDOW];
    let cargo = &mut Command::new("cargo");
    call(cargo.args(build).args(package).current_dir(root))?;
    let window = root
        .join("target")
        .join(TARGET)
        .join("release")
        .join(WINDOW);
    if let Some((major, minor)) = too_new_glibc(&fs::read(&window)?) {
        return Err(
            format!("the window needs glibc {major}.{minor}: build on an older one").into(),
        );
    }

    let work = root.join("target/packages");
    if work.exists() {
        fs::remove_dir_all(&work)?;
    }
    let tree = work.join("tree");
    let archive = dist.join(name);
    let linux = root.join("packaging/linux");
    for program in ["dimmglow", "dimmglow-live"] {
        put(&archive.join(program), &tree.join("usr/bin").join(program))?;
    }
    put(&window, &tree.join("usr/bin").join(WINDOW))?;
    put(&linux.join("dimmglow.desktop"), &tree.join(DESKTOP))?;
    put(&linux.join("dimmglow.svg"), &tree.join(ICON))?;
    let policy = "usr/share/polkit-1/actions/io.github.quentingimenez.dimmglow.policy";
    put(&linux.join("dimmglow.policy"), &tree.join(policy))?;
    let modules = "usr/lib/modules-load.d/dimmglow.conf";
    put(&linux.join("modules.conf"), &tree.join(modules))?;
    let documents = tree.join("usr/share/doc/dimmglow");
    for document in ["README.md", "CHANGELOG.md", "LICENSE", "RUST-LIBRARY.html"] {
        put(&archive.join(document), &documents.join(document))?;
    }
    // Those of the window are among them.
    let mut used = libraries(
        root,
        "x86_64-unknown-linux-musl",
        &["dimmglow", "dimmglow-live"],
    )?;
    used.extend(libraries(root, TARGET, &[WINDOW])?);
    used.sort_by(|a, b| a.title.cmp(&b.title));
    used.dedup_by(|a, b| a.title == b.title);
    fs::write(documents.join("LIBRARIES.txt"), notices(&used)?)?;
    call(Command::new("chmod").args(["-R", "u=rwX,go=rX"]).arg(&tree))?;

    let file = |extension: &str| dist.join(format!("{name}.{extension}"));
    let packages = vec![file("deb"), file("rpm"), file("AppImage")];
    deb(&linux.join("deb"), &tree, &work.join("deb"), &packages[0])?;
    rpm(&linux.join("rpm/dimmglow.spec"), &tree, &work, &packages[1])?;
    appimage(root, &tree, &work, &packages[2])?;
    Ok(packages)
}

fn deb(scripts: &Path, tree: &Path, folder: &Path, package: &Path) -> Result<()> {
    call(Command::new("cp").arg("-a").args([tree, folder]))?;
    let size = output(
        Command::new("du")
            .args(["-sk", "--apparent-size"])
            .arg(tree),
    )?;
    let size = size.split_whitespace().next().ok_or("du says nothing")?;
    let control = fs::read_to_string(scripts.join("control"))?;
    let control = control
        .replace("@VERSION@", VERSION)
        .replace("@SIZE@", size);
    let about = folder.join("DEBIAN");
    fs::create_dir(&about)?;
    fs::write(about.join("control"), control)?;
    for script in ["postinst", "prerm", "postrm"] {
        fs::copy(scripts.join(script), about.join(script))?;
        call(Command::new("chmod").arg("755").arg(about.join(script)))?;
    }
    let build = ["--root-owner-group", "-Zxz", "--build"];
    call(Command::new("dpkg-deb").args(build).args([folder, package]))
}

fn rpm(spec: &Path, tree: &Path, work: &Path, package: &Path) -> Result<()> {
    let name = package.file_name().ok_or("the package has no name")?;
    let folder = package.parent().ok_or("the package has no folder")?;
    let mut build = Command::new("rpmbuild");
    build.args(["-bb", "--quiet", "--target", "x86_64"]);
    for (name, value) in [
        ("version", VERSION),
        ("tree", &tree.to_string_lossy()),
        ("_topdir", &work.join("rpm").to_string_lossy()),
        ("_rpmdir", &folder.to_string_lossy()),
        ("_rpmfilename", &name.to_string_lossy()),
        // Every rpm can read it, and the programs are ready.
        ("_binary_payload", "w9.xzdio"),
        ("debug_package", "%{nil}"),
        ("_build_id_links", "none"),
        ("__os_install_post", "%{nil}"),
    ] {
        build.args(["--define", &format!("{name} {value}")]);
    }
    call(build.arg(spec))
}

fn appimage(root: &Path, tree: &Path, work: &Path, package: &Path) -> Result<()> {
    let runtime = root.join("target/appimage-runtime");
    if !runtime.exists() {
        call(
            Command::new("curl")
                .args(["-fsSL", RUNTIME, "-o"])
                .arg(&runtime),
        )?;
    }
    let sum = output(Command::new("sha256sum").arg(&runtime))?;
    if sum.split_whitespace().next() != Some(RUNTIME_SHA256) {
        return Err(format!("{} is not the expected file", runtime.display()).into());
    }

    let folder = work.join("AppDir");
    call(Command::new("cp").arg("-a").args([tree, &folder]))?;
    let licence = folder.join("usr/share/doc/dimmglow/AppImage.txt");
    put(&root.join("packaging/linux/AppImage.txt"), &licence)?;
    // Where the desktops look for them.
    for (link, file) in [
        ("AppRun", "usr/bin/dimmglow-ui"),
        ("dimmglow.desktop", DESKTOP),
        ("dimmglow.svg", ICON),
        (".DirIcon", ICON),
    ] {
        call(Command::new("ln").args(["-s", file]).arg(folder.join(link)))?;
    }
    let content = work.join("content.squashfs");
    let options = [
        "-root-owned",
        "-noappend",
        "-comp",
        "zstd",
        "-quiet",
        "-no-progress",
    ];
    let squash = &mut Command::new("mksquashfs");
    call(squash.args([&folder, &content]).args(options))?;
    fs::write(package, [fs::read(runtime)?, fs::read(content)?].concat())?;
    call(Command::new("chmod").arg("755").arg(package))
}

/// Copies a file, and makes the folders above it.
fn put(from: &Path, to: &Path) -> Result<()> {
    fs::create_dir_all(to.parent().ok_or("a file needs a folder")?)?;
    fs::copy(from, to).map_err(|error| format!("{}: {error}", from.display()))?;
    Ok(())
}

/// The version of the C library that a program needs, when one of the systems has an older one.
fn too_new_glibc(program: &[u8]) -> Option<(u32, u32)> {
    newest_glibc(program).filter(|version| *version > OLDEST_GLIBC)
}

/// The version of the C library that a program needs, from the names of the functions it asks for.
fn newest_glibc(program: &[u8]) -> Option<(u32, u32)> {
    const MARK: &[u8] = b"GLIBC_";
    let starts = program.windows(MARK.len()).enumerate();
    let starts = starts.filter(|(_, bytes)| *bytes == MARK);
    let version = |(at, _): (usize, _)| {
        let name = &program[at + MARK.len()..];
        let end = name.iter().position(|c| !matches!(c, b'0'..=b'9' | b'.'))?;
        let mut numbers = std::str::from_utf8(&name[..end]).ok()?.split('.');
        let mut next = || numbers.next()?.parse().ok();
        Some((next()?, next()?))
    };
    starts.filter_map(version).max()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_function_decides_which_glibc_is_needed() {
        assert_eq!(
            newest_glibc(b"\0GLIBC_2.9\0GLIBC_2.34\0GLIBC_2.2.5\0GLIBC_PRIVATE\0"),
            Some((2, 34))
        );
        assert_eq!(newest_glibc(b"GLIBC_2.39\0GCC_4.2\0"), Some((2, 39)));
        assert_eq!(newest_glibc(b"\0GCC_4.2.0\0GLIBC_PRIVATE\0GLIBC_"), None);
        assert_eq!(newest_glibc(b""), None);
    }

    #[test]
    fn a_window_for_newer_systems_only_is_refused() {
        assert_eq!(too_new_glibc(b"\0GLIBC_2.35\0"), None);
        assert_eq!(too_new_glibc(b"\0GLIBC_2.4\0"), None);
        assert_eq!(too_new_glibc(b"\0GLIBC_2.36\0"), Some((2, 36)));
    }

    /// The files of the packages name each other.
    #[test]
    fn the_desktop_finds_what_the_packages_install() {
        let desktop = include_str!("../../packaging/linux/dimmglow.desktop");
        assert!(desktop.contains(&format!("\nExec={WINDOW}\n")));
        assert!(desktop.contains("\nIcon=dimmglow\n") && ICON.ends_with("/dimmglow.svg"));
        let policy = include_str!("../../packaging/linux/dimmglow.policy");
        assert!(policy.contains(&format!(">/usr/bin/{WINDOW}</annotate>")));
        // Never without a password, nor for a while after one.
        assert_eq!(policy.matches(">auth_admin<").count(), 3);
        let spec = include_str!("../../packaging/linux/rpm/dimmglow.spec");
        for file in [ICON, DESKTOP, "usr/bin/dimmglow-ui"] {
            assert!(spec.contains(&format!("\n/{file}\n")), "{file}");
        }
    }
}
