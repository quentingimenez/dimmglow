//! ENE lighting controllers: identification and settings.
//!
//! The registers of the controller are behind a pointer: a word written to command 0x00 selects a
//! register (high byte first), then command 0x81 reads it. Reading therefore writes the pointer,
//! which changes no setting, and only happens once the chip has shown the ENE signature.

use std::fmt;

use crate::bus::{Address, Bus, BusError, SmBus};
use crate::effect::{Color, Effect, Mode, Speed};

const SELECT_REGISTER: u8 = 0x00;
const WRITE_REGISTER: u8 = 0x01;
/// Writes several registers in a row.
const WRITE_REGISTERS: u8 = 0x03;
const READ_REGISTER: u8 = 0x81;
const SIGNATURE: std::ops::RangeInclusive<u8> = 0xA0..=0xAF;

const NAME: u16 = 0x1000;
const TEXT_LENGTH: u16 = 16;
/// Some Micron modules pass the signature test but are no lighting controller.
const MICRON: u16 = 0x1030;
const LED_COUNT: u16 = 0x1C02;
const DIRECT: u16 = 0x8020;
const MODE: u16 = 0x8021;
const SPEED: u16 = 0x8022;
const DIRECTION: u16 = 0x8023;
/// Counts the steps of the effect that plays, from 0 at each turn. Seen on real memory.
const STEP: u16 = 0x80F4;

/// The zones of the controller, of which one kind tells that it plays `double-fade`.
const ZONES: std::ops::Range<u16> = 0x1C13..0x1C1B;
const DOUBLE_FADE_ZONE: u8 = 0x0E;

const APPLY: u16 = 0x80A0;
const APPLY_NOW: u8 = 0x01;
/// Stores the settings in the memory of the chip, which wears out: once per choice of the user.
const APPLY_AND_STORE: u8 = 0xAA;

/// What differs from one controller to another.
struct Layout {
    /// The first register of the effect colours: red, blue, then green for each LED.
    colors: u16,
    /// The same for the colours that software gives.
    direct: u16,
    /// How many LEDs in a row one transfer may paint: what was tried on real memory.
    block: usize,
    max_leds: u8,
}

/// The layout of a controller whose registers are known.
fn layout(name: &str) -> Option<Layout> {
    match name {
        "DIMM_LED-0102" | "DIMM_LED-0103" => Some(Layout {
            colors: 0x8010,
            direct: 0x8000,
            block: 1,
            max_leds: 5,
        }),
        "AUDA0-E6K5-0101" => Some(Layout {
            colors: 0x8160,
            direct: 0x8100,
            block: 8,
            max_leds: 10,
        }),
        _ => None,
    }
}

/// Failures in a row after which the bus is left alone.
const MAX_FAILURES: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Controller {
    pub address: Address,
    pub name: String,
    pub leds: u8,
    /// Whether the colours come from software instead of an effect of the chip.
    pub direct: bool,
    pub mode: u8,
    pub speed: u8,
    pub direction: u8,
    /// The effect colour of each LED, or nothing when the registers are unknown.
    pub colors: Vec<Color>,
    /// Whether the chip plays the `double-fade` effect.
    pub double_fade: bool,
}

impl Controller {
    /// Whether DimmGlow knows this controller well enough to change its settings.
    pub fn is_supported(&self) -> bool {
        self.layout().is_some()
    }

    /// The effect that the chip plays by itself, when its settings make sense.
    pub fn effect(&self) -> Option<Effect> {
        let mode = Mode::from_number(self.mode).filter(|_| !self.direct)?;
        let colors = if mode.has_colors() {
            self.colors.clone()
        } else {
            Vec::new()
        };
        let speed = Speed::from_number(self.speed).filter(|_| mode.has_speed());
        let reverse = mode.has_direction() && self.direction != 0;
        Effect::new(mode, colors, speed, reverse).ok()
    }

    /// The register of each LED for the colours that software gives, or nothing when unknown.
    pub(crate) fn direct_registers(&self) -> Option<Vec<u16>> {
        let registers = |layout: Layout| (layout.direct..).step_by(3).take(self.leds.into());
        Some(registers(self.layout()?).collect())
    }

    /// How many LEDs in a row one transfer may paint, or nothing when unknown.
    pub(crate) fn direct_block(&self) -> Option<usize> {
        Some(self.layout()?.block)
    }

