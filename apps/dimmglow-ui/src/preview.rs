//! What an effect looks like. The chip draws the real one, so this only comes close to it.
//!
//! The chip counts steps, and the steps of its effects were read from its registers while a real
//! kit was filmed: 4 × F5-6000J3038F16G, 8 LEDs, December 2026.

use std::hash::{DefaultHasher, Hash, Hasher};

use dimmglow_core::effect::{Color, Effect, Mode, Speed};
use dimmglow_core::live::{Light, LiveMode, Shade};

const DARK: Light = [0.0; 3];

/// The light of the LEDs that wait for the bright one.
const FAINT: f64 = 1.0 / 16.0;

/// How long a module starts after the one before, in seconds.
pub const LAG: f64 = 0.05;

/// The colour wheel of the chip has 256 parts.
const PART: f64 = 360.0 / 256.0;

/// Where an LED is: which module, then which of its LEDs, from the top.
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    pub module: usize,
    pub led: u8,
    pub leds: u8,
}

/// The colour of an LED once its module has played the effect for some `seconds`.
pub fn led(effect: &Effect, spot: Spot, seconds: f64) -> Color {
    let mode = effect.mode();
    let steps = seconds.max(0.0) * 1000.0 / step(mode, effect.speed());
    let (lap, now) = split(steps, length(mode));
    // The effects go down the module, unless they are reversed.
    let from_start = f64::from(if effect.reverse() {
        spot.leds.saturating_sub(spot.led + 1)
    } else {
        spot.led
    });
    let chosen = effect
        .colors_for(spot.leds)
        .and_then(|colors| colors.get(usize::from(spot.led)).copied())
        .map(light);
    // The colour of a turn of the effect.
    let turn = |number: f64| chosen.unwrap_or_else(|| hue(number * 16.0 * PART));
    color(match mode {
        Mode::Off => DARK,
        Mode::Static => turn(0.0),
        Mode::Breathing | Mode::SpectrumBreathing => {
            // It falls until 64, is dark until 96, then rises until 160.
            let level = ((now - 80.0).abs() - 16.0) / 64.0;
            let (breath, _) = split(steps + 108.0, length(mode));
            dim(turn(breath), level.clamp(0.0, 1.0))
        }
        Mode::Flashing if now < 25.0 => turn(0.0),
        Mode::Flashing => DARK,
        Mode::SpectrumCycle => hue(steps * PART),
        Mode::Rainbow => hue((steps - from_start * 16.0) * PART),
        Mode::SpectrumWave => {
            let (_, step) = split(steps - from_start * 5.0, length(mode));
            dim(
                hue(steps * 8.0 / 50.0 * PART),
                swell((step - 25.0).abs() / 25.0),
            )
        }
        Mode::Chase | Mode::SpectrumChase => {
            let bright = (0.0..2.0).contains(&(now - from_start * 3.0));
            dim(turn(lap), if bright { 1.0 } else { FAINT })
        }
        Mode::ChaseFade | Mode::SpectrumChaseFade => {
            let behind = now.floor() - from_start - 1.0;
            if (0.0..8.0).contains(&behind) {
                dim(turn(lap), 0.5_f64.powf(behind))
            } else {
                DARK
            }
        }
        Mode::RainbowPulseChase => {
            // A light runs down with the next colours, then all the LEDs pulse once.
            let (lap, step) = split(steps - from_start, length(mode));
            let level = if step < 1.0 {
                1.0
            } else {
                swell(1.0 - (now - 31.0).abs() / 20.0)
            };
            dim(hue((lap * 128.0 + from_start * 16.0) * PART), level)
        }
        Mode::RandomFlicker => {
            let bright = draw((steps.floor() as i64, spot.module, spot.led)) < 1.0 / 50.0;
            dim(hue(lap * PART), if bright { 1.0 } else { FAINT })
        }
        Mode::DoubleFade => {
            let (from, to) = (hue(lap * 67.0), hue(lap * 67.0 + 67.0));
            std::array::from_fn(|n| from[n] + (to[n] - from[n]) * now)
        }
    })
}

