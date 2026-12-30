//! `dimmglow live`: effects that the PC animates, by a program that stays only as long as they
//! play.

use std::error::Error;
use std::thread;
use std::time::Duration;

use clap::{Args, Subcommand};
use dimmglow_core::effect::{Color, Speed};
use dimmglow_core::kit::require_gskill;
use dimmglow_core::live::{Heard, LiveEffect, LiveMode};
use dimmglow_core::smbios::MemoryModule;
use dimmglow_live::control::{Control, Host, State, Wish, now};
use dimmglow_live::{HAS_SOUND, Sensors};

use crate::chip::SpeedArg;
use crate::require_tested;

#[derive(Subcommand)]
pub enum LiveCommand {
    /// A rainbow that goes from one module to the next
    Rainbow {
        #[command(flatten)]
        moves: MoveArgs,
        #[command(flatten)]
        play: PlayArgs,
    },
    /// A wave over all the modules, whose colour changes slowly
    Wave {
        #[command(flatten)]
        moves: MoveArgs,
        #[command(flatten)]
        play: PlayArgs,
    },
    /// Two colours that melt into each other
    Gradient {
        #[command(flatten)]
        colors: ColorArgs,
        #[arg(long, value_enum, default_value = "normal")]
        speed: SpeedArg,
        #[command(flatten)]
        play: PlayArgs,
    },
    /// LEDs that rise with the sound, from the first colour to the second. No sound is recorded
    Audio {
        #[command(flatten)]
        colors: ColorArgs,
        /// Follow one program only, by a name that `dimmglow live apps` shows
        #[arg(long)]
        app: Option<String>,
        /// How high a sound goes, from 1 to 5
        #[arg(long, default_value_t = 3, value_parser = clap::value_parser!(u8).range(1..=5))]
        sensitivity: u8,
        #[command(flatten)]
        play: PlayArgs,
    },
    /// The temperature of the processor, from the first colour at 40 °C to the second at 85 °C
    Temperature {
        #[command(flatten)]
        colors: ColorArgs,
        #[command(flatten)]
        play: PlayArgs,
    },
    /// Stop the effect: the memory plays its own again
    Stop,
    /// Tell what plays now
    Status,
    /// Show the programs that have a sound open
    Apps,
}

#[derive(Args)]
pub struct MoveArgs {
    #[arg(long, value_enum, default_value = "normal")]
    speed: SpeedArg,
    /// Climb instead of going down
    #[arg(long)]
    reverse: bool,
}

#[derive(Args)]
pub struct ColorArgs {
    /// Two colours, such as 0000ff ff0000
    #[arg(num_args = 2)]
    colors: Option<Vec<Color>>,
}

#[derive(Args)]
pub struct PlayArgs {
    /// In percent, from 10 to 100
    #[arg(long, default_value_t = 100, value_parser = clap::value_parser!(u8).range(10..=100))]
    brightness: u8,
    /// Play the effect again each time you log in
    #[arg(long)]
    at_login: bool,
    /// Go on with memory that nobody has tested yet
    #[arg(long)]
    accept_untested: bool,
}

impl LiveCommand {
    pub fn run(
        self,
        modules: &[MemoryModule],
        control: &Control<impl Host>,
    ) -> Result<String, Box<dyn Error>> {
        let (mut effect, play) = match self {
            Self::Stop => {
                control.stop()?;
                return Ok("stopped\n".into());
            }
            Self::Status => return Ok(status(&control.state())),
            Self::Apps => return Ok(apps(&hear()?)),
            Self::Rainbow { moves, play } => (moves.effect(LiveMode::Rainbow), play),
            Self::Wave { moves, play } => (moves.effect(LiveMode::Wave), play),
            Self::Gradient {
                colors,
                speed,
                play,
            } => {
                let mut effect = colors.effect(LiveMode::Gradient);
                effect.speed = Speed::from(speed);
                (effect, play)
            }
            Self::Audio {
                colors,
                app,
                sensitivity,
                play,
            } => {
                let mut effect = colors.effect(LiveMode::Audio);
                effect.sensitivity = sensitivity;
                let heard = hear()?;
                effect.app = app.map(|app| file(&app, &heard)).transpose()?;
                (effect, play)
            }
            Self::Temperature { colors, play } => (colors.effect(LiveMode::Temperature), play),
        };
        require_gskill(modules)?;
        require_tested(modules, play.accept_untested)?;
        effect.brightness = play.brightness;
        control.start(Wish {
            effect,
            origin: now(),
            at_login: play.at_login,
            accept_untested: play.accept_untested,
        })?;
        Ok(status(&control.state()))
    }
}

