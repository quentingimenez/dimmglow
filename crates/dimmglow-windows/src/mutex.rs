//! The mutex that hardware tools share, by convention, around their SMBus transfers.

use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{
    CreateMutexExW, MUTEX_MODIFY_STATE, ReleaseMutex, SYNCHRONIZATION_SYNCHRONIZE,
    WaitForSingleObject,
};
use windows::core::{PCWSTR, w};

/// The one around the registers of an AMD processor.
const PCI: PCWSTR = w!("Global\\Access_PCI");
const SMBUS: PCWSTR = w!("Global\\Access_SMBUS.HTP.Method");

pub struct Mutex(HANDLE);

/// Releases the mutex when dropped.
pub struct Held<'a>(&'a Mutex);

impl Mutex {
    pub fn smbus() -> windows::core::Result<Self> {
        Self::named(SMBUS)
    }

    pub fn pci() -> windows::core::Result<Self> {
        Self::named(PCI)
    }

    fn named(name: PCWSTR) -> windows::core::Result<Self> {
        let access = MUTEX_MODIFY_STATE.0 | SYNCHRONIZATION_SYNCHRONIZE.0;
        // SAFETY: the name is a valid string that ends with a zero.
        unsafe { CreateMutexExW(None, name, 0, access) }.map(Self)
    }

    /// Waits for the mutex, or returns `None` after `timeout_ms`.
    pub fn hold(&self, timeout_ms: u32) -> Option<Held<'_>> {
        // SAFETY: the handle is open as long as `self` lives.
        let outcome = unsafe { WaitForSingleObject(self.0, timeout_ms) };
        // An abandoned mutex belongs to the waiter too: its last owner died while holding it.
        (outcome == WAIT_OBJECT_0 || outcome == WAIT_ABANDONED).then_some(Held(self))
    }
}

impl Drop for Mutex {
    fn drop(&mut self) {
        // SAFETY: `self` owns the handle, which nothing uses after this.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        // SAFETY: this thread owns the mutex, since `Held` only exists after a successful wait
        // and the raw handle inside keeps it from moving to another thread.
        let _ = unsafe { ReleaseMutex(self.0.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_held_mutex_makes_others_wait_until_it_is_released() {
        let name = w!("Local\\DimmGlow.Test.Mutex");
        let first = Mutex::named(name).unwrap();
        let held = first.hold(0);
        assert!(held.is_some());
        // A mutex can be taken again by its own thread, hence another one here.
        let taken_elsewhere =
            || std::thread::spawn(move || Mutex::named(name_again()).unwrap().hold(0).is_some());
        assert!(!taken_elsewhere().join().unwrap());
        drop(held);
        assert!(taken_elsewhere().join().unwrap());
    }

    #[test]
    fn a_dropped_mutex_leaves_no_handle_open() {
        let before = crate::handles::count();
        for _ in 0..1000 {
            drop(Mutex::named(w!("Local\\DimmGlow.Test.Handles")).unwrap());
        }
        // Other tests open a few handles meanwhile, never this many.
        assert!(crate::handles::count() < before + 500);
    }

    fn name_again() -> PCWSTR {
        w!("Local\\DimmGlow.Test.Mutex")
    }
}
