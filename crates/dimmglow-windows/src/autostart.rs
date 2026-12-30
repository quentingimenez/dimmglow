//! The scheduled tasks that start a program with administrator rights and without a question: when
//! the user logs in, or when the window needs its helper.

use std::ffi::c_void;
use std::io;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::{fs, ptr};

use windows::Win32::Foundation::{CloseHandle, HANDLE, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser};
use windows::Win32::System::Threading::{CREATE_NO_WINDOW, GetCurrentProcess, OpenProcessToken};
use windows::core::PWSTR;

use crate::folder::folder;

const TASK: &str = "DimmGlow";
/// The installer also knows this name.
const HELPER_TASK: &str = "DimmGlow window";

/// What a task starts.
struct Action<'a> {
    program: &'a Path,
    arguments: &'a str,
    description: &'a str,
    /// Otherwise it only starts when somebody asks for it.
    at_login: bool,
}

/// Starts `program` at each login, or nothing any more. Only an administrator may be able to
/// change this program and its folder.
pub fn set_autostart(program: Option<&Path>) -> io::Result<()> {
    let action = program.map(|program| Action {
        program,
        arguments: "",
        description: "Plays the lighting effect chosen in DimmGlow.",
        at_login: true,
    });
    set_task(TASK, action.as_ref())
}

/// Lets [`run_task`] start `program` with these arguments. Only an administrator may be able to
/// change this program and its folder.
pub(crate) fn set_helper(program: &Path, arguments: &str) -> io::Result<()> {
    let action = Action {
        program,
        arguments,
        description: "Gives the window of DimmGlow access to the lighting of the memory.",
        at_login: false,
    };
    set_task(HELPER_TASK, Some(&action))
}

/// Starts what [`set_helper`] chose, which needs no rights.
pub(crate) fn run_task() -> io::Result<()> {
    schtasks(&["/Run", "/TN", HELPER_TASK])
}

fn set_task(name: &str, action: Option<&Action>) -> io::Result<()> {
    let Some(action) = action else {
        // It fails when there is no such task.
        return match schtasks(&["/Query", "/TN", name]) {
            Ok(()) => schtasks(&["/Delete", "/TN", name, "/F"]),
            Err(_) => Ok(()),
        };
    };
    let task = document(&user()?, action)?;
    let file = action.program.with_extension("xml");
    // The only encoding that every Windows reads here.
    let text: Vec<u8> = ("\u{FEFF}".encode_utf16())
        .chain(task.encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect();
    fs::write(&file, text)?;
    let made = match file.to_str() {
        Some(file) => schtasks(&["/Create", "/TN", name, "/XML", file, "/F"]),
        None => Err(io::ErrorKind::InvalidInput.into()),
    };
    fs::remove_file(&file)?;
    made
}

fn schtasks(arguments: &[&str]) -> io::Result<()> {
    let output = Command::new(folder().join(r"System32\schtasks.exe"))
        .args(arguments)
        .stdin(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW.0)
        .output()?;
    if output.status.success() {
        return Ok(());
    }
    let reason = String::from_utf8_lossy(&output.stderr);
    Err(io::Error::other(format!(
        "the scheduled task was refused: {}",
        reason.trim()
    )))
}

/// The task, for this user only. It has no time limit, and laptops keep it on battery. Each window
/// has its own helper, so the same task may run twice.
fn document(user: &str, action: &Action) -> io::Result<String> {
    let program = (action.program.to_str())
        .ok_or(io::ErrorKind::InvalidInput)?
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let Action {
        arguments,
        description,
        ..
    } = action;
    let trigger = if action.at_login {
        format!("<LogonTrigger><UserId>{user}</UserId></LogonTrigger>")
    } else {
        String::new()
    };
    Ok(format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>{description}</Description>
  </RegistrationInfo>
  <Triggers>{trigger}</Triggers>
  <Principals>
    <Principal id="User">
      <UserId>{user}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>Parallel</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>5</Priority>
  </Settings>
  <Actions Context="User">
    <Exec>
      <Command>"{program}"</Command>
      <Arguments>{arguments}</Arguments>
    </Exec>
  </Actions>
</Task>
"#
    ))
}

/// The security identifier of the user who runs this program.
fn user() -> windows::core::Result<String> {
    let mut token = HANDLE::default();
    // SAFETY: the pointer is valid for a write.
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }?;
    // Aligned for the structure at its start, and long enough for any identifier after it.
    let mut space = [0_u64; 32];
    let length = size_of_val(&space) as u32;
    let start: *mut c_void = space.as_mut_ptr().cast();
    // SAFETY: the function writes within the space, whose length it gets.
    let read = unsafe { GetTokenInformation(token, TokenUser, Some(start), length, &mut 0) };
    // SAFETY: nothing uses the token after this.
    let _ = unsafe { CloseHandle(token) };
    read?;
    // SAFETY: Windows just wrote this structure there.
    let user = unsafe { ptr::read(start.cast::<TOKEN_USER>()) };
    let mut text = PWSTR::null();
    // SAFETY: the identifier is in `space`, which is still there.
    unsafe { ConvertSidToStringSidW(user.User.Sid, &mut text) }?;
    // SAFETY: Windows returned a valid string.
    let copy = unsafe { text.to_string() };
    // SAFETY: the string belongs to this function, which has its own copy now.
    unsafe { LocalFree(Some(HLOCAL(text.0.cast()))) };
    Ok(copy?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_task_is_for_this_user_and_this_program() {
        let mut action = Action {
            program: Path::new(r"C:\Tom & Co\live.exe"),
            arguments: "--helper",
            description: "Plays.",
            at_login: true,
        };
        let user = "<UserId>S-1-5-21-7</UserId>";
        let task = document("S-1-5-21-7", &action).unwrap();
        assert_eq!(task.matches(user).count(), 2);
        assert!(task.contains(&format!("<LogonTrigger>{user}</LogonTrigger>")));
        assert!(task.contains(r#"<Command>"C:\Tom &amp; Co\live.exe"</Command>"#));
        assert!(task.contains("<Arguments>--helper</Arguments>"));
        assert!(task.contains("<Description>Plays.</Description>"));

        action.at_login = false;
        action.program = Path::new("<>");
        let task = document("S-1-5-21-7", &action).unwrap();
        assert_eq!(task.matches(user).count(), 1);
        assert!(task.contains("<Triggers></Triggers>"), "only when asked");
        assert!(task.contains("\"&lt;&gt;\""));
    }

    #[test]
    fn the_user_has_an_identifier() {
        let user = user().unwrap();
        assert!(user.starts_with("S-1-5-"), "{user}");
    }

    #[test]
    fn a_task_that_is_not_there_can_be_removed() {
        set_task("DimmGlow test that nobody made", None).unwrap();
        assert!(schtasks(&["/Query", "/TN", "DimmGlow test that nobody made"]).is_err());
    }
}
