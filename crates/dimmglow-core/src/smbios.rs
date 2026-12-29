//! Memory modules, read from the SMBIOS table that the firmware leaves to the system.

/// The structure type of a memory device.
const MEMORY_DEVICE: u8 = 17;
/// The structure type that closes the table.
const END_OF_TABLE: u8 = 127;
const HEADER_LENGTH: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryModule {
    /// The bank and the slot, as the firmware names them.
    pub bank: String,
    pub slot: String,
    pub manufacturer: String,
    pub part_number: String,
}

impl MemoryModule {
    /// Whether the maker is G.SKILL, by name or by its JEDEC code (0x04CD).
    pub fn is_gskill(&self) -> bool {
        let name: String = self
            .manufacturer
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .map(|c| c.to_ascii_uppercase())
            .collect();
        name.starts_with("GSKILL") || name.starts_with("04CD")
    }
}

/// Lists the installed modules of an SMBIOS structure table.
///
/// The table comes from the firmware: a truncated or absurd one gives fewer modules, never a panic.
pub fn memory_modules(mut table: &[u8]) -> Vec<MemoryModule> {
    let mut modules = Vec::new();
    while let Some((structure, rest)) = split_structure(table) {
        if structure.kind == END_OF_TABLE {
            break;
        }
        modules.extend(structure.memory_module());
        table = rest;
    }
    modules
}

struct Structure<'a> {
    kind: u8,
    /// The fixed fields, header included: offsets are those of the SMBIOS specification.
    fields: &'a [u8],
    strings: &'a [u8],
}

/// Splits the first structure from the table: a header with its length, the fixed fields, then
/// strings that end with two zeros.
fn split_structure(table: &[u8]) -> Option<(Structure<'_>, &[u8])> {
    let kind = *table.first()?;
    let length = usize::from(*table.get(1)?);
    if length < HEADER_LENGTH {
        return None;
    }
    let (fields, tail) = table.split_at_checked(length)?;
    let end = tail.windows(2).position(|pair| pair == [0, 0])?;
    let structure = Structure {
        kind,
        fields,
        strings: &tail[..end],
    };
    Some((structure, &tail[end + 2..]))
}

impl Structure<'_> {
    fn memory_module(&self) -> Option<MemoryModule> {
        if self.kind != MEMORY_DEVICE {
            return None;
        }
        let size = self.fields.get(0x0C..0x0E)?;
        if size == [0, 0] {
            return None;
        }
        Some(MemoryModule {
            bank: self.string(0x11)?,
            slot: self.string(0x10)?,
            manufacturer: self.string(0x17)?,
            part_number: self.string(0x1A)?,
        })
    }

    /// The string whose number, counted from 1, is in the field at `offset`. Zero means none.
    fn string(&self, offset: usize) -> Option<String> {
        let number = usize::from(*self.fields.get(offset)?);
        let bytes = number
            .checked_sub(1)
            .and_then(|index| self.strings.split(|&byte| byte == 0).nth(index))
            .unwrap_or_default();
        let text: String = String::from_utf8_lossy(bytes)
            .chars()
            .filter(|c| !c.is_control())
            .collect();
        Some(text.trim().to_owned())
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    /// A structure of `kind` with the memory device layout.
    fn device(kind: u8, size: u16, strings: [&str; 3]) -> Vec<u8> {
        let mut formatted = vec![0u8; 0x28];
        formatted[0] = kind;
        formatted[1] = 0x28;
        formatted[0x0C..0x0E].copy_from_slice(&size.to_le_bytes());
        formatted[0x10] = 1;
        formatted[0x11] = 4;
        formatted[0x17] = 2;
        formatted[0x1A] = 3;
        for string in strings.into_iter().chain(["BANK 0"]) {
            formatted.extend_from_slice(string.as_bytes());
            formatted.push(0);
        }
        formatted.push(0);
        formatted
    }

    /// A structure without strings, which ends with two zeros.
    fn plain(kind: u8) -> Vec<u8> {
        vec![kind, 4, 0, 0, 0, 0]
    }

    fn module(manufacturer: &str) -> MemoryModule {
        MemoryModule {
            bank: "BANK 0".into(),
            slot: "DIMM 1".into(),
            manufacturer: manufacturer.into(),
            part_number: "F5-6000J3038F16G".into(),
        }
    }

    #[test]
    fn lists_installed_modules_only() {
        let table = [
            plain(0),
            device(17, 16384, ["DIMM 1", "G Skill Intl", "F5-6000J3038F16G   "]),
            device(17, 0, ["DIMM 2", "Unknown", "Unknown"]),
            device(16, 16384, ["DIMM 3", "Not a module", "X"]),
            device(17, 0x7FFF, ["DIMM 4", "Other", "Y"]),
        ]
        .concat();
        let other = MemoryModule {
            bank: "BANK 0".into(),
            slot: "DIMM 4".into(),
            manufacturer: "Other".into(),
            part_number: "Y".into(),
        };
        assert_eq!(memory_modules(&table), [module("G Skill Intl"), other]);
    }

    #[test]
    fn stops_at_the_end_of_table_structure() {
        let table = [plain(127), device(17, 1, ["DIMM 1", "A", "B"])].concat();
        assert_eq!(memory_modules(&table), []);
    }

    #[test]
    fn a_missing_string_is_empty() {
        let mut table = device(17, 1, ["DIMM 1", "A", "B"]);
        table[0x17] = 0;
        table[0x1A] = 9;
        let found = memory_modules(&table);
        assert_eq!((&*found[0].manufacturer, &*found[0].part_number), ("", ""));
    }

    #[test]
    fn a_short_structure_is_not_a_module() {
        let mut table = plain(17);
        table.extend(device(17, 1, ["DIMM 1", "A", "B"]));
        assert_eq!(memory_modules(&table).len(), 1);
    }

    #[test]
    fn recognises_the_ways_gskill_is_written() {
        for name in [
            "G Skill Intl",
            "G.Skill",
            "G-SKILL",
            "GSkill",
            "04CD",
            "04CD00000000",
        ] {
            assert!(module(name).is_gskill(), "{name}");
        }
        for name in ["", "Corsair", "Kingston", "Not G.Skill", "CD04"] {
            assert!(!module(name).is_gskill(), "{name}");
        }
    }

    proptest! {
        #[test]
        fn any_table_is_read_without_panic(table in proptest::collection::vec(any::<u8>(), 0..512)) {
            for module in memory_modules(&table) {
                prop_assert!(!module.bank.contains(|c: char| c.is_control()));
                prop_assert!(!module.slot.contains(|c: char| c.is_control()));
                prop_assert!(!module.manufacturer.contains(|c: char| c.is_control()));
                prop_assert!(!module.part_number.contains(|c: char| c.is_control()));
            }
        }

        #[test]
        fn a_truncated_table_keeps_a_prefix_of_the_modules(cut in 0usize..200) {
            let table = [
                device(17, 1, ["DIMM 1", "A", "B"]),
                device(17, 1, ["DIMM 2", "C", "D"]),
                device(17, 1, ["DIMM 3", "E", "F"]),
            ]
            .concat();
            let all = memory_modules(&table);
            let some = memory_modules(&table[..cut.min(table.len())]);
            prop_assert_eq!(&all[..some.len()], &some[..]);
        }
    }
}
