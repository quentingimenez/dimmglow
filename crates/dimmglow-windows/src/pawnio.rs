//! The PawnIO driver, through the library that its installer puts next to it.

use std::ffi::{CStr, c_void};
use std::path::PathBuf;
use std::ptr;

use windows::Win32::Foundation::{FreeLibrary, HMODULE};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::Win32::UI::Shell::{FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
use windows::core::{HRESULT, HSTRING, PCSTR, s};

type RawHandle = *mut c_void;
type Open = unsafe extern "system" fn(*mut RawHandle) -> HRESULT;
type Load = unsafe extern "system" fn(RawHandle, *const u8, usize) -> HRESULT;
type Execute = unsafe extern "system" fn(
    RawHandle,
    *const std::ffi::c_char,
    *const u64,
    usize,
    *mut u64,
    usize,
    *mut usize,
) -> HRESULT;
type Close = unsafe extern "system" fn(RawHandle) -> HRESULT;

/// `PawnIOLib.dll`, loaded for as long as this value lives.
pub struct Library {
    module: HMODULE,
    open: Open,
    load: Load,
    execute: Execute,
    close: Close,
}

/// A module of PawnIO, loaded in the driver.
pub struct Module {
    library: Library,
    handle: RawHandle,
}

impl Library {
    /// Loads the library, or returns `None` when PawnIO is not installed.
    pub fn load() -> Option<Self> {
        let path = HSTRING::from(library_path()?.as_path());
        // The full path and these flags keep the search away from folders that others can write to.
        let flags = LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32;
        // SAFETY: the path is a valid string, and the library of PawnIO has no unsafe start-up.
        let module = unsafe { LoadLibraryExW(&path, None, flags) }.ok()?;
        // SAFETY: the types are those that PawnIOLib.h declares for these names.
        let functions = unsafe {
            (
                function(module, s!("pawnio_open"))
                    .map(|f| std::mem::transmute::<Function, Open>(f)),
                function(module, s!("pawnio_load"))
                    .map(|f| std::mem::transmute::<Function, Load>(f)),
                function(module, s!("pawnio_execute"))
                    .map(|f| std::mem::transmute::<Function, Execute>(f)),
                function(module, s!("pawnio_close"))
                    .map(|f| std::mem::transmute::<Function, Close>(f)),
            )
        };
        let (Some(open), Some(load), Some(execute), Some(close)) = functions else {
            // SAFETY: nothing of the library is in use.
            let _ = unsafe { FreeLibrary(module) };
            return None;
        };
        Some(Self {
            module,
            open,
            load,
            execute,
            close,
        })
    }

    /// Opens the driver and loads a signed module in it.
    pub fn start(self, module: &[u8]) -> Result<Module, (Self, HRESULT)> {
        let mut handle = ptr::null_mut();
        // SAFETY: `handle` is valid for a write.
        let opened = unsafe { (self.open)(&mut handle) };
        if opened.is_err() {
            return Err((self, opened));
        }
        // SAFETY: the driver just gave the handle, and the slice is valid for its length.
        let loaded = unsafe { (self.load)(handle, module.as_ptr(), module.len()) };
        if loaded.is_err() {
            // SAFETY: nothing uses the handle after this.
            let _ = unsafe { (self.close)(handle) };
            return Err((self, loaded));
        }
        Ok(Module {
            library: self,
            handle,
        })
    }
}

type Function = unsafe extern "system" fn() -> isize;

/// # Safety
///
/// `module` is a loaded library.
unsafe fn function(module: HMODULE, name: PCSTR) -> Option<Function> {
    // SAFETY: the caller vouches for the module, and the name ends with a zero.
    unsafe { GetProcAddress(module, name) }
}

fn library_path() -> Option<PathBuf> {
    // SAFETY: the folder identifier is a constant of Windows.
    let folder =
        unsafe { SHGetKnownFolderPath(&FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, None) }.ok()?;
    // SAFETY: Windows returned a valid string.
    let path = unsafe { folder.to_string() };
    // SAFETY: the string belongs to this function, which has its own copy now.
    unsafe { CoTaskMemFree(Some(folder.0.cast())) };
    Some(
        PathBuf::from(path.ok()?)
            .join("PawnIO")
            .join("PawnIOLib.dll"),
    )
}

impl Module {
    /// Calls a function of the module.
    pub fn execute(&self, name: &CStr, input: &[u64], output: &mut [u64]) -> Result<(), HRESULT> {
        let mut returned = 0;
        // SAFETY: the handle is open as long as `self` lives, and each pointer is valid for the
        // length that goes with it.
        unsafe {
            (self.library.execute)(
                self.handle,
                name.as_ptr(),
                input.as_ptr(),
                input.len(),
                output.as_mut_ptr(),
                output.len(),
                &mut returned,
            )
        }
        .ok()
        .map_err(|error| error.code())
    }
}

impl Drop for Module {
    fn drop(&mut self) {
        // SAFETY: `self` owns the handle. The library is freed after this, with its field.
        let _ = unsafe { (self.library.close)(self.handle) };
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        // SAFETY: `self` owns the module, and its functions are private to this file.
        let _ = unsafe { FreeLibrary(self.module) };
    }
}
