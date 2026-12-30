//! What DimmGlow needs from Linux: the memory SMBus, through the drivers of the kernel, and the
//! list of memory modules that the firmware gives.

#![cfg(target_os = "linux")]

mod adapter;
mod appimage;
mod firmware;
mod smbus;
mod thermometer;

use std::fmt;
use std::io;

pub use appimage::appimage;
pub use firmware::memory_modules;
pub use smbus::{LinuxBus, LockedBus};
pub use thermometer::Thermometer;

#[derive(Debug, PartialEq, Eq)]
pub enum OpenError {
    NotRoot,
    /// The kernel does not give the tables of the firmware.
    NoFirmwareTable,
    /// No SMBus driver that knows this motherboard is active.
    NoController,
    /// The SMBus driver is there, but not the module that lets programs use it.
    NoDeviceFile,
    System(io::ErrorKind),
}

impl OpenError {
    /// What a failure to open a file means, when `missing` tells what its absence means.
    fn new(error: &io::Error, missing: Self) -> Self {
        match error.kind() {
            io::ErrorKind::PermissionDenied => Self::NotRoot,
            io::ErrorKind::NotFound => missing,
            kind => Self::System(kind),
        }
    }
}

impl fmt::Display for OpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotRoot => write!(f, "root rights are needed: run the command with sudo"),
            Self::NoFirmwareTable => {
                write!(f, "this system does not tell which memory is installed")
            }
            Self::NoController => write!(
                f,
                "no SMBus controller found. Load its driver: \
                 `sudo modprobe i2c-piix4` for AMD, `sudo modprobe i2c-i801` for Intel. \
                 If the kernel log then shows an ACPI conflict, the motherboard keeps the bus to \
                 itself, unless Linux starts with acpi_enforce_resources=lax"
            ),
            Self::NoDeviceFile => write!(
                f,
                "programs have no access to the SMBus yet: run `sudo modprobe i2c-dev`"
            ),
            Self::System(kind) => write!(f, "the SMBus could not be opened: {kind}"),
        }
    }
}

impl std::error::Error for OpenError {}

#[cfg(test)]
mod scratch {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::{env, fs, process};

    /// A folder of its own for a test, deleted when dropped.
    pub struct Scratch(PathBuf);

    impl Scratch {
        pub fn new() -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let name = format!(
                "dimmglow-{}-{}",
                process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            );
            let path = env::temp_dir().join(name);
            fs::create_dir(&path).unwrap();
            Self(path)
        }

        pub fn path(&self) -> &Path {
            &self.0
        }

        pub fn file(&self, path: &str, content: &[u8]) {
            let path = self.0.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, content).unwrap();
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_to_open_is_explained() {
        let explain =
            |kind: io::ErrorKind| OpenError::new(&kind.into(), OpenError::NoDeviceFile).to_string();
        assert!(explain(io::ErrorKind::PermissionDenied).contains("with sudo"));
        assert!(explain(io::ErrorKind::NotFound).contains("modprobe i2c-dev"));
        assert_eq!(
            explain(io::ErrorKind::TimedOut),
            "the SMBus could not be opened: timed out"
        );
        assert!(OpenError::NoController.to_string().contains("i2c-piix4"));
        assert!(
            OpenError::NoFirmwareTable
                .to_string()
                .contains("memory is installed")
        );
    }
}
