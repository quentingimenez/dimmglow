//! A resident that leaves the memory alone, for the tests.

use std::cell::Cell;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;
use std::{env, fs, io, process, thread};

use crate::control::{Control, Host};
use crate::folder::{End, Folder, Settings, Stage};

/// Has a folder of its own, deleted when dropped.
pub struct Resident {
    path: PathBuf,
    autostart: Cell<bool>,
    refusal: Option<End>,
}

impl Default for Resident {
    fn default() -> Self {
        Self::new()
    }
}

impl Resident {
    pub fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("dimmglow-fake-{}-{number}", process::id());
        Self {
            path: env::temp_dir().join(name),
            autostart: Cell::new(false),
            refusal: None,
        }
    }

    /// Leaves at once, for this reason.
    pub fn refusing(end: End) -> Self {
        let mut resident = Self::new();
        resident.refusal = Some(end);
        resident
    }

    fn folder(&self) -> Folder {
        Folder::new(&self.path)
    }

    pub fn control(&self) -> Control<&Self> {
        Control::new(self.folder(), self)
    }

    pub fn plays(&self) -> bool {
        self.folder().is_running()
    }

    pub fn has_autostart(&self) -> bool {
        self.autostart.get()
    }

    /// What it was asked to play.
    pub fn settings(&self) -> Settings {
        self.folder().settings().expect("it was never started")
    }
}

impl Drop for Resident {
    fn drop(&mut self) {
        let _ = self.control().stop();
        let _ = fs::remove_dir_all(&self.path);
    }
}

impl Host for &Resident {
    fn install(&self) -> io::Result<()> {
        Ok(())
    }

    fn is_installed(&self) -> bool {
        true
    }

    fn uninstall(&self) -> io::Result<()> {
        Ok(())
    }

    fn launch(&self) -> io::Result<()> {
        if let Some(end) = &self.refusal {
            return self.folder().set_stage(Some(&Stage::Ended(end.clone())));
        }
        let folder = self.folder();
        let lock = folder.lock()?;
        folder.set_stage(Some(&Stage::Playing))?;
        thread::spawn(move || {
            let plays = || match folder.settings() {
                Ok(settings) => settings.on,
                Err(error) => error.kind() != ErrorKind::NotFound,
            };
            while plays() {
                thread::sleep(Duration::from_millis(5));
            }
            drop(lock);
        });
        Ok(())
    }

    fn set_autostart(&self, on: bool) -> io::Result<()> {
        self.autostart.set(on);
        Ok(())
    }
}
