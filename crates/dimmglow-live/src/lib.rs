//! The effects that the PC animates: a program without a window, only there while one plays, and
//! what starts and stops it.

#![forbid(unsafe_code)]

pub mod control;
#[cfg(feature = "fake")]
pub mod fake;
pub mod folder;
pub mod log;
#[cfg_attr(windows, path = "windows.rs")]
#[cfg_attr(target_os = "linux", path = "linux.rs")]
mod platform;
pub mod resident;

use std::env;
use std::io;
use std::path::PathBuf;
use std::process::ExitCode;

use control::Control;
use folder::Folder;

pub use platform::{HAS_AUTOSTART, HAS_SOUND, Sensors, ThisSystem};

/// The program of the resident.
const PROGRAM: &str = if cfg!(windows) {
    "dimmglow-live.exe"
} else {
    "dimmglow-live"
};

/// What starts and stops the resident of this PC.
pub fn control() -> Control<ThisSystem> {
    Control::new(folder(), ThisSystem)
}

fn folder() -> Folder {
    Folder::new(platform::folder())
}

/// Next to the program that runs, as in the archive.
fn program() -> io::Result<PathBuf> {
    Ok(env::current_exe()?.with_file_name(PROGRAM))
}

/// Is the resident, until the user stops it.
pub fn serve() -> ExitCode {
    let folder = folder();
    match folder.lock() {
        Ok(Some(_lock)) => match resident::run(&folder, &mut platform::ThisPc::default()) {
            Ok(()) => ExitCode::SUCCESS,
            // The folder has the reason.
            Err(_) => ExitCode::FAILURE,
        },
        // There is one already.
        Ok(None) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}
