//! The helper of the window: the same program with administrator rights, at the other end of a pipe.
//!
//! The installer allows it once, with a scheduled task that Windows starts without a question. The
//! window itself never has these rights.

use std::fs::{self, File};
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use std::{env, process, thread};

use windows::Win32::Foundation::{
    CloseHandle, ERROR_CANCELLED, ERROR_NO_DATA, ERROR_PIPE_CONNECTED, ERROR_PIPE_LISTENING, HANDLE,
};
use windows::Win32::Storage::FileSystem::{PIPE_ACCESS_DUPLEX, SECURITY_IDENTIFICATION};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeServerProcessId,
    PIPE_NOWAIT, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE,
    PIPE_UNLIMITED_INSTANCES, PIPE_WAIT, SetNamedPipeHandleState,
};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::Shell::{
    SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, PCWSTR, PWSTR, w};

use crate::autostart::{run_task, set_helper};
use crate::com::Com;
use crate::folder::programs;

/// What tells the program to be the helper.
pub const HELPER: &str = "--helper";

/// How long a helper that Windows started may take to come.
const PATIENCE: Duration = Duration::from_secs(10);
const BUFFER: u32 = 64 * 1024;

/// Lets Windows start this program as the helper without a question, for the user who runs it.
pub fn allow_helper() -> io::Result<()> {
    let program = env::current_exe()?;
    if !is_installed(&program) {
        // Any program of the user could take its place, and get its rights.
        return Err(io::Error::other("only the installed program can do this"));
    }
    set_helper(&program, HELPER)
}

/// Starts a helper and waits for it. Windows only asks the user when nothing allowed it before: an
/// answer of no is a [`io::ErrorKind::BrokenPipe`].
pub fn call_helper() -> io::Result<File> {
    let program = env::current_exe()?;
    let door = Door::open(&name()?)?;
    if is_installed(&program)
        && run_task().is_ok()
        && let Some(pipe) = door.wait(PATIENCE)?
    {
        return Ok(pipe);
    }
    ask_rights(&program, &format!("{HELPER} {}", process::id()))?;
    let late = || io::Error::new(io::ErrorKind::TimedOut, "the helper does not answer");
    door.wait(PATIENCE)?.ok_or_else(late)
}

/// The end of the helper. It only works for the process `window`, or without one for a window of
/// the very same program: others would get rights that the user did not give them.
pub fn answer_window(window: Option<u32>) -> io::Result<File> {
    answer(&name()?, window)
}

fn answer(name: &str, window: Option<u32>) -> io::Result<File> {
    let pipe = File::options()
        .read(true)
        .write(true)
        // The other end may know who this is, but not act with its rights.
        .security_qos_flags(SECURITY_IDENTIFICATION.0)
        .open(name)?;
    let mut server = 0;
    // SAFETY: the pipe is open, and the pointer is valid for a write.
    unsafe { GetNamedPipeServerProcessId(handle(&pipe), &mut server) }?;
    let known = match window {
        Some(window) => server == window,
        None => image(server)? == image(process::id())?,
    };
    if known {
        Ok(pipe)
    } else {
        Err(io::ErrorKind::PermissionDenied.into())
    }
}

/// One for each session: two users may each have a window.
fn name() -> io::Result<String> {
    let mut session = 0;
    // SAFETY: the pointer is valid for a write.
    unsafe { ProcessIdToSessionId(process::id(), &mut session) }?;
    Ok(format!(r"\\.\pipe\DimmGlow.{session}"))
}

/// Whether the installer put this program where only an administrator can change it.
fn is_installed(program: &Path) -> bool {
    let folder = program
        .parent()
        .and_then(|path| fs::canonicalize(path).ok());
    let installed = programs().and_then(|path| fs::canonicalize(path.join("DimmGlow")).ok());
    folder.is_some() && folder == installed
}

/// The file of the program that a process runs.
fn image(process: u32) -> io::Result<PathBuf> {
    let mut path = [0; 1024];
    let mut length = path.len() as u32;
    // SAFETY: the function writes within the space, whose length it gets, and nothing uses the
    // process after it is closed.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process)?;
        let text = PWSTR(path.as_mut_ptr());
        let read = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, text, &mut length);
        let _ = CloseHandle(process);
        read?;
    }
    Ok(HSTRING::from_wide(&path[..length as usize])
        .to_os_string()
        .into())
}

/// Starts the program again after the question of Windows, and waits for the answer of the user.
fn ask_rights(program: &Path, arguments: &str) -> io::Result<()> {
    // The shell may need it to start a program.
    let _com = Com::start();
    let (program, arguments) = (HSTRING::from(program), HSTRING::from(arguments));
    let mut request = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        // This thread has no message loop, and the window tells what went wrong itself.
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(program.as_ptr()),
        lpParameters: PCWSTR(arguments.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..SHELLEXECUTEINFOW::default()
    };
    // SAFETY: the structure is complete, and its strings live until the end of the call.
    unsafe { ShellExecuteExW(&mut request) }.map_err(refusal)
}

/// Tells an answer of no from what goes wrong.
fn refusal(error: windows::core::Error) -> io::Error {
    if error.code() == ERROR_CANCELLED.to_hresult() {
        io::ErrorKind::BrokenPipe.into()
    } else {
        error.into()
    }
}

/// The end of the window, before a helper comes.
struct Door(File);

