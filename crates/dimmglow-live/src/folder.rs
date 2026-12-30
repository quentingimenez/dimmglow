//! The files that the resident and the programs that control it share.

use std::fs::{self, File, TryLockError};
use std::io::{self, ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use dimmglow_core::live::LiveEffect;
use serde::{Deserialize, Serialize};

/// No file of settings is this long.
const LONGEST: u64 = 8 * 1024;

const SETTINGS: &str = "live.json";
const STAGE: &str = "live.stage";
const LOCK: &str = "live.lock";

const LOCK_TRIES: u32 = 25;
const LOCK_PAUSE: Duration = Duration::from_millis(20);

/// What the user asked for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    /// Whether the resident has to play. It leaves when this becomes false.
    pub on: bool,
    /// Whether it starts again when the user logs in.
    pub at_login: bool,
    /// Whether the user agreed to go on with memory that nobody has tested yet.
    pub accept_untested: bool,
    /// The time when the effect began, in seconds since 1970.
    pub origin: f64,
    pub effect: LiveEffect,
}

impl Settings {
    /// Reads a file of settings, and refuses what no program of DimmGlow writes.
    pub fn parse(text: &[u8]) -> Option<Self> {
        let settings: Self = serde_json::from_slice(text).ok()?;
        settings.is_valid().then_some(settings)
    }

    pub fn is_valid(&self) -> bool {
        self.effect.is_valid() && self.origin.abs() <= 1e11
    }
}

/// Where the resident is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Stage {
    Starting,
    Playing,
    /// It left by itself, for this reason.
    Ended(End),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum End {
    /// Another program took the lighting back again and again.
    Rival,
    Failed(String),
}

impl std::error::Error for End {}

impl std::fmt::Display for End {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Rival => write!(f, "another program controls the lighting"),
            Self::Failed(reason) => write!(f, "{reason}"),
        }
    }
}

/// Only an administrator may change what is there: the resident runs with those rights.
#[derive(Clone, Debug)]
pub struct Folder(PathBuf);

impl Folder {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self(path.into())
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn log(&self) -> PathBuf {
        self.0.join("live.log")
    }

    pub fn settings(&self) -> io::Result<Settings> {
        let mut text = Vec::new();
        let file = File::open(self.0.join(SETTINGS))?;
        file.take(LONGEST).read_to_end(&mut text)?;
        Settings::parse(&text).ok_or_else(|| ErrorKind::InvalidData.into())
    }

    pub fn save(&self, settings: &Settings) -> io::Result<()> {
        if !settings.is_valid() {
            return Err(ErrorKind::InvalidInput.into());
        }
        self.write(SETTINGS, settings)
    }

    /// The last stage of the resident, which may be gone since: see [`Folder::is_running`].
    pub fn stage(&self) -> Option<Stage> {
        serde_json::from_slice(&fs::read(self.0.join(STAGE)).ok()?).ok()
    }

