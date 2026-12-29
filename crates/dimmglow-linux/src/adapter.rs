//! Which I2C bus of the kernel is the SMBus of the memory modules.

use std::fs;
use std::path::Path;

/// Finds the number N of the bus, as in `/dev/i2c-N`.
///
/// `devices` is `/sys/bus/i2c/devices`, which exists without the `i2c-dev` module.
pub fn find(devices: &Path) -> Option<u32> {
    let entries = fs::read_dir(devices).ok()?;
    entries
        .flatten()
        .filter_map(|entry| {
            let number = entry
                .file_name()
                .to_str()?
                .strip_prefix("i2c-")?
                .parse()
                .ok()?;
            let name = fs::read_to_string(entry.path().join("name")).ok()?;
            is_memory_bus(&name).then_some(number)
        })
        .min()
}

/// Recognises the names that the drivers `i2c-piix4` and `i2c-i801` give.
///
/// An AMD controller has several ports, and the memory is on the first. A second Intel controller
/// is named "I801 IDF".
fn is_memory_bus(name: &str) -> bool {
    name.starts_with("SMBus PIIX4 adapter port 0 at ") || name.starts_with("SMBus I801 adapter at ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scratch::Scratch;

    fn find_among(buses: &[(&str, &str)]) -> Option<u32> {
        let scratch = Scratch::new();
        for (folder, name) in buses {
            scratch.file(&format!("{folder}/name"), format!("{name}\n").as_bytes());
        }
        find(scratch.path())
    }

    #[test]
    fn the_memory_is_on_the_first_port_of_an_amd_controller() {
        let buses = [
            ("i2c-0", "NVIDIA i2c adapter 1 at 1:00.0"),
            ("i2c-7", "SMBus PIIX4 adapter port 2 at 0b00"),
            ("i2c-8", "SMBus PIIX4 adapter port 1 at 0b20"),
            ("i2c-11", "SMBus PIIX4 adapter port 0 at 0b00"),
        ];
        assert_eq!(find_among(&buses), Some(11));
    }

    #[test]
    fn the_memory_is_on_the_main_intel_controller() {
        let buses = [
            ("i2c-3", "SMBus I801 IDF adapter at 0000:00:1f.3"),
            ("i2c-4", "SMBus I801 adapter at 0000:00:1f.4"),
        ];
        assert_eq!(find_among(&buses), Some(4));
    }

    #[test]
    fn other_buses_are_left_alone() {
        let buses = [
            ("i2c-0", "AMDGPU DM i2c hw bus 0"),
            ("i2c-1", "Synopsys DesignWare I2C adapter"),
            ("i2c-2", "SMBus PIIX4 adapter port 3 at 0b00"),
            // A chip on a bus, not a bus.
            ("0-0050", "SMBus PIIX4 adapter port 0 at 0b00"),
            ("i2c-x", "SMBus PIIX4 adapter port 0 at 0b00"),
        ];
        assert_eq!(find_among(&buses), None);
        assert_eq!(find(Path::new("/nowhere")), None);
    }

    #[test]
    fn the_first_of_two_controllers_is_taken() {
        let name = "SMBus I801 adapter at 0000:00:1f.4";
        assert_eq!(find_among(&[("i2c-10", name), ("i2c-9", name)]), Some(9));
    }
}