impl MoveArgs {
    fn effect(&self, mode: LiveMode) -> LiveEffect {
        LiveEffect {
            speed: self.speed.into(),
            reverse: self.reverse,
            ..LiveEffect::new(mode)
        }
    }
}

impl ColorArgs {
    fn effect(self, mode: LiveMode) -> LiveEffect {
        let mut effect = LiveEffect::new(mode);
        if let Some(Ok(colors)) = self.colors.map(<[Color; 2]>::try_from) {
            effect.colors = colors;
        }
        effect
    }
}

/// Listens to the PC for a moment.
fn hear() -> Result<Heard, &'static str> {
    if !HAS_SOUND {
        return Err("DimmGlow cannot follow the sound on Linux yet");
    }
    let mut sensors = Sensors::default();
    sensors.sound();
    thread::sleep(Duration::from_millis(500));
    Ok(sensors.sound())
}

/// The file of a program, from any of its names. One that is closed needs the whole name.
fn file(name: &str, heard: &Heard) -> Result<String, String> {
    let name = name.to_lowercase();
    let known = heard.apps.iter().find(|app| {
        let stem = app.file.strip_suffix(".exe");
        app.file == name || stem == Some(&name) || app.name.to_lowercase() == name
    });
    match known {
        Some(app) => Ok(app.file.clone()),
        None if name.ends_with(".exe") => Ok(name),
        None => Err(format!(
            "`{name}` has no sound open, see `dimmglow live apps`. For a program that is closed, \
             give the name of its file, such as {name}.exe"
        )),
    }
}

fn apps(heard: &Heard) -> String {
    if heard.apps.is_empty() {
        return "no program has a sound open\n".into();
    }
    let line = |app: &dimmglow_core::live::App| {
        let level = (app.level * 100.0).round();
        format!("{}: {} at {level} %\n", app.file, app.name)
    };
    heard.apps.iter().map(line).collect()
}

fn status(state: &State) -> String {
    if let Some(end) = &state.end {
        return format!("stopped: {end}\n");
    }
    let Some(settings) = state.settings.as_ref().filter(|_| state.running) else {
        return "stopped\n".into();
    };
    let effect = &settings.effect;
    let app = effect.app.as_ref().map(|app| format!(" of {app}"));
    let login = if settings.at_login {
        ", again at each login"
    } else {
        ""
    };
    format!(
        "playing {}{} at {} %{login}\n",
        effect.mode.name(),
        app.unwrap_or_default(),
        effect.brightness
    )
}

#[cfg(test)]
mod tests {
    use clap::Parser;
    use dimmglow_core::live::App;
    use dimmglow_live::fake::Resident;
    use dimmglow_live::folder::End;

    use super::*;

    #[derive(Parser)]
    struct Line {
        #[command(subcommand)]
        live: LiveCommand,
    }

    fn run_line(line: &str, resident: &Resident) -> Result<String, String> {
        let words = ["live"].into_iter().chain(line.split_whitespace());
        let line = Line::try_parse_from(words).map_err(|error| error.to_string())?;
        let modules = [MemoryModule {
            bank: "BANK 0".into(),
            slot: "DIMM 1".into(),
            manufacturer: "G.Skill".into(),
            part_number: "F5-6000J3038F16G".into(),
        }];
        let result = line.live.run(&modules, &resident.control());
        result.map_err(|error| error.to_string())
    }

    #[test]
    fn a_line_starts_an_effect_and_another_stops_it() {
        let resident = Resident::new();
        assert_eq!(run_line("status", &resident), Ok("stopped\n".into()));
        let line = "wave --speed slow --reverse --brightness 40 --at-login";
        let playing = "playing wave at 40 %, again at each login\n";
        let before = now();
        assert_eq!(run_line(line, &resident), Ok(playing.into()));
        assert!(resident.plays() && resident.has_autostart());
        let settings = resident.settings();
        let expected = LiveEffect {
            speed: Speed::Slow,
            reverse: true,
            brightness: 40,
            ..LiveEffect::new(LiveMode::Wave)
        };
        assert_eq!(settings.effect, expected);
        assert!((before..=now()).contains(&settings.origin));
        assert_eq!(run_line("status", &resident), Ok(playing.into()));
        assert_eq!(run_line("stop", &resident), Ok("stopped\n".into()));
        assert!(!resident.plays() && !resident.has_autostart());
        assert_eq!(run_line("status", &resident), Ok("stopped\n".into()));
    }

