//! Starts and stops the resident.

use std::io;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use dimmglow_core::live::LiveEffect;
use serde::{Deserialize, Serialize};

use crate::folder::{End, Folder, Settings, Stage};

/// How long the resident may take to start or to stop.
const PATIENCE: Duration = Duration::from_secs(15);
const PAUSE: Duration = Duration::from_millis(30);

/// What the system does for the resident.
pub trait Host {
    /// Puts the program of the resident where it runs from.
    fn install(&self) -> io::Result<()>;
    /// Whether that program is there, and the same as the one to install.
    fn is_installed(&self) -> bool;
    /// Takes it away.
    fn uninstall(&self) -> io::Result<()>;
    fn launch(&self) -> io::Result<()>;
    /// Whether the system starts the resident when the user logs in.
    fn set_autostart(&self, on: bool) -> io::Result<()>;
}

/// What a user wants to play.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Wish {
    pub effect: LiveEffect,
    /// The time when the effect began, in seconds since 1970.
    pub origin: f64,
    pub at_login: bool,
    pub accept_untested: bool,
}

/// What plays now, and what the user chose last.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub settings: Option<Settings>,
    pub running: bool,
    /// Why the resident left by itself, when it did.
    pub end: Option<End>,
}

pub struct Control<H> {
    folder: Folder,
    host: H,
    patience: Duration,
}

/// The time of the system, in seconds since 1970.
pub fn now() -> f64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0.0, |since| since.as_secs_f64())
}

impl<H: Host> Control<H> {
    pub fn new(folder: Folder, host: H) -> Self {
        Self {
            folder,
            host,
            patience: PATIENCE,
        }
    }

    pub fn state(&self) -> State {
        let settings = self.folder.settings().ok();
        let running = self.folder.is_running();
        let gone = !running && settings.as_ref().is_some_and(|settings| settings.on);
        let end = match self.folder.stage() {
            Some(Stage::Ended(end)) if gone => Some(end),
            _ => None,
        };
        State {
            settings,
            running,
            end,
        }
    }

    /// Plays an effect, and waits until it shows. A resident that already plays only takes the new
    /// settings.
    pub fn start(&self, wish: Wish) -> Result<(), End> {
        self.play(wish).map_err(|error| match error {
            Error::End(end) => end,
            Error::System(error) => End::Failed(error.to_string()),
        })
    }

    fn play(&self, wish: Wish) -> Result<(), Error> {
        let mut settings = Settings {
            on: true,
            at_login: false,
            accept_untested: wish.accept_untested,
            origin: wish.origin,
            effect: wish.effect,
        };
        if !settings.is_valid() {
            return Err(io::Error::from(io::ErrorKind::InvalidInput).into());
        }
        if self.folder.is_running() && !self.host.is_installed() {
            self.leave()?;
        }
        let launches = !self.folder.is_running();
        if launches {
            self.folder.set_stage(None)?;
            self.host.install()?;
        }
        if launches || !wish.at_login {
            self.host.set_autostart(false)?;
        }
        self.folder.save(&settings)?;
        if launches {
            if let Err(error) = self.host.launch() {
                settings.on = false;
                self.folder.save(&settings)?;
                return Err(error.into());
            }
            self.wait_for_colors()?;
        }
        // Only an effect that shows comes back at each login.
        if wish.at_login {
            self.host.set_autostart(true)?;
            settings.at_login = true;
            self.folder.save(&settings)?;
        }
        Ok(())
    }

    fn wait_for_colors(&self) -> Result<(), Error> {
        let start = Instant::now();
        while start.elapsed() < self.patience {
            match self.folder.stage() {
                Some(Stage::Playing) => return Ok(()),
                Some(Stage::Ended(end)) => return Err(Error::End(end)),
                Some(Stage::Starting) | None => thread::sleep(PAUSE),
            }
        }
        let reason = "the program that plays the effect did not start";
        Err(Error::End(End::Failed(reason.into())))
    }

    /// Tells the resident to leave, and waits until it is gone.
    fn leave(&self) -> io::Result<()> {
        if let Ok(mut settings) = self.folder.settings() {
            settings.on = false;
            settings.at_login = false;
            self.folder.save(&settings)?;
        }
        let start = Instant::now();
        while self.folder.is_running() {
            if start.elapsed() >= self.patience {
                return Err(io::ErrorKind::TimedOut.into());
            }
            thread::sleep(PAUSE);
        }
        Ok(())
    }

