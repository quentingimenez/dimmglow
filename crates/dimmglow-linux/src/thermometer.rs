//! The temperature of the processor, as the drivers of the kernel give it.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const SENSORS: &str = "/sys/class/hwmon";

/// The drivers of processors. Their first input is the control temperature of AMD, and the package
/// of Intel.
const DRIVERS: [&str; 3] = ["k10temp", "zenpower", "coretemp"];

/// It does not change much faster.
const PERIOD: Duration = Duration::from_secs(1);

#[derive(Default)]
pub struct Thermometer(Option<(Instant, Option<f64>)>);

impl Thermometer {
    /// The temperature in degrees Celsius. Asks the kernel once per second at most.
    pub fn read(&mut self) -> Option<f64> {
        if let Some((at, temperature)) = self.0
            && at.elapsed() < PERIOD
        {
            return temperature;
        }
        // Looked for each time: the numbers change when a driver comes back.
        let temperature = find(Path::new(SENSORS)).and_then(|input| read(&input));
        self.0 = Some((Instant::now(), temperature));
        temperature
    }
}

fn find(sensors: &Path) -> Option<PathBuf> {
    fs::read_dir(sensors)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .find(|sensor| {
            fs::read_to_string(sensor.join("name")).is_ok_and(|name| DRIVERS.contains(&name.trim()))
        })
        .map(|sensor| sensor.join("temp1_input"))
}

/// The kernel counts in thousandths of a degree.
fn read(input: &Path) -> Option<f64> {
    let text = fs::read_to_string(input).ok()?;
    let thousandths: i32 = text.trim().parse().ok()?;
    Some(f64::from(thousandths) / 1000.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scratch::Scratch;

    #[test]
    fn it_finds_the_sensor_of_the_processor() {
        let scratch = Scratch::new();
        assert_eq!(find(&scratch.path().join("nowhere")), None);
        scratch.file("hwmon0/name", b"nvme\n");
        scratch.file("hwmon0/temp1_input", b"40000\n");
        assert_eq!(find(scratch.path()), None);
        scratch.file("hwmon3/name", b"k10temp\n");
        scratch.file("hwmon3/temp1_input", b"62125\n");
        let input = find(scratch.path()).unwrap();
        assert_eq!(read(&input), Some(62.125));
        scratch.file("hwmon3/temp1_input", b"\n");
        assert_eq!(read(&input), None);
    }

    #[test]
    fn a_reading_lasts_a_second() {
        let mut thermometer = Thermometer(Some((Instant::now(), Some(-1.0))));
        assert_eq!(thermometer.read(), Some(-1.0));
        thermometer.0 = Instant::now()
            .checked_sub(PERIOD)
            .map(|at| (at, Some(-1.0)));
        assert_ne!(thermometer.read(), Some(-1.0));
    }
}
