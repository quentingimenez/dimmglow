//! Starts a program that outlives this one.

use std::io;
use std::path::Path;

use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Threading::{
    CREATE_NO_WINDOW, CreateProcessW, PROCESS_INFORMATION, STARTUPINFOW,
};
use windows::core::{HSTRING, PWSTR};

/// Starts `program` from its own folder. It gets nothing that this program has open, unlike with
/// [`std::process::Command`]: whoever reads what this program writes would wait for the other one.
pub fn launch(program: &Path) -> io::Result<()> {
    let folder = program.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let folder = HSTRING::from(folder);
    // Between quotes, so that a space does not cut the name.
    let mut line: Vec<u16> = (HSTRING::from("\"").iter())
        .chain(HSTRING::from(program).iter())
        .chain(HSTRING::from("\"").iter())
        .copied()
        .chain([0])
        .collect();
    let start = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        ..STARTUPINFOW::default()
    };
    let mut started = PROCESS_INFORMATION::default();
    // SAFETY: every string ends with a zero, and the pointers are valid for the time of the call.
    unsafe {
        CreateProcessW(
            &HSTRING::from(program),
            Some(PWSTR(line.as_mut_ptr())),
            None,
            None,
            false,
            CREATE_NO_WINDOW,
            None,
            &folder,
            &start,
            &mut started,
        )
    }?;
    for handle in [started.hThread, started.hProcess] {
        // SAFETY: both belong to this function, and nothing uses them after this.
        let _ = unsafe { CloseHandle(handle) };
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_starts_a_program_and_keeps_no_handle() {
        // It only writes the name of the PC, to nobody.
        let program = crate::folder().join(r"System32\hostname.exe");
        launch(&program).unwrap();
        let before = crate::handles::count();
        for _ in 0..20 {
            launch(&program).unwrap();
        }
        let after = crate::handles::count();
        assert!(after < before + 20, "{before} then {after}");
    }

    #[test]
    fn a_program_that_is_missing_is_an_error() {
        let program = crate::folder().join("nobody made this.exe");
        let error = launch(&program).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }
}
