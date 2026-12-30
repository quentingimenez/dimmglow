//! The tab of the effects that the PC animates, apart from any drawing.

use dimmglow_core::effect::Speed;
use dimmglow_core::live::{App, Heard, LiveEffect, LiveMode, Senses, same_turn};
use dimmglow_live::control::{State, Wish};
use dimmglow_live::{HAS_AUTOSTART, HAS_SOUND};

/// The seconds without a program after which it is closed. The first look at the sounds takes some
/// time.
const CLOSED: f64 = 1.5;

/// What the PC feels now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sensed {
    pub sound: Heard,
    pub temperature: Option<f64>,
}

/// A row of the list of sounds.
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    /// The file of a program, or nothing for all the sound of the PC.
    pub file: Option<String>,
    /// The name to show, unless it is all the sound.
    pub name: String,
    /// Absent when the program is closed.
    pub level: Option<f64>,
}

#[derive(Debug)]
pub struct Live {
    /// What the user chose. Each effect finds its own settings again after another one.
    pub effect: LiveEffect,
    pub at_login: bool,
    /// When the effect began, in seconds since 1970.
    origin: f64,
    /// What the resident plays and since when.
    playing: Option<Wish>,
    /// Whether the window knows what the resident does.
    known: bool,
    /// The sound of everything, then of each program, without any jump.
    all: Senses,
    quiet: Senses,
    sources: Vec<(App, Senses)>,
    /// The programs that were ever there, for the name of a closed one.
    names: Vec<(String, String)>,
    /// When the PC last told what it feels, and when the followed program was last there.
    sensed: f64,
    heard: f64,
    /// What this system can do.
    pub has_sound: bool,
    pub has_autostart: bool,
}

impl Default for Live {
    fn default() -> Self {
        let mut effect = LiveEffect::new(LiveMode::Rainbow);
        effect.reverse = true;
        Self {
            effect,
            at_login: HAS_AUTOSTART,
            origin: 0.0,
            playing: None,
            known: false,
            all: Senses::default(),
            quiet: Senses::default(),
            sources: Vec::new(),
            names: Vec::new(),
            sensed: 0.0,
            heard: 0.0,
            has_sound: HAS_SOUND,
            has_autostart: HAS_AUTOSTART,
        }
    }
}

impl Live {
    pub fn kinds(&self) -> impl Iterator<Item = LiveMode> + use<> {
        let has_sound = self.has_sound;
        let mut kinds = LiveMode::ALL.into_iter();
        std::iter::from_fn(move || kinds.find(|&kind| kind != LiveMode::Audio || has_sound))
    }

    /// Takes what the resident does at the time `now`, in seconds since 1970. The first time, the
    /// window shows what plays, or what played last.
    pub fn know(&mut self, state: &State, now: f64) {
        let settings = state.settings.as_ref();
        self.playing = settings.filter(|_| state.running).map(|settings| Wish {
            effect: settings.effect.clone(),
            origin: settings.origin,
            at_login: settings.at_login,
            accept_untested: settings.accept_untested,
        });
        if std::mem::replace(&mut self.known, true) {
            return;
        }
        self.origin = now;
        if let Some(settings) = settings {
            self.effect = settings.effect.clone();
        }
        if let Some(playing) = &self.playing {
            self.origin = playing.origin;
            self.at_login = playing.at_login;
        }
    }

    pub fn is_playing(&self) -> bool {
        self.playing.is_some()
    }

    /// Whether the memory shows what the window shows.
    pub fn is_shown(&self) -> bool {
        let same = |playing: &Wish| playing.effect == self.effect;
        self.playing.as_ref().is_some_and(same)
    }

    /// Whether the resident plays the right effect, but not as long as the user wants now.
    pub fn is_misunderstood(&self) -> bool {
        let differs = |playing: &Wish| playing.at_login != self.at_login;
        self.is_shown() && self.playing.as_ref().is_some_and(differs)
    }

    /// Nothing plays any more, as a chip plays its own effect.
    pub fn stopped(&mut self) {
        self.playing = None;
    }

    pub fn wish(&self, accept_untested: bool) -> Wish {
        Wish {
            effect: self.effect.clone(),
            origin: self.origin,
            at_login: self.at_login,
            accept_untested,
        }
    }

    /// Changes the speed without a jump.
    pub fn set_speed(&mut self, speed: Speed, now: f64) {
        self.origin = same_turn(self.origin, now, self.effect.speed, speed);
        self.effect.speed = speed;
    }

    /// For how long the effect has played.
    pub fn played(&self, now: f64) -> f64 {
        now - self.origin
    }

