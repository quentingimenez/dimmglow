//! What the resident and its control need from Linux.

use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use std::{fs, io, thread};

use dimmglow_core::live::Heard;
use dimmglow_core::smbios::MemoryModule;
use dimmglow_linux::{LinuxBus, Thermometer, appimage, memory_modules};

use crate::control::{Host, now};
use crate::resident::{Event, Machine};
use crate::{PROGRAM, program};

pub const HAS_SOUND: bool = false;
pub const HAS_AUTOSTART: bool = false;

/// Only root can change it.
pub fn folder() -> PathBuf {
    "/var/lib/dimmglow".into()
}

/// The program runs from where it is, except out of an AppImage: what is inside goes away with the
/// window.
pub struct ThisSystem;

fn copy() -> PathBuf {
    folder().join(PROGRAM)
}

fn resident() -> io::Result<PathBuf> {
    appimage().map_or_else(program, |_| Ok(copy()))
}

/// Replaces the copy at once: Linux refuses to write into a program that runs.
fn install(program: &Path, copy: &Path) -> io::Result<()> {
    if let Some(folder) = copy.parent() {
        fs::create_dir_all(folder)?;
    }
    let new = copy.with_extension("new");
    fs::copy(program, &new)?;
    fs::rename(new, copy)
}

fn same(program: &Path, copy: &Path) -> bool {
    program == copy || fs::read(program).is_ok_and(|new| fs::read(copy).is_ok_and(|old| old == new))
}

fn uninstall(copy: &Path) -> io::Result<()> {
    match fs::remove_file(copy) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        removed => removed,
    }
}

impl Host for ThisSystem {
    fn install(&self) -> io::Result<()> {
        let program = program()?;
        if appimage().is_some() {
            return install(&program, &copy());
        }
        program.metadata().map(drop)
    }

    fn is_installed(&self) -> bool {
        program().is_ok_and(|program| resident().is_ok_and(|resident| same(&program, &resident)))
    }

    fn uninstall(&self) -> io::Result<()> {
        uninstall(&copy())
    }

    fn launch(&self) -> io::Result<()> {
        let mut resident = Command::new(resident()?)
            .current_dir("/")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            // Ctrl+C in the terminal does not stop it.
            .process_group(0)
            .spawn()?;
        // Somebody has to take note of its end.
        thread::spawn(move || resident.wait());
        Ok(())
    }

    fn set_autostart(&self, on: bool) -> io::Result<()> {
        if on {
            let reason = "DimmGlow cannot start at login on Linux yet";
            return Err(io::Error::new(io::ErrorKind::Unsupported, reason));
        }
        Ok(())
    }
}

/// What the effects react to.
#[derive(Default)]
pub struct Sensors(Thermometer);

impl Sensors {
    /// Nothing yet: see [`HAS_SOUND`].
    pub fn sound(&mut self) -> Heard {
        Heard::default()
    }

    /// The temperature of the processor, in degrees Celsius.
    pub fn temperature(&mut self) -> Option<f64> {
        self.0.read()
    }
}

#[derive(Default)]
pub struct ThisPc {
    bus: Option<LinuxBus>,
    sensors: Sensors,
}

impl Machine for ThisPc {
    type Bus = LinuxBus;

    fn memory(&mut self) -> Result<Vec<MemoryModule>, String> {
        memory_modules().map_err(|error| error.to_string())
    }

    fn bus(&mut self) -> Result<&mut LinuxBus, String> {
        match &mut self.bus {
            Some(bus) => Ok(bus),
            closed => {
                let bus = LinuxBus::open().map_err(|error| error.to_string())?;
                Ok(closed.insert(bus))
            }
        }
    }

    fn now(&mut self) -> f64 {
        now()
    }

    fn wait(&mut self, seconds: f64) -> Event {
        let (clock, start) = (Instant::now(), now());
        thread::sleep(Duration::from_secs_f64(seconds));
        if slept(now() - start, clock.elapsed().as_secs_f64()) {
            Event::Woke
        } else {
            Event::Nothing
        }
    }

    fn sound(&mut self, app: Option<&str>) -> f64 {
        self.sensors.sound().level(app)
    }

    fn temperature(&mut self) -> Option<f64> {
        self.sensors.temperature()
    }
}

/// The clock of programs stops while the PC sleeps, unlike the time of the day.
fn slept(day: f64, clock: f64) -> bool {
    day - clock > 2.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::folder::scratch::Scratch;

    #[test]
    fn the_copy_outside_an_appimage_follows_its_version() {
        use std::os::unix::fs::PermissionsExt;

        let scratch = Scratch::new();
        let folder = scratch.0.path();
        fs::create_dir(folder).unwrap();
        let (program, copy) = (folder.join("inside"), folder.join("lib/dimmglow-live"));
        assert!(uninstall(&copy).is_ok(), "there is none");
        fs::copy("/bin/sleep", &program).unwrap();
        assert!(!same(&program, &copy));
        install(&program, &copy).unwrap();
        assert!(same(&program, &copy));
        // One that still runs does not get in the way.
        let mut old = Command::new(&copy).arg("30").spawn().unwrap();
        fs::write(&program, "the next version").unwrap();
        assert!(!same(&program, &copy));
        let installed = install(&program, &copy);
        old.kill().unwrap();
        old.wait().unwrap();
        installed.unwrap();
        assert!(same(&program, &copy));
        assert_eq!(copy.metadata().unwrap().permissions().mode() & 0o777, 0o755);
        assert_eq!(fs::read_dir(folder.join("lib")).unwrap().count(), 1);
        uninstall(&copy).unwrap();
        assert!(!copy.exists() && !same(&program, &copy));
        assert!(same(&program, &program));
        fs::create_dir(&copy).unwrap();
        assert!(uninstall(&copy).is_err(), "something else stays there");
    }

    #[test]
    fn a_time_that_jumps_is_a_sleep() {
        assert!(slept(30.0, 0.07));
        assert!(!slept(0.07, 0.07));
        assert!(!slept(5.0, 5.0));
        assert!(!slept(-3600.0, 0.07));
    }

    #[test]
    fn a_wait_lasts_as_long_as_asked() {
        let start = Instant::now();
        assert_eq!(ThisPc::default().wait(0.05), Event::Nothing);
        assert!(start.elapsed() >= Duration::from_millis(50));
    }

    #[test]
    fn there_is_no_start_at_login_yet() {
        let error = ThisSystem.set_autostart(true).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Unsupported);
        assert!(ThisSystem.set_autostart(false).is_ok());
    }
}
