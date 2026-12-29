//! The real program as a helper, the way the window starts it on Linux.

#![cfg(target_os = "linux")]

use std::process::{Command, Stdio};

use dimmglow_ui::helper::Client;
use dimmglow_ui::machine::{Job, Report};

#[test]
fn the_program_answers_as_a_helper_and_ends_with_the_window() {
    let mut helper = Command::new(env!("CARGO_BIN_EXE_dimmglow-ui"))
        .arg("--helper")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut client = Client::new(helper.stdout.take().unwrap(), helper.stdin.take().unwrap());
    // What it finds depends on the computer and on the rights of the test.
    for _ in 0..2 {
        let report = client.ask(&Job::Look).unwrap();
        assert!(
            matches!(report, Report::Found { .. } | Report::Blocked(_)),
            "{report:?}"
        );
    }
    drop(client);
    assert!(helper.wait().unwrap().success());
}
