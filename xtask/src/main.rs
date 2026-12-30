//! `cargo xtask verify` runs exactly what the CI runs, `cargo xtask package` makes
//! the archives, the installer and the packages.

mod linux;
mod package;

use std::process::{Command, ExitCode};

const VERIFY: [&[&str]; 5] = [
    &["fmt", "--all", "--", "--check"],
    &[
        "clippy",
        "--workspace",
        "--all-targets",
        "--locked",
        "--",
        "-D",
        "warnings",
    ],
    &[
        "nextest",
        "run",
        "--workspace",
        "--locked",
        "--no-fail-fast",
    ],
    &["test", "--doc", "--workspace", "--locked", "--quiet"],
    &["deny", "--locked", "check"],
];

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match arguments.join(" ").as_str() {
        "verify" => verify(),
        "package" => match package::run() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("error: {error}");
                ExitCode::FAILURE
            }
        },
        _ => {
            eprintln!("usage: cargo xtask <verify|package>");
            ExitCode::FAILURE
        }
    }
}

fn verify() -> ExitCode {
    for arguments in VERIFY {
        println!("> cargo {}", arguments.join(" "));
        let succeeded = Command::new("cargo")
            .args(arguments)
            .status()
            .is_ok_and(|s| s.success());
        if !succeeded {
            eprintln!("failed: cargo {}", arguments.join(" "));
            return ExitCode::FAILURE;
        }
    }
    println!("verify: all checks passed");
    ExitCode::SUCCESS
}
