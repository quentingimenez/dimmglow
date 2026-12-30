//! COM, for as long as a thread needs it.

use std::marker::PhantomData;

use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};

/// Ends COM on its thread when dropped, unless something else started it another way.
pub struct Com {
    owned: bool,
    /// Keeps this value on its thread.
    thread: PhantomData<*const ()>,
}

impl Com {
    pub fn start() -> Self {
        // SAFETY: the call only concerns this thread, and `drop` balances it.
        let owned = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
        Self {
            owned,
            thread: PhantomData,
        }
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.owned {
            // SAFETY: balances the successful start, on the same thread.
            unsafe { CoUninitialize() };
        }
    }
}