    pub fn sense(&mut self, sensed: Sensed, now: f64) {
        self.all.hear(now, sensed.sound.all);
        self.all.feel(now, sensed.temperature);
        let mut before = std::mem::take(&mut self.sources);
        for app in sensed.sound.apps {
            let old = before.iter().position(|(old, _)| old.file == app.file);
            let mut senses = old.map_or_else(Senses::default, |old| before.swap_remove(old).1);
            senses.hear(now, app.level);
            senses.feel(now, sensed.temperature);
            if self.name(&app.file).is_none() {
                self.names.push((app.file.clone(), app.name.clone()));
            }
            self.sources.push((app, senses));
        }
        // Nothing is closed yet when nobody has listened for a while.
        let starts = now - self.sensed > 1.0;
        self.sensed = now;
        if starts || self.followed().is_some() {
            self.heard = now;
        }
    }

    fn name(&self, file: &str) -> Option<&str> {
        let mut names = self.names.iter();
        let found = names.find(|(known, _)| known == file);
        found.map(|(_, name)| name.as_str())
    }

    /// The program that the effect follows, when it is there.
    fn followed(&self) -> Option<&(App, Senses)> {
        let file = self.effect.app.as_ref()?;
        self.sources.iter().find(|(app, _)| app.file == *file)
    }

    /// What the effect reacts to.
    pub fn senses(&self) -> &Senses {
        match self.followed() {
            Some((_, senses)) => senses,
            // The LEDs stay dark while the followed program is closed.
            None if self.effect.mode == LiveMode::Audio && self.effect.app.is_some() => &self.quiet,
            None => &self.all,
        }
    }

    /// Whether the followed program is closed: the LEDs wait for it.
    pub fn is_waiting(&self) -> bool {
        self.effect.app.is_some() && self.followed().is_none() && self.sensed - self.heard >= CLOSED
    }

    /// Follows a program, or all the sound of the PC.
    pub fn follow(&mut self, file: Option<String>) {
        self.effect.app = file;
        self.heard = self.sensed;
    }

    /// Everything that the effect could follow, all the sound first.
    pub fn sources(&self) -> Vec<Source> {
        let all = Source {
            file: None,
            name: String::new(),
            level: Some(self.all.level(0)),
        };
        let open = self.sources.iter().map(|(app, senses)| Source {
            file: Some(app.file.clone()),
            name: app.name.clone(),
            level: Some(senses.level(0)),
        });
        let mut sources: Vec<Source> = std::iter::once(all).chain(open).collect();
        if let Some(file) = &self.effect.app
            && self.followed().is_none()
        {
            let stem = file.strip_suffix(".exe").unwrap_or(file);
            sources.push(Source {
                file: Some(file.clone()),
                name: self.name(file).unwrap_or(stem).into(),
                level: (!self.is_waiting()).then_some(0.0),
            });
        }
        sources
    }

    pub fn temperature(&self) -> Option<f64> {
        self.all.temperature()
    }
}

#[cfg(test)]
pub mod tests {
    use dimmglow_live::folder::Settings;

    use super::*;

    pub fn playing(mode: LiveMode) -> State {
        State {
            settings: Some(Settings {
                on: true,
                at_login: false,
                accept_untested: false,
                origin: 500.0,
                effect: LiveEffect::new(mode),
            }),
            running: true,
            end: None,
        }
    }

    pub fn sound(all: f64, apps: &[(&str, f64)]) -> Sensed {
        let app = |&(name, level): &(&str, f64)| App {
            file: format!("{}.exe", name.to_lowercase()),
            name: name.into(),
            level,
        };
        Sensed {
            sound: Heard {
                all,
                apps: apps.iter().map(app).collect(),
            },
            temperature: None,
        }
    }

    #[test]
    fn it_opens_on_what_plays() {
        let mut live = Live::default();
        live.know(&playing(LiveMode::Wave), 1000.0);
        assert!(live.is_playing() && live.is_shown());
        assert_eq!((live.effect.mode, live.at_login), (LiveMode::Wave, false));
        assert_eq!(live.played(1000.0), 500.0, "as the memory shows it");
        // What the user changes afterwards stays.
        live.effect.brightness = 50;
        live.know(&playing(LiveMode::Wave), 1001.0);
        assert_eq!(live.effect.brightness, 50);
        assert!(live.is_playing() && !live.is_shown());
        live.stopped();
        assert!(!live.is_playing());
    }

    #[test]
    fn it_opens_on_what_played_last() {
        let mut live = Live::default();
        let at_login = live.at_login;
        let mut state = playing(LiveMode::Gradient);
        state.running = false;
        live.know(&state, 1000.0);
        assert!(!live.is_playing() && !live.is_shown());
        assert_eq!(live.effect.mode, LiveMode::Gradient);
        assert_eq!((live.played(1000.0), live.at_login), (0.0, at_login));

        let mut live = Live::default();
        live.know(&State::default(), 1000.0);
        assert_eq!(
            (live.effect.mode, live.played(1000.0)),
            (LiveMode::Rainbow, 0.0)
        );
        assert!(live.effect.reverse, "upwards, as in the mock-up");
    }