    fn layout(&self) -> Option<Layout> {
        layout(&self.name).filter(|layout| (1..=layout.max_leds).contains(&self.leds))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Probe {
    /// Nothing answers at this address.
    Empty,
    /// Something answers, but it is not an ENE lighting controller.
    Other,
    Ene(Controller),
}

/// Whether an effect outlives a power cut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Storage {
    /// Until the memory loses its power.
    Temporary,
    /// Written to the memory of the chip, which wears out: never do this in a loop.
    Stored,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApplyError {
    Bus(BusError),
    Unsupported,
    UnsupportedEffect(Mode),
    /// The effect does not have as many colours as the module has LEDs.
    ColorCount(u8),
    /// The chip did not keep the settings, so nothing was stored.
    NotKept,
}

impl From<BusError> for ApplyError {
    fn from(error: BusError) -> Self {
        Self::Bus(error)
    }
}

impl fmt::Display for ApplyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bus(error) => error.fmt(f),
            Self::Unsupported => write!(f, "this controller is not supported"),
            Self::UnsupportedEffect(mode) => {
                write!(f, "this controller does not play `{}`", mode.name())
            }
            Self::ColorCount(leds) => {
                write!(f, "give one colour, or one for each of the {leds} LEDs")
            }
            Self::NotKept => write!(
                f,
                "the settings did not stay, another program probably controls the lighting"
            ),
        }
    }
}

impl std::error::Error for ApplyError {}

/// The registers to set for an effect, and their values.
struct Settings {
    colors: Vec<(u16, [u8; 3])>,
    modes: [(u16, u8); 4],
}

impl Settings {
    fn new(controller: &Controller, effect: &Effect) -> Result<Self, ApplyError> {
        let layout = controller.layout().ok_or(ApplyError::Unsupported)?;
        if effect.mode() == Mode::DoubleFade && !controller.double_fade {
            return Err(ApplyError::UnsupportedEffect(effect.mode()));
        }
        let colors = effect
            .colors_for(controller.leds)
            .ok_or(ApplyError::ColorCount(controller.leds))?;
        let bytes = colors.iter().copied().map(color_bytes);
        Ok(Self {
            colors: (layout.colors..).step_by(3).zip(bytes).collect(),
            modes: [
                (DIRECT, 0),
                (MODE, effect.mode().number()),
                (SPEED, effect.speed() as u8),
                (DIRECTION, effect.reverse().into()),
            ],
        })
    }

    /// Fails with [`ApplyError::NotKept`] when the chip has other settings.
    fn check(&self, bus: &mut impl SmBus, address: Address) -> Result<(), ApplyError> {
        let colors = self
            .colors
            .iter()
            .flat_map(|&(register, bytes)| (register..).zip(bytes));
        for (register, value) in self.modes.into_iter().chain(colors) {
            if read_register(bus, address, register)? != value {
                return Err(ApplyError::NotKept);
            }
        }
        Ok(())
    }
}

/// Makes a controller play an effect by itself, until the memory loses its power.
///
/// Another program can only undo it once the bus is free: see [`confirm`].
pub fn apply(
    bus: &mut impl Bus,
    controller: &Controller,
    effect: &Effect,
) -> Result<(), ApplyError> {
    let settings = Settings::new(controller, effect)?;
    let address = controller.address;
    let mut bus = bus.lock()?;
    for &(register, bytes) in &settings.colors {
        write_bytes(&mut bus, address, register, &bytes)?;
    }
    for (register, value) in settings.modes {
        write_register(&mut bus, address, register, value)?;
    }
    write_register(&mut bus, address, APPLY, APPLY_NOW)?;
    settings.check(&mut bus, address)
}

/// Checks that an applied effect is still there, then stores it if asked.
///
/// Leave some time after [`apply`], so that a program which controls the lighting too shows up.
pub fn confirm(
    bus: &mut impl Bus,
    controller: &Controller,
    effect: &Effect,
    storage: Storage,
) -> Result<(), ApplyError> {
    let settings = Settings::new(controller, effect)?;
    let address = controller.address;
    let mut bus = bus.lock()?;
    settings.check(&mut bus, address)?;
    if storage == Storage::Stored {
        write_register(&mut bus, address, APPLY, APPLY_AND_STORE)?;
    }
    Ok(())
}

/// Gives colours to LEDs, in software mode: each block starts at a register and goes in one
/// transfer. With `take`, the controller enters that mode once it has them: do so the first time.
/// Nothing is stored.
pub(crate) fn paint(
    bus: &mut impl Bus,
    address: Address,
    blocks: &[(u16, &[Color])],
    take: bool,
) -> Result<(), BusError> {
    let mut bus = bus.lock()?;
    for &(register, colors) in blocks {
        let bytes: Vec<u8> = colors.iter().copied().flat_map(color_bytes).collect();
        write_bytes(&mut bus, address, register, &bytes)?;
    }
    if take {
        write_register(&mut bus, address, DIRECT, 1)?;
        write_register(&mut bus, address, APPLY, APPLY_NOW)?;
    }
    Ok(())
}

