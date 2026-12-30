//! `dimmglow-ui`, the window of DimmGlow.

// No terminal behind the window.
#![cfg_attr(windows, windows_subsystem = "windows")]

use std::process::Command;

use dimmglow_core::session::SETTLE;
use dimmglow_live::Sensors;
use dimmglow_ui::live::Sensed;
use dimmglow_ui::machine::{Job, Machine};
use dimmglow_ui::text::Language;

/// What the PC feels, for the effects that react to it.
#[cfg(target_os = "linux")]
fn sense() -> impl FnMut() -> Sensed {
    let mut sensors = Sensors::default();
    move || Sensed {
        sound: sensors.sound(),
        temperature: sensors.temperature(),
    }
}

#[cfg(windows)]
fn main() -> eframe::Result {
    use std::sync::Arc;

    use dimmglow_ui::helper::{Client, Shared};
    use dimmglow_windows::{HELPER, allow_helper, answer_window, call_helper, folder, is_french};

    let failed = |error: std::io::Error| eframe::Error::AppCreation(error.into());
    let arguments: Vec<_> = std::env::args().skip(1).collect();
    match arguments.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [HELPER] => return serve(answer_window(None)).map_err(failed),
        [HELPER, window] => {
            let window = window.parse().map_err(std::io::Error::other);
            let pipe = window.and_then(|window| answer_window(Some(window)));
            return serve(pipe).map_err(failed);
        }
        // For the installer.
        ["--allow-helper"] => return allow_helper().map_err(failed),
        _ => {}
    }

    let language = if is_french() {
        Language::French
    } else {
        Language::English
    };
    let shared = Arc::new(Shared::default());
    let thermometer = Arc::clone(&shared);
    let start = || {
        let pipe = call_helper()?;
        Ok(Client::new(pipe.try_clone()?, pipe))
    };
    let work = move || move |job: &Job| shared.ask(start, job);
    let sense = move || {
        let mut sensors = Sensors::default();
        move || Sensed {
            sound: sensors.sound(),
            temperature: thermometer.temperature(),
        }
    };
    // The font of Windows for signs and gauges.
    let font = std::fs::read(folder().join(r"Fonts\bahnschrift.ttf")).ok();
    dimmglow_ui::run(language, font, work, sense, |address| {
        // The desktop opens the page, whoever started this program.
        let _ = Command::new(folder().join("explorer.exe"))
            .arg(address)
            .spawn();
    })
}

/// Is the helper, until the window closes.
#[cfg(windows)]
fn serve(pipe: std::io::Result<std::fs::File>) -> std::io::Result<()> {
    use dimmglow_ui::machine::Report;
    use dimmglow_windows::{WindowsBus, memory_modules};

    let pipe = pipe?;
    let mut machine = Machine::default();
    let mut sensors = Sensors::default();
    let live = dimmglow_live::control();
    dimmglow_ui::helper::serve(pipe.try_clone()?, pipe, |job| match job {
        Job::Feel => Report::Felt(sensors.temperature()),
        job => machine.answer(job, &memory_modules(), WindowsBus::open, SETTLE, &live),
    })
}

#[cfg(target_os = "linux")]
fn main() -> eframe::Result {
    use dimmglow_linux::{LinuxBus, memory_modules};
    use dimmglow_ui::helper;
    use dimmglow_ui::machine::{Blocked, Report};

    let mut machine = Machine::default();
    let live = dimmglow_live::control();
    let direct = move |job: &Job| match memory_modules() {
        Ok(modules) => machine.answer(job, &modules, LinuxBus::open, SETTLE, &live),
        Err(error) => Report::Blocked(Blocked::from(error)),
    };
    if std::env::args().nth(1).as_deref() == Some("--helper") {
        let served = helper::serve(std::io::stdin(), std::io::stdout(), direct);
        return served.map_err(|error| eframe::Error::AppCreation(error.into()));
    }

    let language = Language::from_variables(|name| std::env::var(name).ok());
    let work = || {
        let mut client = None;
        move |job: &Job| helper::ask(&mut client, linux::start_helper, job)
    };
    dimmglow_ui::run(language, None, work, sense, |address| {
        let _ = Command::new("xdg-open").arg(address).spawn();
    })
}

#[cfg(target_os = "linux")]
mod linux {
    use std::io;
    use std::process::{ChildStdin, ChildStdout, Command, Stdio};

    use dimmglow_linux::appimage;
    use dimmglow_ui::helper::Client;

    /// Runs this program again as root, once the user has given a password.
    pub fn start_helper() -> io::Result<Client<ChildStdout, ChildStdin>> {
        // Root cannot read what is inside an AppImage of the user, only open it again.
        let program = appimage().map_or_else(std::env::current_exe, Ok)?;
        let mut helper = Command::new("pkexec")
            .arg(program)
            .arg("--helper")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|error| match error.kind() {
                io::ErrorKind::NotFound => io::Error::other(
                    "the window gets root rights through pkexec, which is not installed: \
                     it comes with polkit",
                ),
                _ => error,
            })?;
        match (helper.stdout.take(), helper.stdin.take()) {
            (Some(reports), Some(jobs)) => Ok(Client::new(reports, jobs)),
            _ => Err(io::ErrorKind::BrokenPipe.into()),
        }
    }
}
