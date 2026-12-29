#![no_main]

use dimmglow_ui::helper::serve;
use dimmglow_ui::machine::{Job, Report};
use libfuzzer_sys::fuzz_target;

// The helper runs as root and reads what a window without rights sends.
fuzz_target!(|line: &[u8]| {
    let _ = serve(line, std::io::sink(), |job| {
        if let Job::Change(change) = job {
            for (address, effect) in &change.effects {
                assert!((0x70..=0x77).contains(&address.get()));
                assert!(effect.mode().has_direction() || !effect.reverse());
            }
        }
        if let Job::Listen(addresses) = job {
            assert!(addresses.iter().all(|address| (0x70..=0x77).contains(&address.get())));
        }
        Report::Changed(vec![])
    });
});
