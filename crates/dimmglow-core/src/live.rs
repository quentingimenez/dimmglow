//! The effects that the PC animates, LED by LED.
//!
//! An effect is a function of the time of the system, so a preview shows what the memory shows
//! without any word between the two.

use std::collections::VecDeque;
use std::f64::consts::TAU;

use crate::effect::{Color, Speed};

/// Red, green and blue, from 0 to 1.
pub type Light = [f64; 3];

/// How long a module hears a sound after the one before, in seconds.
const ECHO: f64 = 0.06;

/// How many modules a sound goes through: a PC has no more.
const ECHOES: usize = 8;

/// Below this level, no LED shows anything.
const FAINT: f64 = 1.0 / 512.0;

/// The seconds that a sound takes to fall to a third of its level.
const FALL: f64 = 0.25;

/// The seconds that it takes to go most of the way to a new temperature.
const DRIFT: f64 = 2.0;

/// The temperatures of the two colours, in degrees Celsius.
pub const COLD: f64 = 40.0;
pub const HOT: f64 = 85.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum LiveMode {
    Rainbow,
    Wave,
    Gradient,
    Audio,
    Temperature,
}

impl LiveMode {
    pub const ALL: [Self; 5] = [
        Self::Rainbow,
        Self::Wave,
        Self::Gradient,
        Self::Audio,
        Self::Temperature,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Rainbow => "rainbow",
            Self::Wave => "wave",
            Self::Gradient => "gradient",
            Self::Audio => "audio",
            Self::Temperature => "temperature",
        }
    }

    /// Whether the effect goes from one chosen colour to another, instead of its own.
    pub fn has_colors(self) -> bool {
        !matches!(self, Self::Rainbow | Self::Wave)
    }

    pub fn has_speed(self) -> bool {
        !matches!(self, Self::Audio | Self::Temperature)
    }

    pub fn has_direction(self) -> bool {
        matches!(self, Self::Rainbow | Self::Wave)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct LiveEffect {
    pub mode: LiveMode,
    /// From the first to the last: also the bottom and the top of a sound, the cold and the hot.
    pub colors: [Color; 2],
    /// From 10 to 100.
    pub brightness: u8,
    pub speed: Speed,
    /// Whether the effect climbs, instead of going down the modules.
    pub reverse: bool,
    /// How high a sound goes, from 1 to 5.
    pub sensitivity: u8,
    /// The program whose sound is followed, or nothing for all of them.
    pub app: Option<String>,
}

impl LiveEffect {
    pub fn new(mode: LiveMode) -> Self {
        Self {
            mode,
            colors: [
                Color {
                    red: 0x1F,
                    green: 0x3B,
                    blue: 0xFF,
                },
                Color {
                    red: 0xFF,
                    green: 0x2A,
                    blue: 0x00,
                },
            ],
            brightness: 100,
            speed: Speed::Normal,
            reverse: false,
            sensitivity: 3,
            app: None,
        }
    }

    /// Whether each setting is among those that a user can choose.
    pub fn is_valid(&self) -> bool {
        let named = |app: &String| {
            (1..=255).contains(&app.chars().count()) && !app.contains(char::is_control)
        };
        (10..=100).contains(&self.brightness)
            && (1..=5).contains(&self.sensitivity)
            && self.app.as_ref().is_none_or(named)
    }
}

/// Where an LED is, among the modules and from the top of its own.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    pub module: usize,
    pub modules: usize,
    pub led: u8,
    pub leds: u8,
}

/// The light of an LED: a colour, and how much of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shade {
    pub light: Light,
    pub level: f64,
}

impl Shade {
    /// What the chip has to receive: it gives as much light as the number says.
    pub fn color(self) -> Color {
        // The cast keeps to the range of a byte.
        let [red, green, blue] = self
            .light
            .map(|part| (part * self.level * 255.0).round() as u8);
        Color { red, green, blue }
    }
}

