//! What the window asks from the memory, and what comes back.

use std::error::Error;
use std::time::Duration;

use dimmglow_core::bus::{Address, Bus, BusError};
use dimmglow_core::effect::Effect;
use dimmglow_core::ene::{ApplyError, Controller, Storage, step};
use dimmglow_core::kit::{KitError, require_gskill, require_tested};
use dimmglow_core::session::{ChangeError, Changed, change, controllers};
use dimmglow_core::smbios::MemoryModule;
use dimmglow_live::control::{Control, Host, State, Wish};
use dimmglow_live::folder::End;
use serde::{Deserialize, Serialize};

use crate::preview::follow;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Job {
    /// Find the lighting controllers, without changing any setting.
    Look,
    Change(Change),
    /// Read where these modules are in their effect, without changing any setting.
    Listen(Vec<Address>),
    /// Play an effect that the PC animates.
    Play(Wish),
    /// Stop it, then look at what the chips play again.
    Stop,
    /// Tell whether it still plays, without a word to the memory.
    Watch,
    /// Tell how warm the processor is, which only the helper of Windows can read.
    Feel,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    pub effects: Vec<(Address, Effect)>,
    pub storage: Storage,
    /// Whether the user agreed to go on with memory that nobody has tested yet.
    pub accept_untested: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Report {
    Found {
        controllers: Vec<Controller>,
        /// Memory that nobody has tested yet, by maker and part number.
        untested: Option<String>,
        live: State,
    },
    Blocked(Blocked),
    /// The modules that changed, and for how many milliseconds they have played their effect.
    Changed(Vec<(Address, u32)>),
    /// The step of each module that answered.
    Heard(Vec<(Address, u8)>),
    /// What the PC animates.
    Live(State),
    /// The temperature of the processor, in degrees Celsius.
    Felt(Option<f64>),
    Failed(Failure),
}

/// Why the window has nothing to show.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Blocked {
    /// The driver that gives access to the memory is missing.
    NoDriver,
    /// The user did not give the rights that the bus needs.
    NoRights,
    NoGskill,
    /// There is G.SKILL memory, but no lighting that DimmGlow knows.
    NoLighting,
    Other(String),
}

#[cfg(windows)]
impl From<dimmglow_windows::OpenError> for Blocked {
    fn from(error: dimmglow_windows::OpenError) -> Self {
        use dimmglow_windows::OpenError;
        match error {
            OpenError::PawnIoMissing => Self::NoDriver,
            OpenError::NotAdministrator => Self::NoRights,
            OpenError::NoController | OpenError::System(_) => Self::Other(error.to_string()),
        }
    }
}

#[cfg(target_os = "linux")]
impl From<dimmglow_linux::OpenError> for Blocked {
    fn from(error: dimmglow_linux::OpenError) -> Self {
        match error {
            dimmglow_linux::OpenError::NotRoot => Self::NoRights,
            _ => Self::Other(error.to_string()),
        }
    }
}

/// Why a change did not happen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Failure {
    /// Another program took the lighting back.
    Rival,
    Other(String),
}

impl From<End> for Failure {
    fn from(end: End) -> Self {
        match end {
            End::Rival => Self::Rival,
            End::Failed(reason) => Self::Other(reason),
        }
    }
}

/// Does what the window asks, and keeps the bus open from one job to the next. The bus is only
/// locked for the time of a transfer, so other programs keep their turn.
pub struct Machine<B> {
    bus: Option<B>,
    /// The lighting controllers that a look or a change found: no other chip is read later.
    found: Vec<Address>,
}

impl<B> Default for Machine<B> {
    fn default() -> Self {
        Self {
            bus: None,
            found: Vec::new(),
        }
    }
}

