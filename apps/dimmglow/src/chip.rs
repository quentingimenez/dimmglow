//! `dimmglow chip` and `dimmglow off`: effects that the memory plays by itself.

use std::error::Error;
use std::time::Duration;

use clap::builder::PossibleValue;
use clap::{Args, ValueEnum};
use dimmglow_core::bus::{Address, Bus};
use dimmglow_core::effect::{Color, Effect, EffectError, Mode, Speed};
use dimmglow_core::ene::{Controller, Storage};
use dimmglow_core::session::{ChangeError, change};

#[derive(Args)]
pub struct ChipArgs {
    /// The effect to play
    #[arg(value_enum)]
    mode: ModeArg,
    /// One colour for all LEDs, or one per LED from the top, such as ff8000
    colors: Vec<Color>,
    #[arg(long, value_enum)]
    speed: Option<SpeedArg>,
    /// Play the effect the other way round
    #[arg(long)]
    reverse: bool,
    #[command(flatten)]
    pub target: TargetArgs,
}

#[derive(Args)]
pub struct TargetArgs {
    /// Change a single module, by the address that `dimmglow status` shows, such as 0x70
    #[arg(long, value_parser = parse_address)]
    only: Option<Address>,
    /// Do not store the setting in the memory, which then forgets it without power
    #[arg(long)]
    temporary: bool,
    /// Go on with memory that nobody has tested yet
    #[arg(long)]
    pub accept_untested: bool,
}

/// [`Mode`], for the command line.
#[derive(Clone, Copy)]
struct ModeArg(Mode);

impl ValueEnum for ModeArg {
    fn value_variants<'a>() -> &'a [Self] {
        const ALL: [ModeArg; 15] = {
            let mut all = [ModeArg(Mode::Off); 15];
            let mut i = 0;
            while i < all.len() {
                all[i] = ModeArg(Mode::ALL[i]);
                i += 1;
            }
            all
        };
        &ALL
    }

    fn to_possible_value(&self) -> Option<PossibleValue> {
        Some(PossibleValue::new(self.0.name()))
    }
}

#[derive(Clone, Copy, ValueEnum)]
pub enum SpeedArg {
    Slowest,
    Slow,
    Normal,
    Fast,
    Fastest,
}

impl From<SpeedArg> for Speed {
    fn from(speed: SpeedArg) -> Self {
        match speed {
            SpeedArg::Slowest => Self::Slowest,
            SpeedArg::Slow => Self::Slow,
            SpeedArg::Normal => Self::Normal,
            SpeedArg::Fast => Self::Fast,
            SpeedArg::Fastest => Self::Fastest,
        }
    }
}

fn parse_address(text: &str) -> Result<Address, String> {
    text.strip_prefix("0x")
        .and_then(|digits| u8::from_str_radix(digits, 16).ok())
        .and_then(Address::new)
        .filter(|&address| address != Address::UNASSIGNED)
        .ok_or_else(|| "expected an address from 0x70 to 0x76".into())
}

impl ChipArgs {
    pub fn effect(&self) -> Result<Effect, EffectError> {
        Effect::new(
            self.mode.0,
            self.colors.clone(),
            self.speed.map(Speed::from),
            self.reverse,
        )
    }
}

/// Applies the effect to the chosen modules, and tells which ones changed.
///
/// Nothing is stored before every module took the effect and kept it for `settle`.
pub fn run(
    bus: &mut impl Bus,
    effect: &Effect,
    target: &TargetArgs,
    settle: Duration,
) -> Result<String, Box<dyn Error>> {
    let storage = if target.temporary {
        Storage::Temporary
    } else {
        Storage::Stored
    };
    let choose = |controller: &Controller| {
        target
            .only
            .is_none_or(|only| only == controller.address)
            .then(|| effect.clone())
    };
    let report = |done: &[Address]| -> String {
        let name = effect.mode().name();
        done.iter()
            .map(|address| format!("{address}: {name}\n"))
            .collect()
    };
    match change(bus, choose, storage, settle) {
        Ok(done) => {
            let done: Vec<Address> = done.iter().map(|changed| changed.address).collect();
            Ok(report(&done))
        }
        Err(ChangeError::Nothing) => {
            Err("no lighting controller to change, see `dimmglow status`".into())
        }
        Err(error) => {
            let done = match &error {
                ChangeError::Module { done, .. } => report(done),
                _ => String::new(),
            };
            Err(format!("{done}{error}").into())
        }
    }
}

#[cfg(test)]
mod tests {
    use clap::Parser;
    use dimmglow_core::fake::{FakeBus, FakeChip};

    use super::*;

    #[derive(Parser)]
    struct Line {
        #[command(flatten)]
        chip: ChipArgs,
    }

