//! Command line of DimmGlow.

mod status;

use std::process::ExitCode;

use clap::{Parser, Subcommand};

/// Lighting of G.SKILL memory, without a resident program.
#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Show the memory modules and their lighting controllers, without changing any setting.
    Status,
}

fn main() -> ExitCode {
    match Cli::parse().command {
        Command::Status => match status::run() {
            Ok(report) => {
                print!("{report}");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("error: {error}");
                ExitCode::FAILURE
            }
        },
    }
}
