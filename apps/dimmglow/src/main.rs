//! Command line of DimmGlow.

mod chip;
mod status;

use std::error::Error;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use dimmglow_core::bus::Bus;
use dimmglow_core::effect::{Effect, Mode};
use dimmglow_core::kit;
use dimmglow_core::session::SETTLE;
use dimmglow_core::smbios::MemoryModule;

/// Lighting of G.SKILL memory, without a resident program.
#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Show the memory modules and their lighting controllers, without changing any setting
    Status,
    /// Make the memory play an effect by itself
    Chip(chip::ChipArgs),
    /// Turn the lighting off
    Off(chip::TargetArgs),
}

/// A command whose arguments make sense.
enum Task {
    Status,
    Change(Effect, chip::TargetArgs),
}

impl Command {
    fn check(self) -> Result<Task, Box<dyn Error>> {
        Ok(match self {
            Self::Status => Task::Status,
            Self::Chip(args) => Task::Change(args.effect()?, args.target),
            Self::Off(target) => Task::Change(Effect::new(Mode::Off, vec![], None, false)?, target),
        })
    }
}

impl Task {
    /// Runs on the memory of this machine. `open` gives the bus, once the memory allows it.
    fn run<B: Bus, E: Error + 'static>(
        self,
        modules: &[MemoryModule],
        open: impl FnOnce() -> Result<B, E>,
    ) -> Result<String, Box<dyn Error>> {
        kit::require_gskill(modules)?;
        match self {
            Self::Status => Ok(status::run(modules, &mut open()?)?),
            Self::Change(effect, target) => {
                if !target.accept_untested {
                    kit::require_tested(modules).map_err(|error| {
                        format!("{error}. To try it anyway, add --accept-untested")
                    })?;
                }
                chip::run(&mut open()?, &effect, &target, SETTLE)
            }
        }
    }
}

#[cfg(windows)]
fn run(command: Command) -> Result<String, Box<dyn Error>> {
    use dimmglow_windows::{WindowsBus, memory_modules};

    command.check()?.run(&memory_modules(), WindowsBus::open)
}

#[cfg(target_os = "linux")]
fn run(command: Command) -> Result<String, Box<dyn Error>> {
    use dimmglow_linux::{LinuxBus, memory_modules};

    command.check()?.run(&memory_modules()?, LinuxBus::open)
}

fn main() -> ExitCode {
    match run(Cli::parse().command) {
        Ok(report) => {
            print!("{report}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use std::convert::Infallible;

    use dimmglow_core::fake::{FakeBus, FakeChip};

    use super::*;

    fn run_line(line: &str, manufacturer: &str) -> Result<String, String> {
        let modules = [MemoryModule {
            bank: "BANK 0".into(),
            slot: "DIMM 1".into(),
            manufacturer: manufacturer.into(),
            part_number: "UNKNOWN".into(),
        }];
        let words = ["dimmglow"].into_iter().chain(line.split_whitespace());
        let bus = FakeBus::default().with(0x70, FakeChip::new("AUDA0-E6K5-0101", 8));
        let task = Cli::try_parse_from(words).unwrap().command.check();
        task.and_then(|task| task.run(&modules, || Ok::<_, Infallible>(bus)))
            .map_err(|error| error.to_string())
    }

    #[test]
    fn the_bus_stays_closed_without_gskill_memory() {
        let modules = [];
        let open = || -> Result<FakeBus, Infallible> { panic!("the bus was opened") };
        assert!(Task::Status.run(&modules, open).is_err());
    }

    #[test]
    fn untested_memory_can_be_shown_but_not_changed_without_the_flag() {
        assert!(run_line("status", "G.Skill").unwrap().contains("0x70"));
        assert!(
            run_line("off", "G.Skill")
                .unwrap_err()
                .contains("--accept-untested")
        );
        assert_eq!(
            run_line("off --accept-untested", "G.Skill"),
            Ok("0x70: off\n".into())
        );
        assert_eq!(
            run_line("chip rainbow --accept-untested", "G.Skill"),
            Ok("0x70: rainbow\n".into())
        );
        assert!(run_line("off --accept-untested", "Corsair").is_err());
    }

    #[test]
    fn a_setting_without_a_meaning_is_refused_first() {
        assert_eq!(
            run_line("chip rainbow ff0000", "Corsair"),
            Err("`rainbow` chooses its own colours".into())
        );
    }
}
