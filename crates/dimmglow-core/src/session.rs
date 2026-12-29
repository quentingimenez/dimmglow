//! Changing the lighting of several modules at once.

use std::fmt;
use std::thread;
use std::time::{Duration, Instant};

use crate::bus::{Address, Bus, BusError};
use crate::effect::Effect;
use crate::ene::{ApplyError, Controller, Probe, Storage, apply, confirm, scan};

/// How long a program that controls the lighting too has to show up.
pub const SETTLE: Duration = Duration::from_secs(1);

/// A module that changed, and when.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Changed {
    pub address: Address,
    pub applied: Instant,
    /// Absent when the effect was not stored.
    pub stored: Option<Instant>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChangeError {
    Bus(BusError),
    /// No controller was chosen among those found.
    Nothing,
    Module {
        address: Address,
        error: ApplyError,
        /// The modules that kept the effect before this one failed.
        done: Vec<Address>,
    },
}

impl From<BusError> for ChangeError {
    fn from(error: BusError) -> Self {
        Self::Bus(error)
    }
}

impl fmt::Display for ChangeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bus(error) => error.fmt(f),
            Self::Nothing => write!(f, "no lighting controller to change"),
            Self::Module { address, error, .. } => write!(f, "{address}: {error}"),
        }
    }
}

impl std::error::Error for ChangeError {}

/// The lighting controllers of the memory.
pub fn controllers(bus: &mut impl Bus) -> Result<Vec<Controller>, BusError> {
    let found = scan(bus)?.found.into_iter();
    Ok(found
        .filter_map(|(_, probe)| match probe {
            Probe::Ene(controller) => Some(controller),
            Probe::Empty | Probe::Other => None,
        })
        .collect())
}

