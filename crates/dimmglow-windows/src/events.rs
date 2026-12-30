//! What Windows tells to a program that has no window: the PC woke up, the session ends, the user
//! touches its icon.

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    ChangeWindowMessageFilterEx, CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW,
    KillTimer, MSG, MSGFLT_ALLOW, PBT_APMRESUMEAUTOMATIC, RegisterClassW, RegisterWindowMessageW,
    SetTimer, WINDOW_EX_STYLE, WINDOW_STYLE, WM_ENDSESSION, WM_POWERBROADCAST, WM_TIMER, WNDCLASSW,
};
use windows::core::{PCWSTR, w};

use crate::tray::{self, Choice, TOUCHED, Touch, Tray};

const CLASS: PCWSTR = w!("DimmGlow.Live");

/// The time that the program has to leave once the session ends. Windows waits no longer.
const LAST_WORDS: Duration = Duration::from_millis(if cfg!(test) { 300 } else { 5000 });

/// The pause before the icon is shown again, in milliseconds, when the taskbar did not answer.
const TRY_AGAIN: u32 = 3000;
const TIMER: usize = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// The PC slept.
    Woke,
    /// The session of the user ends: the program has five seconds.
    Leave,
    /// The user wants to see the window of DimmGlow.
    Open,
    /// The user wants the program to stop.
    Stop,
}

/// Listens until it is dropped, which also takes the icon away.
pub struct Events {
    events: Receiver<Event>,
    /// The window that has the icon, or zero.
    window: Arc<AtomicIsize>,
}

/// What the window of a thread works with.
struct Desk {
    events: Sender<Event>,
    tray: Option<Tray>,
    /// What Windows sends when a new taskbar has lost the icons.
    taskbar: u32,
}

thread_local! {
    static DESK: RefCell<Option<Desk>> = const { RefCell::new(None) };
}

impl Events {
    /// Listens, and shows an icon if there is one to show.
    pub fn listen(tray: Option<Tray>) -> Self {
        let (sender, events) = channel();
        let window = Arc::new(AtomicIsize::new(0));
        let shared = Arc::clone(&window);
        thread::spawn(move || {
            // SAFETY: the name is a valid string.
            let taskbar = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
            DESK.set(Some(Desk {
                events: sender,
                tray,
                taskbar,
            }));
            // Without a window, the thread ends and no event ever comes.
            let _ = serve(taskbar, &shared);
        });
        Self { events, window }
    }

    /// Waits for an event, for this long at most.
    pub fn wait(&self, time: Duration) -> Option<Event> {
        match self.events.recv_timeout(time) {
            Ok(event) => Some(event),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => {
                thread::sleep(time);
                None
            }
        }
    }
}

impl Drop for Events {
    fn drop(&mut self) {
        let window = self.window.load(Ordering::Relaxed);
        if window != 0 {
            tray::hide(HWND(std::ptr::with_exposed_provenance_mut(window as usize)));
        }
    }
}

/// Windows only tells these events to real windows, so this one stays hidden.
fn serve(taskbar: u32, shared: &AtomicIsize) -> windows::core::Result<()> {
    // SAFETY: without a name, this is the program itself.
    let program = unsafe { GetModuleHandleW(None) }?;
    let class = WNDCLASSW {
        lpfnWndProc: Some(procedure),
        hInstance: program.into(),
        lpszClassName: CLASS,
        ..WNDCLASSW::default()
    };
    // SAFETY: the class is complete, and its procedure lives as long as the program. A class that
    // is there already is the same one.
    unsafe { RegisterClassW(&class) };
    let (style, size) = (WINDOW_STYLE(0), 0);
    // SAFETY: the class is registered, and the window belongs to this thread.
    let window = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS,
            CLASS,
            style,
            size,
            size,
            size,
            size,
            None,
            None,
            Some(program.into()),
            None,
        )
    }?;
    if DESK.with_borrow(|desk| desk.as_ref().is_some_and(|desk| desk.tray.is_some())) {
        shared.store(window.0.expose_provenance() as isize, Ordering::Relaxed);
        // The taskbar has fewer rights than this program, whose windows ignore it otherwise.
        // SAFETY: the window belongs to this thread.
        let _ = unsafe { ChangeWindowMessageFilterEx(window, taskbar, MSGFLT_ALLOW, None) };
        show_icon(window);
    }
    let mut message = MSG::default();
    // SAFETY: the pointers are valid for the time of each call.
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        // SAFETY: the message was just read.
        unsafe { DispatchMessageW(&message) };
    }
    Ok(())
}