/// What an LED shows after this many seconds.
pub fn shade(effect: &LiveEffect, place: Place, seconds: f64, senses: &Senses) -> Shade {
    let count = f64::from(place.leds.max(1));
    // From the bottom, where the first LED of a bar is.
    let led = f64::from(place.leds.saturating_sub(place.led).saturating_sub(1));
    let height = led / (count - 1.0).max(1.0);
    let module = place.module as f64;
    let all = (module + led / count) / place.modules.max(1) as f64 * TAU;
    let turn = seconds * pace(effect.speed);
    let way = if effect.reverse { -1.0 } else { 1.0 };
    let [first, last] = effect.colors.map(light);
    let (light, level) = match effect.mode {
        LiveMode::Rainbow => {
            let degrees = module * 45.0 + led * 12.0 + way * turn * 80.0;
            (hue(degrees), 1.0)
        }
        LiveMode::Wave => {
            let crest = 0.5 + 0.5 * (all + way * turn * 2.4).sin();
            (hue(200.0 + turn * 12.0), 0.12 + 0.88 * crest)
        }
        LiveMode::Gradient => (mix(first, last, 0.5 + 0.5 * (all + turn * 1.3).sin()), 1.0),
        LiveMode::Audio => {
            let gain = 0.35 + 0.13 * f64::from(effect.sensitivity.clamp(1, 5));
            // A full sound goes a little over the top.
            let bar = gain * senses.level(place.module) * count * 11.0 / 8.0;
            (mix(first, last, height), (bar - led).clamp(0.0, 1.0))
        }
        LiveMode::Temperature => {
            let degrees = senses.temperature().unwrap_or(COLD);
            let warmth = ((degrees - COLD) / (HOT - COLD)).clamp(0.0, 1.0);
            (mix(first, last, warmth), 0.8 + 0.2 * height)
        }
    };
    let brightness = f64::from(effect.brightness.min(100)) / 100.0;
    Shade {
        light: light.map(|part| part.clamp(0.0, 1.0)),
        level: level * brightness,
    }
}

/// How fast the time of the animated effects goes.
pub fn pace(speed: Speed) -> f64 {
    match speed {
        Speed::Slowest => 0.35,
        Speed::Slow => 0.6,
        Speed::Normal => 1.0,
        Speed::Fast => 1.6,
        Speed::Fastest => 2.5,
    }
}

/// When the effect should have begun, so that it goes on from where it is at another speed.
pub fn same_turn(origin: f64, now: f64, from: Speed, to: Speed) -> f64 {
    now - (now - origin) * pace(from) / pace(to)
}

fn light(color: Color) -> Light {
    [color.red, color.green, color.blue].map(|part| f64::from(part) / 255.0)
}

fn mix(from: Light, to: Light, share: f64) -> Light {
    std::array::from_fn(|part| from[part] + (to[part] - from[part]) * share)
}

/// A full colour of the wheel, in degrees.
fn hue(degrees: f64) -> Light {
    [5.0, 3.0, 1.0].map(|shift| {
        let part = (shift + degrees / 60.0).rem_euclid(6.0);
        1.0 - part.min(4.0 - part).clamp(0.0, 1.0)
    })
}

/// A program that has a sound open, even when it is silent now.
#[derive(Clone, Debug, PartialEq)]
pub struct App {
    /// The name of its file in lower case, which stays the same from one start to the next.
    pub file: String,
    /// The name to show.
    pub name: String,
    /// From 0 to 1.
    pub level: f64,
}

/// How loud the PC is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Heard {
    /// All the sound of the PC, from 0 to 1.
    pub all: f64,
    pub apps: Vec<App>,
}

impl Heard {
    /// The level of a program, or of all of them.
    pub fn level(&self, file: Option<&str>) -> f64 {
        let Some(file) = file else {
            return self.all;
        };
        let app = self.apps.iter().find(|app| app.file == file);
        app.map_or(0.0, |app| app.level)
    }
}

/// What the effects react to, without any jump.
#[derive(Clone, Debug, Default)]
pub struct Senses {
    /// The last levels of the sound and when they were heard, the oldest first.
    levels: VecDeque<(f64, f64)>,
    temperature: Option<(f64, f64)>,
}

impl Senses {
    /// The sound has this level, from 0 to 1. It rises at once and falls slowly.
    pub fn hear(&mut self, now: f64, level: f64) {
        let mut level = level.clamp(0.0, 1.0);
        match self.levels.back() {
            // The clock of the PC was set back.
            Some(&(last, _)) if last > now => self.levels.clear(),
            Some(&(last, before)) => {
                level = level.max(before * ((last - now) / FALL).exp());
            }
            None => {}
        }
        if level < FAINT {
            level = 0.0;
        }
        self.levels.push_back((now, level));
        let useful = now - ECHO * ECHOES as f64;
        while self.levels.get(1).is_some_and(|&(time, _)| time < useful) {
            self.levels.pop_front();
        }
    }

