//! What Windows tells to a program that has no window: the PC woke up, the session ends.

use std::cell::RefCell;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, MSG, PBT_APMRESUMEAUTOMATIC,
    RegisterClassW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_ENDSESSION, WM_POWERBROADCAST, WNDCLASSW,
};
use windows::core::{PCWSTR, w};

const CLASS: PCWSTR = w!("DimmGlow.Live");

/// The time that the program has to leave once the session ends. Windows waits no longer.
const LAST_WORDS: Duration = Duration::from_millis(if cfg!(test) { 300 } else { 5000 });

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// The PC slept.
    Woke,
    /// The session of the user ends: the program has five seconds.
    Leave,
}

pub struct Events(Receiver<Event>);

thread_local! {
    /// Where the window of this thread tells its events.
    static EVENTS: RefCell<Option<Sender<Event>>> = const { RefCell::new(None) };
}

impl Events {
    pub fn listen() -> Self {
        let (sender, receiver) = channel();
        thread::spawn(move || {
            EVENTS.set(Some(sender));
            // Without a window, the thread ends and no event ever comes.
            let _ = serve();
        });
        Self(receiver)
    }

    /// Waits for an event, for this long at most.
    pub fn wait(&self, time: Duration) -> Option<Event> {
        match self.0.recv_timeout(time) {
            Ok(event) => Some(event),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => {
                thread::sleep(time);
                None
            }
        }
    }
}

/// Windows only tells these events to real windows, so this one stays hidden.
fn serve() -> windows::core::Result<()> {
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
    unsafe {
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
    let mut message = MSG::default();
    // SAFETY: the pointers are valid for the time of each call.
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        // SAFETY: the message was just read.
        unsafe { DispatchMessageW(&message) };
    }
    Ok(())
}

extern "system" fn procedure(window: HWND, message: u32, detail: WPARAM, more: LPARAM) -> LRESULT {
    let event = match message {
        WM_POWERBROADCAST if detail.0 == PBT_APMRESUMEAUTOMATIC as usize => Some(Event::Woke),
        WM_ENDSESSION if detail.0 != 0 => Some(Event::Leave),
        _ => None,
    };
    if let Some(event) = event {
        EVENTS.with_borrow(|events| {
            if let Some(events) = events {
                let _ = events.send(event);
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
        let events = Events::listen();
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
    fn a_window_that_is_gone_does_not_make_it_hurry() {
        let (sender, receiver) = channel();
        drop(sender);
        let start = Instant::now();
        assert_eq!(Events(receiver).wait(Duration::from_millis(60)), None);
        assert!(start.elapsed() >= Duration::from_millis(60));
    }
}
