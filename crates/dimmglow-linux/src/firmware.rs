use std::fs;
use std::path::Path;

use dimmglow_core::smbios::{self, MemoryModule};

use crate::OpenError;

/// The structure table of the firmware, as the kernel gives it.
const TABLE: &str = "/sys/firmware/dmi/tables/DMI";

/// Lists the installed memory modules. Only root can read the tables of the firmware.
pub fn memory_modules() -> Result<Vec<MemoryModule>, OpenError> {
    read_table(Path::new(TABLE))
}

fn read_table(path: &Path) -> Result<Vec<MemoryModule>, OpenError> {
    let table =
        fs::read(path).map_err(|error| OpenError::new(&error, OpenError::NoFirmwareTable))?;
    Ok(smbios::memory_modules(&table))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scratch::Scratch;

    #[test]
    fn reads_the_modules_of_the_table() {
        // A memory device of 0x1B bytes, 0x0010 MB, with its strings, then the end of the table.
        let mut table = vec![0; 0x1B];
        table[..2].copy_from_slice(&[17, 0x1B]);
        table[0x0C] = 0x10;
        table[0x10] = 1;
        table[0x17] = 2;
        table[0x1A] = 3;
        table.extend(b"DIMM 1\0G Skill Intl\0F5-A\0\0");
        table.extend([127, 4, 0, 0, 0, 0]);
        let scratch = Scratch::new();
        scratch.file("DMI", &table);
        let modules = read_table(&scratch.path().join("DMI")).unwrap();
        assert_eq!(modules.len(), 1);
        assert_eq!(modules[0].part_number, "F5-A");
        assert!(modules[0].is_gskill());
    }

    /// Most test machines do not let the table be read, which has to show.
    #[test]
    fn an_unreadable_table_is_an_error() {
        assert_eq!(memory_modules().is_ok(), fs::read(TABLE).is_ok());
    }

    #[test]
    fn a_missing_table_is_not_an_empty_one() {
        assert_eq!(
            read_table(Path::new("/nowhere/DMI")),
            Err(OpenError::NoFirmwareTable)
        );
    }
}