    /// Stops the resident and its automatic start, and waits until the chips play their own effect
    /// again.
    pub fn stop(&self) -> io::Result<()> {
        if !self.folder.path().exists() {
            return Ok(());
        }
        self.host.set_autostart(false)?;
        self.leave()?;
        self.host.uninstall()
    }
}

enum Error {
    End(End),
    System(io::Error),
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::System(error)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::fs::File;

    use dimmglow_core::live::LiveMode;

    use super::*;
    use crate::folder::scratch::Scratch;

    /// A system whose resident only keeps its lock.
    struct Fake {
        folder: Folder,
        calls: RefCell<Vec<&'static str>>,
        lock: RefCell<Option<File>>,
        /// What the resident says when it starts, and whether it stays.
        stage: Option<Stage>,
        installed: Cell<bool>,
        fails: Cell<&'static str>,
    }

    impl Fake {
        fn call(&self, name: &'static str) -> io::Result<()> {
            self.calls.borrow_mut().push(name);
            if self.fails.get() == name {
                return Err(io::Error::other(format!("{name} failed")));
            }
            Ok(())
        }
    }

    impl Host for &Fake {
        fn install(&self) -> io::Result<()> {
            assert!(!self.folder.is_running(), "Windows would refuse");
            self.installed.set(true);
            self.call("install")
        }

        fn is_installed(&self) -> bool {
            self.installed.get()
        }

        fn uninstall(&self) -> io::Result<()> {
            assert!(!self.folder.is_running(), "Windows would refuse");
            self.call("uninstall")
        }

        fn launch(&self) -> io::Result<()> {
            assert!(self.folder.settings().unwrap().on);
            assert_eq!(self.folder.stage(), None, "what the last one said");
            self.call("launch")?;
            self.folder.set_stage(self.stage.as_ref())?;
            if self.stage != Some(Stage::Ended(End::Rival)) {
                *self.lock.borrow_mut() = self.folder.lock()?;
            }
            Ok(())
        }

        fn set_autostart(&self, on: bool) -> io::Result<()> {
            self.call(if on { "autostart" } else { "no autostart" })
        }
    }

    fn fake(folder: &Folder, stage: Option<Stage>) -> Fake {
        Fake {
            folder: folder.clone(),
            calls: RefCell::default(),
            lock: RefCell::default(),
            stage,
            installed: Cell::new(false),
            fails: Cell::new(""),
        }
    }

    fn control(fake: &Fake) -> Control<&Fake> {
        Control {
            patience: Duration::from_millis(300),
            ..Control::new(fake.folder.clone(), fake)
        }
    }

    fn wish(mode: LiveMode) -> Wish {
        Wish {
            effect: LiveEffect::new(mode),
            origin: 12.0,
            at_login: false,
            accept_untested: false,
        }
    }