    #[test]
    fn the_wish_is_what_the_window_shows() {
        let mut live = Live::default();
        live.know(&State::default(), 1000.0);
        live.set_speed(Speed::Fastest, 1010.0);
        live.at_login = false;
        let wish = live.wish(true);
        assert_eq!(wish.effect, live.effect);
        assert_eq!(wish.effect.speed, Speed::Fastest);
        assert!(wish.accept_untested && !wish.at_login);
        // 10 seconds at the normal speed are 4 at the fastest one.
        assert!((wish.origin - 1006.0).abs() < 1e-9);
    }

    #[test]
    fn only_the_start_at_login_can_be_misunderstood() {
        let mut live = Live::default();
        live.know(&playing(LiveMode::Wave), 1000.0);
        assert!(!live.is_misunderstood());
        live.at_login = true;
        assert!(live.is_misunderstood());
        live.effect.brightness = 50;
        assert!(!live.is_misunderstood(), "the start button does both");
        live.stopped();
        assert!(!live.is_misunderstood());
    }

    #[test]
    fn the_sounds_are_listed_with_their_level() {
        let mut live = Live::default();
        live.sense(sound(0.5, &[("Game", 0.0), ("Music", 0.5)]), 10.0);
        let row = |file: Option<&str>, name: &str, level| Source {
            file: file.map(Into::into),
            name: name.into(),
            level,
        };
        let all = row(None, "", Some(0.5));
        let game = row(Some("game.exe"), "Game", Some(0.0));
        let music = row(Some("music.exe"), "Music", Some(0.5));
        assert_eq!(live.sources(), [all, game.clone(), music]);
        assert_eq!(live.senses().level(0), 0.5);
        live.follow(Some("game.exe".into()));
        assert_eq!(live.senses().level(0), 0.0);

        // The levels fall slowly, and a program that left stays when it is followed.
        live.sense(sound(0.0, &[("Music", 0.0)]), 10.1);
        let sources = live.sources();
        assert!(sources[0].level.unwrap() > 0.2 && sources[1].level.unwrap() > 0.2);
        assert_eq!(sources[2], game);
        let mut wait = |from: u32, to: u32| {
            for tenth in from..to {
                live.sense(sound(0.0, &[("Music", 0.0)]), f64::from(tenth) / 10.0);
            }
            (live.is_waiting(), live.sources()[2].clone())
        };
        assert_eq!(wait(102, 115), (false, game));
        assert_eq!(wait(115, 117), (true, row(Some("game.exe"), "Game", None)));
        live.sense(sound(0.0, &[("Game", 0.3)]), 11.8);
        assert!(!live.is_waiting());
        assert_eq!(live.sources().len(), 2);
    }

    #[test]
    fn nothing_is_closed_when_the_tab_comes_back() {
        let mut live = Live::default();
        live.follow(Some("music.exe".into()));
        live.sense(sound(0.5, &[("Music", 0.5)]), 10.0);
        live.sense(sound(0.0, &[]), 500.0);
        assert!(!live.is_waiting(), "the first look takes some time");
        live.sense(sound(0.0, &[]), 500.9);
        assert!(!live.is_waiting());
        live.sense(sound(0.0, &[]), 501.6);
        assert!(live.is_waiting());
    }

    #[test]
    fn a_closed_program_from_another_day_has_the_name_of_its_file() {
        let mut live = Live::default();
        live.effect.app = Some("music.exe".into());
        live.sense(sound(0.5, &[]), 1000.0);
        assert!(!live.is_waiting(), "the first look takes some time");
        live.sense(sound(0.5, &[]), 1000.8);
        live.sense(sound(0.5, &[]), 1001.6);
        assert!(live.is_waiting());
        assert_eq!(live.senses().level(0), 0.5);
        live.effect.mode = LiveMode::Audio;
        assert_eq!(live.senses().level(0), 0.0, "the LEDs wait for it");
        let sources = live.sources();
        assert_eq!(
            (sources[1].name.as_str(), sources[1].level),
            ("music", None)
        );
        live.follow(None);
        assert!(!live.is_waiting());
        assert_eq!(live.sources().len(), 1);
    }

    #[test]
    fn the_temperature_reaches_the_effect() {
        let mut live = Live::default();
        let sensed = Sensed {
            temperature: Some(52.0),
            ..sound(0.0, &[("Music", 0.0)])
        };
        live.sense(sensed, 10.0);
        assert_eq!(live.temperature(), Some(52.0));
        live.follow(Some("music.exe".into()));
        assert_eq!(live.senses().temperature(), Some(52.0));
    }

    #[test]
    fn an_effect_that_the_system_cannot_play_is_not_there() {
        let mut live = Live {
            has_sound: true,
            ..Live::default()
        };
        assert_eq!(live.kinds().collect::<Vec<_>>(), LiveMode::ALL);
        live.has_sound = false;
        assert_eq!(live.kinds().count(), 4);
        assert!(!live.kinds().any(|kind| kind == LiveMode::Audio));
    }
}
