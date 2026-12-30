//! Plays an effect until the user stops it.

use std::io::ErrorKind;

use dimmglow_core::bus::{Bus, BusError};
use dimmglow_core::kit::{require_gskill, require_tested};
use dimmglow_core::live::{LiveMode, Place, Senses, shade};
use dimmglow_core::paint::Painter;
use dimmglow_core::session::controllers;
use dimmglow_core::smbios::MemoryModule;

use crate::folder::{End, Folder, Settings, Stage};
use crate::log::Log;

/// The bus of four modules is busy a little more than half of the time at this pace.
const FRAME: f64 = 1.0 / 15.0;

/// How often the settings are read, in frames.
const READ: u64 = 4;

/// How often a module is asked whether it still shows its colours, in frames.
const CHECK: u64 = 8;

/// How many times in a minute the modules may lose their colours. All of them do when the PC wakes
/// up.
const LOSSES: u32 = 10;

/// Failures in a row after which the bus is left alone.
const FAILURES: u32 = 3;
const AFTER_FAILURE: f64 = 1.0;

/// The driver may come after the resident when the user logs in.
const TRIES: u32 = 5;
const BETWEEN_TRIES: f64 = 2.0;

/// The time that the memory gets when the PC wakes up.
const AFTER_WAKE: f64 = 3.0;

/// What happened while the resident waited.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Nothing,
    /// The PC slept.
    Woke,
    /// The session of the user ends.
    Leave,
    /// The user stops the effect, without the window nor a command.
    Stop,
}

/// The PC that the resident runs on.
pub trait Machine {
    type Bus: Bus;

    fn memory(&mut self) -> Result<Vec<MemoryModule>, String>;

    /// The bus, which stays open from one call to the next.
    fn bus(&mut self) -> Result<&mut Self::Bus, String>;

    /// The seconds since 1970.
    fn now(&mut self) -> f64;

    /// Waits for this many seconds, or until something happens.
    fn wait(&mut self, seconds: f64) -> Event;

    /// The highest level since the last call, from 0 to 1: of one program, or of all.
    fn sound(&mut self, app: Option<&str>) -> f64;

    /// The temperature of the processor, in degrees Celsius.
    fn temperature(&mut self) -> Option<f64>;
}

/// Plays what the settings say, until they say to stop.
pub fn run(folder: &Folder, machine: &mut impl Machine) -> Result<(), End> {
    let Some(settings) = wanted(folder) else {
        return Ok(());
    };
    let mut log = Log::new(folder.log());
    // What a full disk does not let in is only missing for the window.
    let _ = folder.set_stage(Some(&Stage::Starting));
    let result = play(folder, machine, settings, &mut log);
    match &result {
        Ok(()) => {
            log.write(machine.now(), "stopped");
            let _ = folder.set_stage(None);
        }
        Err(end) => {
            log.write(machine.now(), &format!("gave up: {end}"));
            let _ = folder.set_stage(Some(&Stage::Ended(end.clone())));
        }
    }
    result
}

/// The settings, unless they say that nothing has to play.
fn wanted(folder: &Folder) -> Option<Settings> {
    folder.settings().ok().filter(|settings| settings.on)
}