impl<B: Bus> Machine<B> {
    /// `open` gives the bus, once the memory allows it.
    pub fn answer<E: Into<Blocked> + Error>(
        &mut self,
        job: &Job,
        modules: &[MemoryModule],
        open: impl FnOnce() -> Result<B, E>,
        settle: Duration,
        live: &Control<impl Host>,
    ) -> Report {
        if *job == Job::Watch {
            return Report::Live(live.state());
        }
        if *job == Job::Feel {
            // The helper asks its thermometer itself.
            return Report::Felt(None);
        }
        if require_gskill(modules).is_err() {
            return Report::Blocked(Blocked::NoGskill);
        }
        let untested = match require_tested(modules) {
            Err(KitError::Untested(memory)) => Some(memory),
            Err(KitError::NoGskill) | Ok(()) => None,
        };
        let accepted = match job {
            Job::Change(change) => change.accept_untested,
            Job::Play(wish) => wish.accept_untested,
            Job::Look | Job::Listen(_) | Job::Stop | Job::Watch | Job::Feel => true,
        };
        if let Some(memory) = untested.as_ref().filter(|_| !accepted) {
            let error = KitError::Untested(memory.clone());
            return Report::Failed(Failure::Other(error.to_string()));
        }
        if let Job::Play(wish) = job {
            return match live.start(wish.clone()) {
                Ok(()) => Report::Live(live.state()),
                Err(end) => Report::Failed(end.into()),
            };
        }
        // The effects of the PC and those of the chips take turns.
        if matches!(job, Job::Change(_) | Job::Stop)
            && let Err(error) = live.stop()
        {
            return Report::Failed(Failure::Other(error.to_string()));
        }
        let bus = match self.bus.take().map_or_else(open, Ok) {
            Ok(bus) => self.bus.insert(bus),
            Err(error) => return Report::Blocked(error.into()),
        };
        let (report, works) = match job {
            Job::Look | Job::Stop | Job::Play(_) | Job::Watch | Job::Feel => {
                let report = look(bus, untested, live.state());
                self.found = match &report {
                    Report::Found { controllers, .. } => {
                        controllers.iter().map(|found| found.address).collect()
                    }
                    _ => Vec::new(),
                };
                let works = !self.found.is_empty();
                (report, works)
            }
            Job::Change(change) => match play(bus, change, settle) {
                Ok(started) => {
                    self.found
                        .extend(started.iter().map(|(address, _)| *address));
                    self.found.sort_unstable();
                    self.found.dedup();
                    (Report::Changed(started), true)
                }
                Err(failure) => (Report::Failed(failure), false),
            },
            Job::Listen(wanted) => {
                let asked = self.found.iter().filter(|found| wanted.contains(found));
                let steps: Vec<_> = asked
                    .map(|&address| Ok((address, step(bus, address)?)))
                    .collect();
                let works = steps.iter().all(Result::is_ok);
                let heard = steps.into_iter().filter_map(Result::<_, BusError>::ok);
                (Report::Heard(heard.collect()), works)
            }
        };
        if !works {
            // The next job tries again with a new bus.
            self.bus = None;
        }
        report
    }
}

fn look(bus: &mut impl Bus, untested: Option<String>, live: State) -> Report {
    match controllers(bus) {
        Ok(mut controllers) => {
            controllers.retain(Controller::is_supported);
            if controllers.is_empty() {
                return Report::Blocked(Blocked::NoLighting);
            }
            Report::Found {
                controllers,
                untested,
                live,
            }
        }
        Err(error) => Report::Blocked(Blocked::Other(error.to_string())),
    }
}

fn play(
    bus: &mut impl Bus,
    wanted: &Change,
    settle: Duration,
) -> Result<Vec<(Address, u32)>, Failure> {
    let effect = |address: Address| {
        let mut wanted = wanted.effects.iter();
        let found = wanted.find(|(wanted, _)| *wanted == address);
        found.map(|(_, effect)| effect.clone())
    };
    let choose = |controller: &Controller| effect(controller.address);
    match change(bus, choose, wanted.storage, settle) {
        Ok(done) if done.len() == wanted.effects.len() => Ok(done
            .iter()
            .map(|changed| {
                let count = step(bus, changed.address).ok();
                let played = effect(changed.address).map(|effect| played(&effect, changed, count));
                let played = played.unwrap_or_default();
                (changed.address, (played * 1000.0).round() as u32)
            })
            .collect()),
        Ok(done) => Err(Failure::Other(format!(
            "only {} of {} modules answered",
            done.len(),
            wanted.effects.len()
        ))),
        Err(ChangeError::Module {
            error: ApplyError::NotKept,
            ..
        }) => Err(Failure::Rival),
        Err(error) => Err(Failure::Other(error.to_string())),
    }
}

