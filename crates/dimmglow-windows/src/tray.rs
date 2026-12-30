//! The icon next to the clock, for a program that has no window: it shows that the program runs,
//! and lets the user stop it.

use std::io;
use std::path::Path;
use std::process::Command;

use windows::Win32::Foundation::{HMODULE, HWND, LPARAM, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION,
    NIN_SELECT, NOTIFY_ICON_MESSAGE, NOTIFYICON_VERSION_4, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyIcon, DestroyMenu, FindWindowW, GetSystemMetrics, HICON,
    IMAGE_ICON, IsIconic, LR_DEFAULTCOLOR, LoadImageW, MF_STRING, PostMessageW, SM_CXSMICON,
    SM_CYSMICON, SW_RESTORE, SetForegroundWindow, SetMenuDefaultItem, ShowWindow, TPM_NONOTIFY,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, TPM_WORKAREA, TrackPopupMenuEx, WM_APP, WM_CONTEXTMENU,
    WM_NULL,
};
use windows::core::{HSTRING, PCWSTR, w};

use crate::folder::folder;

/// What Windows sends when the user does something with the icon.
pub(crate) const TOUCHED: u32 = WM_APP + 1;
/// A key of the keyboard chose the icon. The crate lacks it.
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;

const OPEN: u32 = 1;
const STOP: u32 = 2;

/// The words of the icon, in the language of the user.
#[derive(Clone, Copy, Debug)]
pub struct Tray {
    /// What the icon says under the mouse, in 127 letters at most.
    pub tip: &'static str,
    /// Opens the window of DimmGlow, when there is one to open.
    pub open: Option<&'static str>,
    pub stop: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Choice {
    Open,
    Stop,
}

/// What the user wants from the icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Touch {
    Open,
    /// The menu, at this place of the screen.
    Menu(i32, i32),
}

impl Tray {
    /// Understands [`TOUCHED`].
    pub(crate) fn touch(&self, place: WPARAM, what: LPARAM) -> Option<Touch> {
        // Two signed numbers of 16 bits: a screen may be left of the first one.
        let menu = Touch::Menu(
            i32::from(place.0 as u16 as i16),
            i32::from((place.0 >> 16) as u16 as i16),
        );
        match what.0 as u32 & 0xFFFF {
            NIN_SELECT | NIN_KEYSELECT if self.open.is_some() => Some(Touch::Open),
            NIN_SELECT | NIN_KEYSELECT | WM_CONTEXTMENU => Some(menu),
            _ => None,
        }
    }

    /// Shows the icon. Fails while the taskbar is not there, which happens when the session starts.
    pub(crate) fn show(&self, window: HWND) -> bool {
        let mut data = data(window);
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
        data.uCallbackMessage = TOUCHED;
        // The taskbar makes its own copy.
        // SAFETY: without a name, the module is the program itself.
        let image = unsafe { GetModuleHandleW(None) }.ok().and_then(Image::load);
        data.hIcon = image.as_ref().map_or(HICON::default(), |image| image.0);
        // One zero stays at the end.
        let length = data.szTip.len() - 1;
        for (to, from) in (data.szTip[..length].iter_mut()).zip(self.tip.encode_utf16()) {
            *to = from;
        }
        // It is there already when the taskbar was only slow to answer.
        if !tell(NIM_ADD, &data) && !tell(NIM_MODIFY, &data) {
            return false;
        }
        data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        tell(NIM_SETVERSION, &data)
    }

    /// Shows the menu, and waits for the choice of the user.
    pub(crate) fn ask(&self, window: HWND, x: i32, y: i32) -> Option<Choice> {
        // SAFETY: the menu belongs to this function, its texts live until the end of each call, and
        // the window belongs to this thread.
        let command = unsafe {
            let menu = CreatePopupMenu().ok()?;
            for (command, text) in [(OPEN, self.open), (STOP, Some(self.stop))] {
                if let Some(text) = text {
                    let _ = AppendMenuW(menu, MF_STRING, command as usize, &HSTRING::from(text));
                }
            }
            let _ = SetMenuDefaultItem(menu, OPEN, 0);
            // Without both of these, a click elsewhere does not close the menu.
            let _ = SetForegroundWindow(window);
            // Outside the work area, the taskbar would cover the menu.
            let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON | TPM_WORKAREA;
            let command = TrackPopupMenuEx(menu, flags.0, x, y, window, None);
            let _ = PostMessageW(Some(window), WM_NULL, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(menu);
            command
        };
        match command.0 as u32 {
            OPEN => Some(Choice::Open),
            STOP => Some(Choice::Stop),
            _ => None,
        }
    }
}

/// Takes the icon away. Windows would only notice under the mouse that the program is gone.
pub(crate) fn hide(window: HWND) {
    tell(NIM_DELETE, &data(window));
}

fn data(window: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: window,
        uID: 1,
        ..NOTIFYICONDATAW::default()
    }
}