    fn calls(fake: &Fake) -> Vec<&'static str> {
        fake.calls.take()
    }

    #[test]
    fn it_starts_the_resident_and_changes_it() {
        let scratch = Scratch::new();
        let fake = fake(&scratch.0, Some(Stage::Playing));
        let control = control(&fake);
        let nothing = State {
            settings: None,
            running: false,
            end: None,
        };
        assert_eq!(control.state(), nothing);

        let mut wanted = wish(LiveMode::Wave);
        wanted.accept_untested = true;
        control.start(wanted.clone()).unwrap();
        assert_eq!(calls(&fake), ["install", "no autostart", "launch"]);
        let expected = Settings {
            on: true,
            at_login: false,
            accept_untested: true,
            origin: 12.0,
            effect: wanted.effect.clone(),
        };
        let playing = State {
            settings: Some(expected.clone()),
            running: true,
            end: None,
        };
        assert_eq!(control.state(), playing);

        // The same resident goes on with the new settings.
        wanted.effect.brightness = 50;
        wanted.at_login = true;
        control.start(wanted.clone()).unwrap();
        assert_eq!(calls(&fake), ["autostart"]);
        let settings = control.state().settings.unwrap();
        assert_eq!(settings.effect, wanted.effect);
        assert!(settings.at_login);

        wanted.at_login = false;
        control.start(wanted).unwrap();
        assert_eq!(calls(&fake), ["no autostart"], "only for this time");
        assert!(!control.state().settings.unwrap().at_login);
    }

    #[test]
    fn it_replaces_a_resident_of_another_version() {
        let scratch = Scratch::new();
        let fake = fake(&scratch.0, Some(Stage::Playing));
        let control = control(&fake);
        control.start(wish(LiveMode::Wave)).unwrap();
        calls(&fake);
        fake.installed.set(false);
        std::thread::scope(|scope| {
            let folder = scratch.0.clone();
            let lock = fake.lock.take();
            // It leaves once it is told to.
            scope.spawn(move || {
                while folder.settings().unwrap().on {
                    thread::sleep(Duration::from_millis(1));
                }
                drop(lock);
            });
            control.start(wish(LiveMode::Rainbow)).unwrap();
        });
        assert_eq!(calls(&fake), ["install", "no autostart", "launch"]);
        assert!(control.state().running);
        let settings = control.state().settings.unwrap();
        assert_eq!(settings.effect.mode, LiveMode::Rainbow);
    }

    #[test]
    fn it_tells_why_the_resident_left() {
        let scratch = Scratch::new();
        let ended = fake(&scratch.0, Some(Stage::Ended(End::Rival)));
        let result = control(&ended).start(wish(LiveMode::Wave));
        assert_eq!(result, Err(End::Rival));
        let state = control(&ended).state();
        assert_eq!((state.running, state.end), (false, Some(End::Rival)));
        // An old reason says nothing about a resident that plays, nor about one that was stopped.
        let lock = scratch.0.lock().unwrap();
        assert_eq!(control(&ended).state().end, None);
        drop(lock);
        let mut settings = scratch.0.settings().unwrap();
        settings.on = false;
        scratch.0.save(&settings).unwrap();
        assert_eq!(control(&ended).state().end, None);
        settings.on = true;
        scratch.0.save(&settings).unwrap();
        // Without a word, it was stopped from outside: that is no news for the user.
        scratch.0.set_stage(Some(&Stage::Playing)).unwrap();
        assert_eq!(control(&ended).state().end, None);

        let silent = fake(&scratch.0, None);
        let Err(End::Failed(reason)) = control(&silent).start(wish(LiveMode::Wave)) else {
            panic!("nobody plays")
        };
        assert!(reason.contains("did not start"), "{reason}");
    }

    #[test]
    fn a_step_that_fails_is_told() {
        for (step, playing) in [("install", false), ("launch", false), ("autostart", true)] {
            let scratch = Scratch::new();
            let fake = fake(&scratch.0, Some(Stage::Playing));
            fake.fails.set(step);
            let mut wanted = wish(LiveMode::Wave);
            wanted.at_login = true;
            let result = control(&fake).start(wanted);
            assert_eq!(result, Err(End::Failed(format!("{step} failed"))));
            let state = control(&fake).state();
            assert_eq!(state.running, playing, "{step}");
            // The window shows what really happens.
            let settings = state.settings;
            let on = settings.as_ref().is_some_and(|settings| settings.on);
            assert_eq!(on, playing, "{step}");
            assert!(
                !settings.is_some_and(|settings| settings.at_login),
                "{step}"
            );
        }
        let scratch = Scratch::new();
        let fake = fake(&scratch.0, Some(Stage::Playing));
        let mut wanted = wish(LiveMode::Wave);
        wanted.effect.brightness = 0;
        assert!(control(&fake).start(wanted).is_err());
        assert!(calls(&fake).is_empty() && !scratch.0.is_running());
    }

    #[test]
    fn it_stops_the_resident_for_good() {
        let scratch = Scratch::new();
        let fake = fake(&scratch.0, Some(Stage::Playing));
        let control = control(&fake);
        let mut wanted = wish(LiveMode::Wave);
        wanted.at_login = true;
        control.start(wanted).unwrap();
        calls(&fake);
        // It does not leave: the user has to know.
        assert_eq!(control.stop().unwrap_err().kind(), io::ErrorKind::TimedOut);
        assert_eq!(calls(&fake), ["no autostart"]);
        fake.lock.take();
        control.stop().unwrap();
        assert_eq!(calls(&fake), ["no autostart", "uninstall"]);
        let state = control.state();
        let settings = state.settings.unwrap();
        assert_eq!(
            (state.running, settings.on, settings.at_login),
            (false, false, false)
        );
        assert_eq!(settings.effect.mode, LiveMode::Wave, "for the next time");
    }

    #[test]
    fn nothing_is_touched_when_no_resident_was_ever_there() {
        let scratch = Scratch::new();
        let fake = fake(&scratch.0, None);
        control(&fake).stop().unwrap();
        assert!(calls(&fake).is_empty());
        assert!(!scratch.0.path().exists());
    }

    #[test]
    fn the_time_is_the_one_of_now() {
        assert!((1.7e9..1e10).contains(&now()));
    }
}
