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

/// The check comes before any access to the hardware.
#[test]
fn explains_a_setting_without_a_meaning() {
    let output = Command::new(env!("CARGO_BIN_EXE_dimmglow"))
        .args(["chip", "rainbow", "ff0000"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert_eq!(
        String::from_utf8(output.stderr).unwrap().trim(),
        "error: `rainbow` chooses its own colours"
    );
}
