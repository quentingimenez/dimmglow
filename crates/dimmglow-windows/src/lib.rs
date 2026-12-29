//! What DimmGlow needs from Windows: the memory SMBus, through the PawnIO driver, and the list of
//! memory modules that the firmware gives.

#![cfg(windows)]

mod firmware;
mod folder;
mod language;
mod mutex;
mod pawnio;
mod smbus;

pub use firmware::memory_modules;
pub use folder::folder;
pub use language::is_french;
pub use smbus::{LockedBus, OpenError, WindowsBus};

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