    #[test]
    fn each_effect_has_its_own_options() {
        let effect = |line: &str| {
            let resident = Resident::new();
            run_line(line, &resident).map(|_| resident.settings().effect)
        };
        let colors = ["112233".parse().unwrap(), "445566".parse().unwrap()];
        let rainbow = LiveEffect::new(LiveMode::Rainbow);
        assert_eq!(effect("rainbow"), Ok(rainbow));
        let gradient = LiveEffect {
            colors,
            speed: Speed::Fastest,
            ..LiveEffect::new(LiveMode::Gradient)
        };
        assert_eq!(
            effect("gradient 112233 445566 --speed fastest"),
            Ok(gradient)
        );
        let temperature = LiveEffect {
            colors,
            ..LiveEffect::new(LiveMode::Temperature)
        };
        assert_eq!(effect("temperature 112233 445566"), Ok(temperature));
        for refused in [
            "disco",
            "rainbow 112233 445566",
            "gradient 112233",
            "gradient --reverse",
            "temperature --speed fast",
            "wave --brightness 9",
            "audio --sensitivity 6",
        ] {
            assert!(effect(refused).is_err(), "{refused}");
        }
    }

    #[test]
    #[cfg(windows)]
    fn the_sound_of_a_closed_program_can_be_chosen() {
        let resident = Resident::new();
        let line = "audio 112233 445566 --app Closed.exe --sensitivity 5";
        let playing = "playing audio of closed.exe at 100 %\n";
        assert_eq!(run_line(line, &resident), Ok(playing.into()));
        let effect = resident.settings().effect;
        assert_eq!((effect.sensitivity, effect.colors[1].red), (5, 0x44));
        assert!(run_line("audio --app nobody-has-this", &resident).is_err());
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn there_is_no_sound_on_linux_yet() {
        let resident = Resident::new();
        for line in ["audio", "apps"] {
            assert!(run_line(line, &resident).unwrap_err().contains("Linux"));
        }
        assert!(!resident.plays());
    }

    fn heard() -> Heard {
        let app = |file: &str, name: &str, level| App {
            file: file.into(),
            name: name.into(),
            level,
        };
        Heard {
            all: 0.5,
            apps: vec![
                app("msc.exe", "Music Player", 0.256),
                app("game.exe", "Game", 0.0),
            ],
        }
    }

    #[test]
    fn a_program_is_known_by_any_of_its_names() {
        for name in ["msc.exe", "MSC", "music player"] {
            assert_eq!(file(name, &heard()), Ok("msc.exe".into()), "{name}");
        }
        assert_eq!(file("Other.EXE", &heard()), Ok("other.exe".into()));
        assert!(file("other", &heard()).unwrap_err().contains("other.exe"));
    }

    #[test]
    fn the_programs_are_listed_with_their_level() {
        let expected = "msc.exe: Music Player at 26 %\ngame.exe: Game at 0 %\n";
        assert_eq!(apps(&heard()), expected);
        assert!(apps(&Heard::default()).contains("no program"));
    }

    #[test]
    fn the_status_tells_why_it_stopped() {
        let state = State {
            settings: None,
            running: false,
            end: Some(End::Failed("no bus".into())),
        };
        assert_eq!(status(&state), "stopped: no bus\n");
    }

    #[test]
    fn memory_that_nobody_tested_needs_a_word() {
        let resident = Resident::new();
        let unknown = [MemoryModule {
            bank: "BANK 0".into(),
            slot: "DIMM 1".into(),
            manufacturer: "G.Skill".into(),
            part_number: "UNKNOWN".into(),
        }];
        let run = |line: &str, modules: &[MemoryModule]| {
            let words = ["live"].into_iter().chain(line.split_whitespace());
            let live = Line::try_parse_from(words).unwrap().live;
            live.run(modules, &resident.control())
        };
        assert!(run("wave", &unknown).is_err());
        assert!(run("wave --accept-untested", &[]).is_err());
        assert!(!resident.plays());
        assert!(run("wave --accept-untested", &unknown).is_ok());
        assert!(resident.settings().accept_untested);
    }
}