/// Whether a controller is still in software mode, with this colour in this register.
pub(crate) fn is_painted(
    bus: &mut impl Bus,
    address: Address,
    register: u16,
    color: Color,
) -> Result<bool, BusError> {
    let mut bus = bus.lock()?;
    Ok(read_register(&mut bus, address, DIRECT)? == 1
        && read_color(&mut bus, address, register)? == color)
}

/// Ends the software mode: the chip plays its own effect again.
pub(crate) fn give_back(bus: &mut impl Bus, address: Address) -> Result<(), BusError> {
    let mut bus = bus.lock()?;
    write_register(&mut bus, address, DIRECT, 0)?;
    write_register(&mut bus, address, APPLY, APPLY_NOW)
}

/// The step where the effect of a controller is.
///
/// Only ask a controller that a [`scan`] found: reading selects a register of the chip.
pub fn step(bus: &mut impl Bus, address: Address) -> Result<u8, BusError> {
    read_register(&mut bus.lock()?, address, STEP)
}

/// What answers at every lighting address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scan {
    /// Whether modules still wait for an address of their own.
    pub unassigned: bool,
    pub found: Vec<(Address, Probe)>,
    pub failed: Vec<(Address, BusError)>,
}

/// Probes every address that a module can own. The bus is locked for one address at a time, so
/// that other programs keep their turn. Gives up after three failures in a row.
pub fn scan(bus: &mut impl Bus) -> Result<Scan, BusError> {
    let unassigned = has_unassigned(&mut bus.lock()?)?;
    let mut scan = Scan {
        unassigned,
        found: Vec::new(),
        failed: Vec::new(),
    };
    let mut failures = 0;
    for address in Address::assignable() {
        match bus
            .lock()
            .and_then(|mut locked| probe(&mut locked, address))
        {
            Ok(result) => {
                failures = 0;
                if result != Probe::Empty {
                    scan.found.push((address, result));
                }
            }
            Err(error) => {
                failures += 1;
                scan.failed.push((address, error));
                if failures == MAX_FAILURES {
                    break;
                }
            }
        }
    }
    Ok(scan)
}

/// Whether modules still wait for an address of their own.
fn has_unassigned(bus: &mut impl SmBus) -> Result<bool, BusError> {
    answers(bus, Address::UNASSIGNED)
}

/// Identifies what is at `address`, without changing any setting.
fn probe(bus: &mut impl SmBus, address: Address) -> Result<Probe, BusError> {
    if !answers(bus, address)? {
        return Ok(Probe::Empty);
    }
    for (expected, command) in (0..).zip(SIGNATURE) {
        if bus.read_byte_data(address, command)? != expected {
            return Ok(Probe::Other);
        }
    }
    if read_text(bus, address, MICRON)? == "Micron" {
        return Ok(Probe::Other);
    }
    let mut controller = Controller {
        address,
        name: read_text(bus, address, NAME)?,
        leds: read_register(bus, address, LED_COUNT)?,
        direct: read_register(bus, address, DIRECT)? != 0,
        mode: read_register(bus, address, MODE)?,
        speed: read_register(bus, address, SPEED)?,
        direction: read_register(bus, address, DIRECTION)?,
        colors: Vec::new(),
        double_fade: has_zone(bus, address, DOUBLE_FADE_ZONE)?,
    };
    if let Some(layout) = controller.layout() {
        for register in (layout.colors..).step_by(3).take(controller.leds.into()) {
            let color = read_color(bus, address, register)?;
            controller.colors.push(color);
        }
    }
    Ok(Probe::Ene(controller))
}

fn answers(bus: &mut impl SmBus, address: Address) -> Result<bool, BusError> {
    match bus.read_byte(address) {
        Ok(_) => Ok(true),
        Err(BusError::NoDevice) => Ok(false),
        Err(error) => Err(error),
    }
}

fn read_register(bus: &mut impl SmBus, address: Address, register: u16) -> Result<u8, BusError> {
    select(bus, address, register)?;
    bus.read_byte_data(address, READ_REGISTER)
}

fn write_register(
    bus: &mut impl SmBus,
    address: Address,
    register: u16,
    value: u8,
) -> Result<(), BusError> {
    select(bus, address, register)?;
    bus.write_byte_data(address, WRITE_REGISTER, value)
}

/// The registers of a colour, in the order of the chip.
fn color_bytes(color: Color) -> [u8; 3] {
    [color.red, color.blue, color.green]
}

