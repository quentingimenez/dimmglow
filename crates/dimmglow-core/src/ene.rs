//! Identification of ENE lighting controllers.
//!
//! The registers of the controller are behind a pointer: a word written to command 0x00 selects a
//! register (high byte first), then command 0x81 reads it. Reading therefore writes the pointer,
//! which changes no setting, and only happens once the chip has shown the ENE signature.

use crate::bus::{Address, Bus, BusError, SmBus};

const SELECT_REGISTER: u8 = 0x00;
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

/// The most LEDs that the colour registers of a controller hold (30 bytes, 3 per LED).
const MAX_LEDS: u8 = 10;

/// Controller names whose registers are known.
const KNOWN_NAMES: [&str; 3] = ["DIMM_LED-0102", "DIMM_LED-0103", "AUDA0-E6K5-0101"];

/// The effects of the chip, by mode number.
const MODE_NAMES: [&str; 15] = [
    "off",
    "static",
    "breathing",
    "flashing",
    "spectrum cycle",
    "rainbow",
    "spectrum breathing",
    "chase fade",
    "spectrum chase fade",
    "chase",
    "spectrum chase",
    "spectrum wave",
    "rainbow pulse chase",
    "random flicker",
    "double fade",
];

/// Failures in a row after which the bus is left alone.
const MAX_FAILURES: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Controller {
    pub address: Address,
    pub name: String,
    pub leds: u8,
    /// Whether the colours come from software instead of an effect of the chip.
    pub direct: bool,
    pub mode: u8,
    pub speed: u8,
    pub direction: u8,
}

impl Controller {
    /// Whether DimmGlow knows this controller well enough to change its settings.
    pub fn is_supported(&self) -> bool {
        KNOWN_NAMES.contains(&self.name.as_str()) && (1..=MAX_LEDS).contains(&self.leds)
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

/// The name of an effect of the chip, or `None` for a mode that DimmGlow does not know.
pub fn mode_name(mode: u8) -> Option<&'static str> {
    MODE_NAMES.get(usize::from(mode)).copied()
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
    Ok(Probe::Ene(Controller {
        address,
        name: read_text(bus, address, NAME)?,
        leds: read_register(bus, address, LED_COUNT)?,
        direct: read_register(bus, address, DIRECT)? != 0,
        mode: read_register(bus, address, MODE)?,
        speed: read_register(bus, address, SPEED)?,
        direction: read_register(bus, address, DIRECTION)?,
    }))
}

fn answers(bus: &mut impl SmBus, address: Address) -> Result<bool, BusError> {
    match bus.read_byte(address) {
        Ok(_) => Ok(true),
        Err(BusError::NoDevice) => Ok(false),
        Err(error) => Err(error),
    }
}

fn read_register(bus: &mut impl SmBus, address: Address, register: u16) -> Result<u8, BusError> {
    bus.write_word_data(address, SELECT_REGISTER, register.swap_bytes())?;
    bus.read_byte_data(address, READ_REGISTER)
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
        };
        assert_eq!(probe(&mut bus, at(0x71)), Ok(Probe::Ene(expected)));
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
            fn write_word_data(&mut self, _: Address, _: u8, _: u16) -> Result<(), BusError> {
                Err(BusError::NoDevice)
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

    impl SmBus for &mut Failing {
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
        fn write_word_data(&mut self, _: Address, _: u8, _: u16) -> Result<(), BusError> {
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

    #[test]
    fn modes_have_a_name() {
        assert_eq!(mode_name(0), Some("off"));
        assert_eq!(mode_name(5), Some("rainbow"));
        assert_eq!(mode_name(14), Some("double fade"));
        assert_eq!(mode_name(15), None);
    }

    proptest! {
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
}