    /// The processor has this temperature. Without an answer, the last one stays.
    pub fn feel(&mut self, now: f64, temperature: Option<f64>) {
        let Some(temperature) = temperature else {
            return;
        };
        let next = match self.temperature {
            Some((last, before)) => {
                let left = ((last - now).min(0.0) / DRIFT).exp();
                temperature + (before - temperature) * left
            }
            None => temperature,
        };
        self.temperature = Some((now, next));
    }

    /// The level that a module shows: the sound goes from one to the next.
    pub fn level(&self, module: usize) -> f64 {
        let Some(&(now, _)) = self.levels.back() else {
            return 0.0;
        };
        let then = now - ECHO * module as f64;
        let heard = self.levels.iter().rev().find(|&&(time, _)| time <= then);
        heard.map_or(0.0, |&(_, level)| level)
    }

    pub fn temperature(&self) -> Option<f64> {
        self.temperature.map(|(_, temperature)| temperature)
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    const BLUE: Light = [31.0 / 255.0, 59.0 / 255.0, 1.0];
    const RED: Light = [1.0, 42.0 / 255.0, 0.0];

    fn at(module: usize, led: u8) -> Place {
        Place {
            module,
            modules: 4,
            led,
            leds: 8,
        }
    }

    fn silent() -> Senses {
        Senses::default()
    }

    /// The LEDs of a module, from the top.
    fn leds(effect: &LiveEffect, module: usize, seconds: f64, senses: &Senses) -> Vec<Shade> {
        (0..8)
            .map(|led| shade(effect, at(module, led), seconds, senses))
            .collect()
    }

    fn near(a: Light, b: Light) -> bool {
        a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-6)
    }

    #[test]
    fn a_rainbow_starts_red_at_the_bottom_of_the_first_module() {
        let rainbow = LiveEffect::new(LiveMode::Rainbow);
        assert!(near(
            leds(&rainbow, 0, 0.0, &silent())[7].light,
            [1.0, 0.0, 0.0]
        ));
        // 12 degrees from an LED to the next, 45 from a module to the next.
        assert!(near(
            leds(&rainbow, 0, 0.0, &silent())[2].light,
            [1.0, 1.0, 0.0]
        ));
        assert!(near(
            leds(&rainbow, 1, 0.0, &silent())[7].light,
            [1.0, 0.75, 0.0]
        ));
        assert!(near(
            leds(&rainbow, 3, 0.0, &silent())[7].light,
            [0.0, 1.0, 0.25]
        ));
    }

    #[test]
    fn the_effects_go_down_and_climb_when_reversed() {
        // At the normal speed, a rainbow does 80 degrees per second: an LED in 0.15 s.
        let mut rainbow = LiveEffect::new(LiveMode::Rainbow);
        let (now, later) = (1000.0, 1000.15);
        let same = |effect: &LiveEffect, from: usize, to: usize| {
            let before = leds(effect, 1, now, &silent())[from];
            near(leds(effect, 1, later, &silent())[to].light, before.light)
        };
        assert!(same(&rainbow, 3, 4) && !same(&rainbow, 3, 2));
        rainbow.reverse = true;
        assert!(same(&rainbow, 3, 2) && !same(&rainbow, 3, 4));

        // The crest of a wave goes over 32 LEDs in 2.4 radians per second.
        let mut wave = LiveEffect::new(LiveMode::Wave);
        let step = TAU / 32.0 / 2.4;
        let same = |effect: &LiveEffect, from: usize, to: usize| {
            let level = |seconds, led: usize| leds(effect, 1, seconds, &silent())[led].level;
            (level(now + step, to) - level(now, from)).abs() < 1e-6
        };
        assert!(same(&wave, 3, 4) && !same(&wave, 3, 2));
        wave.reverse = true;
        assert!(same(&wave, 3, 2) && !same(&wave, 3, 4));
    }

