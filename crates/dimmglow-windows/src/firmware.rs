use dimmglow_core::smbios::{self, MemoryModule};
use windows::Win32::System::SystemInformation::{GetSystemFirmwareTable, RSMB};

/// Lists the installed memory modules. Needs no privilege.
pub fn memory_modules() -> Vec<MemoryModule> {
    // SAFETY: without a buffer, the call only returns the size of the table.
    let size = unsafe { GetSystemFirmwareTable(RSMB, 0, None) };
    let mut raw = vec![0; size as usize];
    // SAFETY: the buffer is valid for the length that the slice carries.
    let written = unsafe { GetSystemFirmwareTable(RSMB, 0, Some(&mut raw)) };
    raw.truncate(written as usize);
    smbios::memory_modules(structure_table(&raw))
}

/// The structure table inside `RawSMBIOSData`: four bytes of versions, a length, then the table.
fn structure_table(raw: &[u8]) -> &[u8] {
    let Some((header, table)) = raw.split_first_chunk::<8>() else {
        return &[];
    };
    let length = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
    table.get(..length).unwrap_or(table)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_follows_an_eight_byte_header() {
        assert_eq!(
            structure_table(&[0, 3, 5, 0, 2, 0, 0, 0, 10, 11, 12]),
            [10, 11]
        );
    }

    #[test]
    fn a_wrong_length_never_reads_past_the_buffer() {
        assert_eq!(
            structure_table(&[0, 3, 5, 0, 255, 255, 255, 255, 10, 11]),
            [10, 11]
        );
        assert_eq!(structure_table(&[0, 3, 5, 0, 2, 0]), []);
        assert_eq!(structure_table(&[]), []);
    }
}
