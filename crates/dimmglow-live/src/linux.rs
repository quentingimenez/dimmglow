//! What the resident and its control need from Linux.

use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use std::{io, thread};

use dimmglow_core::live::Heard;
use dimmglow_core::smbios::MemoryModule;
use dimmglow_linux::{LinuxBus, Thermometer, memory_modules};

use crate::control::{Host, now};
use crate::program;
use crate::resident::{Event, Machine};

pub const HAS_SOUND: bool = false;
pub const HAS_AUTOSTART: bool = false;

/// Only root can change it.
pub fn folder() -> PathBuf {
    "/var/lib/dimmglow".into()
}

/// The program runs from where it is.
pub struct ThisSystem;

impl Host for ThisSystem {
    fn install(&self) -> io::Result<()> {
        program()?.metadata().map(drop)
    }

    fn is_installed(&self) -> bool {
        true
    }

    fn uninstall(&self) -> io::Result<()> {
        Ok(())
    }

    fn launch(&self) -> io::Result<()> {
        let mut resident = Command::new(program()?)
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