fn read_color(bus: &mut impl SmBus, address: Address, register: u16) -> Result<Color, BusError> {
    Ok(Color {
        red: read_register(bus, address, register)?,
        blue: read_register(bus, address, register + 1)?,
        green: read_register(bus, address, register + 2)?,
    })
}

fn write_bytes(
    bus: &mut impl SmBus,
    address: Address,
    register: u16,
    bytes: &[u8],
) -> Result<(), BusError> {
    select(bus, address, register)?;
    bus.write_block_data(address, WRITE_REGISTERS, bytes)
}

fn select(bus: &mut impl SmBus, address: Address, register: u16) -> Result<(), BusError> {
    bus.write_word_data(address, SELECT_REGISTER, register.swap_bytes())
}

fn has_zone(bus: &mut impl SmBus, address: Address, zone: u8) -> Result<bool, BusError> {
    for register in ZONES {
        if read_register(bus, address, register)? == zone {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Reads a text that ends at its first zero byte, with `?` for what a terminal cannot print.
fn read_text(bus: &mut impl SmBus, address: Address, start: u16) -> Result<String, BusError> {
    let mut text = String::new();
    for register in start..start + TEXT_LENGTH {
        match read_register(bus, address, register)? {
            0 => break,
            byte if byte == b' ' || byte.is_ascii_graphic() => text.push(byte.into()),
            _ => text.push('?'),
        }
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::fake::{FakeBus, FakeChip};

    const DDR5: &str = "AUDA0-E6K5-0101";

    fn at(address: u8) -> Address {
        Address::new(address).unwrap()
    }

    fn controller(probe: Probe) -> Controller {
        match probe {
            Probe::Ene(controller) => controller,
            other => panic!("expected a controller, got {other:?}"),
        }
    }

    #[test]
    fn reads_the_settings_of_a_controller() {
        let chip = FakeChip::new(DDR5, 8)
            .with(0x8020, 1)
            .with(0x8021, 5)
            .with(0x8022, 2)
            .with(0x8023, 3);
        let mut bus = FakeBus::default().with(0x71, chip);
        let expected = Controller {
            address: at(0x71),
            name: DDR5.into(),
            leds: 8,
            direct: true,
            mode: 5,
            speed: 2,
            direction: 3,
            colors: vec![Color::BLACK; 8],
            double_fade: false,
        };
        assert_eq!(probe(&mut bus, at(0x71)), Ok(Probe::Ene(expected)));
    }

    #[test]
    fn reads_the_colors_that_an_effect_left() {
        let colors: Vec<Color> = (1..=5)
            .map(|i| Color {
                red: i,
                green: 10 * i,
                blue: 20 * i,
            })
            .collect();
        for name in ["DIMM_LED-0103", DDR5] {
            let mut bus = FakeBus::default().with(0x70, FakeChip::new(name, 5));
            let before = controller(probe(&mut bus, at(0x70)).unwrap());
            let effect = Effect::new(Mode::Static, colors.clone(), None, false).unwrap();
            apply(&mut bus, &before, &effect).unwrap();
            assert_eq!(
                controller(probe(&mut bus, at(0x70)).unwrap()).colors,
                colors
            );
        }
    }

    #[test]
    fn knows_the_effect_that_it_was_given() {
        for mode in Mode::ALL {
            let colors = if mode.has_colors() {
                vec!["102030".parse().unwrap(); 8]
            } else {
                vec![]
            };
            let speed = mode.has_speed().then_some(Speed::Slowest);
            let effect = Effect::new(mode, colors, speed, mode.has_direction()).unwrap();
            let mut chip = FakeChip::new(DDR5, 8);
            chip.registers.insert(0x1C13, DOUBLE_FADE_ZONE);
            let mut bus = FakeBus::default().with(0x70, chip);
            let before = controller(probe(&mut bus, at(0x70)).unwrap());
            apply(&mut bus, &before, &effect).unwrap();
            let after = controller(probe(&mut bus, at(0x70)).unwrap());
            assert_eq!(after.effect(), Some(effect));
        }
    }

    #[test]
    fn colors_from_software_and_unknown_numbers_are_no_effect() {
        let effect = |register, value| {
            let chip = FakeChip::new(DDR5, 8).with(0x8021, 5).with(register, value);
            let mut bus = FakeBus::default().with(0x70, chip);
            controller(probe(&mut bus, at(0x70)).unwrap()).effect()
        };
        assert_eq!(effect(0x8020, 1), None);
        assert_eq!(effect(0x8021, 99), None);
        // An unknown speed is shown as the normal one.
        assert_eq!(
            effect(0x8022, 9),
            Some(Effect::new(Mode::Rainbow, vec![], None, false).unwrap())
        );
    }

    #[test]
    fn the_colors_of_an_unknown_controller_are_not_read() {
        for (name, leds) in [("AUDA0-E6K5-9999", 8), (DDR5, 11), (DDR5, 0)] {
            let mut bus = FakeBus::default().with(0x70, FakeChip::new(name, leds));
            assert_eq!(controller(probe(&mut bus, at(0x70)).unwrap()).colors, []);
        }
    }

    #[test]
    fn an_effect_of_the_chip_is_not_direct() {
        let mut bus = FakeBus::default().with(0x70, FakeChip::new(DDR5, 8));
        assert!(!controller(probe(&mut bus, at(0x70)).unwrap()).direct);
    }

    #[test]
    fn nothing_is_written_to_a_chip_without_the_signature() {
        for wrong in 0..16 {
            let mut chip = FakeChip::new(DDR5, 8);
            chip.signature[wrong] ^= 0x10;
            let mut bus = FakeBus::default().with(0x70, chip);
            assert_eq!(probe(&mut bus, at(0x70)), Ok(Probe::Other));
            assert_eq!(bus.writes, []);
        }
    }

    #[test]
    fn an_empty_address_receives_one_read_and_no_write() {
        let mut bus = FakeBus::default();
        assert_eq!(probe(&mut bus, at(0x70)), Ok(Probe::Empty));
        assert_eq!((bus.transfers, bus.writes.len()), (1, 0));
    }

    #[test]
    fn a_micron_chip_is_not_a_controller() {
        let mut chip = FakeChip::new(DDR5, 8);
        for (register, byte) in (0x1030..).zip(*b"Micron") {
            chip.registers.insert(register, byte);
        }
        let mut bus = FakeBus::default().with(0x70, chip);
        assert_eq!(probe(&mut bus, at(0x70)), Ok(Probe::Other));
    }

    #[test]
    fn a_failed_transfer_is_reported_at_once() {
        let mut bus = FakeBus {
            failure: Some(BusError::Transfer(5)),
            ..FakeBus::default()
        };
        assert_eq!(probe(&mut bus, at(0x70)), Err(BusError::Transfer(5)));
        assert_eq!(bus.transfers, 1);
        assert_eq!(has_unassigned(&mut bus), Err(BusError::Transfer(5)));
    }

    #[test]
    fn a_chip_that_vanishes_midway_is_an_error() {
        struct Vanishing(FakeBus);
        impl SmBus for Vanishing {
            fn read_byte(&mut self, address: Address) -> Result<u8, BusError> {
                self.0.read_byte(address)
            }
            fn read_byte_data(&mut self, _: Address, _: u8) -> Result<u8, BusError> {
                Err(BusError::NoDevice)
            }
            fn write_byte_data(&mut self, _: Address, _: u8, _: u8) -> Result<(), BusError> {
                unreachable!()
            }
            fn write_word_data(&mut self, _: Address, _: u8, _: u16) -> Result<(), BusError> {
                Err(BusError::NoDevice)
            }
            fn write_block_data(&mut self, _: Address, _: u8, _: &[u8]) -> Result<(), BusError> {
                unreachable!()
            }
        }
        let mut bus = Vanishing(FakeBus::default().with(0x70, FakeChip::new(DDR5, 8)));
        assert_eq!(probe(&mut bus, at(0x70)), Err(BusError::NoDevice));
    }

    #[test]
    fn modules_without_an_address_are_seen() {
        assert_eq!(has_unassigned(&mut FakeBus::default()), Ok(false));
        let mut bus = FakeBus::default().with(0x77, FakeChip::new(DDR5, 8));
        assert_eq!(has_unassigned(&mut bus), Ok(true));
        assert_eq!(bus.writes, []);
    }

    #[test]
    fn only_known_controllers_with_a_sane_led_count_are_supported() {
        let supported = |name: &str, leds| {
            let mut bus = FakeBus::default().with(0x70, FakeChip::new(name, leds));
            controller(probe(&mut bus, at(0x70)).unwrap()).is_supported()
        };
        assert!(supported("DIMM_LED-0102", 5));
        assert!(supported("DIMM_LED-0103", 5));
        assert!(supported(DDR5, 1));
        assert!(supported(DDR5, 10));
        assert!(!supported("DIMM_LED-0102", 6));
        assert!(!supported(DDR5, 0));
        assert!(!supported(DDR5, 11));
        assert!(!supported("AUMA0-E6K5-0106", 8));
        assert!(!supported("", 8));
    }

    #[test]
    fn a_scan_finds_each_controller_and_locks_each_address_apart() {
        let mut other = FakeChip::new(DDR5, 8);
        other.signature = [0; 16];
        let mut bus = FakeBus::default()
            .with(0x70, FakeChip::new(DDR5, 8))
            .with(0x73, FakeChip::new(DDR5, 8))
            .with(0x75, other);
        let scan = scan(&mut bus).unwrap();
        let found: Vec<_> = scan
            .found
            .iter()
            .map(|(address, probe)| (address.get(), matches!(probe, Probe::Ene(_))))
            .collect();
        assert_eq!(found, [(0x70, true), (0x73, true), (0x75, false)]);
        assert_eq!((scan.unassigned, scan.failed.len()), (false, 0));
        // The shared address, then the seven that a module can own.
        assert_eq!(bus.locks, 8);
    }

    #[test]
    fn a_scan_sees_modules_without_an_address() {
        let mut bus = FakeBus::default().with(0x77, FakeChip::new(DDR5, 8));
        let scan = scan(&mut bus).unwrap();
        assert!(scan.unassigned);
        assert_eq!(scan.found, []);
        assert_eq!(bus.writes, []);
    }

    /// Fails at the addresses it is given, and finds nothing elsewhere.
    struct Failing(Vec<u8>);

    impl Bus for Failing {
        type Locked<'a> = &'a mut Failing;
        fn lock(&mut self) -> Result<&mut Failing, BusError> {
            Ok(self)
        }
    }

    impl SmBus for Failing {
        fn read_byte(&mut self, address: Address) -> Result<u8, BusError> {
            Err(if self.0.contains(&address.get()) {
                BusError::Transfer(1)
            } else {
                BusError::NoDevice
            })
        }
        fn read_byte_data(&mut self, _: Address, _: u8) -> Result<u8, BusError> {
            unreachable!()
        }
        fn write_byte_data(&mut self, _: Address, _: u8, _: u8) -> Result<(), BusError> {
            unreachable!()
        }
        fn write_word_data(&mut self, _: Address, _: u8, _: u16) -> Result<(), BusError> {
            unreachable!()
        }
        fn write_block_data(&mut self, _: Address, _: u8, _: &[u8]) -> Result<(), BusError> {
            unreachable!()
        }
    }

    #[test]
    fn a_scan_gives_up_after_three_failures_in_a_row() {
        let failed = |addresses: &[u8]| {
            let scan = scan(&mut Failing(addresses.to_vec())).unwrap();
            scan.failed
                .iter()
                .map(|(address, _)| address.get())
                .collect::<Vec<_>>()
        };
        assert_eq!(failed(&[0x70, 0x71, 0x72, 0x73]), [0x70, 0x71, 0x72]);
        assert_eq!(
            failed(&[0x70, 0x71, 0x73, 0x74, 0x76]),
            [0x70, 0x71, 0x73, 0x74, 0x76]
        );
    }

    #[test]
    fn a_scan_stops_when_the_shared_address_fails() {
        assert_eq!(scan(&mut Failing(vec![0x77])), Err(BusError::Transfer(1)));
    }

    /// Applies an effect to a chip at 0x72, next to another one at 0x70.
    fn apply_to(
        chip: FakeChip,
        effect: &Effect,
        storage: Storage,
    ) -> (Result<(), ApplyError>, FakeBus) {
        let mut bus = FakeBus::default()
            .with(0x70, FakeChip::new(DDR5, 8))
            .with(0x72, chip);
        let target = controller(probe(&mut bus, at(0x72)).unwrap());
        let result = apply(&mut bus, &target, effect)
            .and_then(|()| confirm(&mut bus, &target, effect, storage));
        assert_eq!(
            bus.chips[&at(0x70)].written,
            [],
            "another module was changed"
        );
        (result, bus)
    }

    fn effect(mode: Mode, colors: &[&str]) -> Effect {
        let colors = colors.iter().map(|color| color.parse().unwrap()).collect();
        Effect::new(mode, colors, None, false).unwrap()
    }

    #[test]
    fn a_static_color_reaches_every_led() {
        let chip = FakeChip::new(DDR5, 8).with(0x8020, 1).with(0x8023, 1);
        let (result, bus) = apply_to(chip, &effect(Mode::Static, &["112233"]), Storage::Temporary);
        assert_eq!(result, Ok(()));
        let chip = &bus.chips[&at(0x72)];
        let settings = [0x8020, 0x8021, 0x8022, 0x8023].map(|register| chip.register(register));
        assert_eq!(settings, [0, 1, 2, 0]);
        // Red, blue, then green.
        let colors: Vec<u8> = (0x8160..0x8160 + 27)
            .map(|register| chip.register(register))
            .collect();
        assert_eq!(colors[..24], [0x11, 0x33, 0x22].repeat(8));
        assert_eq!(colors[24..], [0, 0, 0]);
        assert_eq!(chip.written.last(), Some(&(0x80A0, 0x01)));
        assert_eq!(chip.saves(), 0);
    }

    #[test]
    fn an_older_controller_has_its_colors_elsewhere() {
        let chip = FakeChip::new("DIMM_LED-0102", 5);
        let (result, bus) = apply_to(chip, &effect(Mode::Static, &["010203"]), Storage::Temporary);
        assert_eq!(result, Ok(()));
        assert_eq!(bus.chips[&at(0x72)].register(0x8010), 1);
        assert_eq!(bus.chips[&at(0x72)].register(0x801E), 2);
        assert_eq!(bus.chips[&at(0x72)].register(0x8160), 0);
    }

    #[test]
    fn speed_and_direction_reach_the_chip() {
        let rainbow = Effect::new(Mode::Rainbow, vec![], Some(Speed::Slowest), true).unwrap();
        let (result, bus) = apply_to(FakeChip::new(DDR5, 8), &rainbow, Storage::Temporary);
        assert_eq!(result, Ok(()));
        let chip = &bus.chips[&at(0x72)];
        assert_eq!(
            [0x8021, 0x8022, 0x8023].map(|register| chip.register(register)),
            [5, 4, 1]
        );
    }

    #[test]
    fn storing_happens_once_and_last() {
        let (result, bus) = apply_to(
            FakeChip::new(DDR5, 8),
            &effect(Mode::Off, &[]),
            Storage::Stored,
        );
        assert_eq!(result, Ok(()));
        let chip = &bus.chips[&at(0x72)];
        assert_eq!(chip.saves(), 1);
        assert_eq!(chip.written.last(), Some(&(0x80A0, 0xAA)));
    }

    #[test]
    fn settings_that_do_not_stay_are_never_stored() {
        for stuck in [0x8020, 0x8021, 0x8022, 0x8160, 0x8177] {
            let mut chip = FakeChip::new(DDR5, 8).with(0x8020, 1);
            chip.stuck = Some(stuck);
            let (result, bus) = apply_to(chip, &effect(Mode::Static, &["112233"]), Storage::Stored);
            assert_eq!(result, Err(ApplyError::NotKept), "0x{stuck:04X}");
            assert_eq!(bus.chips[&at(0x72)].saves(), 0);
        }
        let mut chip = FakeChip::new(DDR5, 8);
        chip.stuck = Some(0x8023);
        let reversed = Effect::new(Mode::Rainbow, vec![], None, true).unwrap();
        assert_eq!(
            apply_to(chip, &reversed, Storage::Stored).0,
            Err(ApplyError::NotKept)
        );
    }

    #[test]
    fn settings_undone_once_the_bus_is_free_are_never_stored() {
        for rival in [
            (0x8020, 1),
            (0x8021, 5),
            (0x8022, 0),
            (0x8023, 1),
            (0x8160, 9),
            (0x8177, 9),
        ] {
            for storage in [Storage::Temporary, Storage::Stored] {
                let mut bus = FakeBus::default().with(0x72, FakeChip::new(DDR5, 8));
                let target = controller(probe(&mut bus, at(0x72)).unwrap());
                let red = effect(Mode::Static, &["ff0000"]);
                bus.rival = Some(rival);
                assert_eq!(apply(&mut bus, &target, &red), Ok(()));
                let result = confirm(&mut bus, &target, &red, storage);
                assert_eq!(result, Err(ApplyError::NotKept), "{rival:?}");
                assert_eq!(bus.chips[&at(0x72)].saves(), 0);
            }
        }
    }

    #[test]
    fn a_refused_effect_writes_nothing() {
        let refused = |chip, effect: &Effect| {
            let (result, bus) = apply_to(chip, effect, Storage::Stored);
            assert_eq!(bus.chips[&at(0x72)].written, []);
            result.unwrap_err()
        };
        let red = effect(Mode::Static, &["ff0000"]);
        assert_eq!(
            refused(FakeChip::new("AUMA0-E6K5-0106", 8), &red),
            ApplyError::Unsupported
        );
        assert_eq!(
            refused(FakeChip::new("DIMM_LED-0102", 6), &red),
            ApplyError::Unsupported
        );
        let two = effect(Mode::Static, &["ff0000", "00ff00"]);
        assert_eq!(
            refused(FakeChip::new(DDR5, 8), &two),
            ApplyError::ColorCount(8)
        );
        let double_fade = effect(Mode::DoubleFade, &[]);
        assert_eq!(
            refused(FakeChip::new(DDR5, 8), &double_fade),
            ApplyError::UnsupportedEffect(Mode::DoubleFade)
        );
    }

    #[test]
    fn double_fade_needs_its_zone() {
        for zone in [0x1C13, 0x1C1A] {
            let chip = FakeChip::new(DDR5, 8).with(zone, 0x0E);
            let double_fade = effect(Mode::DoubleFade, &[]);
            assert_eq!(apply_to(chip, &double_fade, Storage::Temporary).0, Ok(()));
        }
    }

    #[test]
    fn a_failed_transfer_ends_the_change() {
        let mut bus = FakeBus::default().with(0x72, FakeChip::new(DDR5, 8));
        let target = controller(probe(&mut bus, at(0x72)).unwrap());
        bus.failure = Some(BusError::Transfer(7));
        bus.transfers = 0;
        let result = apply(&mut bus, &target, &effect(Mode::Off, &[]));
        assert_eq!(result, Err(ApplyError::Bus(BusError::Transfer(7))));
        assert_eq!(bus.transfers, 1);
    }

    #[test]
    fn apply_errors_are_explained() {
        assert_eq!(
            ApplyError::Bus(BusError::Busy).to_string(),
            BusError::Busy.to_string()
        );
        assert_eq!(
            ApplyError::Unsupported.to_string(),
            "this controller is not supported"
        );
        assert_eq!(
            ApplyError::UnsupportedEffect(Mode::DoubleFade).to_string(),
            "this controller does not play `double-fade`"
        );
        assert_eq!(
            ApplyError::ColorCount(8).to_string(),
            "give one colour, or one for each of the 8 LEDs"
        );
        assert!(ApplyError::NotKept.to_string().contains("another program"));
    }

    proptest! {
        /// No effect reaches a register other than the settings, the colours of the LEDs that
        /// exist and the one that applies them.
        #[test]
        fn an_effect_only_writes_its_registers(
            mode in proptest::sample::select(&Mode::ALL[..]),
            leds in 1u8..=10,
            color in any::<[u8; 3]>(),
            stored: bool,
        ) {
            let [red, green, blue] = color;
            let colors = if mode.has_colors() { vec![Color { red, green, blue }] } else { vec![] };
            let effect = Effect::new(mode, colors, None, false).unwrap();
            let storage = if stored { Storage::Stored } else { Storage::Temporary };
            let chip = FakeChip::new(DDR5, leds).with(0x1C13, 0x0E);
            let (result, bus) = apply_to(chip, &effect, storage);
            prop_assert_eq!(result, Ok(()));
            let chip = &bus.chips[&at(0x72)];
            let last_color = 0x8160 + 3 * u16::from(leds);
            let expected = chip.written.iter().all(|&(register, value)| match register {
                0x8020..=0x8023 => true,
                0x80A0 => value == 0x01 || value == 0xAA,
                _ => (0x8160..last_color).contains(&register),
            });
            prop_assert!(expected);
            prop_assert_eq!(chip.saves(), usize::from(stored));
        }

        /// Whatever a chip answers, a probe only moves its register pointer, and the name it
        /// reports is safe to print in a terminal.
        #[test]
        fn a_probe_never_changes_a_setting(
            name in proptest::collection::vec(any::<u8>(), 16),
            settings in any::<[u8; 5]>(),
        ) {
            let mut chip = FakeChip::new("", settings[0]);
            for (register, byte) in (0x1000..).zip(name) {
                chip.registers.insert(register, byte);
            }
            for (register, value) in (0x8020..).zip(&settings[1..]) {
                chip.registers.insert(register, *value);
            }
            let before = chip.registers.clone();
            let mut bus = FakeBus::default().with(0x73, chip);
            let found = controller(probe(&mut bus, at(0x73)).unwrap());
            prop_assert!(found.name.chars().all(|c| c == ' ' || c.is_ascii_graphic()));
            prop_assert!(bus.writes.iter().all(|&(a, command, _)| a == at(0x73) && command == 0x00));
            prop_assert_eq!(&bus.chips[&at(0x73)].registers, &before);
        }
    }

    #[test]
    fn reads_the_step_without_setting_anything() {
        let chip = FakeChip::new(DDR5, 8).with(0x80F4, 42);
        let mut bus = FakeBus::default().with(0x71, chip);
        assert_eq!(step(&mut bus, at(0x71)), Ok(42));
        assert_eq!(bus.writes, [(at(0x71), 0x00, 0xF480)]);
        assert_eq!(bus.chips[&at(0x71)].written, []);
        assert_eq!(step(&mut bus, at(0x70)), Err(BusError::NoDevice));
    }
}
