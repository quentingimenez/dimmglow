//! Keeps the preview together with a real module.
//!
//! Each module has a clock of its own, up to 1 % away from the one of the computer. So the window
//! reads the step of the effect now and then, and moves what it draws to that step.

use dimmglow_core::effect::Effect;

use crate::preview::{follow, step};

/// How many readings that make no sense it takes to stop believing the module.
const MISSES: u8 = 3;

/// The seconds of play that it takes to know the pace of a module.
const LONG: f64 = 30.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Clock {
    /// When the module was last heard, and how long its effect had played.
    at: f64,
    played: f64,
    /// The same, for the first time.
    first: Option<(f64, f64)>,
    /// The seconds of the effect in a second of the computer.
    pace: f64,
    misses: u8,
    /// Whether the number of turns is known, and not only the step.
    known: bool,
}

impl Clock {
    /// An effect that has played for about `played` seconds at the time `now`.
    pub fn new(now: f64, played: f64) -> Self {
        Self {
            at: now,
            played,
            first: None,
            pace: 1.0,
            misses: 0,
            known: true,
        }
    }

    /// An effect that nobody saw starting.
    pub fn unknown(now: f64) -> Self {
        Self {
            known: false,
            // Far enough from the start to go back to any step.
            ..Self::new(now, 600.0)
        }
    }

    /// Starts an unknown effect like the one of another module, which played it as long.
    pub fn join(&mut self, other: &Self, now: f64) {
        if !self.known && other.known {
            *self = Self::new(now, other.played(now));
        }
    }

    /// How long the effect has played.
    pub fn played(&self, now: f64) -> f64 {
        self.played + (now - self.at) * self.pace
    }

    /// The module is at this step of its effect.
    pub fn hear(&mut self, effect: &Effect, now: f64, count: u8) {
        if self.is_lost() {
            return;
        }
        let Some((played, gap)) = follow(effect, self.played(now), count) else {
            self.misses += 1;
            return;
        };
        self.known = true;
        let steps = (now - self.at) * 1000.0 / step(effect.mode(), effect.speed());
        match self.first {
            Some((at, start)) if gap.abs() <= 2.0 + 0.05 * steps => {
                self.misses = 0;
                if now - at >= LONG {
                    self.pace = (played - start) / (now - at);
                }
            }
            Some(_) => {
                self.misses += 1;
                self.first = Some((now, played));
            }
            None => self.first = Some((now, played)),
        }
        (self.at, self.played) = (now, played);
    }

    /// Whether the module does not count its steps as expected. The preview goes on by itself.
    pub fn is_lost(&self) -> bool {
        self.misses >= MISSES
    }
}

/// The seconds that a small correction takes, and the largest gap that is a small one: the preview
/// never stops nor goes back to wait for a module.
const GLIDE: f64 = 0.5;

/// The seconds that the old picture takes to leave after a larger gap.
const FADE: f64 = 0.4;

/// Moves the picture of a module to where the module is, without a jump.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Smooth {
    /// When the effect started, as it is drawn.
    origin: f64,
    /// When it was last drawn.
    at: f64,
    /// The start of the effect in the old picture, and when that picture began to leave.
    old: Option<(f64, f64)>,
}

impl Smooth {
    pub fn new(now: f64, played: f64) -> Self {
        Self {
            origin: now - played,
            at: now,
            old: None,
        }
    }

    /// The module has played its effect for `played` seconds.
    pub fn follow(&mut self, now: f64, played: f64) {
        let gap = now - played - self.origin;
        if gap.abs() > GLIDE {
            self.old = Some((self.origin, now));
            self.origin += gap;
        } else {
            self.origin += gap * (1.0 - (-(now - self.at) / GLIDE).exp());
        }
        self.at = now;
    }

    /// How long the effect has played in the picture.
    pub fn played(&self) -> f64 {
        self.at - self.origin
    }

