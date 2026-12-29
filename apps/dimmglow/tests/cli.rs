//! The command line, without anything that reaches the hardware.

use std::process::Command;

#[test]
fn prints_its_version() {
    let output = Command::new(env!("CARGO_BIN_EXE_dimmglow"))
        .arg("--version")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(
        String::from_utf8(output.stdout)
            .unwrap()
            .starts_with("dimmglow ")
    );
}

#[test]
fn refuses_an_unknown_command() {
    let output = Command::new(env!("CARGO_BIN_EXE_dimmglow"))
        .arg("explode")
        .output()
        .unwrap();
    assert!(!output.status.success());
}
