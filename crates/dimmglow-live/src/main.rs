//! `dimmglow-live`, which plays the effects that the PC animates. DimmGlow starts and stops it.

// No terminal: nobody reads it.
#![cfg_attr(windows, windows_subsystem = "windows")]

use std::process::ExitCode;

fn main() -> ExitCode {
    dimmglow_live::serve()
}
