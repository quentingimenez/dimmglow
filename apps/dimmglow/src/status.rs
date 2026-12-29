//! `dimmglow status`.

use dimmglow_core::bus::{Bus, BusError};
use dimmglow_core::effect::Mode;
use dimmglow_core::ene::{Controller, Probe, Scan, scan};
use dimmglow_core::smbios::MemoryModule;

pub fn run(modules: &[MemoryModule], bus: &mut impl Bus) -> Result<String, BusError> {
    Ok(render(modules, &scan(bus)?))
}

fn render(modules: &[MemoryModule], scan: &Scan) -> String {
    let mut lines = vec!["Memory modules:".to_owned()];
    if modules.is_empty() {
        lines.push("  none reported by the firmware".into());
    }
    for MemoryModule {
        bank,
        slot,
        manufacturer,
        part_number,
    } in modules
    {
        lines.push(format!("  {bank} {slot}: {manufacturer} {part_number}"));
    }

    lines.push("Lighting controllers:".into());
    for (address, probe) in &scan.found {
        lines.push(match probe {
            Probe::Ene(controller) => format!("  {address}: {}", describe(controller)),
            Probe::Other | Probe::Empty => format!("  {address}: not a lighting controller"),
        });
    }
    for (address, error) in &scan.failed {
        lines.push(format!("  {address}: {error}"));
    }
    if scan.unassigned {
        lines.push("  0x77: at least one module has no address yet".into());
    } else if scan.found.is_empty() && scan.failed.is_empty() {
        lines.push("  none found".into());
    }
    lines.join("\n") + "\n"
}

fn describe(controller: &Controller) -> String {
    let Controller {
        name,
        leds,
        mode,
        speed,
        direction,
        ..
    } = controller;
    let mode = if controller.direct {
        format!("controlled by software (mode {mode})")
    } else {
        format!(
            "mode {mode} ({})",
            Mode::from_number(*mode).map_or("unknown", Mode::name)
        )
    };
    let support = if controller.is_supported() {
        ""
    } else {
        ", not supported"
    };
    format!("{name}, {leds} LEDs, {mode}, speed {speed}, direction {direction}{support}")
}

#[cfg(test)]
mod tests {
    use dimmglow_core::bus::Address;
    use dimmglow_core::fake::{FakeBus, FakeChip};

    use super::*;

    fn module(slot: &str, manufacturer: &str) -> MemoryModule {
        MemoryModule {
            bank: "P0 CHANNEL A".into(),
            slot: slot.into(),
            manufacturer: manufacturer.into(),
            part_number: "F5-6000J3038F16G".into(),
        }
    }

    fn at(address: u8) -> Address {
        Address::new(address).unwrap()
    }

    fn controller(address: u8, name: &str) -> (Address, Probe) {
        let controller = Controller {
            address: at(address),
            name: name.into(),
            leds: 8,
            direct: false,
            mode: 5,
            speed: 2,
            direction: 0,
            colors: vec![],
            double_fade: false,
        };
        (at(address), Probe::Ene(controller))
    }

    #[test]
    fn scans_the_bus_it_is_given() {
        let mut bus = FakeBus::default().with(0x73, FakeChip::new("AUDA0-E6K5-0101", 8));
        assert!(
            run(&[], &mut bus)
                .unwrap()
                .contains("0x73: AUDA0-E6K5-0101, 8 LEDs")
        );
        bus.failure = Some(BusError::Busy);
        assert_eq!(run(&[], &mut bus), Err(BusError::Busy));
    }

    #[test]
    fn shows_modules_and_controllers() {
        let scan = Scan {
            unassigned: false,
            found: vec![
                controller(0x70, "AUDA0-E6K5-0101"),
                (at(0x74), Probe::Other),
            ],
            failed: vec![],
        };
        assert_eq!(
            render(&[module("DIMM 1", "G Skill Intl")], &scan),
            "Memory modules:\n\
             \x20 P0 CHANNEL A DIMM 1: G Skill Intl F5-6000J3038F16G\n\
             Lighting controllers:\n\
             \x20 0x70: AUDA0-E6K5-0101, 8 LEDs, mode 5 (rainbow), speed 2, direction 0\n\
             \x20 0x74: not a lighting controller\n"
        );
    }

    #[test]
    fn shows_what_is_unusual() {
        let (address, probe) = controller(0x70, "SOMETHING-ELSE");
        let Probe::Ene(mut unknown) = probe else {
            unreachable!()
        };
        unknown.direct = true;
        unknown.mode = 99;
        let scan = Scan {
            unassigned: true,
            found: vec![(address, Probe::Ene(unknown))],
            failed: vec![(at(0x71), BusError::Busy)],
        };
        assert_eq!(
            render(&[], &scan),
            "Memory modules:\n\
             \x20 none reported by the firmware\n\
             Lighting controllers:\n\
             \x20 0x70: SOMETHING-ELSE, 8 LEDs, controlled by software (mode 99), speed 2, direction 0, not supported\n\
             \x20 0x71: another program is using the SMBus\n\
             \x20 0x77: at least one module has no address yet\n"
        );
    }

    #[test]
    fn says_when_there_is_no_controller() {
        let scan = Scan {
            unassigned: false,
            found: vec![],
            failed: vec![],
        };
        assert!(render(&[], &scan).ends_with("Lighting controllers:\n  none found\n"));
    }

    #[test]
    fn names_an_unknown_mode() {
        let (address, probe) = controller(0x70, "AUDA0-E6K5-0101");
        let Probe::Ene(mut controller) = probe else {
            unreachable!()
        };
        controller.mode = 99;
        let scan = Scan {
            unassigned: false,
            found: vec![(address, Probe::Ene(controller))],
            failed: vec![],
        };
        assert!(render(&[], &scan).contains("mode 99 (unknown), speed 2"));
    }
}