fn play(
    folder: &Folder,
    machine: &mut impl Machine,
    mut settings: Settings,
    log: &mut Log,
) -> Result<(), End> {
    let Some(mut painter) = connect(folder, machine, &settings, log)? else {
        return Ok(());
    };
    log.write(machine.now(), &playing(&settings));
    let mut senses = Senses::default();
    let mut watch = Watch::new(machine.now());
    let mut shown = false;
    let mut failures = 0;
    let mut due = machine.now();
    for frame in 0.. {
        if frame % READ == 0 {
            match folder.settings() {
                Ok(new) if !new.on => break,
                Ok(new) if new != settings => {
                    settings = new;
                    log.write(machine.now(), &playing(&settings));
                }
                Err(error) if error.kind() == ErrorKind::NotFound => break,
                // What cannot be read now changes nothing.
                Ok(_) | Err(_) => {}
            }
        }
        let mut pause = match show(machine, &mut painter, &settings, &mut senses, frame) {
            Ok(stays) => {
                if !shown {
                    let _ = folder.set_stage(Some(&Stage::Playing));
                    shown = true;
                }
                failures = 0;
                if !stays && watch.lost(machine.now()) {
                    return Err(End::Rival);
                }
                let now = machine.now();
                due = (due + FRAME).clamp(now, now + FRAME);
                due - now
            }
            Err(error) => {
                failures += 1;
                if failures == FAILURES {
                    return Err(End::Failed(error));
                }
                log.write(machine.now(), &error);
                AFTER_FAILURE
            }
        };
        while pause >= 0.0 {
            match machine.wait(pause) {
                Event::Nothing => break,
                Event::Woke => {
                    log.write(machine.now(), "the PC woke up");
                    painter.forget();
                    failures = 0;
                    pause = AFTER_WAKE;
                }
                event @ (Event::Leave | Event::Stop) => {
                    if event == Event::Stop {
                        forget(folder);
                    }
                    release(machine, &mut painter, log);
                    return Ok(());
                }
            }
        }
        if pause > FRAME {
            due = machine.now();
        }
    }
    release(machine, &mut painter, log);
    Ok(())
}

fn playing(settings: &Settings) -> String {
    format!("playing {}", settings.effect.mode.name())
}

/// Finds the modules. Gives nothing when the user does not want to play any more.
fn connect(
    folder: &Folder,
    machine: &mut impl Machine,
    settings: &Settings,
    log: &mut Log,
) -> Result<Option<Painter>, End> {
    let refuse = |error: &dyn ToString| End::Failed(error.to_string());
    let memory = machine.memory().map_err(End::Failed)?;
    require_gskill(&memory).map_err(|error| refuse(&error))?;
    if !settings.accept_untested {
        require_tested(&memory).map_err(|error| refuse(&error))?;
    }
    let mut tries = 1;
    loop {
        let reason = match painter(machine) {
            Ok(painter) => return Ok(Some(painter)),
            Err(reason) => reason,
        };
        if tries == TRIES {
            return Err(End::Failed(reason));
        }
        tries += 1;
        log.write(machine.now(), &reason);
        let leaves = match machine.wait(BETWEEN_TRIES) {
            Event::Leave => true,
            Event::Stop => {
                forget(folder);
                true
            }
            Event::Woke | Event::Nothing => false,
        };
        if leaves || wanted(folder).is_none() {
            return Ok(None);
        }
    }
}

/// Nothing has to play any more, not even at the next login.
fn forget(folder: &Folder) {
    if let Ok(mut settings) = folder.settings() {
        settings.on = false;
        settings.at_login = false;
        // What a full disk does not let in changes nothing for now: the effect stops anyway.
        let _ = folder.save(&settings);
    }
}

fn painter(machine: &mut impl Machine) -> Result<Painter, String> {
    let found = controllers(machine.bus()?).map_err(|error| error.to_string())?;
    let painter = Painter::new(&found);
    if painter.leds().is_empty() {
        return Err("no lighting controller to change".into());
    }
    Ok(painter)
}

/// Shows the effect as it is now. Tells whether the modules still had their last colours.
fn show(
    machine: &mut impl Machine,
    painter: &mut Painter,
    settings: &Settings,
    senses: &mut Senses,
    frame: u64,
) -> Result<bool, String> {
    let effect = &settings.effect;
    let now = machine.now();
    match effect.mode {
        LiveMode::Audio => senses.hear(now, machine.sound(effect.app.as_deref())),
        LiveMode::Temperature => senses.feel(now, machine.temperature()),
        LiveMode::Rainbow | LiveMode::Wave | LiveMode::Gradient => {}
    }
    let leds = painter.leds();
    let modules = leds.len();
    let explain = |error: BusError| error.to_string();
    let mut stays = true;
    if frame % CHECK == CHECK - 1 {
        let turn = (frame / CHECK) as usize % modules;
        stays = painter.check(machine.bus()?, turn).map_err(explain)?;
    }
    for (module, leds) in leds.into_iter().enumerate() {
        // Each module takes some time.
        let seconds = machine.now() - settings.origin;
        let place = |led| Place {
            module,
            modules,
            led,
            leds,
        };
        let colors = (0..leds).map(|led| shade(effect, place(led), seconds, senses).color());
        let colors = colors.collect();
        painter
            .paint(machine.bus()?, module, colors)
            .map_err(explain)?;
    }
    Ok(stays)
}

