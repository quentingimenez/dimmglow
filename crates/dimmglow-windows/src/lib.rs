//! What DimmGlow needs from Windows: the memory SMBus, through the PawnIO driver, and the list of
//! memory modules that the firmware gives.

#![cfg(windows)]

mod autostart;
mod com;
mod events;
mod firmware;
mod folder;
mod helper;
mod language;
mod launch;
mod mutex;
mod pawnio;
mod smbus;
mod sound;
mod thermometer;
mod timer;
mod tray;

pub use autostart::set_autostart;
pub use events::{Event, Events};
pub use firmware::memory_modules;
pub use folder::{folder, programs};
pub use helper::{HELPER, allow_helper, answer_window, call_helper};
pub use language::is_french;
pub use launch::launch;
pub use smbus::{LockedBus, OpenError, WindowsBus};
pub use sound::Ear;
pub use thermometer::Thermometer;
pub use tray::{Tray, open_window};

#[cfg(test)]
mod handles {
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessHandleCount};

    /// How many handles this process has open.
    pub fn count() -> u32 {
        let mut count = 0;
        // SAFETY: the pointer is valid for a write.
        unsafe { GetProcessHandleCount(GetCurrentProcess(), &mut count) }.unwrap();
        count
    }
}
