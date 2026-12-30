//! Command line of DimmGlow.

mod chip;
mod live;
mod status;

use std::error::Error;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use dimmglow_core::bus::Bus;
use dimmglow_core::effect::{Effect, Mode};
use dimmglow_core::kit;
use dimmglow_core::session::SETTLE;
use dimmglow_core::smbios::MemoryModule;
use dimmglow_live::control::{Control, Host};

/// Lighting of G.SKILL memory, without a resident program for the effects of the memory.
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
    /// Play an effect that the PC animates, until another command stops it
    #[command(subcommand)]
    Live(live::LiveCommand),
}

/// A command whose arguments make sense.
enum Task {
    Status,
    Change(Effect, chip::TargetArgs),
    Live(live::LiveCommand),
}

impl Command {
    fn check(self) -> Result<Task, Box<dyn Error>> {
        Ok(match self {
            Self::Status => Task::Status,
            Self::Chip(args) => Task::Change(args.effect()?, args.target),
            Self::Off(target) => Task::Change(Effect::new(Mode::Off, vec![], None, false)?, target),
            Self::Live(command) => Task::Live(command),
        })
    }
}

impl Task {
    /// Runs on the memory of this machine. `open` gives the bus, once the memory allows it.
    fn run<B: Bus, E: Error + 'static>(
        self,
        modules: &[MemoryModule],
        open: impl FnOnce() -> Result<B, E>,
        control: &Control<impl Host>,
    ) -> Result<String, Box<dyn Error>> {
        match self {
            // It asks for the memory itself, except to stop: the memory may be gone by then.
            Self::Live(command) => command.run(modules, control),
            Self::Status => {
                kit::require_gskill(modules)?;
                Ok(status::run(modules, &mut open()?)?)
            }
            Self::Change(effect, target) => {
                kit::require_gskill(modules)?;
                require_tested(modules, target.accept_untested)?;
                // Both would write to the memory.
                control.stop()?;
                chip::run(&mut open()?, &effect, &target, SETTLE)
            }
        }
    }
}

fn require_tested(modules: &[MemoryModule], accepted: bool) -> Result<(), String> {
    if accepted {
        return Ok(());
    }
    kit::require_tested(modules)
        .map_err(|error| format!("{error}. To try it anyway, add --accept-untested"))
}

#[cfg(windows)]
fn run(command: Command) -> Result<String, Box<dyn Error>> {
    use dimmglow_windows::{WindowsBus, memory_modules};

    command.check()?.run(
        &memory_modules(),
        WindowsBus::open,
        &dimmglow_live::control(),
    )
}

#[cfg(target_os = "linux")]
fn run(command: Command) -> Result<String, Box<dyn Error>> {
    use dimmglow_linux::{LinuxBus, memory_modules};

    command.check()?.run(
        &memory_modules()?,
        LinuxBus::open,
        &dimmglow_live::control(),
    )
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
    use dimmglow_live::fake::Resident;

    use super::*;

    fn run_line(line: &str, manufacturer: &str) -> Result<String, String> {
        run_with(line, manufacturer, &Resident::new())
    }

    fn run_with(line: &str, manufacturer: &str, resident: &Resident) -> Result<String, String> {
        let modules = [MemoryModule {
            bank: "BANK 0".into(),
            slot: "DIMM 1".into(),
            manufacturer: manufacturer.into(),
            part_number: "UNKNOWN".into(),
        }];
        let words = ["dimmglow"].into_iter().chain(line.split_whitespace());
        let bus = FakeBus::default().with(0x70, FakeChip::new("AUDA0-E6K5-0101", 8));
        let task = Cli::try_parse_from(words).unwrap().command.check();
        let open = || {
            assert!(!resident.plays(), "both write to the memory");
            Ok::<_, Infallible>(bus)
        };
        task.and_then(|task| task.run(&modules, open, &resident.control()))
            .map_err(|error| error.to_string())
    }

    #[test]
    fn the_bus_stays_closed_without_gskill_memory() {
        let modules = [];
        let open = || -> Result<FakeBus, Infallible> { panic!("the bus was opened") };
        let resident = Resident::new();
        let control = resident.control();
        assert!(Task::Status.run(&modules, open, &control).is_err());
    }

    #[test]
    fn an_effect_of_the_pc_stops_even_when_the_memory_was_replaced() {
        let resident = Resident::new();
        assert!(run_with("live wave --accept-untested", "G.Skill", &resident).is_ok());
        assert!(run_with("live stop", "Corsair", &resident).is_ok());
        assert!(!resident.plays());
        assert!(run_with("live wave --accept-untested", "Corsair", &resident).is_err());
        assert!(!resident.plays());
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

    #[test]
    fn the_effects_of_the_memory_and_of_the_pc_take_turns() {
        let resident = Resident::new();
        assert!(run_with("live wave --accept-untested", "G.Skill", &resident).is_ok());
        assert!(resident.plays());
        // A change that is refused stops nothing.
        assert!(run_with("off", "G.Skill", &resident).is_err());
        assert!(resident.plays());
        assert_eq!(
            run_with("off --accept-untested", "G.Skill", &resident),
            Ok("0x70: off\n".into())
        );
        assert!(!resident.plays());
    }
}