/// For how many seconds a module has played its new effect, when it is at the step `count`.
///
/// Storing the effect may start it again or not: the step tells which start is the right one.
fn played(effect: &Effect, changed: &Changed, count: Option<u8>) -> f64 {
    let starts = [Some(changed.applied), changed.stored];
    let since = starts.map(|start| start.map(|start| start.elapsed().as_secs_f64()));
    let closest = since
        .into_iter()
        .flatten()
        .filter_map(|since| follow(effect, since, count?))
        .min_by(|(_, a), (_, b)| a.abs().total_cmp(&b.abs()));
    closest.map_or(changed.applied.elapsed().as_secs_f64(), |(played, _)| {
        played
    })
}

#[cfg(test)]
mod tests {
    use std::fmt;

    use dimmglow_core::bus::BusError;
    use dimmglow_core::effect::Mode;
    use dimmglow_core::fake::{FakeBus, FakeChip};
    use dimmglow_core::live::{LiveEffect, LiveMode};
    use dimmglow_live::fake::Resident;

    use super::*;

    const KNOWN: &str = "F5-6000J3038F16G";

    #[derive(Debug)]
    struct Closed;

    impl fmt::Display for Closed {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "closed")
        }
    }

    impl Error for Closed {}

    impl From<Closed> for Blocked {
        fn from(_: Closed) -> Self {
            Self::NoDriver
        }
    }

    #[test]
    #[cfg(windows)]
    fn each_obstacle_of_windows_has_its_help() {
        use dimmglow_windows::OpenError;
        assert_eq!(Blocked::from(OpenError::PawnIoMissing), Blocked::NoDriver);
        assert_eq!(
            Blocked::from(OpenError::NotAdministrator),
            Blocked::NoRights
        );
        let other = OpenError::NoController.to_string();
        assert_eq!(
            Blocked::from(OpenError::NoController),
            Blocked::Other(other)
        );
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn each_obstacle_of_linux_has_its_help() {
        use dimmglow_linux::OpenError;
        assert_eq!(Blocked::from(OpenError::NotRoot), Blocked::NoRights);
        let other = OpenError::NoDeviceFile.to_string();
        assert_eq!(
            Blocked::from(OpenError::NoDeviceFile),
            Blocked::Other(other)
        );
    }

    fn at(address: u8) -> Address {
        Address::new(address).unwrap()
    }

    fn memory(manufacturer: &str, part_number: &str) -> [MemoryModule; 1] {
        [MemoryModule {
            bank: "BANK 0".into(),
            slot: "DIMM 1".into(),
            manufacturer: manufacturer.into(),
            part_number: part_number.into(),
        }]
    }

    fn two_modules() -> FakeBus {
        let chip = FakeChip::new("AUDA0-E6K5-0101", 8);
        FakeBus::default().with(0x70, chip.clone()).with(0x72, chip)
    }

    /// Asks a bus that stays with the test, to look at it afterwards.
    fn ask(bus: &mut FakeBus, part_number: &str, job: &Job) -> Report {
        struct Lent<'a>(&'a mut FakeBus);
        impl Bus for Lent<'_> {
            type Locked<'b>
                = &'b mut FakeBus
            where
                Self: 'b;
            fn lock(&mut self) -> Result<&mut FakeBus, BusError> {
                self.0.lock()
            }
        }
        let lent = Lent(bus);
        let open = move || Ok::<_, Closed>(lent);
        Machine::default().answer(
            job,
            &memory("G Skill Intl", part_number),
            open,
            Duration::ZERO,
            &Resident::new().control(),
        )
    }

    fn rainbow(addresses: &[u8], storage: Storage) -> Change {
        let effect = Effect::new(Mode::Rainbow, vec![], None, false).unwrap();
        Change {
            effects: addresses
                .iter()
                .map(|&address| (at(address), effect.clone()))
                .collect(),
            storage,
            accept_untested: false,
        }
    }

    #[test]
    fn finds_the_modules_without_changing_them() {
        let mut bus = two_modules();
        let Report::Found {
            controllers,
            untested,
            live,
        } = ask(&mut bus, KNOWN, &Job::Look)
        else {
            panic!("nothing found")
        };
        let addresses: Vec<Address> = controllers.iter().map(|c| c.address).collect();
        assert_eq!((addresses, untested), (vec![at(0x70), at(0x72)], None));
        assert_eq!(live, State::default());
        assert!(bus.chips.values().all(|chip| chip.written.is_empty()));
    }

    #[test]
    fn the_bus_stays_closed_without_gskill_memory() {
        let open = || -> Result<FakeBus, Closed> { panic!("the bus was opened") };
        let modules = memory("Corsair", KNOWN);
        let report = Machine::default().answer(
            &Job::Look,
            &modules,
            open,
            Duration::ZERO,
            &Resident::new().control(),
        );
        assert_eq!(report, Report::Blocked(Blocked::NoGskill));
    }

    #[test]
    fn tells_why_there_is_nothing_to_show() {
        let open = || Err::<FakeBus, _>(Closed);
        let known = memory("G Skill Intl", KNOWN);
        assert_eq!(
            Machine::default().answer(
                &Job::Look,
                &known,
                open,
                Duration::ZERO,
                &Resident::new().control()
            ),
            Report::Blocked(Blocked::NoDriver)
        );
        assert_eq!(
            ask(&mut FakeBus::default(), KNOWN, &Job::Look),
            Report::Blocked(Blocked::NoLighting)
        );
        let mut unknown = FakeBus::default().with(0x70, FakeChip::new("SOMETHING-ELSE", 8));
        assert_eq!(
            ask(&mut unknown, KNOWN, &Job::Look),
            Report::Blocked(Blocked::NoLighting)
        );
        let mut broken = two_modules();
        broken.failure = Some(BusError::Busy);
        assert_eq!(
            ask(&mut broken, KNOWN, &Job::Look),
            Report::Blocked(Blocked::Other(BusError::Busy.to_string()))
        );
    }

    #[test]
    fn changes_the_modules_that_were_asked() {
        for (storage, saves) in [(Storage::Temporary, 0), (Storage::Stored, 1)] {
            let mut bus = two_modules();
            let job = Job::Change(rainbow(&[0x72], storage));
            assert!(matches!(ask(&mut bus, KNOWN, &job), Report::Changed(_)));
            assert_eq!(bus.chips[&at(0x70)].written, []);
            assert_eq!(bus.chips[&at(0x72)].register(0x8021), 5);
            assert_eq!(bus.chips[&at(0x72)].saves(), saves);
        }
    }

    #[test]
    fn untested_memory_only_changes_once_the_user_agrees() {
        let mut bus = two_modules();
        let Report::Found { untested, .. } = ask(&mut bus, "F5-B", &Job::Look) else {
            panic!("nothing found")
        };
        assert_eq!(untested, Some("G Skill Intl F5-B".into()));

        let mut change = rainbow(&[0x70], Storage::Temporary);
        let refusal = ask(&mut bus, "F5-B", &Job::Change(change.clone()));
        assert!(
            matches!(&refusal, Report::Failed(Failure::Other(why)) if why.contains("F5-B")),
            "{refusal:?}"
        );
        assert!(bus.chips.values().all(|chip| chip.written.is_empty()));

        change.accept_untested = true;
        let report = ask(&mut bus, "F5-B", &Job::Change(change));
        assert!(matches!(report, Report::Changed(_)));
    }

    #[test]
    fn another_program_is_told_apart_from_other_failures() {
        let job = Job::Change(rainbow(&[0x70, 0x72], Storage::Stored));
        let mut bus = two_modules();
        bus.rival = Some((0x8021, 1));
        assert_eq!(ask(&mut bus, KNOWN, &job), Report::Failed(Failure::Rival));

        let mut bus = two_modules();
        bus.failure = Some(BusError::Busy);
        assert_eq!(
            ask(&mut bus, KNOWN, &job),
            Report::Failed(Failure::Other(BusError::Busy.to_string()))
        );
    }

    #[test]
    fn a_module_that_disappeared_is_reported() {
        let job = Job::Change(rainbow(&[0x70, 0x73], Storage::Temporary));
        assert_eq!(
            ask(&mut two_modules(), KNOWN, &job),
            Report::Failed(Failure::Other("only 1 of 2 modules answered".into()))
        );
    }

    /// A machine and how often it opened its bus.
    struct Rig {
        machine: Machine<FakeBus>,
        opened: usize,
    }

    impl Rig {
        fn new() -> Self {
            Self {
                machine: Machine::default(),
                opened: 0,
            }
        }

        fn ask(&mut self, job: &Job) -> Report {
            let modules = memory("G Skill Intl", KNOWN);
            let open = || {
                self.opened += 1;
                let mut bus = two_modules();
                for (address, step) in [(0x70, 12), (0x72, 34)] {
                    let chip = bus.chips.get_mut(&at(address)).unwrap();
                    chip.registers.insert(0x80F4, step);
                }
                Ok::<_, Closed>(bus)
            };
            self.machine.answer(
                job,
                &modules,
                open,
                Duration::ZERO,
                &Resident::new().control(),
            )
        }

        fn bus(&mut self) -> &mut FakeBus {
            self.machine.bus.as_mut().unwrap()
        }
    }

    #[test]
    fn hears_the_step_of_the_modules_that_it_found() {
        let mut rig = Rig::new();
        let both = Job::Listen(vec![at(0x70), at(0x72), at(0x74)]);
        assert_eq!(rig.ask(&both), Report::Heard(vec![]), "nothing found yet");
        assert_eq!(rig.bus().writes, [], "no chip was touched");
        rig.ask(&Job::Look);
        let steps = vec![(at(0x70), 12), (at(0x72), 34)];
        assert_eq!(rig.ask(&both), Report::Heard(steps));
        let one = Job::Listen(vec![at(0x72)]);
        assert_eq!(rig.ask(&one), Report::Heard(vec![(at(0x72), 34)]));
        assert!(rig.bus().chips.values().all(|chip| chip.written.is_empty()));
        assert_eq!(rig.opened, 1, "the bus stays open");
    }

    #[test]
    fn hears_the_modules_that_it_changed_without_a_look() {
        // The helper of Linux starts again like this.
        let mut rig = Rig::new();
        for _ in 0..2 {
            rig.ask(&Job::Change(rainbow(&[0x72], Storage::Temporary)));
        }
        let both = Job::Listen(vec![at(0x70), at(0x72)]);
        assert_eq!(rig.ask(&both), Report::Heard(vec![(at(0x72), 34)]));
    }

    #[test]
    fn a_bus_that_fails_is_opened_again() {
        let listen = Job::Listen(vec![at(0x70)]);
        let change = Job::Change(rainbow(&[0x70], Storage::Temporary));
        for job in [listen, Job::Look, change] {
            let mut rig = Rig::new();
            rig.ask(&Job::Look);
            rig.bus().failure = Some(BusError::Busy);
            let failed = rig.ask(&job);
            assert!(
                matches!(&failed, Report::Blocked(_) | Report::Failed(_))
                    || failed == Report::Heard(vec![]),
                "{failed:?}"
            );
            rig.ask(&Job::Look);
            assert_eq!(rig.opened, 2);
        }
    }

    #[test]
    fn tells_for_how_long_the_modules_have_played() {
        let mut rig = Rig::new();
        rig.ask(&Job::Look);
        let change = rainbow(&[0x70, 0x72], Storage::Stored);
        let Report::Changed(started) = rig.ask(&Job::Change(change)) else {
            panic!("not changed")
        };
        // The simulated steps, 20 ms each at this speed.
        assert_eq!(started, [(at(0x70), 240), (at(0x72), 680)]);
    }

    #[test]
    fn the_step_tells_whether_storing_started_the_effect_again() {
        use std::time::Instant;
        // A turn of this effect lasts 32 steps of 61 ms, almost two seconds.
        let chase = Effect::new(Mode::SpectrumChase, vec![], None, false).unwrap();
        let ago = |ms| {
            Instant::now()
                .checked_sub(Duration::from_millis(ms))
                .unwrap()
        };
        let changed = Changed {
            address: at(0x70),
            applied: ago(3000),
            stored: Some(ago(400)),
        };
        let near = |count, seconds: f64| {
            let played = played(&chase, &changed, count);
            assert!((played - seconds).abs() < 0.07, "{played}, not {seconds}");
        };
        near(Some((3000 / 61 % 32) as u8), 3.0);
        near(Some(6), 0.4);
        near(None, 3.0);
        // A step that the effect does not have tells nothing.
        near(Some(200), 3.0);
    }

    #[test]
    fn the_effects_of_the_pc_and_of_the_chips_take_turns() {
        let resident = Resident::new();
        let control = resident.control();
        let modules = memory("G Skill Intl", "F5-B");
        let mut machine = Machine::default();
        let mut ask = |job: &Job, plays: bool| {
            let open = || {
                assert_eq!(resident.plays(), plays, "both write to the memory");
                Ok::<_, Closed>(two_modules())
            };
            let report = machine.answer(job, &modules, open, Duration::ZERO, &control);
            machine.bus = None;
            report
        };
        let mut wish = Wish {
            effect: LiveEffect::new(LiveMode::Wave),
            origin: 12.0,
            at_login: true,
            accept_untested: false,
        };
        assert_eq!(ask(&Job::Watch, false), Report::Live(State::default()));
        let refusal = ask(&Job::Play(wish.clone()), false);
        assert!(matches!(refusal, Report::Failed(Failure::Other(why)) if why.contains("F5-B")));
        assert!(!resident.plays());

        wish.accept_untested = true;
        let Report::Live(state) = ask(&Job::Play(wish.clone()), false) else {
            panic!("it does not play")
        };
        assert!(state.running && resident.plays() && resident.has_autostart());
        assert_eq!(state.settings.as_ref().unwrap().effect, wish.effect);
        assert_eq!(ask(&Job::Watch, true), Report::Live(state.clone()));
        let Report::Found { live, .. } = ask(&Job::Look, true) else {
            panic!("nothing found")
        };
        assert_eq!(live, state);

        let Report::Found { live, .. } = ask(&Job::Stop, false) else {
            panic!("nothing found")
        };
        assert!(!live.running && !resident.plays() && !resident.has_autostart());

        assert!(matches!(ask(&Job::Play(wish), false), Report::Live(_)));
        let mut change = rainbow(&[0x70], Storage::Temporary);
        let refusal = ask(&Job::Change(change.clone()), true);
        assert!(matches!(refusal, Report::Failed(_)) && resident.plays());
        change.accept_untested = true;
        assert!(matches!(
            ask(&Job::Change(change), false),
            Report::Changed(_)
        ));
        assert!(!resident.plays());
    }

    #[test]
    fn an_effect_that_does_not_start_says_why() {
        assert_eq!(Failure::from(End::Rival), Failure::Rival);
        let other = End::Failed("no bus".into());
        assert_eq!(Failure::from(other), Failure::Other("no bus".into()));
        let resident = Resident::refusing(End::Rival);
        let wish = Wish {
            effect: LiveEffect::new(LiveMode::Wave),
            origin: 12.0,
            at_login: false,
            accept_untested: false,
        };
        let modules = memory("G Skill Intl", KNOWN);
        let open = || -> Result<FakeBus, Closed> { panic!("the resident has a bus of its own") };
        let report = Machine::default().answer(
            &Job::Play(wish),
            &modules,
            open,
            Duration::ZERO,
            &resident.control(),
        );
        assert_eq!(report, Report::Failed(Failure::Rival));
    }
}
