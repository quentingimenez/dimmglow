//! The window with simulated memory: no driver, no rights and no G.SKILL module needed.
//!
//! `cargo run -p dimmglow-ui --example demo -- [fr|en] [ok|rival|untested|driver|gskill]`
//!
//! With the name of an effect instead of a situation, the PC already plays it.

use std::error::Error;
use std::fmt;
use std::time::{Duration, Instant};

use dimmglow_core::bus::{Bus, BusError};
use dimmglow_core::effect::{Mode, Speed};
use dimmglow_core::fake::{FakeBus, FakeChip};
use dimmglow_core::live::{App, Heard, LiveEffect, LiveMode};
use dimmglow_core::smbios::MemoryModule;
use dimmglow_live::control::{Wish, now};
use dimmglow_live::fake::Resident;
use dimmglow_ui::live::Sensed;
use dimmglow_ui::machine::{Blocked, Job, Machine};
use dimmglow_ui::preview::{length, step};
use dimmglow_ui::text::Language;

#[derive(Debug)]
struct NoDriver;

impl fmt::Display for NoDriver {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "no driver")
    }
}

impl Error for NoDriver {}

impl From<NoDriver> for Blocked {
    fn from(_: NoDriver) -> Self {
        Self::NoDriver
    }
}

/// Modules that count the steps of their effect, each with a clock of its own.
struct Playing {
    bus: FakeBus,
    since: Instant,
}

impl Bus for Playing {
    type Locked<'a> = &'a mut FakeBus;

    fn lock(&mut self) -> Result<&mut FakeBus, BusError> {
        let played = self.since.elapsed().as_secs_f64() * 1000.0;
        for (i, chip) in self.bus.chips.values_mut().enumerate() {
            let mode = Mode::ALL
                .into_iter()
                .find(|mode| mode.number() == chip.register(0x8021));
            let speed = Speed::ALL
                .into_iter()
                .find(|&speed| speed as u8 == chip.register(0x8022));
            if let (Some(mode), Some(speed)) = (mode, speed) {
                let played = (played - 50.0 * i as f64) * (0.99 + 0.005 * i as f64);
                let count = (played / step(mode, speed)).rem_euclid(length(mode));
                chip.registers.insert(0x80F4, count as u8);
            }
        }
        self.bus.lock()
    }
}

/// Programs that play, one that is silent, and a processor that warms up and cools down.
fn sense() -> impl FnMut() -> Sensed {
    let start = Instant::now();
    move || {
        let time = start.elapsed().as_secs_f64();
        let beat = |pace: f64| ((time * pace).sin() * (time * pace * 0.62 + 1.0).cos()).abs();
        let app = |name: &str, pace| App {
            file: format!("{}.exe", name.to_lowercase()),
            name: name.into(),
            level: beat(pace) * f64::from(u8::from(pace > 0.0)),
        };
        let apps = vec![app("Game", 3.7), app("Music", 2.1), app("Voice", 0.0)];
        Sensed {
            sound: Heard {
                all: apps.iter().map(|app| app.level).fold(0.0, f64::max),
                apps,
            },
            temperature: Some(62.0 + 22.0 * (time * 0.3).sin()),
        }
    }
}

fn main() -> eframe::Result {
    let mut arguments = std::env::args().skip(1);
    let language = Language::from_tag(&arguments.next().unwrap_or_default());
    let situation = arguments.next().unwrap_or_default();
    let module = |part_number: &str, manufacturer: &str| MemoryModule {
        bank: "BANK 0".into(),
        slot: "DIMM 1".into(),
        manufacturer: manufacturer.into(),
        part_number: part_number.into(),
    };
    let modules = [match situation.as_str() {
        "untested" => module("F5-7200J3445G16G", "G Skill Intl"),
        "gskill" => module("X", "Corsair"),
        _ => module("F5-6000J3038F16G", "G Skill Intl"),
    }];
    let no_driver = situation == "driver";
    let mut machine = Machine::default();
    let resident = Resident::new();
    if let Some(mode) = LiveMode::ALL.into_iter().find(|m| m.name() == situation) {
        let wish = Wish {
            effect: LiveEffect::new(mode),
            origin: now(),
            at_login: true,
            accept_untested: false,
        };
        let _ = resident.control().start(wish);
    }
    let answer = move |job: &Job| {
        let open = || {
            if no_driver {
                return Err(NoDriver);
            }
            let chip = FakeChip::new("AUDA0-E6K5-0101", 8)
                .with(0x8021, 5)
                .with(0x8022, 2);
            let mut bus = (0x70..0x74).fold(FakeBus::default(), |bus, address| {
                bus.with(address, chip.clone())
            });
            bus.rival = (situation == "rival").then_some((0x8021, 5));
            Ok(Playing {
                bus,
                since: Instant::now(),
            })
        };
        machine.answer(
            job,
            &modules,
            open,
            Duration::from_secs(1),
            &resident.control(),
        )
    };
    let font = std::fs::read(r"C:\Windows\Fonts\bahnschrift.ttf").ok();
    dimmglow_ui::run(
        language,
        font,
        || answer,
        sense,
        |address| println!("open {address}"),
    )
}