fn release(machine: &mut impl Machine, painter: &mut Painter, log: &mut Log) {
    let released = machine
        .bus()
        .and_then(|bus| painter.release(bus).map_err(|error| error.to_string()));
    if let Err(error) = released {
        log.write(machine.now(), &error);
    }
}

/// Tells another program from a module that lost its colours once.
struct Watch {
    /// The start of the minute.
    since: f64,
    losses: u32,
}

impl Watch {
    fn new(now: f64) -> Self {
        Self {
            since: now,
            losses: 0,
        }
    }

    /// A module lost its colours: whether it happens too often.
    fn lost(&mut self, now: f64) -> bool {
        if !(0.0..60.0).contains(&(now - self.since)) {
            *self = Self::new(now);
        }
        self.losses += 1;
        self.losses == LOSSES
    }
}

#[cfg(test)]
mod tests {
    use dimmglow_core::bus::Address;
    use dimmglow_core::effect::{Color, Speed};
    use dimmglow_core::fake::{FakeBus, FakeChip};

    use super::*;
    use crate::folder::scratch::Scratch;
    use crate::folder::tests::settings;

    const KNOWN: &str = "F5-6000J3038F16G";

    type Act = Box<dyn FnMut(&mut Fake, &Folder) -> Event>;

    /// A PC whose time only goes by when the resident waits.
    struct Fake {
        folder: Folder,
        bus: FakeBus,
        part_number: &'static str,
        /// How many times the bus does not open.
        closed: u32,
        /// How many times it opens before it is busy.
        ready: Option<u32>,
        now: f64,
        waits: Vec<f64>,
        /// What happens at each wait.
        act: Option<Act>,
        heard: Vec<Option<String>>,
        level: f64,
        temperature: Option<f64>,
    }

    impl Machine for Fake {
        type Bus = FakeBus;

        fn memory(&mut self) -> Result<Vec<MemoryModule>, String> {
            Ok(vec![MemoryModule {
                bank: "BANK 0".into(),
                slot: "DIMM 1".into(),
                manufacturer: "G.Skill".into(),
                part_number: self.part_number.into(),
            }])
        }

        fn bus(&mut self) -> Result<&mut FakeBus, String> {
            if self.closed > 0 {
                self.closed -= 1;
                return Err("no driver".into());
            }
            if let Some(ready) = self.ready {
                self.ready = ready.checked_sub(1);
                self.bus.failure = (ready == 0).then_some(BusError::Busy);
            }
            Ok(&mut self.bus)
        }

        fn now(&mut self) -> f64 {
            self.now
        }

        fn wait(&mut self, seconds: f64) -> Event {
            assert!((0.0..=10.0).contains(&seconds), "{seconds}");
            self.now += seconds.max(0.001);
            self.waits.push(seconds);
            assert!(self.waits.len() < 5000, "it never stops");
            let mut act = self.act.take().unwrap();
            let folder = self.folder.clone();
            let event = act(self, &folder);
            self.act = Some(act);
            event
        }

        fn sound(&mut self, app: Option<&str>) -> f64 {
            self.heard.push(app.map(str::to_owned));
            self.level
        }

        fn temperature(&mut self) -> Option<f64> {
            self.temperature
        }
    }