    #[test]
    fn the_speed_changes_the_pace() {
        for mode in [LiveMode::Rainbow, LiveMode::Wave, LiveMode::Gradient] {
            let mut effect = LiveEffect::new(mode);
            let mut seen = |speed, seconds| {
                effect.speed = speed;
                leds(&effect, 0, seconds, &silent())
            };
            let normal = seen(Speed::Normal, 1.0);
            for (speed, pace) in [
                (Speed::Slowest, 0.35),
                (Speed::Slow, 0.6),
                (Speed::Fast, 1.6),
                (Speed::Fastest, 2.5),
            ] {
                for (a, b) in seen(speed, 1.0 / pace).iter().zip(&normal) {
                    assert!(near(a.light, b.light) && (a.level - b.level).abs() < 1e-6);
                }
            }
        }
    }

    #[test]
    fn a_new_speed_goes_on_from_the_same_place() {
        let mut effect = LiveEffect::new(LiveMode::Wave);
        let (origin, now) = (1000.0, 1234.5);
        effect.speed = Speed::Slow;
        let before = leds(&effect, 2, now - origin, &silent());
        effect.speed = Speed::Fastest;
        let origin = same_turn(origin, now, Speed::Slow, Speed::Fastest);
        for (a, b) in leds(&effect, 2, now - origin, &silent()).iter().zip(before) {
            assert!(near(a.light, b.light) && (a.level - b.level).abs() < 1e-6);
        }
        assert!(origin > 1000.0 && origin < now);
    }

    #[test]
    fn a_wave_is_one_crest_over_all_the_modules() {
        let wave = LiveEffect::new(LiveMode::Wave);
        for modules in 1..=4 {
            let levels: Vec<f64> = (0..modules)
                .flat_map(|module| (0..8).rev().map(move |led| (module, led)))
                .map(|(module, led)| {
                    let place = Place {
                        modules,
                        ..at(module, led)
                    };
                    shade(&wave, place, 0.0, &silent()).level
                })
                .collect();
            let count = levels.len();
            // The crest is a quarter of the way, the lowest light at three quarters.
            assert!((levels[count / 4] - 1.0).abs() < 1e-6, "{levels:?}");
            assert!((levels[count * 3 / 4] - 0.12).abs() < 1e-6, "{levels:?}");
        }
        // One colour for all, which turns slowly: 200 degrees, then 12 more each second.
        for module in 0..4 {
            for led in leds(&wave, module, 0.0, &silent()) {
                assert!(near(led.light, [0.0, 2.0 / 3.0, 1.0]), "{led:?}");
            }
            assert!(near(
                leds(&wave, module, 5.0, &silent())[0].light,
                [1.0 / 3.0, 0.0, 1.0]
            ));
        }
    }

    #[test]
    fn a_gradient_goes_from_one_color_to_the_other_and_back() {
        let gradient = LiveEffect::new(LiveMode::Gradient);
        let light = |module, led| shade(&gradient, at(module, led), 0.0, &silent()).light;
        let half = std::array::from_fn(|i| (BLUE[i] + RED[i]) / 2.0);
        assert!(near(light(0, 7), half) && near(light(2, 7), half));
        assert!(near(light(1, 7), RED) && near(light(3, 7), BLUE));
        // It moves: 1.3 radians per second.
        let later = TAU / 4.0 / 1.3;
        assert!(near(
            shade(&gradient, at(0, 7), later, &silent()).light,
            RED
        ));
        assert_eq!(shade(&gradient, at(0, 7), later, &silent()).level, 1.0);
    }

    #[test]
    fn a_sound_ends_and_one_moment_has_its_loudest_level() {
        let mut senses = Senses::default();
        senses.hear(1.0, 0.8);
        senses.hear(1.0, 0.2);
        assert_eq!(senses.level(0), 0.8);
        senses.hear(1.0 + 1.0 / 15.0, 0.0);
        assert!(senses.level(0) > 0.0, "it falls slowly");
        senses.hear(60.0, 0.0);
        assert_eq!(senses.level(0), 0.0, "nothing is left of it");
    }

    #[test]
    fn a_program_has_its_own_level() {
        let app = |file: &str, level| App {
            file: file.into(),
            name: file.to_uppercase(),
            level,
        };
        let heard = Heard {
            all: 0.9,
            apps: vec![app("game.exe", 0.5), app("music.exe", 0.2)],
        };
        assert_eq!(heard.level(None), 0.9);
        assert_eq!(heard.level(Some("music.exe")), 0.2);
        assert_eq!(heard.level(Some("closed.exe")), 0.0);
    }