    /// The same in the old picture, and how much of it is left, from 1 to 0.
    pub fn leaving(&self) -> Option<(f64, f64)> {
        let (origin, since) = self.old?;
        let left = 1.0 - (self.at - since) / FADE;
        (left > 0.0).then_some((self.at - origin, left))
    }
}

#[cfg(test)]
mod tests {
    use dimmglow_core::effect::{Mode, Speed};

    use super::*;

    fn wave() -> Effect {
        Effect::new(Mode::SpectrumWave, vec![], Some(Speed::Fastest), false).unwrap()
    }

    /// What the register of a module says, whose clock runs at this pace. A turn has 50 steps
    /// of 40 ms.
    fn count(seconds: f64, pace: f64) -> u8 {
        ((seconds * pace / 0.040).floor() % 50.0) as u8
    }

    #[test]
    fn time_goes_on_between_two_readings() {
        let clock = Clock::new(100.0, 1.5);
        assert_eq!([100.0, 102.0].map(|now| clock.played(now)), [1.5, 3.5]);
    }

    #[test]
    fn stays_with_a_module_whose_clock_is_not_right() {
        for pace in [0.98, 0.99, 1.0, 1.01, 1.02] {
            let mut clock = Clock::new(10.0, 0.0);
            for second in 0..120 {
                let real = f64::from(second);
                clock.hear(&wave(), 10.0 + real, count(real, pace));
                assert!(!clock.is_lost());
                // Also just before the next reading, and with the right number of turns.
                for later in [0.0, 0.5, 0.99] {
                    let gap = clock.played(10.0 + real + later) - (real + later) * pace;
                    assert!(gap.abs() < 0.061, "{gap} s after {second} s at {pace}");
                }
            }
        }
    }

    #[test]
    fn learns_the_pace_of_a_module() {
        // It already played for four turns of two seconds.
        let mut clock = Clock::new(1000.0, 8.0);
        for second in 0..=60 {
            let real = f64::from(second);
            clock.hear(&wave(), 1000.0 + real, count(real, 0.98));
            assert_eq!(clock.pace == 1.0, second < 30, "{second} s is too short");
        }
        // Nobody listened for five minutes: that is two turns away without the pace.
        let gap = clock.played(1360.0) - 8.0 - 360.0 * 0.98;
        assert!(gap.abs() < 0.4, "{gap}");
    }

    #[test]
    fn the_first_reading_sets_the_step_whatever_it_is() {
        let mut clock = Clock::new(5.0, 0.0);
        clock.hear(&wave(), 5.0, 20);
        assert!(!clock.is_lost() && clock.misses == 0);
        assert_eq!(clock.played(5.0), 0.8);
    }

    #[test]
    fn a_module_that_does_not_count_is_left_alone() {
        let mut stuck = Clock::new(0.0, 0.0);
        for second in 0..10 {
            stuck.hear(&wave(), f64::from(second) * 0.9, 0);
        }
        assert!(stuck.is_lost());
        // The preview does not stand still on the step that never changes.
        let now = stuck.at;
        stuck.hear(&wave(), now + 1.0, 0);
        assert_eq!(stuck.played(now + 1.0), stuck.played(now) + 1.0);

        // An effect of 50 steps has no step 50.
        let mut wrong = Clock::new(0.0, 0.0);
        for misses in 0..3 {
            assert!(!wrong.is_lost(), "after {misses}");
            wrong.hear(&wave(), 1.0, 50);
        }
        assert!(wrong.is_lost());
    }

    #[test]
    fn a_long_silence_excuses_a_larger_gap() {
        // The gap in steps after so many seconds of silence, and whether it makes no sense.
        for (seconds, gap, missed) in [
            (1.0, 0.0, 0),
            (1.0, 3.0, 0),
            (1.0, 4.0, 1),
            (1.0, -3.0, 0),
            (1.0, -5.0, 1),
            (20.0, 10.0, 0),
            (0.04, 3.0, 1),
        ] {
            let mut clock = Clock::new(1000.0, 0.02);
            clock.hear(&wave(), 1000.0, 0);
            let now = 1000.0 + seconds;
            clock.hear(&wave(), now, count(seconds + 0.02 + gap * 0.040, 1.0));
            assert_eq!(clock.misses, missed, "{gap} steps after {seconds} s");
        }
    }