/// Makes the controllers for which `choose` gives an effect play it, and tells which ones changed.
///
/// Nothing is stored before every module took its effect and kept it for `settle`.
pub fn change(
    bus: &mut impl Bus,
    choose: impl Fn(&Controller) -> Option<Effect>,
    storage: Storage,
    settle: Duration,
) -> Result<Vec<Changed>, ChangeError> {
    let chosen: Vec<(Controller, Effect)> = controllers(bus)?
        .into_iter()
        .filter_map(|controller| choose(&controller).map(|effect| (controller, effect)))
        .collect();
    if chosen.is_empty() {
        return Err(ChangeError::Nothing);
    }

    let mut applied = Vec::new();
    for (controller, effect) in &chosen {
        apply(bus, controller, effect).map_err(|error| ChangeError::Module {
            address: controller.address,
            error,
            done: Vec::new(),
        })?;
        applied.push(Instant::now());
    }
    thread::sleep(settle);
    let mut done: Vec<Changed> = Vec::new();
    for ((controller, effect), applied) in chosen.iter().zip(applied) {
        let address = controller.address;
        if let Err(error) = confirm(bus, controller, effect, storage) {
            return Err(ChangeError::Module {
                address,
                error,
                done: done.iter().map(|changed| changed.address).collect(),
            });
        }
        done.push(Changed {
            address,
            applied,
            stored: (storage == Storage::Stored).then(Instant::now),
        });
    }
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effect::{Color, Mode};
    use crate::fake::{FakeBus, FakeChip};

    const NOW: Duration = Duration::ZERO;

    fn at(address: u8) -> Address {
        Address::new(address).unwrap()
    }

    fn two_modules() -> FakeBus {
        let chip = FakeChip::new("AUDA0-E6K5-0101", 8);
        FakeBus::default().with(0x70, chip.clone()).with(0x72, chip)
    }

    fn addresses(done: Result<Vec<Changed>, ChangeError>) -> Result<Vec<Address>, ChangeError> {
        done.map(|done| done.iter().map(|changed| changed.address).collect())
    }

    #[test]
    fn tells_when_each_module_took_its_effect() {
        let settle = Duration::from_millis(30);
        for storage in [Storage::Temporary, Storage::Stored] {
            let before = Instant::now();
            let done = change(
                &mut two_modules(),
                |_| Some(fixed("ff0000")),
                storage,
                settle,
            );
            let [first, second] = done.unwrap()[..] else {
                panic!("two modules")
            };
            assert!(before <= first.applied && first.applied <= second.applied);
            for module in [first, second] {
                assert!(module.applied.elapsed() >= settle);
                assert_eq!(module.stored.is_some(), storage == Storage::Stored);
                assert!(module.stored.is_none_or(|at| at - module.applied >= settle));
            }
        }
    }

    fn fixed(color: &str) -> Effect {
        let color: Color = color.parse().unwrap();
        Effect::new(Mode::Static, vec![color], None, false).unwrap()
    }

    #[test]
    fn only_lighting_controllers_are_listed() {
        let mut other = FakeChip::new("AUDA0-E6K5-0101", 8);
        other.signature[3] = 0xFF;
        let mut bus = two_modules().with(0x71, other);
        let found: Vec<Address> = controllers(&mut bus)
            .unwrap()
            .iter()
            .map(|controller| controller.address)
            .collect();
        assert_eq!(found, [at(0x70), at(0x72)]);
    }

    #[test]
    fn each_module_takes_its_own_effect() {
        let mut bus = two_modules();
        let choose = |controller: &Controller| {
            Some(fixed(if controller.address == at(0x70) {
                "ff0000"
            } else {
                "0000ff"
            }))
        };
        assert_eq!(
            addresses(change(&mut bus, choose, Storage::Stored, NOW)),
            Ok(vec![at(0x70), at(0x72)])
        );
        let reds = [0x70, 0x72].map(|address| bus.chips[&at(address)].register(0x8160));
        assert_eq!(reds, [0xFF, 0]);
        assert!(bus.chips.values().all(|chip| chip.saves() == 1));
    }

    #[test]
    fn a_module_that_was_not_chosen_is_left_alone() {
        let mut bus = two_modules();
        let choose =
            |controller: &Controller| (controller.address == at(0x72)).then(|| fixed("ff0000"));
        assert_eq!(
            addresses(change(&mut bus, choose, Storage::Temporary, NOW)),
            Ok(vec![at(0x72)])
        );
        assert_eq!(bus.chips[&at(0x70)].written, []);
        assert_eq!(bus.chips[&at(0x72)].saves(), 0);
        assert_eq!(
            change(&mut bus, |_| None, Storage::Stored, NOW),
            Err(ChangeError::Nothing)
        );
    }

    #[test]
    fn a_refusal_stops_everything_before_a_module_is_stored() {
        let mut bus = two_modules();
        bus.chips.get_mut(&at(0x72)).unwrap().stuck = Some(0x8021);
        let error = change(&mut bus, |_| Some(fixed("ff0000")), Storage::Stored, NOW).unwrap_err();
        assert_eq!(
            error,
            ChangeError::Module {
                address: at(0x72),
                error: ApplyError::NotKept,
                done: vec![],
            }
        );
        assert!(error.to_string().starts_with("0x72: the settings did not"));
        assert!(bus.chips.values().all(|chip| chip.saves() == 0));
    }

    #[test]
    fn a_late_refusal_tells_which_modules_were_stored() {
        let mut bus = two_modules();
        bus.chips.get_mut(&at(0x72)).unwrap().rival = Some((0x8021, 5));
        assert_eq!(
            change(&mut bus, |_| Some(fixed("ff0000")), Storage::Stored, NOW),
            Err(ChangeError::Module {
                address: at(0x72),
                error: ApplyError::NotKept,
                done: vec![at(0x70)],
            })
        );
        let saves = [0x70, 0x72].map(|address| bus.chips[&at(address)].saves());
        assert_eq!(saves, [1, 0]);
    }

    #[test]
    fn a_bus_that_fails_is_reported() {
        let mut bus = two_modules();
        bus.failure = Some(BusError::Busy);
        let error = change(&mut bus, |_| None, Storage::Stored, NOW).unwrap_err();
        assert_eq!(error, ChangeError::Bus(BusError::Busy));
        assert_eq!(error.to_string(), BusError::Busy.to_string());
    }
}