    #[test]
    fn a_sound_rises_from_the_bottom() {
        let mut audio = LiveEffect::new(LiveMode::Audio);
        let levels = |effect: &LiveEffect, level| {
            let mut senses = Senses::default();
            senses.hear(10.0, level);
            leds(effect, 0, 10.0, &senses)
                .iter()
                .rev()
                .map(|led| (led.level * 100.0).round())
                .collect::<Vec<_>>()
        };
        assert_eq!(levels(&audio, 0.0), [0.0; 8]);
        // 0.74 × 11 LEDs at the full level.
        assert_eq!(levels(&audio, 1.0), [100.0; 8]);
        let half = [100.0, 100.0, 100.0, 100.0, 7.0, 0.0, 0.0, 0.0];
        assert_eq!(levels(&audio, 0.5), half);
        audio.sensitivity = 5;
        let more = [100.0, 100.0, 100.0, 100.0, 100.0, 50.0, 0.0, 0.0];
        assert_eq!(levels(&audio, 0.5), more);
        audio.sensitivity = 1;
        assert_eq!(levels(&audio, 0.5)[2..4], [64.0, 0.0]);

        let mut senses = Senses::default();
        senses.hear(10.0, 1.0);
        let leds = leds(&LiveEffect::new(LiveMode::Audio), 0, 10.0, &senses);
        assert!(near(leds[7].light, BLUE) && near(leds[0].light, RED));
    }

    #[test]
    fn a_sound_goes_from_one_module_to_the_next() {
        let mut senses = Senses::default();
        assert_eq!(senses.level(0), 0.0);
        let mut heard = |time, level| {
            senses.hear(time, level);
            [0, 1, 2].map(|module| senses.level(module))
        };
        assert_eq!(heard(0.0, 0.0), [0.0, 0.0, 0.0]);
        assert_eq!(heard(0.07, 0.8), [0.8, 0.0, 0.0]);
        assert_eq!(heard(0.14, 0.9), [0.9, 0.8, 0.0]);
        assert_eq!(heard(0.21, 1.0), [1.0, 0.9, 0.8]);
    }

    #[test]
    fn a_sound_falls_slowly() {
        let mut senses = Senses::default();
        senses.hear(5.0, 1.0);
        senses.hear(5.0 + FALL, 0.0);
        assert!((senses.level(0) - (-1.0_f64).exp()).abs() < 1e-9);
        senses.hear(5.1 + FALL, 0.9);
        assert_eq!(senses.level(0), 0.9, "it rises at once");
        // A clock that goes back does not make it louder.
        senses.hear(1.0, 0.0);
        assert!(senses.level(0) <= 0.9);
        // In the end it is quite dark, which leaves the bus alone.
        senses.hear(60.0, 0.0);
        assert_eq!(senses.level(0), 0.0);
    }

    #[test]
    fn only_the_sounds_that_a_module_still_shows_are_kept() {
        let mut senses = Senses::default();
        for number in 0..10_000 {
            senses.hear(f64::from(number) / 15.0, 0.5);
        }
        assert!(senses.levels.len() < 32, "{}", senses.levels.len());
    }

    #[test]
    fn the_temperature_goes_from_the_cold_color_to_the_hot_one() {
        let effect = LiveEffect::new(LiveMode::Temperature);
        let shown = |temperature| {
            let mut senses = Senses::default();
            senses.feel(0.0, temperature);
            leds(&effect, 2, 0.0, &senses)
        };
        let half = std::array::from_fn(|i| (BLUE[i] + RED[i]) / 2.0);
        for (temperature, light) in [
            (None, BLUE),
            (Some(20.0), BLUE),
            (Some(COLD), BLUE),
            (Some(62.5), half),
            (Some(HOT), RED),
            (Some(110.0), RED),
        ] {
            let leds = shown(temperature);
            assert!(
                leds.iter().all(|led| near(led.light, light)),
                "{temperature:?}"
            );
            // A little brighter at the top.
            assert_eq!((leds[0].level, leds[7].level), (1.0, 0.8));
        }
    }

