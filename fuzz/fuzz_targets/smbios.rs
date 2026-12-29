#![no_main]

use dimmglow_core::smbios::memory_modules;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|table: &[u8]| {
    for module in memory_modules(table) {
        for text in [&module.bank, &module.slot, &module.manufacturer, &module.part_number] {
            assert!(!text.contains(|c: char| c.is_control()));
        }
    }
});
