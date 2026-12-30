//! The single file that holds all of DimmGlow and shows it as a folder while it runs. Only the user
//! who started it can read that folder, not even root can, and it goes away with the program.

use std::env;
use std::path::{Path, PathBuf};

/// The AppImage that this program runs from.
pub fn appimage() -> Option<PathBuf> {
    let variable = |name| env::var_os(name).map(PathBuf::from);
    around(
        &env::current_exe().ok()?,
        &variable("APPDIR")?,
        variable("APPIMAGE")?,
    )
}

/// The variables also reach the programs that another AppImage starts, such as a terminal.
fn around(program: &Path, folder: &Path, appimage: PathBuf) -> Option<PathBuf> {
    let inside = folder.parent().is_some() && program.starts_with(folder);
    (inside && appimage.is_absolute()).then_some(appimage)
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;

    /// Runs itself again, as a program inside an AppImage.
    #[test]
    fn a_program_inside_an_appimage_knows_it() {
        const INSIDE: &str = "DIMMGLOW_TEST_INSIDE";
        let file = "/home/a/DimmGlow.AppImage";
        if env::var_os(INSIDE).is_some() {
            assert_eq!(appimage(), Some(file.into()));
            return;
        }
        let program = env::current_exe().unwrap();
        let test = "appimage::tests::a_program_inside_an_appimage_knows_it";
        let inside = Command::new(&program)
            .args(["--exact", test])
            .envs([(INSIDE, "1"), ("APPIMAGE", file)])
            .env("APPDIR", program.parent().unwrap())
            .output()
            .unwrap();
        let words = String::from_utf8_lossy(&inside.stdout);
        assert!(
            inside.status.success() && words.contains("1 passed"),
            "{words}"
        );
    }

    #[test]
    fn only_the_appimage_around_the_program_counts() {
        let around = |program: &str, folder: &str, appimage: &str| {
            around(program.as_ref(), folder.as_ref(), appimage.into())
        };
        let own = "/tmp/.mount_DimmGlAbc/usr/bin/dimmglow-ui";
        assert_eq!(
            around(own, "/tmp/.mount_DimmGlAbc", "/home/a/DimmGlow.AppImage"),
            Some("/home/a/DimmGlow.AppImage".into())
        );
        // The program of a package, started by the AppImage of a terminal.
        let package = "/usr/bin/dimmglow-ui";
        assert_eq!(around(package, "/tmp/.mount_TermAbc", "/home/a/Term"), None);
        assert_eq!(around(own, "/tmp/.mount_DimmGl", "/home/a/Other"), None);
        for nothing in ["", "/"] {
            assert_eq!(around(package, nothing, "/home/a/Term"), None);
        }
        assert_eq!(around(own, "/tmp/.mount_DimmGlAbc", "Term"), None);
    }
}