    #[test]
    fn an_unknown_effect_joins_a_known_one_only() {
        let known = Clock::new(0.0, 1.0);
        let mut unknown = Clock::unknown(5.0);
        unknown.join(&Clock::unknown(3.0), 6.0);
        assert!(!unknown.known);
        unknown.join(&known, 6.0);
        assert_eq!(unknown.played(6.0), 7.0);
        unknown.join(&Clock::new(0.0, 50.0), 6.0);
        assert_eq!(unknown.played(6.0), 7.0, "it is known now");
        let mut heard = Clock::unknown(5.0);
        heard.hear(&wave(), 5.0, 3);
        let played = heard.played(6.0);
        heard.join(&known, 6.0);
        assert_eq!(heard.played(6.0), played);
    }

    #[test]
    fn a_single_jump_is_forgiven() {
        let mut clock = Clock::new(0.0, 0.0);
        let mut late = 0.0;
        for second in 0..40 {
            // Each time, the module starts its effect again.
            if second % 5 == 0 {
                late += 0.8;
            }
            let real = f64::from(second) + late;
            clock.hear(&wave(), f64::from(second), count(real, 1.0));
            assert!(!clock.is_lost());
        }
    }

    /// Draws thirty pictures per second of a module, and gives how far each one went.
    fn glide(
        smooth: &mut Smooth,
        from: f64,
        seconds: f64,
        module: impl Fn(f64) -> f64,
    ) -> Vec<f64> {
        let pictures = (seconds * 30.0) as u32;
        let mut moves = Vec::new();
        for picture in 1..=pictures {
            let before = smooth.played();
            let now = from + f64::from(picture) / 30.0;
            smooth.follow(now, module(now));
            moves.push(smooth.played() - before);
        }
        moves
    }

    #[test]
    fn a_small_correction_never_shows() {
        for late in [0.02, -0.02, 0.3, -0.3, 0.49, -0.49] {
            let mut smooth = Smooth::new(100.0, 7.0);
            let module = |now: f64| now - 93.0 + late;
            let moves = glide(&mut smooth, 100.0, 3.0, module);
            assert!((smooth.played() - module(103.0)).abs() < 0.002, "{late}");
            assert_eq!(smooth.leaving(), None);
            // It only goes faster or slower for a while: no picture jumps, stops or goes back.
            for step in moves {
                assert!((0.0..0.067).contains(&step), "{step} s for {late}");
            }
        }
    }

    #[test]
    fn half_of_a_small_correction_takes_a_third_of_a_second() {
        let mut smooth = Smooth::new(0.0, 0.0);
        glide(&mut smooth, 0.0, 1.0 / 3.0, |now| now + 0.4);
        let left = 1.0 / 3.0 + 0.4 - smooth.played();
        assert!((left - 0.205).abs() < 0.005, "{left}");
    }

    #[test]
    fn a_large_correction_mixes_two_pictures() {
        for late in [0.6, -0.6, 30.0] {
            let mut smooth = Smooth::new(100.0, 50.0);
            smooth.follow(100.0, 50.0 + late);
            assert_eq!(smooth.played(), 50.0 + late);
            assert_eq!(smooth.leaving(), Some((50.0, 1.0)), "nothing changed yet");
            smooth.follow(100.1, 50.1 + late);
            let (played, left) = smooth.leaving().unwrap();
            assert!((played - 50.1).abs() < 1e-9 && (left - 0.75).abs() < 1e-9);
            smooth.follow(100.41, 50.41 + late);
            assert_eq!(smooth.leaving(), None);
        }
    }
}