    impl Fake {
        /// Two modules that play the rainbow of their chip.
        fn new(folder: &Folder, act: impl FnMut(&mut Self, &Folder) -> Event + 'static) -> Self {
            let chip = FakeChip::new("AUDA0-E6K5-0101", 8).with(0x8021, 5);
            Self {
                folder: folder.clone(),
                bus: FakeBus::default().with(0x70, chip.clone()).with(0x72, chip),
                part_number: KNOWN,
                closed: 0,
                ready: None,
                now: 2000.0,
                waits: Vec::new(),
                act: Some(Box::new(act)),
                heard: Vec::new(),
                level: 0.0,
                temperature: None,
            }
        }

        fn chip(&mut self, address: u8) -> &mut FakeChip {
            let address = Address::new(address).unwrap();
            self.bus.chips.get_mut(&address).unwrap()
        }

        /// The colours that a module shows, from the top.
        fn shown(&mut self, address: u8) -> Vec<Color> {
            let chip = self.chip(address);
            assert_eq!(chip.register(0x8020), 1, "the chip plays its own effect");
            (0x8100..0x8118)
                .step_by(3)
                .map(|register| Color {
                    red: chip.register(register),
                    blue: chip.register(register + 1),
                    green: chip.register(register + 2),
                })
                .collect()
        }
    }

    fn stop(folder: &Folder) {
        let mut settings = folder.settings().unwrap();
        settings.on = false;
        folder.save(&settings).unwrap();
    }

