//! The folders of Windows.

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;

use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;
use windows::Win32::UI::Shell::{FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, SHGetKnownFolderPath};

/// Asks the system: any program of the user can change the variables that also name this folder,
/// and a program with administrator rights starts and reads files from it.
pub fn folder() -> PathBuf {
    let mut path = [0; 260];
    // SAFETY: the function writes within the slice, whose length it gets.
    let length = unsafe { GetSystemWindowsDirectoryW(Some(&mut path)) };
    // A longer path is not there: Windows itself limits this one to the length of the slice.
    PathBuf::from(OsString::from_wide(
        path.get(..length as usize).unwrap_or_default(),
    ))
}

/// The folder of the installed programs, which only an administrator can change.
pub fn programs() -> Option<PathBuf> {
    // SAFETY: the folder identifier is a constant of Windows.
    let folder =
        unsafe { SHGetKnownFolderPath(&FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, None) }.ok()?;
    // SAFETY: Windows returned a valid string.
    let path = unsafe { folder.to_string() };
    // SAFETY: the string belongs to this function, which has its own copy now.
    unsafe { CoTaskMemFree(Some(folder.0.cast())) };
    path.ok().map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_has_the_desktop() {
        let folder = folder();
        assert!(folder.is_absolute(), "{folder:?}");
        assert!(folder.join("explorer.exe").is_file(), "{folder:?}");
    }

    #[test]
    fn the_programs_are_in_a_folder_of_their_own() {
        let programs = programs().unwrap();
        assert!(programs.is_absolute() && programs.is_dir(), "{programs:?}");
        assert!(!programs.starts_with(folder()), "{programs:?}");
    }
}
