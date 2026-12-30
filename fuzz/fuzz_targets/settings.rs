#![no_main]

use dimmglow_core::live::{Place, Senses, shade};
use dimmglow_live::folder::Settings;
use libfuzzer_sys::fuzz_target;

// The resident runs with all the rights and plays what this file says.
fuzz_target!(|text: &[u8]| {
    let Some(settings) = Settings::parse(text) else {
        return;
    };
    assert!(settings.is_valid());
    let mut senses = Senses::default();
    senses.hear(1.0, 0.5);
    senses.feel(1.0, Some(60.0));
    for led in 0..8 {
        let place = Place { module: 1, modules: 4, led, leds: 8 };
        let shade = shade(&settings.effect, place, 1.8e9 - settings.origin, &senses);
        assert!((0.0..=1.0).contains(&shade.level), "{shade:?}");
        assert!(shade.light.iter().all(|part| (0.0..=1.0).contains(part)), "{shade:?}");
    }
});