impl Door {
    fn open(name: &str) -> io::Result<Self> {
        // SAFETY: the name is a valid string.
        let pipe = unsafe {
            CreateNamedPipeW(
                &HSTRING::from(name),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_NOWAIT | PIPE_REJECT_REMOTE_CLIENTS,
                PIPE_UNLIMITED_INSTANCES,
                BUFFER,
                BUFFER,
                0,
                None,
            )
        };
        if pipe.is_invalid() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the handle is valid, and belongs to nobody else.
        Ok(Self(unsafe { File::from_raw_handle(pipe.0) }))
    }

    /// The pipe once somebody is at the other end, or `None` after this time.
    fn wait(&self, time: Duration) -> io::Result<Option<File>> {
        let start = Instant::now();
        let pipe = handle(&self.0);
        loop {
            // SAFETY: the pipe is open. It does not wait, so this returns at once.
            match unsafe { ConnectNamedPipe(pipe, None) } {
                Err(error) if error.code() == ERROR_PIPE_CONNECTED.to_hresult() => break,
                // SAFETY: the pipe is open.
                Err(error) if error.code() == ERROR_NO_DATA.to_hresult() => unsafe {
                    // Somebody came and left.
                    DisconnectNamedPipe(pipe)?;
                },
                Err(error) if error.code() != ERROR_PIPE_LISTENING.to_hresult() => {
                    return Err(error.into());
                }
                _ => {}
            }
            if start.elapsed() >= time {
                return Ok(None);
            }
            thread::sleep(Duration::from_millis(10));
        }
        // From now on, a reading waits for the answer.
        let mode = PIPE_READMODE_BYTE | PIPE_WAIT;
        // SAFETY: the pipe is open, and the pointer is valid for the time of the call.
        unsafe { SetNamedPipeHandleState(pipe, Some(&mode), None, None) }?;
        self.0.try_clone().map(Some)
    }
}

fn handle(file: &File) -> HANDLE {
    HANDLE(file.as_raw_handle())
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};

    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, WIN32_ERROR};

    use super::*;

    const SHORT: Duration = Duration::from_millis(60);
    const LONG: Duration = Duration::from_secs(5);

    fn own(test: &str) -> String {
        format!(r"\\.\pipe\DimmGlow.test.{test}.{}", process::id())
    }

    #[test]
    fn the_window_and_its_helper_talk_both_ways() {
        for window in [None, Some(process::id())] {
            let name = own("talk");
            let door = Door::open(&name).unwrap();
            let helper = thread::spawn(move || {
                let mut pipe = answer(&name, window).unwrap();
                let mut question = [0; 2];
                pipe.read_exact(&mut question).unwrap();
                // The window waits meanwhile, instead of reading nothing.
                thread::sleep(SHORT);
                pipe.write_all(&question.map(|byte| byte + 1)).unwrap();
                // The end of the window is the end of the pipe, not an error.
                assert_eq!(pipe.read(&mut question).unwrap(), 0);
            });
            let mut pipe = door.wait(LONG).unwrap().expect("a helper");
            drop(door);
            pipe.write_all(&[1, 2]).unwrap();
            let mut answer = [0; 2];
            pipe.read_exact(&mut answer).unwrap();
            assert_eq!(answer, [2, 3]);
            drop(pipe);
            helper.join().unwrap();
        }
    }

    #[test]
    fn the_window_waits_for_a_helper_that_stays() {
        let name = own("wait");
        let door = Door::open(&name).unwrap();
        let start = Instant::now();
        assert!(door.wait(SHORT).unwrap().is_none());
        assert!(start.elapsed() >= SHORT);
        drop(answer(&name, None).unwrap());
        assert!(door.wait(SHORT).unwrap().is_none(), "it left");
        let _helper = answer(&name, None).unwrap();
        assert!(door.wait(LONG).unwrap().is_some());
    }

    #[test]
    fn the_helper_works_for_nobody_else() {
        let name = own("other");
        assert!(answer(&name, None).is_err(), "there is no window");
        let _door = Door::open(&name).unwrap();
        let refused = answer(&name, Some(process::id() + 1)).unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::PermissionDenied);
    }

    #[test]
    fn a_user_who_says_no_is_not_a_failure() {
        let kind = |error: WIN32_ERROR| refusal(error.to_hresult().into()).kind();
        assert_eq!(kind(ERROR_CANCELLED), io::ErrorKind::BrokenPipe);
        assert_eq!(kind(ERROR_FILE_NOT_FOUND), io::ErrorKind::NotFound);
    }

    #[test]
    fn a_process_tells_its_program() {
        assert_eq!(image(process::id()).unwrap(), env::current_exe().unwrap());
        // The system itself is no program.
        assert!(image(0).is_err());
    }

    #[test]
    fn each_session_has_its_own_pipe() {
        let name = name().unwrap();
        let session = name.strip_prefix(r"\\.\pipe\DimmGlow.").unwrap();
        assert!(session.parse::<u32>().is_ok(), "{name}");
    }

    #[test]
    fn only_the_installed_program_is_allowed() {
        assert!(!is_installed(&env::current_exe().unwrap()));
        let installed = programs().unwrap().join("DimmGlow");
        let there = installed.is_dir();
        assert_eq!(is_installed(&installed.join("any.exe")), there);
        assert!(!is_installed(&installed.join(r"live\any.exe")));
        assert!(!is_installed(Path::new(r"C:\nobody made this\any.exe")));
        let refused = allow_helper().unwrap_err().to_string();
        assert!(refused.contains("installed"), "{refused}");
    }
}
