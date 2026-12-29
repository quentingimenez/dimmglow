//! The folder of Windows.

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;

use windows::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_has_the_desktop() {
        let folder = folder();
        assert!(folder.is_absolute(), "{folder:?}");
        assert!(folder.join("explorer.exe").is_file(), "{folder:?}");
    }
}