    fn parse(line: &str) -> Result<ChipArgs, clap::Error> {
        Line::try_parse_from(["chip"].into_iter().chain(line.split_whitespace()))
            .map(|line| line.chip)
    }

    fn two_modules() -> FakeBus {
        let chip = FakeChip::new("AUDA0-E6K5-0101", 8);
        FakeBus::default().with(0x70, chip.clone()).with(0x72, chip)
    }

    fn run_line(bus: &mut FakeBus, line: &str) -> Result<String, String> {
        let args = parse(line).unwrap();
        run(bus, &args.effect().unwrap(), &args.target, Duration::ZERO)
            .map_err(|error| error.to_string())
    }

    fn at(address: u8) -> Address {
        Address::new(address).unwrap()
    }

    #[test]
    fn every_effect_has_its_name_on_the_command_line() {
        for mode in Mode::ALL {
            assert_eq!(parse(mode.name()).unwrap().mode.0, mode);
        }
        assert!(parse("disco").is_err());
    }

    #[test]
    fn the_line_becomes_an_effect() {
        let args = parse("chase ff0000 0000ff --speed slowest --reverse").unwrap();
        let colors = vec!["ff0000".parse().unwrap(), "0000ff".parse().unwrap()];
        assert_eq!(
            args.effect(),
            Effect::new(Mode::Chase, colors, Some(Speed::Slowest), true)
        );
        assert_eq!(
            parse("static").unwrap().effect(),
            Err(EffectError::MissingColor(Mode::Static))
        );
    }

    #[test]
    fn every_speed_has_its_name() {
        let speed = |name: &str| {
            parse(&format!("rainbow --speed {name}"))
                .unwrap()
                .effect()
                .unwrap()
                .speed()
        };
        assert_eq!(
            ["slowest", "slow", "normal", "fast", "fastest"].map(speed),
            [
                Speed::Slowest,
                Speed::Slow,
                Speed::Normal,
                Speed::Fast,
                Speed::Fastest
            ]
        );
    }

    #[test]
    fn only_takes_an_address_that_a_module_can_own() {
        assert_eq!(
            parse("off --only 0x71").unwrap().target.only,
            Some(at(0x71))
        );
        for wrong in ["0x77", "0x50", "0x6F", "71", "0x", "0x171"] {
            assert!(parse(&format!("off --only {wrong}")).is_err(), "{wrong}");
        }
    }

    #[test]
    fn changes_and_stores_every_module() {
        let mut bus = two_modules();
        assert_eq!(
            run_line(&mut bus, "static ff0000"),
            Ok("0x70: static\n0x72: static\n".into())
        );
        for chip in bus.chips.values() {
            assert_eq!(
                (chip.register(0x8021), chip.register(0x8160), chip.saves()),
                (1, 0xFF, 1)
            );
        }
    }

    #[test]
    fn changes_a_single_module_without_storing() {
        let mut bus = two_modules();
        let result = run_line(&mut bus, "static ff0000 --only 0x72 --temporary");
        assert_eq!(result, Ok("0x72: static\n".into()));
        assert_eq!(bus.chips[&at(0x70)].written, []);
        assert_eq!(bus.chips[&at(0x72)].saves(), 0);
        assert_eq!(bus.chips[&at(0x72)].register(0x8021), 1);
    }

    #[test]
    fn nothing_is_stored_when_a_module_refuses() {
        let mut bus = two_modules();
        bus.chips.get_mut(&at(0x72)).unwrap().stuck = Some(0x8021);
        let error = run_line(&mut bus, "static ff0000").unwrap_err();
        assert!(
            error.starts_with("0x72: the settings did not stay"),
            "{error}"
        );
        assert!(bus.chips.values().all(|chip| chip.saves() == 0));
    }

    #[test]
    fn another_program_that_undoes_the_effect_is_reported() {
        let mut bus = two_modules();
        bus.rival = Some((0x8022, 0));
        let error = run_line(&mut bus, "static ff0000").unwrap_err();
        assert!(
            error.starts_with("0x70: the settings did not stay"),
            "{error}"
        );
        assert!(bus.chips.values().all(|chip| chip.saves() == 0));
    }

    #[test]
    fn a_late_refusal_comes_after_the_modules_that_changed() {
        let mut bus = two_modules();
        bus.chips.get_mut(&at(0x72)).unwrap().rival = Some((0x8021, 5));
        let error = run_line(&mut bus, "static ff0000").unwrap_err();
        assert!(
            error.starts_with("0x70: static\n0x72: the settings did not stay"),
            "{error}"
        );
    }

    #[test]
    fn nothing_to_change_is_an_error() {
        assert!(run_line(&mut FakeBus::default(), "off").is_err());
        assert!(run_line(&mut two_modules(), "off --only 0x74").is_err());
    }
}
