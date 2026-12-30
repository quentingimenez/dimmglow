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
fn sense() -> impl FnMut() -> Sensed {
    let mut sensors = Sensors::default();
    move || Sensed {
        sound: sensors.sound(),
        temperature: sensors.temperature(),
    }
}

#[cfg(windows)]
fn main() -> eframe::Result {
    use dimmglow_windows::{WindowsBus, folder, is_french, memory_modules};

    let language = if is_french() {
        Language::French
    } else {
        Language::English
    };
    let work = || {
        let mut machine = Machine::default();
        let live = dimmglow_live::control();
        move |job: &Job| machine.answer(job, &memory_modules(), WindowsBus::open, SETTLE, &live)
    };
    // The font of Windows for signs and gauges.
    let font = std::fs::read(folder().join(r"Fonts\bahnschrift.ttf")).ok();
    dimmglow_ui::run(language, font, work, sense, |address| {
        // The desktop opens the page, so that the browser does not get administrator rights.
        let _ = Command::new(folder().join("explorer.exe"))
            .arg(address)
            .spawn();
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
