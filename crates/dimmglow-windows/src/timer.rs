//! Short sleeps that end on time.

use windows::Win32::Media::{TIMERR_NOERROR, timeBeginPeriod, timeEndPeriod};
use windows::Win32::System::Threading::{
    GetCurrentProcess, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
    PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION, PROCESS_POWER_THROTTLING_STATE,
    ProcessPowerThrottling, SetProcessInformation,
};

/// In milliseconds.
const PERIOD: u32 = 1;

/// While this lives, a sleep of this program ends within a millisecond or so, in the drivers that
/// it calls too. Otherwise Windows wakes programs 64 times per second.
pub struct ShortSleeps(());

impl ShortSleeps {
    /// Returns nothing when Windows refuses.
    pub fn start() -> Option<Self> {
        let state = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION,
            StateMask: 0,
        };
        // Windows 11 forgets the period of a program that shows no window, unless told otherwise.
        // Windows 10 does not know this setting, and does not need it.
        // SAFETY: the pointer is valid for the size that goes with it.
        let _ = unsafe {
            SetProcessInformation(
                GetCurrentProcess(),
                ProcessPowerThrottling,
                (&raw const state).cast(),
                size_of_val(&state) as u32,
            )
        };
        // SAFETY: nothing to uphold. `drop` ends the period.
        (unsafe { timeBeginPeriod(PERIOD) } == TIMERR_NOERROR).then_some(Self(()))
    }
}

impl Drop for ShortSleeps {
    fn drop(&mut self) {
        // SAFETY: `start` began this period.
        unsafe { timeEndPeriod(PERIOD) };
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use windows::Win32::System::Threading::Sleep;

    use super::*;

    /// How long a sleep of a millisecond takes most of the time, in milliseconds.
    fn sleep() -> f64 {
        let mut times: Vec<f64> = (0..31)
            .map(|_| {
                let start = Instant::now();
                // SAFETY: nothing to uphold.
                unsafe { Sleep(1) };
                start.elapsed().as_secs_f64() * 1000.0
            })
            .collect();
        times.sort_by(f64::total_cmp);
        times[15]
    }

    #[test]
    fn sleeps_are_short_until_the_end() {
        let short = ShortSleeps::start().unwrap();
        let during = sleep();
        drop(short);
        let after = sleep();
        assert!(during < 5.0, "{during} ms");
        assert!(after > 10.0, "{after} ms");
    }
}