/// Shows the icon, now or as soon as the taskbar answers.
fn show_icon(window: HWND) {
    let shown = DESK.with_borrow(|desk| {
        let tray = desk.as_ref().and_then(|desk| desk.tray);
        tray.is_none_or(|tray| tray.show(window))
    });
    // SAFETY: the window belongs to this thread.
    unsafe {
        if shown {
            let _ = KillTimer(Some(window), TIMER);
        } else {
            SetTimer(Some(window), TIMER, TRY_AGAIN, None);
        }
    }
}

/// What the user asks for with the icon. The menu stays open meanwhile.
fn touched(window: HWND, detail: WPARAM, more: LPARAM) -> Option<Event> {
    let tray = DESK.with_borrow(|desk| desk.as_ref().and_then(|desk| desk.tray))?;
    let choice = match tray.touch(detail, more)? {
        Touch::Open => Choice::Open,
        Touch::Menu(x, y) => tray.ask(window, x, y)?,
    };
    Some(match choice {
        Choice::Open => Event::Open,
        Choice::Stop => Event::Stop,
    })
}

extern "system" fn procedure(window: HWND, message: u32, detail: WPARAM, more: LPARAM) -> LRESULT {
    let taskbar = DESK.with_borrow(|desk| desk.as_ref().map(|desk| desk.taskbar));
    let event = match message {
        TOUCHED => touched(window, detail, more),
        WM_TIMER => {
            show_icon(window);
            None
        }
        _ if Some(message) == taskbar => {
            show_icon(window);
            None
        }
        WM_POWERBROADCAST if detail.0 == PBT_APMRESUMEAUTOMATIC as usize => Some(Event::Woke),
        WM_ENDSESSION if detail.0 != 0 => Some(Event::Leave),
        _ => None,
    };
    if let Some(event) = event {
        DESK.with_borrow(|desk| {
            if let Some(desk) = desk {
                let _ = desk.events.send(event);
            }
        });
        if event == Event::Leave {
            // Windows ends the program as soon as this returns: the other thread ends it before.
            thread::sleep(LAST_WORDS);
        }
    }
    // SAFETY: these are the arguments that Windows just gave.
    unsafe { DefWindowProcW(window, message, detail, more) }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use windows::Win32::UI::Shell::{NIN_SELECT, NOTIFYICONIDENTIFIER, Shell_NotifyIconGetRect};
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowExW, GetWindowThreadProcessId, IsWindowVisible, PBT_APMSUSPEND, PostMessageW,
        SendMessageW,
    };

    use super::*;

    /// The window of this process, as a resident may play on the PC meanwhile.
    fn own_window() -> Option<HWND> {
        let mut last = None;
        loop {
            // SAFETY: the class name is a valid string. A window that is gone ends the search.
            let window = unsafe { FindWindowExW(None, last, CLASS, None) }.ok()?;
            let mut process = 0;
            // SAFETY: the pointer is valid for the time of the call.
            unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
            if process == std::process::id() {
                return Some(window);
            }
            last = Some(window);
        }
    }

    #[test]
    fn it_hears_the_pc_wake_up_and_the_session_end() {
        let events = Events::listen(None);
        let start = Instant::now();
        let window = loop {
            if let Some(window) = own_window() {
                break window;
            }
            assert!(start.elapsed() < Duration::from_secs(5), "no window");
            thread::yield_now();
        };
        // SAFETY: the window is there until the test ends.
        assert!(!unsafe { IsWindowVisible(window) }.as_bool());
        let tell = |message, detail: u32| {
            let detail = WPARAM(detail as usize);
            // SAFETY: the window is there, and these messages carry no pointer.
            unsafe { PostMessageW(Some(window), message, detail, LPARAM(0)) }.unwrap();
        };
        let short = Duration::from_millis(50);
        assert_eq!(events.wait(short), None);
        // Going to sleep, or a session that stays in the end, is no event.
        tell(WM_POWERBROADCAST, PBT_APMSUSPEND);
        tell(WM_ENDSESSION, 0);
        assert_eq!(events.wait(short), None);
        tell(WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC);
        tell(WM_ENDSESSION, 1);
        let long = Duration::from_secs(5);
        assert_eq!(events.wait(long), Some(Event::Woke));
        assert_eq!(events.wait(long), Some(Event::Leave));
        assert_eq!(events.wait(short), None);

        // Windows waits for the last words, but not at each wake-up.
        let took = |message, detail| {
            let start = Instant::now();
            // SAFETY: as above.
            unsafe { SendMessageW(window, message, Some(WPARAM(detail)), Some(LPARAM(0))) };
            start.elapsed()
        };
        assert!(took(WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC as usize) < LAST_WORDS);
        assert!(took(WM_ENDSESSION, 1) >= LAST_WORDS);
    }

    #[test]
    fn a_click_on_the_icon_is_an_event() {
        DESK.set(Some(Desk {
            events: channel().0,
            tray: Some(Tray {
                tip: "tip",
                open: Some("open"),
                stop: "stop",
            }),
            taskbar: 0,
        }));
        let click = LPARAM(NIN_SELECT as isize);
        let touched = |more| touched(HWND::default(), WPARAM(0), more);
        assert_eq!(touched(click), Some(Event::Open));
        assert_eq!(touched(LPARAM(0)), None);
        DESK.set(None);
        assert_eq!(touched(click), None, "there is no icon");
    }

    #[test]
    #[ignore = "shows an icon on the desktop"]
    fn the_icon_lives_as_long_as_the_program_listens() {
        let is_there = |window| {
            let icon = NOTIFYICONIDENTIFIER {
                cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
                hWnd: window,
                uID: 1,
                ..NOTIFYICONIDENTIFIER::default()
            };
            // SAFETY: the structure is complete and has its size.
            unsafe { Shell_NotifyIconGetRect(&icon) }.is_ok()
        };
        let long = Duration::from_secs(5);
        let becomes = |window, there: bool| {
            let start = Instant::now();
            while is_there(window) != there {
                assert!(start.elapsed() < long, "the icon: {}", !there);
                thread::sleep(Duration::from_millis(20));
            }
        };
        let events = Events::listen(Some(Tray {
            tip: "test",
            open: Some("open"),
            stop: "stop",
        }));
        let start = Instant::now();
        let window = loop {
            if let Some(window) = own_window() {
                break window;
            }
            assert!(start.elapsed() < long, "no window");
            thread::yield_now();
        };
        becomes(window, true);
        let tell = |message, more: u32| {
            // SAFETY: the window is there, and these messages carry no pointer.
            unsafe { PostMessageW(Some(window), message, WPARAM(0), LPARAM(more as isize)) }
                .unwrap();
        };
        tell(TOUCHED, NIN_SELECT);
        assert_eq!(events.wait(long), Some(Event::Open));

        // A new taskbar knows nothing about the icon. Neither does one that was too slow.
        // SAFETY: the name is a valid string.
        let taskbar = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
        for message in [taskbar, WM_TIMER] {
            tray::hide(window);
            becomes(window, false);
            tell(message, 0);
            becomes(window, true);
        }
        drop(events);
        becomes(window, false);
    }

    #[test]
    fn a_window_that_is_gone_does_not_make_it_hurry() {
        let (sender, events) = channel();
        drop(sender);
        let window = Arc::default();
        let start = Instant::now();
        let events = Events { events, window };
        assert_eq!(events.wait(Duration::from_millis(60)), None);
        assert!(start.elapsed() >= Duration::from_millis(60));
    }
}