    /// Stops after this many waits, and does something else before.
    fn after(
        count: usize,
        mut before: impl FnMut(&mut Fake, &Folder, usize) -> Event + 'static,
    ) -> impl FnMut(&mut Fake, &Folder) -> Event + 'static {
        move |fake, folder| {
            let done = fake.waits.len();
            if done >= count {
                stop(folder);
            }
            before(fake, folder, done)
        }
    }

    fn log(folder: &Folder) -> String {
        std::fs::read_to_string(folder.log()).unwrap()
    }

    #[test]
    fn it_plays_until_it_is_told_to_stop() {
        let scratch = Scratch::new();
        let folder = &scratch.0;
        let wanted = settings(LiveMode::Rainbow);
        folder.save(&wanted).unwrap();
        let mut fake = Fake::new(
            folder,
            after(20, move |fake, folder, _| {
                assert_eq!(folder.stage(), Some(Stage::Playing));
                // The colours of the frame before this wait.
                let seconds = fake.now - fake.waits.last().unwrap() - wanted.origin;
                for (module, address) in [(0, 0x70), (1, 0x72)] {
                    let expected: Vec<Color> = (0..8)
                        .map(|led| {
                            let place = Place {
                                module,
                                modules: 2,
                                led,
                                leds: 8,
                            };
                            shade(&wanted.effect, place, seconds, &Senses::default()).color()
                        })
                        .collect();
                    assert_eq!(fake.shown(address), expected);
                }
                Event::Nothing
            }),
        );
        assert_eq!(run(folder, &mut fake), Ok(()));
        assert!(
            (20..=24).contains(&fake.waits.len()),
            "{}",
            fake.waits.len()
        );
        assert!((fake.now - 2000.0 - fake.waits.len() as f64 / 15.0).abs() < 1e-6);
        for address in [0x70, 0x72] {
            assert_eq!(fake.chip(address).register(0x8020), 0, "back to the chip");
            assert_eq!(fake.chip(address).register(0x8021), 5);
            assert_eq!(fake.chip(address).saves(), 0);
        }
        assert_eq!(folder.stage(), None);
        let log = log(folder);
        assert_eq!(log.lines().count(), 2, "{log}");
        assert!(log.contains("rainbow") && log.contains("stopped"), "{log}");
    }

    #[test]
    fn it_does_nothing_when_it_is_off() {
        let scratch = Scratch::new();
        let folder = &scratch.0;
        let mut fake = Fake::new(folder, |_, _| Event::Nothing);
        assert_eq!(run(folder, &mut fake), Ok(()));
        folder.save(&settings(LiveMode::Rainbow)).unwrap();
        stop(folder);
        assert_eq!(run(folder, &mut fake), Ok(()));
        assert_eq!((fake.bus.locks, fake.waits.len()), (0, 0));
    }

    #[test]
    fn it_takes_new_settings_while_it_plays() {
        let scratch = Scratch::new();
        let folder = &scratch.0;
        folder.save(&settings(LiveMode::Rainbow)).unwrap();
        let mut fake = Fake::new(
            folder,
            after(20, |fake, folder, done| {
                if done == 5 {
                    let mut new = settings(LiveMode::Temperature);
                    new.effect.speed = Speed::Fast;
                    fake.temperature = Some(200.0);
                    folder.save(&new).unwrap();
                }
                if done == 10 {
                    let hot = Color {
                        red: 255,
                        green: 42,
                        blue: 0,
                    };
                    assert_eq!(fake.shown(0x70)[0], hot);
                    // Nonsense changes nothing.
                    std::fs::write(folder.path().join("live.json"), "{").unwrap();
                }
                if done == 14 {
                    folder.save(&settings(LiveMode::Wave)).unwrap();
                }
                Event::Nothing
            }),
        );
        assert_eq!(run(folder, &mut fake), Ok(()));
        let log = log(folder);
        assert!(log.contains("temperature") && log.contains("wave"), "{log}");
    }

    #[test]
    fn it_leaves_when_its_settings_are_gone() {
        let scratch = Scratch::new();
        let folder = &scratch.0;
        folder.save(&settings(LiveMode::Rainbow)).unwrap();
        let mut fake = Fake::new(folder, |_, folder| {
            let _ = std::fs::remove_file(folder.path().join("live.json"));
            Event::Nothing
        });
        assert_eq!(run(folder, &mut fake), Ok(()));
        assert!(fake.waits.len() <= 4);
        assert_eq!(fake.chip(0x70).register(0x8020), 0);
    }

    #[test]
    fn it_follows_the_sound_of_a_program() {
        let scratch = Scratch::new();
        let folder = &scratch.0;
        let mut wanted = settings(LiveMode::Audio);
        wanted.effect.app = Some("music.exe".into());
        folder.save(&wanted).unwrap();
        let mut fake = Fake::new(
            folder,
            after(8, |fake, _, done| {
                if done == 4 {
                    assert!(fake.shown(0x70).iter().all(|&color| color == Color::BLACK));
                    fake.level = 1.0;
                }
                if done == 7 {
                    assert!(fake.shown(0x72).iter().all(|&color| color != Color::BLACK));
                }
                Event::Nothing
            }),
        );
        assert_eq!(run(folder, &mut fake), Ok(()));
        assert!(
            fake.heard
                .iter()
                .all(|app| app.as_deref() == Some("music.exe"))
        );
        assert_eq!(fake.heard.len(), fake.waits.len());
    }

    #[test]
    fn it_plays_once_the_first_colors_show() {
        let scratch = Scratch::new();
        let folder = &scratch.0;
        folder.save(&settings(LiveMode::Rainbow)).unwrap();
        let mut fake = Fake::new(
            folder,
            after(6, |fake, folder, done| {
                let stage = if done == 1 {
                    Stage::Starting
                } else {
                    Stage::Playing
                };
                assert_eq!(folder.stage(), Some(stage), "{done}");
                fake.bus.failure = None;
                Event::Nothing
            }),
        );
        // The modules are found, then the bus is busy.
        fake.ready = Some(1);
        assert_eq!(run(folder, &mut fake), Ok(()));
    }

    #[test]
    fn it_leaves_the_bus_alone_after_three_failures() {
        let scratch = Scratch::new();
        let folder = &scratch.0;
        folder.save(&settings(LiveMode::Rainbow)).unwrap();
        let mut fake = Fake::new(folder, |fake, _| {
            // Two failures in a row are forgiven, as often as they come.
            let count = fake.waits.len();
            fake.bus.failure = (count >= 90 || count % 3 != 0).then_some(BusError::Busy);
            Event::Nothing
        });
        let end = run(folder, &mut fake).unwrap_err();
        assert_eq!(end, End::Failed(BusError::Busy.to_string()));
        assert_eq!(folder.stage(), Some(Stage::Ended(end)));
        assert_eq!(fake.waits.len(), 90);
        assert!(fake.waits.contains(&1.0), "it waits after a failure");
        let log = log(folder);
        assert!(log.contains(&BusError::Busy.to_string()), "{log}");
    }

    #[test]
    fn it_yields_to_another_program() {
        let scratch = Scratch::new();
        let folder = &scratch.0;
        folder.save(&settings(LiveMode::Rainbow)).unwrap();
        let mut fake = Fake::new(folder, |fake, _| {
            fake.chip(0x72).registers.insert(0x8020, 0);
            Event::Nothing
        });
        assert_eq!(run(folder, &mut fake), Err(End::Rival));
        assert_eq!(folder.stage(), Some(Stage::Ended(End::Rival)));
        // A module is asked every 8 frames, each in its turn.
        let expected = 10 * 16;
        let count = fake.waits.len();
        assert!((expected - 16..=expected + 1).contains(&count), "{count}");
    }

    #[test]
    fn it_forgives_a_module_that_loses_its_colors_now_and_then() {
        let scratch = Scratch::new();
        let folder = &scratch.0;
        folder.save(&settings(LiveMode::Rainbow)).unwrap();
        let mut fake = Fake::new(
            folder,
            after(4000, |fake, _, done| {
                if done % 200 == 0 {
                    fake.chip(0x70).registers.insert(0x8020, 0);
                }
                Event::Nothing
            }),
        );
        assert_eq!(run(folder, &mut fake), Ok(()));
        let taken = |chip: &FakeChip| chip.written.iter().filter(|&&w| w == (0x8020, 1)).count();
        // The last loss comes when it stops.
        assert_eq!(taken(fake.chip(0x70)), 20, "it always took it back");
        assert_eq!(taken(fake.chip(0x72)), 1);
    }

    #[test]
    fn it_starts_over_when_the_pc_wakes_up() {
        let scratch = Scratch::new();
        let folder = &scratch.0;
        folder.save(&settings(LiveMode::Rainbow)).unwrap();
        let mut fake = Fake::new(
            folder,
            after(16, |fake, _, done| {
                match done {
                    10 => {
                        for address in [0x70, 0x72] {
                            fake.chip(address).registers.insert(0x8020, 0);
                        }
                        return Event::Woke;
                    }
                    11 => assert_eq!(fake.waits[10], 3.0),
                    12 => {
                        fake.shown(0x70);
                        fake.shown(0x72);
                    }
                    _ => {}
                }
                Event::Nothing
            }),
        );
        assert_eq!(run(folder, &mut fake), Ok(()));
        assert!(log(folder).contains("woke up"));
    }

    #[test]
    fn it_gives_the_modules_back_when_the_session_ends() {
        for moment in [3, 4] {
            let scratch = Scratch::new();
            let folder = &scratch.0;
            folder.save(&settings(LiveMode::Rainbow)).unwrap();
            let mut fake = Fake::new(folder, move |fake, _| match fake.waits.len() {
                3 if moment == 4 => Event::Woke,
                count if count == moment => Event::Leave,
                _ => Event::Nothing,
            });
            assert_eq!(run(folder, &mut fake), Ok(()));
            assert_eq!(fake.waits.len(), moment);
            assert_eq!(fake.chip(0x70).register(0x8020), 0);
            assert!(
                folder.settings().unwrap().on,
                "it comes back at the next login"
            );
        }
    }

    #[test]
    fn a_user_who_stops_it_does_not_find_it_again_at_the_next_login() {
        // While it plays, and while it waits for the driver.
        for closed in [0, 5] {
            let scratch = Scratch::new();
            let folder = &scratch.0;
            let mut wanted = settings(LiveMode::Rainbow);
            wanted.at_login = true;
            folder.save(&wanted).unwrap();
            let mut fake = Fake::new(folder, |_, _| Event::Stop);
            fake.closed = closed;
            assert_eq!(run(folder, &mut fake), Ok(()));
            assert_eq!(fake.waits.len(), 1);
            assert_eq!(fake.chip(0x70).register(0x8020), 0, "back to the chip");
            (wanted.on, wanted.at_login) = (false, false);
            assert_eq!(folder.settings().unwrap(), wanted, "the effect is kept");
            assert_eq!(folder.stage(), None);
        }
    }

    #[test]
    fn it_waits_for_the_driver() {
        let scratch = Scratch::new();
        let folder = &scratch.0;
        folder.save(&settings(LiveMode::Rainbow)).unwrap();
        let mut fake = Fake::new(
            folder,
            after(8, |fake, folder, done| {
                if done <= 4 {
                    assert_eq!(folder.stage(), Some(Stage::Starting));
                    assert_eq!(fake.waits[done - 1], 2.0);
                }
                Event::Nothing
            }),
        );
        fake.closed = 4;
        assert_eq!(run(folder, &mut fake), Ok(()));

        fake.closed = 5;
        fake.waits.clear();
        folder.save(&settings(LiveMode::Rainbow)).unwrap();
        let end = End::Failed("no driver".into());
        assert_eq!(run(folder, &mut fake), Err(end.clone()));
        assert_eq!(folder.stage(), Some(Stage::Ended(end)));
        assert_eq!(fake.waits.len(), 4);
    }

    #[test]
    fn it_can_be_stopped_while_it_waits_for_the_driver() {
        let scratch = Scratch::new();
        let folder = &scratch.0;
        for leaves in [false, true] {
            folder.save(&settings(LiveMode::Rainbow)).unwrap();
            let mut fake = Fake::new(folder, move |_, folder| {
                if leaves {
                    return Event::Leave;
                }
                stop(folder);
                Event::Nothing
            });
            fake.closed = 5;
            assert_eq!(run(folder, &mut fake), Ok(()));
            assert_eq!((fake.waits.len(), fake.closed), (1, 4));
        }
    }

    #[test]
    fn it_refuses_memory_that_nobody_tested() {
        let scratch = Scratch::new();
        let folder = &scratch.0;
        let mut wanted = settings(LiveMode::Rainbow);
        folder.save(&wanted).unwrap();
        let mut fake = Fake::new(folder, after(1, |_, _, _| Event::Nothing));
        fake.part_number = "UNKNOWN";
        let Err(End::Failed(reason)) = run(folder, &mut fake) else {
            panic!("it played")
        };
        assert!(reason.contains("UNKNOWN"));
        assert_eq!((fake.bus.locks, fake.waits.len()), (0, 0));
        wanted.accept_untested = true;
        folder.save(&wanted).unwrap();
        assert_eq!(run(folder, &mut fake), Ok(()));
        assert!(fake.bus.locks > 0);
    }

    #[test]
    fn it_needs_a_module_that_it_knows() {
        let scratch = Scratch::new();
        let folder = &scratch.0;
        folder.save(&settings(LiveMode::Rainbow)).unwrap();
        let mut fake = Fake::new(folder, |_, _| Event::Nothing);
        fake.bus = FakeBus::default().with(0x70, FakeChip::new("SOMETHING-ELSE", 8));
        let end = End::Failed("no lighting controller to change".into());
        assert_eq!(run(folder, &mut fake), Err(end));
        assert!(fake.waits.len() <= 4);
    }

    #[test]
    fn a_clock_that_jumps_does_not_stop_it() {
        let scratch = Scratch::new();
        let folder = &scratch.0;
        folder.save(&settings(LiveMode::Rainbow)).unwrap();
        let mut fake = Fake::new(
            folder,
            after(20, |fake, _, done| {
                match done {
                    5 => fake.now -= 3600.0,
                    10 => fake.now += 7200.0,
                    _ => {}
                }
                assert!(*fake.waits.last().unwrap() <= FRAME);
                Event::Nothing
            }),
        );
        assert_eq!(run(folder, &mut fake), Ok(()));
        // It does not hurry afterwards to catch up.
        let short = fake
            .waits
            .iter()
            .filter(|&&wait| wait < FRAME / 2.0)
            .count();
        assert!(short <= 2, "{:?}", fake.waits);
    }
}