fn tell(message: NOTIFY_ICON_MESSAGE, data: &NOTIFYICONDATAW) -> bool {
    // SAFETY: the structure is complete and has its size.
    unsafe { Shell_NotifyIconW(message, data) }.as_bool()
}

/// An icon in the size of the taskbar.
struct Image(HICON);

impl Image {
    /// The first icon of this program.
    fn load(program: HMODULE) -> Option<Self> {
        let name = PCWSTR(std::ptr::without_provenance(1));
        // SAFETY: a loaded program keeps its resources, and a number below 65536 is a valid name.
        let image = unsafe {
            let (width, height) = (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON));
            let program = Some(program.into());
            LoadImageW(program, name, IMAGE_ICON, width, height, LR_DEFAULTCOLOR)
        };
        image.ok().map(|image| Self(HICON(image.0)))
    }
}

impl Drop for Image {
    fn drop(&mut self) {
        // SAFETY: this image was loaded for this structure alone.
        let _ = unsafe { DestroyIcon(self.0) };
    }
}

/// Shows the window of DimmGlow, or starts `program`, which opens it.
pub fn open_window(program: &Path) -> io::Result<()> {
    // The class tells it from the window of a folder with this name.
    // SAFETY: both names are valid strings.
    if let Ok(window) = unsafe { FindWindowW(w!("Window Class"), w!("DimmGlow")) } {
        // SAFETY: a window that is gone meanwhile is only an error.
        unsafe {
            if IsIconic(window).as_bool() {
                let _ = ShowWindow(window, SW_RESTORE);
            }
            let _ = SetForegroundWindow(window);
        }
        return Ok(());
    }
    // The desktop starts it: the user may be able to change this program, so it must not get the
    // rights of this one without the question of Windows.
    Command::new(folder().join("explorer.exe"))
        .arg(program)
        .spawn()
        .map(drop)
}

#[cfg(test)]
mod tests {
    use windows::Win32::System::Threading::{GR_USEROBJECTS, GetCurrentProcess, GetGuiResources};

    use super::*;

    const TRAY: Tray = Tray {
        tip: "tip",
        open: Some("open"),
        stop: "stop",
    };

    #[test]
    fn the_image_is_given_back() {
        // SAFETY: the name is a valid string.
        let shell = unsafe { GetModuleHandleW(w!("shell32.dll")) }.unwrap();
        // SAFETY: the handle of the program itself is always valid.
        let open = || unsafe { GetGuiResources(GetCurrentProcess(), GR_USEROBJECTS) };
        let first = Image::load(shell).expect("this library has icons");
        let before = open();
        for _ in 0..20 {
            assert!(Image::load(shell).is_some());
        }
        assert_eq!(open(), before);
        drop(first);
        assert!(open() < before);
    }

    #[test]
    fn a_click_opens_the_window_and_the_other_button_the_menu() {
        let place = WPARAM(0x0010_FFFE);
        let touch = |tray: &Tray, what: u32| tray.touch(place, LPARAM(0x0001_0000 | what as isize));
        let menu = Some(Touch::Menu(-2, 16));
        for select in [NIN_SELECT, NIN_KEYSELECT] {
            assert_eq!(touch(&TRAY, select), Some(Touch::Open));
        }
        assert_eq!(touch(&TRAY, WM_CONTEXTMENU), menu);
        // The mouse only moves over it.
        assert_eq!(touch(&TRAY, 0x0200), None);

        let alone = Tray { open: None, ..TRAY };
        for what in [NIN_SELECT, NIN_KEYSELECT, WM_CONTEXTMENU] {
            assert_eq!(touch(&alone, what), menu, "nothing to open");
        }
    }
}