    pub fn set_stage(&self, stage: Option<&Stage>) -> io::Result<()> {
        if let Some(stage) = stage {
            return self.write(STAGE, stage);
        }
        match fs::remove_file(self.0.join(STAGE)) {
            Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    pub fn is_running(&self) -> bool {
        // Shared, so that two looks do not take each other for a resident.
        File::open(self.0.join(LOCK))
            .is_ok_and(|file| matches!(file.try_lock_shared(), Err(TryLockError::WouldBlock)))
    }

    /// Stays the only resident for as long as the file lives, or gives nothing when there is one.
    pub fn lock(&self) -> io::Result<Option<File>> {
        fs::create_dir_all(&self.0)?;
        let mut options = File::options();
        let file = (options.read(true).write(true).create(true).truncate(false))
            .open(self.0.join(LOCK))?;
        for _ in 0..LOCK_TRIES {
            match file.try_lock() {
                Ok(()) => return Ok(Some(file)),
                // Somebody may only be looking whether a resident is there.
                Err(TryLockError::WouldBlock) => thread::sleep(LOCK_PAUSE),
                Err(TryLockError::Error(error)) => return Err(error),
            }
        }
        Ok(None)
    }

    /// Replaces a file at once: a reader sees the old content or the new one.
    fn write(&self, name: &str, content: &impl Serialize) -> io::Result<()> {
        fs::create_dir_all(&self.0)?;
        let new = self.0.join(format!("{name}.new"));
        fs::write(&new, serde_json::to_vec(content)?)?;
        fs::rename(new, self.0.join(name))
    }
}

#[cfg(test)]
pub(crate) mod scratch {
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::{env, process};

    use super::*;

    /// A folder of its own for a test, deleted when dropped.
    pub struct Scratch(pub Folder);

    impl Scratch {
        pub fn new() -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let number = NEXT.fetch_add(1, Ordering::Relaxed);
            let name = format!("dimmglow-live-{}-{number}", process::id());
            Self(Folder::new(env::temp_dir().join(name)))
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(self.0.path());
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use dimmglow_core::live::LiveMode;
    use proptest::prelude::*;

    use super::scratch::Scratch;
    use super::*;

    pub fn settings(mode: LiveMode) -> Settings {
        Settings {
            on: true,
            at_login: false,
            accept_untested: false,
            origin: 1000.0,
            effect: LiveEffect::new(mode),
        }
    }

    #[test]
    fn the_settings_come_back() {
        let scratch = Scratch::new();
        let folder = &scratch.0;
        assert_eq!(folder.settings().unwrap_err().kind(), ErrorKind::NotFound);
        let mut wanted = settings(LiveMode::Audio);
        wanted.effect.app = Some("music.exe".into());
        wanted.origin = 1_766_000_000.123;
        // Twice: the second one replaces a file.
        for on in [true, false] {
            wanted.on = on;
            folder.save(&wanted).unwrap();
            assert_eq!(folder.settings().unwrap(), wanted);
        }
        let files = fs::read_dir(folder.path()).unwrap().count();
        assert_eq!(files, 1, "nothing is left next to it");
    }

    #[test]
    fn settings_without_a_meaning_are_refused() {
        let scratch = Scratch::new();
        let folder = &scratch.0;
        let good = settings(LiveMode::Wave);
        folder.save(&good).unwrap();
        let mut bad = good.clone();
        bad.effect.brightness = 101;
        assert_eq!(
            folder.save(&bad).unwrap_err().kind(),
            ErrorKind::InvalidInput
        );
        bad = good.clone();
        bad.origin = f64::NAN;
        assert!(folder.save(&bad).is_err());
        assert_eq!(folder.settings().unwrap(), good, "the good ones stay");

        let write = |text: &str| fs::write(folder.path().join("live.json"), text).unwrap();
        let text = serde_json::to_string(&good).unwrap();
        write(&text.replace("\"brightness\":100", "\"brightness\":9"));
        assert_eq!(
            folder.settings().unwrap_err().kind(),
            ErrorKind::InvalidData
        );
        let long = format!("{{\"note\":\"{}\",", "x".repeat(10_000));
        write(&text.replacen('{', &long, 1));
        assert_eq!(
            folder.settings().unwrap_err().kind(),
            ErrorKind::InvalidData
        );
        write(&text);
        assert_eq!(folder.settings().unwrap(), good);
    }

    #[test]
    fn the_stage_comes_back() {
        let scratch = Scratch::new();
        let folder = &scratch.0;
        assert_eq!(folder.stage(), None);
        folder.set_stage(None).unwrap();
        for stage in [
            Stage::Starting,
            Stage::Playing,
            Stage::Ended(End::Rival),
            Stage::Ended(End::Failed("no bus".into())),
        ] {
            folder.set_stage(Some(&stage)).unwrap();
            assert_eq!(folder.stage(), Some(stage));
        }
        folder.set_stage(None).unwrap();
        assert_eq!(folder.stage(), None);
        // Something that stays there is no silence.
        fs::create_dir(folder.path().join(STAGE)).unwrap();
        assert!(folder.set_stage(None).is_err());
    }

    #[test]
    fn the_longest_settings_come_back() {
        let scratch = Scratch::new();
        let mut wanted = settings(LiveMode::Audio);
        wanted.effect.app = Some("𝄞".repeat(255));
        scratch.0.save(&wanted).unwrap();
        assert_eq!(scratch.0.settings().unwrap(), wanted);
    }

    #[test]
    fn there_is_only_one_resident() {
        let scratch = Scratch::new();
        let folder = &scratch.0;
        assert!(!folder.is_running());
        let lock = folder.lock().unwrap();
        assert!(lock.is_some() && folder.is_running());
        assert!(folder.lock().unwrap().is_none());
        assert!(folder.is_running());
        drop(lock);
        assert!(!folder.is_running());
        assert!(folder.lock().unwrap().is_some());
    }

    #[test]
    fn a_look_does_not_keep_a_resident_from_starting() {
        let scratch = Scratch::new();
        let folder = &scratch.0;
        drop(folder.lock().unwrap());
        let look = File::open(folder.path().join("live.lock")).unwrap();
        look.try_lock_shared().unwrap();
        assert!(!folder.is_running(), "another look is no resident");
        thread::scope(|scope| {
            let resident = scope.spawn(|| folder.lock().unwrap().is_some());
            thread::sleep(Duration::from_millis(100));
            drop(look);
            assert!(resident.join().unwrap());
        });
    }

    #[test]
    fn the_end_is_explained() {
        assert!(End::Rival.to_string().contains("another program"));
        assert_eq!(End::Failed("no bus".into()).to_string(), "no bus");
    }

    proptest! {
        #[test]
        fn any_file_is_read_without_a_crash(text: Vec<u8>) {
            prop_assert!(Settings::parse(&text).is_none_or(|settings| settings.is_valid()));
        }

        #[test]
        fn only_valid_settings_are_read(
            brightness: u8, sensitivity: u8, origin: f64, app in ".{0,300}",
        ) {
            let mut wanted = settings(LiveMode::Audio);
            wanted.effect.brightness = brightness;
            wanted.effect.sensitivity = sensitivity;
            wanted.origin = origin;
            wanted.effect.app = Some(app);
            let read = Settings::parse(&serde_json::to_vec(&wanted).unwrap());
            prop_assert_eq!(read.is_some(), wanted.is_valid());
        }
    }

    #[test]
    fn the_fuzzer_starts_from_real_settings() {
        let audio = include_bytes!("../../../fuzz/seeds/settings/audio");
        let gradient = include_bytes!("../../../fuzz/seeds/settings/gradient");
        assert!(Settings::parse(audio).is_some_and(|settings| settings.on));
        assert!(Settings::parse(gradient).is_some_and(|settings| !settings.on));
    }
}
