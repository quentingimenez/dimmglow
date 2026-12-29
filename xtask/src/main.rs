//! `cargo xtask verify` runs exactly what the CI runs.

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
    if std::env::args().skip(1).ne(["verify".to_owned()]) {
        eprintln!("usage: cargo xtask verify");
        return ExitCode::FAILURE;
    }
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