/// How an LED looks that the PC lights. A chosen colour is already one of the screen, unlike those
/// of the wheel.
pub fn live(mode: LiveMode, shade: Shade) -> Color {
    let light = if mode.has_colors() {
        shade.light
    } else {
        shade.light.map(seen)
    };
    color(dim(light, shade.level))
}

/// Whether the chip counts the steps of this effect.
pub fn counts(mode: Mode) -> bool {
    !matches!(mode, Mode::Off | Mode::Static | Mode::DoubleFade)
}

/// How long the effect has played when the chip is at the step `count`: the closest answer to the
/// `seconds` that it should have played, and how many steps there are between them.
pub fn follow(effect: &Effect, seconds: f64, count: u8) -> Option<(f64, f64)> {
    /// Stays inside of the step.
    const EDGE: f64 = 0.01;
    let mode = effect.mode();
    let (length, count) = (length(mode), f64::from(count));
    if !counts(mode) || count >= length {
        return None;
    }
    // These two count by twos.
    let width = if matches!(mode, Mode::SpectrumCycle | Mode::Rainbow) {
        2.0
    } else {
        1.0
    };
    let step = step(mode, effect.speed()) / 1000.0;
    let steps = seconds / step;
    let ahead = (steps - count).rem_euclid(length);
    let gap = if ahead < width {
        0.0
    } else if ahead - width < length - ahead {
        width - EDGE - ahead
    } else {
        length - ahead
    };
    // Nothing has played for less than no time.
    let turns = if steps + gap < 0.0 { length } else { 0.0 };
    Some(((steps + gap + turns) * step, gap))
}

/// How many steps a turn of the effect has.
pub fn length(mode: Mode) -> f64 {
    match mode {
        Mode::Off | Mode::Static | Mode::DoubleFade => 1.0,
        Mode::Breathing | Mode::SpectrumBreathing => 188.0,
        Mode::Flashing | Mode::SpectrumWave => 50.0,
        Mode::SpectrumCycle | Mode::Rainbow => 256.0,
        Mode::ChaseFade | Mode::SpectrumChaseFade => 18.0,
        Mode::Chase | Mode::SpectrumChase => 32.0,
        Mode::RainbowPulseChase => 112.0,
        Mode::RandomFlicker => 26.0,
    }
}

/// How long a step of the effect lasts, in milliseconds.
pub fn step(mode: Mode, speed: Speed) -> f64 {
    let (fastest, slower) = match mode {
        Mode::Off | Mode::Static => (1.0, 0.0),
        Mode::Breathing | Mode::SpectrumBreathing => (30.0, 10.0),
        Mode::Flashing => (40.0, 5.0),
        Mode::SpectrumCycle => (31.0, 11.0),
        Mode::Rainbow => (15.0, 2.5),
        Mode::ChaseFade | Mode::SpectrumChaseFade => (100.0, 20.0),
        Mode::Chase | Mode::SpectrumChase => (47.0, 7.0),
        Mode::SpectrumWave => (40.0, 7.0),
        Mode::RainbowPulseChase => (23.0, 4.0),
        Mode::RandomFlicker => (32.0, 7.0),
        // Not measured: the kit that was filmed does not have it.
        Mode::DoubleFade => (1200.0, 400.0),
    };
    fastest + slower * f64::from(speed as u8)
}

/// How many turns are over, and how many steps of the next one.
fn split(steps: f64, turn: f64) -> (f64, f64) {
    ((steps / turn).floor(), steps.rem_euclid(turn))
}

/// From the faint light to the full one.
fn swell(part: f64) -> f64 {
    FAINT + (1.0 - FAINT) * part.clamp(0.0, 1.0)
}

/// A number from 0 to 1 that looks drawn at random, but is the same for the same seed.
fn draw(seed: impl Hash) -> f64 {
    let mut hasher = DefaultHasher::new();
    seed.hash(&mut hasher);
    hasher.finish() as f64 / u64::MAX as f64
}

/// The colour at some degrees of the colour wheel: 0 is red, 120 green, 240 blue.
///
/// The chip mixes light, so half of the green is brighter than half of the value of a screen.
fn hue(degrees: f64) -> Light {
    [5.0, 3.0, 1.0].map(|offset| {
        let k = (offset + degrees.rem_euclid(360.0) / 60.0).rem_euclid(6.0);
        seen(1.0 - k.min(4.0 - k).clamp(0.0, 1.0))
    })
}