    #[test]
    fn a_new_temperature_comes_slowly() {
        let mut senses = Senses::default();
        assert_eq!(senses.temperature(), None);
        senses.feel(0.0, Some(50.0));
        assert_eq!(senses.temperature(), Some(50.0), "the first one at once");
        senses.feel(DRIFT, Some(60.0));
        let expected = 60.0 - 10.0 * (-1.0_f64).exp();
        assert!((senses.temperature().unwrap() - expected).abs() < 1e-9);
        let before = senses.temperature();
        senses.feel(DRIFT + 1.0, None);
        assert_eq!(senses.temperature(), before, "no answer changes nothing");
        senses.feel(0.0, Some(90.0));
        assert_eq!(
            senses.temperature(),
            before,
            "a clock that goes back neither"
        );
    }

    #[test]
    fn brightness_dims_every_effect() {
        let mut senses = Senses::default();
        senses.hear(0.0, 1.0);
        senses.feel(0.0, Some(60.0));
        for mode in LiveMode::ALL {
            let mut effect = LiveEffect::new(mode);
            let full = leds(&effect, 0, 0.0, &senses);
            effect.brightness = 40;
            for (dim, full) in leds(&effect, 0, 0.0, &senses).iter().zip(full) {
                assert!(
                    (dim.level - full.level * 0.4).abs() < 1e-9,
                    "{}",
                    mode.name()
                );
                assert_eq!(dim.light, full.light);
            }
        }
    }

    #[test]
    fn the_chip_receives_a_share_of_the_color() {
        let shade = Shade {
            light: [1.0, 0.5, 0.0],
            level: 0.5,
        };
        let expected = Color {
            red: 128,
            green: 64,
            blue: 0,
        };
        assert_eq!(shade.color(), expected);
    }

    #[test]
    fn only_settings_that_a_user_can_choose_are_valid() {
        let effect = LiveEffect::new(LiveMode::Audio);
        assert!(effect.is_valid());
        for (brightness, valid) in [(9, false), (10, true), (100, true), (101, false)] {
            let effect = LiveEffect {
                brightness,
                ..effect.clone()
            };
            assert_eq!(effect.is_valid(), valid, "{brightness}");
        }
        for (sensitivity, valid) in [(0, false), (1, true), (5, true), (6, false)] {
            let effect = LiveEffect {
                sensitivity,
                ..effect.clone()
            };
            assert_eq!(effect.is_valid(), valid, "{sensitivity}");
        }
        let long = "x".repeat(256);
        for (app, valid) in [
            ("Musique d'été.exe", true),
            (&long[1..], true),
            (&long, false),
            ("", false),
            ("a\nb", false),
        ] {
            let effect = LiveEffect {
                app: Some(app.into()),
                ..effect.clone()
            };
            assert_eq!(effect.is_valid(), valid, "{app:?}");
        }
    }

    #[test]
    fn each_effect_has_its_settings() {
        let settings = |mode: LiveMode| (mode.has_colors(), mode.has_speed(), mode.has_direction());
        assert_eq!(
            LiveMode::ALL.map(settings),
            [
                (false, true, true),
                (false, true, true),
                (true, true, false),
                (true, false, false),
                (true, false, false),
            ]
        );
        let names: std::collections::BTreeSet<_> = LiveMode::ALL.map(LiveMode::name).into();
        assert_eq!(names.len(), 5);
        assert!(names.contains("audio"));
    }

    proptest! {
        /// Whatever a settings file says, an LED gets a light that exists.
        #[test]
        fn any_setting_gives_a_light(
            mode in proptest::sample::select(&LiveMode::ALL[..]),
            brightness: u8,
            sensitivity: u8,
            reverse: bool,
            module in 0usize..8,
            modules in 0usize..9,
            led: u8,
            leds: u8,
            seconds in -1e12..1e12,
            level in -10.0..10.0,
            temperature in proptest::option::of(-1e3..1e3),
        ) {
            let effect = LiveEffect { brightness, sensitivity, reverse, ..LiveEffect::new(mode) };
            let mut senses = Senses::default();
            senses.hear(seconds, level);
            senses.feel(seconds, temperature);
            let place = Place { module, modules, led, leds };
            let shade = shade(&effect, place, seconds, &senses);
            prop_assert!((0.0..=1.0).contains(&shade.level), "{shade:?}");
            prop_assert!(shade.light.iter().all(|part| (0.0..=1.0).contains(part)), "{shade:?}");
        }
    }
}
