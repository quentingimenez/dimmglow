//! What the resident and its control need from Windows.

use std::path::PathBuf;
use std::time::Duration;
use std::{fs, io, thread};

use dimmglow_core::live::Heard;
use dimmglow_core::smbios::MemoryModule;
use dimmglow_windows::{
    Ear, Events, Thermometer, Tray, WindowsBus, is_french, launch, memory_modules, open_window,
    programs, set_autostart,
};

use crate::control::{Host, now};
use crate::resident::{Event, Machine};
use crate::{PROGRAM, program};

pub const HAS_SOUND: bool = true;
pub const HAS_AUTOSTART: bool = true;

/// The programs of this folder run with administrator rights, so only an administrator may change
/// it. One of its own, as users may put the archive in the folder above.
pub fn folder() -> PathBuf {
    programs()
        .unwrap_or_else(dimmglow_windows::folder)
        .join(r"DimmGlow\live")
}

pub struct ThisSystem;

impl Host for ThisSystem {
    fn install(&self) -> io::Result<()> {
        fs::create_dir_all(folder())?;
        patiently(|| fs::copy(program()?, folder().join(PROGRAM)).map(drop))
    }

    fn is_installed(&self) -> bool {
        let read = |path: io::Result<PathBuf>| fs::read(path?);
        let there = read(Ok(folder().join(PROGRAM)));
        there.is_ok_and(|there| read(program()).is_ok_and(|new| new == there))
    }

    fn uninstall(&self) -> io::Result<()> {
        patiently(|| match fs::remove_file(folder().join(PROGRAM)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            removed => removed,
        })
    }

    fn launch(&self) -> io::Result<()> {
        launch(&folder().join(PROGRAM))
    }

    fn set_autostart(&self, on: bool) -> io::Result<()> {
        let program = folder().join(PROGRAM);
        set_autostart(on.then_some(program.as_path()))
    }
}

/// Tries again for a while: Windows keeps the file of a program that just left.
fn patiently(mut change: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    for _ in 0..50 {
        match change() {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                thread::sleep(Duration::from_millis(50));
            }
            result => return result,
        }
    }
    change()
}

/// What the effects react to. Each part only works once somebody asks for it.
#[derive(Default)]
pub struct Sensors {
    thermometer: Thermometer,
    ear: Ear,
}

impl Sensors {
    /// The highest levels since the last call.
    pub fn sound(&mut self) -> Heard {
        self.ear.hear()
    }

    /// The temperature of the processor, in degrees Celsius.
    pub fn temperature(&mut self) -> Option<f64> {
        self.thermometer.read()
    }
}

/// The window, when the installer put it next to the folder of the resident.
fn window() -> Option<PathBuf> {
    let window = folder().parent()?.join("dimmglow-ui.exe");
    window.is_file().then_some(window)
}

/// The icon next to the clock.
fn tray(french: bool, has_window: bool) -> Tray {
    let (tip, open, stop) = if french {
        (
            "DimmGlow : un effet animé par le PC joue",
            "Ouvrir DimmGlow",
            "Arrêter l'effet",
        )
    } else {
        (
            "DimmGlow: an effect that the PC animates is playing",
            "Open DimmGlow",
            "Stop the effect",
        )
    };
    let open = has_window.then_some(open);
    Tray { tip, open, stop }
}

#[derive(Default)]
pub struct ThisPc {
    bus: Option<WindowsBus>,
    sensors: Sensors,
    events: Option<Events>,
}

impl Machine for ThisPc {
    type Bus = WindowsBus;

    fn memory(&mut self) -> Result<Vec<MemoryModule>, String> {
        Ok(memory_modules())
    }

    fn bus(&mut self) -> Result<&mut WindowsBus, String> {
        match &mut self.bus {
            Some(bus) => Ok(bus),
            closed => {
                let mut bus = WindowsBus::open().map_err(|error| error.to_string())?;
                bus.spare_processor();
                Ok(closed.insert(bus))
            }
        }
    }

    fn now(&mut self) -> f64 {
        now()
    }

    fn wait(&mut self, seconds: f64) -> Event {
        let events = (self.events)
            .get_or_insert_with(|| Events::listen(Some(tray(is_french(), window().is_some()))));
        match events.wait(Duration::from_secs_f64(seconds)) {
            Some(dimmglow_windows::Event::Woke) => Event::Woke,
            Some(dimmglow_windows::Event::Leave) => Event::Leave,
            Some(dimmglow_windows::Event::Open) => {
                if let Some(window) = window() {
                    // The user sees that nothing opens.
                    let _ = open_window(&window);
                }
                Event::Nothing
            }
            Some(dimmglow_windows::Event::Stop) => {
                // A task that stays finds that nothing has to play.
                let _ = set_autostart(None);
                Event::Stop
            }
            None => Event::Nothing,
        }
    }

    fn sound(&mut self, app: Option<&str>) -> f64 {
        self.sensors.sound().level(app)
    }

    fn temperature(&mut self) -> Option<f64> {
        self.sensors.temperature()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icon_speaks_to_the_user() {
        for (french, word) in [(true, "Arrêter"), (false, "Stop")] {
            let tray = tray(french, true);
            assert!(tray.stop.starts_with(word) && tray.tip.contains("DimmGlow"));
            assert!(tray.open.is_some_and(|open| open.contains("DimmGlow")));
            // What Windows cuts.
            assert!(tray.tip.encode_utf16().count() < 128);
        }
        assert_eq!(super::tray(true, false).open, None, "nothing to open");
    }

    #[test]
    fn the_folder_belongs_to_the_administrator() {
        assert!(folder().starts_with(programs().unwrap()));
    }

    #[test]
    fn a_file_that_windows_keeps_is_tried_again() {
        let mut tries = 0;
        let result = patiently(|| {
            tries += 1;
            if tries < 3 {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            Ok(())
        });
        assert!(result.is_ok() && tries == 3);
        let missing = patiently(|| Err(io::ErrorKind::NotFound.into()));
        assert_eq!(missing.unwrap_err().kind(), io::ErrorKind::NotFound);
    }
}