fn dim(light: Light, level: f64) -> Light {
    light.map(|part| part * seen(level))
}

/// The value that makes a screen show a share of the full light: its values are not linear.
fn seen(level: f64) -> f64 {
    level.powf(1.0 / 2.2)
}

fn light(color: Color) -> Light {
    [color.red, color.green, color.blue].map(|part| f64::from(part) / 255.0)
}

fn color(light: Light) -> Color {
    // The cast keeps to the range of a byte.
    let [red, green, blue] = light.map(|part| (part * 255.0).round() as u8);
    Color { red, green, blue }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Color = Color {
        red: 255,
        green: 0,
        blue: 0,
    };

    fn effect(mode: Mode, speed: Speed, reverse: bool) -> Effect {
        let colors = if mode.has_colors() { vec![RED] } else { vec![] };
        let speed = mode.has_speed().then_some(speed);
        Effect::new(mode, colors, speed, reverse).unwrap()
    }

    /// The LEDs of the first module, from the top, in the middle of a step of the fastest speed.
    fn at(mode: Mode, step: u32) -> Vec<Color> {
        module(&effect(mode, Speed::Fastest, false), 0, middle(mode, step))
    }

    fn middle(mode: Mode, number: u32) -> f64 {
        (f64::from(number) + 0.5) * step(mode, Speed::Fastest) / 1000.0
    }

    /// The LEDs of a module, from the top.
    fn module(effect: &Effect, module: usize, seconds: f64) -> Vec<Color> {
        let spot = |led| Spot {
            module,
            led,
            leds: 8,
        };
        (0..8)
            .map(|led| led_at(effect, spot(led), seconds))
            .collect()
    }

    fn led_at(effect: &Effect, spot: Spot, seconds: f64) -> Color {
        super::led(effect, spot, seconds)
    }

    /// The milliseconds of a step from the fastest speed to the slowest, as measured.
    fn measured(mode: Mode) -> [f64; 5] {
        match mode {
            Mode::Breathing => [29.8, 39.6, 49.4, 59.5, 69.5],
            Mode::SpectrumBreathing => [29.8, 39.5, 49.9, 59.7, 69.6],
            Mode::Flashing => [39.5, 44.9, 49.4, 54.4, 59.6],
            Mode::SpectrumCycle => [30.9, 41.8, 52.6, 63.4, 74.8],
            Mode::Rainbow => [14.9, 17.4, 19.9, 22.2, 24.9],
            Mode::ChaseFade => [98.7, 117.7, 141.1, 159.7, 183.0],
            Mode::SpectrumChaseFade => [98.7, 117.6, 137.5, 159.5, 176.6],
            Mode::Chase => [47.1, 53.8, 61.1, 67.7, 74.8],
            Mode::SpectrumChase => [46.7, 53.7, 61.0, 67.7, 75.0],
            Mode::SpectrumWave => [39.5, 46.6, 53.8, 61.0, 67.6],
            Mode::RainbowPulseChase => [22.9, 26.8, 30.9, 35.0, 38.6],
            Mode::RandomFlicker => [31.8, 38.7, 45.7, 52.5, 59.7],
            Mode::Off | Mode::Static | Mode::DoubleFade => panic!("not measured"),
        }
    }

    fn is_measured(mode: &Mode) -> bool {
        !matches!(mode, Mode::Off | Mode::Static | Mode::DoubleFade)
    }

    fn reds(leds: &[Color]) -> Vec<u8> {
        leds.iter().map(|led| led.red).collect()
    }

    /// A share of the light of the wheel, `part` 256ths of a turn after red.
    fn shade(part: f64, level: f64) -> Color {
        color(dim(hue(part * 360.0 / 256.0), level))
    }

    #[test]
    fn the_wheel_goes_through_red_green_and_blue() {
        assert_eq!(hue(0.0), [1.0, 0.0, 0.0]);
        assert_eq!(hue(120.0), [0.0, 1.0, 0.0]);
        assert_eq!(hue(240.0), [0.0, 0.0, 1.0]);
        assert_eq!(hue(60.0), [1.0, 1.0, 0.0]);
        assert_eq!(hue(-120.0), hue(240.0));
        assert_eq!(color(hue(30.0)).green, 186);
    }

    #[test]
    fn a_light_of_the_pc_is_drawn_like_one_of_the_chip() {
        let shade = |light, level| Shade { light, level };
        let orange = [1.0, 0.5, 0.0];
        let drawn = |mode, level| live(mode, shade(orange, level));
        let rgb = |red, green, blue| Color { red, green, blue };
        assert_eq!(drawn(LiveMode::Rainbow, 1.0), rgb(255, 186, 0));
        assert_eq!(drawn(LiveMode::Gradient, 1.0), rgb(255, 128, 0));
        assert_eq!(drawn(LiveMode::Gradient, 0.5), rgb(186, 93, 0));
    }

    #[test]
    fn a_light_is_drawn_as_bright_as_the_eye_sees_it() {
        assert_eq!(color(dim(light(RED), 1.0)), RED);
        assert_eq!(color(dim(light(RED), 0.0)), Color::BLACK);
        // Half of the light is much more than half of the value of a screen.
        assert_eq!(color(dim(light(RED), 0.5)).red, 186);
        assert_eq!(color(dim(light(RED), 1.0 / 16.0)).red, 72);
        assert_eq!([0.0, 0.5, 1.0].map(swell), [0.0625, 0.53125, 1.0]);
    }

    #[test]
    fn a_step_lasts_as_long_as_on_the_real_memory() {
        for mode in Mode::ALL.into_iter().filter(is_measured) {
            for (number, real) in (0..).zip(measured(mode)) {
                let speed = Speed::from_number(number).unwrap();
                let drawn = step(mode, speed);
                let gap = (drawn - real).abs() / real;
                assert!(gap < 0.03, "{} {speed:?}: {drawn}, not {real}", mode.name());
            }
        }
    }

    #[test]
    fn the_speed_sets_the_pace_of_what_is_drawn() {
        for mode in Mode::ALL.into_iter().filter(|mode| mode.has_speed()) {
            let ratio = step(mode, Speed::Slowest) / step(mode, Speed::Fastest);
            let fast = effect(mode, Speed::Fastest, false);
            let slow = effect(mode, Speed::Slowest, false);
            for tenth in 0..200 {
                // Never on the very edge of a step.
                let seconds = f64::from(tenth) * 0.1 + 0.0123;
                let (fast, slow) = (module(&fast, 0, seconds), module(&slow, 0, seconds * ratio));
                assert_eq!(fast, slow, "{} after {seconds} s", mode.name());
            }
        }
    }

    #[test]
    fn off_is_dark_and_static_shows_each_color() {
        let off = effect(Mode::Off, Speed::Normal, false);
        assert_eq!(module(&off, 0, 1.0), [Color::BLACK; 8]);
        let colors: Vec<Color> = (0..8).map(|red| Color { red, ..RED }).collect();
        let fixed = Effect::new(Mode::Static, colors.clone(), None, false).unwrap();
        assert_eq!(module(&fixed, 0, 5.0), colors);
    }

    #[test]
    fn a_breath_falls_rests_in_the_dark_and_rises() {
        let level = |step| at(Mode::Breathing, step)[0].red;
        assert!(level(0) > level(1) && level(63) > 0);
        assert_eq!([level(64), level(95)], [0, 0]);
        assert!(level(96) > 0 && level(159) < 255);
        assert_eq!([level(160), level(187)], [255, 255]);
        assert_eq!(level(188), level(0));
        let half = color(dim(light(RED), 0.5));
        let halfway = |number: f64| {
            let effect = effect(Mode::Breathing, Speed::Fastest, false);
            module(&effect, 0, number * 0.03)[0]
        };
        assert_eq!([halfway(32.0), halfway(128.0)], [half, half]);
    }

    #[test]
    fn a_flash_is_on_half_of_the_time() {
        let lit = |step| at(Mode::Flashing, step)[0];
        assert_eq!([lit(0), lit(24)], [RED; 2]);
        assert_eq!([lit(25), lit(49)], [Color::BLACK; 2]);
        assert_eq!(lit(50), RED);
        // It goes out right at the step 25, after one second.
        let flash = effect(Mode::Flashing, Speed::Fastest, false);
        assert_eq!(module(&flash, 0, 1.0), [Color::BLACK; 8]);
    }

    #[test]
    fn a_cycle_goes_round_the_wheel_in_256_steps() {
        for step in [0, 64, 128, 255] {
            let color = shade(f64::from(step) + 0.5, 1.0);
            assert_eq!(at(Mode::SpectrumCycle, step), [color; 8]);
        }
        assert_eq!(at(Mode::SpectrumCycle, 256), at(Mode::SpectrumCycle, 0));
    }

    #[test]
    fn a_rainbow_shows_half_of_the_wheel_and_comes_down() {
        let leds = at(Mode::Rainbow, 0);
        for (number, led) in (0..).zip(&leds) {
            assert_eq!(*led, shade(0.5 - 16.0 * f64::from(number), 1.0));
        }
        assert_eq!(at(Mode::Rainbow, 16)[1..], leds[..7]);
    }

    #[test]
    fn a_wave_moves_a_soft_light_down_the_leds() {
        // Each LED is the brightest five steps after the one above it.
        for (number, step) in (0..8).zip((0..).step_by(5)) {
            let light = |step| {
                let led = at(Mode::SpectrumWave, step)[number];
                led.red.max(led.green).max(led.blue)
            };
            let before = step + 50;
            assert!(light(before) > light(before - 5) && light(before) > light(before + 5));
            assert!((250..=255).contains(&light(before)));
            assert!((72..84).contains(&light(before + 25)));
        }
        // The whole module takes the next colour together, slowly.
        let hues = [0, 50, 100, 200].map(|step| {
            let part = (f64::from(step) + 0.5) * 8.0 / 50.0;
            let level = swell(1.0 - 0.5 / 25.0);
            (at(Mode::SpectrumWave, step)[0], shade(part, level))
        });
        assert!(hues.iter().all(|(led, hue)| led == hue), "{hues:?}");
    }

    #[test]
    fn a_chase_runs_a_bright_light_over_a_faint_one() {
        let faint = color(dim(light(RED), 1.0 / 16.0));
        for number in 0..8 {
            for step in [0, 1] {
                let mut leds = at(Mode::Chase, number * 3 + step);
                assert_eq!(leds.remove(number as usize), RED);
                assert_eq!(leds, [faint; 7]);
            }
            assert_eq!(at(Mode::Chase, number * 3 + 2), [faint; 8]);
        }
        // It waits before the next run.
        for step in 24..32 {
            assert_eq!(at(Mode::Chase, step), [faint; 8]);
        }
        assert_eq!(at(Mode::Chase, 32), at(Mode::Chase, 0));
    }

    #[test]
    fn a_fading_chase_halves_its_light_at_each_step() {
        assert_eq!(at(Mode::ChaseFade, 0), [Color::BLACK; 8]);
        let halves = [1.0, 0.5, 0.25, 0.125, 0.0625, 0.03125, 0.015625, 0.0078125];
        let mut tail = halves.map(|level| color(dim(light(RED), level)));
        tail.reverse();
        assert_eq!(at(Mode::ChaseFade, 8), tail);
        // The last LED goes dark before the next run starts from the first.
        assert_eq!(at(Mode::ChaseFade, 15)[7], tail[0]);
        assert_eq!(at(Mode::ChaseFade, 16), [Color::BLACK; 8]);
        assert_eq!(at(Mode::ChaseFade, 17), [Color::BLACK; 8]);
        assert_eq!(at(Mode::ChaseFade, 19), at(Mode::ChaseFade, 1));
    }

    #[test]
    fn a_multicolor_effect_takes_the_next_color_at_each_turn() {
        for (mode, turn, first) in [
            (Mode::SpectrumBreathing, 188, 170),
            (Mode::SpectrumChase, 32, 0),
            (Mode::SpectrumChaseFade, 18, 1),
        ] {
            for number in 0..20 {
                let led = at(mode, turn * number + first)[0];
                // The first full light of a breath comes after the first dark.
                let number = number + u32::from(mode == Mode::SpectrumBreathing);
                assert_eq!(led, shade(f64::from(number * 16), 1.0), "{}", mode.name());
            }
        }
        // A breath changes its colour in the dark, not in the light.
        assert_eq!(at(Mode::SpectrumBreathing, 63)[0].green, 0);
        assert!(at(Mode::SpectrumBreathing, 96)[0].green > 0);
        let faint = shade(16.0, 1.0 / 16.0);
        assert_eq!(at(Mode::SpectrumChase, 32)[1..], [faint; 7]);
    }

    #[test]
    fn a_pulsing_rainbow_runs_down_then_pulses() {
        let turn = |start: u32, first: f64| {
            let shade = |led: u32, level| shade(first + f64::from(led) * 16.0, level);
            for led in 0..8 {
                let color = |step| at(Mode::RainbowPulseChase, start + step)[led as usize];
                assert_eq!(color(led), shade(led, 1.0), "the light runs down");
                for step in [led + 1, 10, 52, 111] {
                    assert_eq!(color(step), shade(led, 1.0 / 16.0), "step {step}");
                }
                let pulse: Vec<u8> = [12, 20, 30, 31, 42, 50]
                    .map(color)
                    .map(|c| c.red.max(c.green).max(c.blue))
                    .into();
                assert!(pulse[0] < pulse[1] && pulse[1] < pulse[2], "{pulse:?}");
                assert_eq!(pulse[2], pulse[3]);
                assert!(pulse[2] > 250);
                assert!(pulse[3] > pulse[4] && pulse[4] > pulse[5], "{pulse:?}");
            }
        };
        // The first light leaves right after one step of 23 ms.
        let pulse = effect(Mode::RainbowPulseChase, Speed::Fastest, false);
        assert_eq!(module(&pulse, 0, 0.023)[0], shade(0.0, FAINT));
        turn(0, 0.0);
        turn(112, 128.0);
        turn(224, 0.0);
        // The LEDs that the light has not reached yet keep the colour of the turn before.
        assert_eq!(at(Mode::RainbowPulseChase, 112)[1], shade(16.0, 1.0 / 16.0));
    }

    #[test]
    fn a_flicker_changes_the_light_not_the_color() {
        let effect = effect(Mode::RandomFlicker, Speed::Fastest, false);
        let mut bright = [[0; 8]; 4];
        for step in 0..260 {
            for (number, bright) in bright.iter_mut().enumerate() {
                let seconds = middle(Mode::RandomFlicker, step);
                for (led, bright) in module(&effect, number, seconds).iter().zip(bright) {
                    // The colour takes ten turns to go from red towards orange.
                    assert_eq!(led.blue, 0);
                    assert_eq!(led.green == 0, step < 26, "{led:?} at step {step}");
                    let turn = f64::from(step / 26);
                    assert!([1.0, FAINT].map(|level| shade(turn, level)).contains(led));
                    match led.red {
                        255 => *bright += 1,
                        faint => assert!(faint == 72 && led.green < 40, "{led:?}"),
                    }
                }
            }
        }
        // On the real memory: about four lights per module and per turn of 26 steps.
        for module in bright {
            assert!((28..56).contains(&module.iter().sum::<i32>()), "{bright:?}");
            assert!(module.iter().all(|&count| count > 0), "{bright:?}");
        }
    }

    #[test]
    fn a_flicker_lasts_one_step() {
        let effect = effect(Mode::RandomFlicker, Speed::Fastest, false);
        let seen = |step: f64| module(&effect, 0, step * 0.032);
        assert!((0..100).all(|step| {
            let step = f64::from(step);
            seen(step + 0.01) == seen(step + 0.99)
        }));
        let changes = (0..100).filter(|&step| {
            let step = f64::from(step);
            seen(step + 0.99) != seen(step + 1.01)
        });
        assert!(changes.count() > 20);
    }

    #[test]
    fn a_double_fade_goes_from_one_color_to_the_next() {
        let fade = effect(Mode::DoubleFade, Speed::Normal, false);
        let at = |seconds| module(&fade, 0, seconds)[0];
        assert_eq!(at(0.0), RED);
        let (from, to) = (hue(0.0), hue(67.0));
        let half = std::array::from_fn(|n| (from[n] + to[n]) / 2.0);
        assert_eq!(at(1.0), color(half));
        assert_eq!(at(2.0), color(to));
        let next = hue(134.0);
        let half = std::array::from_fn(|n| (to[n] + next[n]) / 2.0);
        assert_eq!(at(3.0), color(half));
    }

    #[test]
    fn a_reversed_effect_climbs() {
        for mode in Mode::ALL.into_iter().filter(|mode| mode.has_direction()) {
            for step in [3, 40, 90] {
                let mut up = module(&effect(mode, Speed::Fastest, true), 0, middle(mode, step));
                let down = module(&effect(mode, Speed::Fastest, false), 0, middle(mode, step));
                up.reverse();
                assert_eq!(up, down, "{}", mode.name());
            }
        }
        // The light of the chase goes to the LEDs above.
        let up = |step| {
            let effect = effect(Mode::Chase, Speed::Fastest, true);
            let leds = module(&effect, 0, middle(Mode::Chase, step));
            reds(&leds).iter().position(|&red| red == 255)
        };
        assert_eq!([up(0), up(3), up(21)], [Some(7), Some(6), Some(0)]);
    }

    #[test]
    fn the_step_of_the_chip_moves_the_preview_to_the_closest_place() {
        // A turn has 50 steps of 40 ms.
        let wave = effect(Mode::SpectrumWave, Speed::Fastest, false);
        let near = |found: Option<(f64, f64)>, seconds: f64, gap: f64| {
            let (played, steps) = found.unwrap();
            (played - seconds).abs() < 1e-9 && (steps - gap).abs() < 1e-9
        };
        // Already there, anywhere in the step.
        assert!(near(follow(&wave, 0.400, 10), 0.400, 0.0));
        assert!(near(follow(&wave, 0.436, 10), 0.436, 0.0));
        // Late, then ahead: the closest end of the step.
        assert!(near(follow(&wave, 0.300, 10), 0.400, 2.5));
        assert!(near(follow(&wave, 0.500, 10), 0.4396, -1.51));
        // Up to half a turn away, which is between 25 and 26 steps ahead of the start of the step.
        assert!(near(follow(&wave, 1.200, 10), 0.4396, -19.01));
        assert!(near(follow(&wave, 1.412, 10), 0.4396, -24.31));
        assert!(near(follow(&wave, 1.428, 10), 2.400, 24.3));
        // Over the end of a turn, both ways, and in a later turn.
        assert!(near(follow(&wave, 3.980, 1), 4.040, 1.5));
        assert!(near(follow(&wave, 4.020, 49), 3.9996, -0.51));
        // Before the start there is only the turn after.
        assert!(near(follow(&wave, 0.020, 49), 1.9996, -0.51));

        let cycle = effect(Mode::SpectrumCycle, Speed::Fastest, false);
        assert!(near(follow(&cycle, 0.031 * 5.5, 4), 0.031 * 5.5, 0.0));
        assert!(near(follow(&cycle, 0.031 * 7.0, 4), 0.031 * 5.99, -1.01));
    }

    #[test]
    fn only_steps_that_the_effect_has_are_followed() {
        for mode in Mode::ALL {
            let effect = effect(mode, Speed::Normal, false);
            let last = (0..=u8::MAX).rfind(|&count| follow(&effect, 1.0, count).is_some());
            let steps = match mode {
                Mode::Off | Mode::Static | Mode::DoubleFade => None,
                Mode::Breathing | Mode::SpectrumBreathing => Some(187),
                Mode::Flashing | Mode::SpectrumWave => Some(49),
                Mode::SpectrumCycle | Mode::Rainbow => Some(255),
                Mode::ChaseFade | Mode::SpectrumChaseFade => Some(17),
                Mode::Chase | Mode::SpectrumChase => Some(31),
                Mode::RainbowPulseChase => Some(111),
                Mode::RandomFlicker => Some(25),
            };
            assert_eq!(last, steps, "{}", mode.name());
            assert_eq!(counts(mode), steps.is_some());
        }
    }

    #[test]
    fn a_module_that_has_not_started_yet_waits_at_the_start() {
        for mode in Mode::ALL {
            let effect = effect(mode, Speed::Fastest, false);
            assert_eq!(module(&effect, 0, -1.0), module(&effect, 0, 0.0));
        }
    }
}
