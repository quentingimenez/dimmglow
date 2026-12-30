//! The temperature of the processor, through the signed modules of PawnIO.

use std::ffi::CStr;
use std::time::{Duration, Instant};

use crate::mutex::Mutex;
use crate::pawnio::{Library, Module};

const AMD_MODULE: &[u8] = include_bytes!("../modules/AMDFamily17.bin");
const INTEL_MODULE: &[u8] = include_bytes!("../modules/IntelMSR.bin");

/// The control temperature of an AMD processor, in its management network.
const AMD_TEMPERATURE: u64 = 0x0005_9800;
/// How long another program may keep these registers: a reading can wait for the next time.
const LOCK_TIMEOUT_MS: u32 = 100;

/// The limit of an Intel processor, then how far from it the package is.
const INTEL_TARGET: u64 = 0x1A2;
const INTEL_PACKAGE: u64 = 0x1B1;

/// It does not change much faster, and each reading asks the driver.
const PERIOD: Duration = Duration::from_secs(1);

#[derive(Default)]
pub struct Thermometer {
    /// Absent before the first reading, then empty when this PC has none.
    probe: Option<Option<Probe>>,
    last: Option<(Instant, Option<f64>)>,
}

struct Probe {
    module: Module,
    /// Only for AMD: Intel has a register for each core, without any sharing.
    mutex: Option<Mutex>,
}

impl Thermometer {
    /// The temperature in degrees Celsius. Asks the processor once per second at most.
    pub fn read(&mut self) -> Option<f64> {
        if let Some((at, temperature)) = self.last
            && at.elapsed() < PERIOD
        {
            return temperature;
        }
        let probe = self.probe.get_or_insert_with(Probe::open);
        let temperature = probe.as_ref().and_then(Probe::read);
        self.last = Some((Instant::now(), temperature));
        temperature
    }
}

impl Probe {
    /// Each module refuses the processors of the other maker.
    fn open() -> Option<Self> {
        let library = match Library::load()?.start(AMD_MODULE) {
            Ok(module) => {
                let mutex = Some(Mutex::pci().ok()?);
                return Some(Self { module, mutex });
            }
            Err((library, _)) => library,
        };
        let module = library.start(INTEL_MODULE).ok()?;
        Some(Self {
            module,
            mutex: None,
        })
    }

    fn read(&self) -> Option<f64> {
        let Some(mutex) = &self.mutex else {
            let target = self.ask(c"ioctl_read_msr", INTEL_TARGET)?;
            return intel(target, self.ask(c"ioctl_read_msr", INTEL_PACKAGE)?);
        };
        let _held = mutex.hold(LOCK_TIMEOUT_MS)?;
        amd(self.ask(c"ioctl_read_smn", AMD_TEMPERATURE)?)
    }

    fn ask(&self, name: &CStr, register: u64) -> Option<u64> {
        let mut answer = [0];
        self.module.execute(name, &[register], &mut answer).ok()?;
        Some(answer[0])
    }
}

/// Eighths of a degree in the upper bits. Two marks say that the scale starts at -49 degrees.
fn amd(value: u64) -> Option<f64> {
    let eighths = (value >> 21 & 0x7FF) as f64;
    let shifted = value & 1 << 19 != 0 || value >> 16 & 0b11 == 0b11;
    sensible(eighths / 8.0 - if shifted { 49.0 } else { 0.0 })
}

/// A processor that has no reading yet says so with its upper bit.
fn intel(target: u64, package: u64) -> Option<f64> {
    if package & 1 << 31 == 0 {
        return None;
    }
    let limit = (target >> 16 & 0xFF) as f64;
    sensible(limit - (package >> 16 & 0x7F) as f64)
}

/// No processor works at another temperature: the register means something else there.
fn sensible(temperature: f64) -> Option<f64> {
    (temperature > 0.0 && temperature < 130.0).then_some(temperature)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_amd_register_becomes_a_temperature() {
        assert_eq!(amd(500 << 21), Some(62.5));
        assert_eq!(amd(501 << 21 | 0xFFFF), Some(62.625));
        assert_eq!(amd(892 << 21 | 1 << 19), Some(62.5));
        assert_eq!(amd(892 << 21 | 0b11 << 16), Some(62.5));
        assert_eq!(amd(500 << 21 | 0b10 << 16), Some(62.5));
        assert_eq!(amd(0xFFFF_FFFF), None);
        assert_eq!(amd(0), None);
    }

    #[test]
    fn an_intel_register_becomes_a_temperature() {
        assert_eq!(intel(100 << 16 | 0xFFFF, 1 << 31 | 38 << 16), Some(62.0));
        assert_eq!(intel(100 << 16, 1 << 31 | 1 << 23 | 38 << 16), Some(62.0));
        assert_eq!(intel(100 << 16, 38 << 16), None);
        assert_eq!(intel(0, 1 << 31 | 38 << 16), None);
    }

    #[test]
    fn only_a_possible_temperature_counts() {
        assert_eq!(sensible(0.0), None);
        assert_eq!(sensible(0.125), Some(0.125));
        assert_eq!(sensible(129.875), Some(129.875));
        assert_eq!(sensible(130.0), None);
    }

    /// Needs PawnIO and an administrator, like the test of the bus.
    #[test]
    #[ignore = "uses the real driver"]
    fn the_processor_of_this_pc_has_a_temperature() {
        let mut thermometer = Thermometer::default();
        let temperature = thermometer.read().expect("no temperature");
        println!("{temperature} °C");
        assert!((15.0..110.0).contains(&temperature), "{temperature}");
        // It does not stay the same for ever.
        let before = crate::handles::count();
        let mut readings = vec![temperature];
        for _ in 0..8 {
            std::thread::sleep(PERIOD);
            readings.extend(thermometer.read());
        }
        println!("{readings:?}");
        assert_eq!(readings.len(), 9);
        assert!(readings.iter().any(|&reading| reading != temperature));
        assert!(crate::handles::count() < before + 5);
    }

    #[test]
    fn a_reading_lasts_a_second() {
        // Without the rights that the driver wants, there is no temperature.
        let mut thermometer = Thermometer {
            last: Some((Instant::now(), Some(50.0))),
            ..Thermometer::default()
        };
        assert_eq!(thermometer.read(), Some(50.0));
        assert!(thermometer.probe.is_none(), "nobody was asked");
        thermometer.last = Instant::now()
            .checked_sub(PERIOD)
            .map(|at| (at, Some(-1.0)));
        assert_ne!(thermometer.read(), Some(-1.0));
        assert!(thermometer.probe.is_some());
    }
}
