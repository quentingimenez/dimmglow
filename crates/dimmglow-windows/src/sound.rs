//! How loud the programs of the PC are. Windows measures it for its mixer: no sound is recorded.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::ffi::c_void;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};
use std::{ptr, slice};

use dimmglow_core::live::{App, Heard};
use windows::Win32::Foundation::{CloseHandle, S_OK};
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{
    AudioSessionStateExpired, DEVICE_STATE_ACTIVE, IAudioSessionControl2, IAudioSessionManager2,
    IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, eRender,
};
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::core::{HSTRING, Interface, PWSTR};

use crate::com::Com;

/// Windows measures the level of a sound over about this time.
const LISTEN: Duration = Duration::from_millis(10);

/// How often programs that started or left are looked for.
const LOOK: Duration = Duration::from_secs(1);

/// Nobody asks any more: the thread leaves.
const UNUSED: Duration = Duration::from_secs(2);

/// Listens on a thread of its own, for as long as somebody asks.
#[derive(Default)]
pub struct Ear(Option<Arc<Mutex<Shared>>>);

struct Shared {
    heard: Heard,
    asked: Instant,
    ended: bool,
}

impl Ear {
    /// What was heard since the last call. The first one only starts to listen.
    pub fn hear(&mut self) -> Heard {
        if let Some(shared) = &self.0 {
            let mut shared = lock(shared);
            if !shared.ended {
                shared.asked = Instant::now();
                let heard = shared.heard.clone();
                shared.heard.all = 0.0;
                for app in &mut shared.heard.apps {
                    app.level = 0.0;
                }
                return heard;
            }
        }
        let shared = Arc::new(Mutex::new(Shared {
            heard: Heard::default(),
            asked: Instant::now(),
            ended: false,
        }));
        self.0 = Some(shared.clone());
        thread::spawn(move || {
            listen(&shared);
            lock(&shared).ended = true;
        });
        Heard::default()
    }
}

fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

fn listen(shared: &Mutex<Shared>) {
    let _com = Com::start();
    let mut names = HashMap::new();
    let mut looked = Instant::now();
    let mut meters = Meters::find(&mut names).unwrap_or_default();
    loop {
        if looked.elapsed() >= LOOK {
            looked = Instant::now();
            // An error passes: the audio service may start again.
            meters = Meters::find(&mut names).unwrap_or_default();
        }
        let heard = meters.read();
        let mut shared = lock(shared);
        if shared.asked.elapsed() >= UNUSED {
            return;
        }
        shared.heard = louder(&shared.heard, heard);
        drop(shared);
        thread::sleep(LISTEN);
    }
}

/// What was just heard, unless it was louder before.
fn louder(before: &Heard, mut now: Heard) -> Heard {
    now.all = now.all.max(before.all);
    for app in &mut now.apps {
        app.level = app.level.max(before.level(Some(&app.file)));
    }
    now
}

/// The meters of the outputs that work, and of each program that plays there.
#[derive(Default)]
struct Meters {
    outputs: Vec<IAudioMeterInformation>,
    apps: Vec<(Name, Vec<IAudioMeterInformation>)>,
}

#[derive(Clone, Debug, PartialEq)]
struct Name {
    file: String,
    name: String,
}

impl Meters {
    /// `names` keeps the names of the processes from one time to the next.
    fn find(names: &mut HashMap<u32, Name>) -> windows::core::Result<Self> {
        let mut meters = Self::default();
        let mut seen = Vec::new();
        // SAFETY: COM is started on this thread, as the caller lives there.
        let devices: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }?;
        // SAFETY: the interface is valid as long as its value lives. So are all the others here.
        let outputs = unsafe { devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) }?;
        // SAFETY: as above.
        for number in 0..unsafe { outputs.GetCount() }? {
            // SAFETY: as above. An output that leaves meanwhile has nothing to measure.
            if let Ok(output) = unsafe { outputs.Item(number) } {
                let _ = meters.add(&output, names, &mut seen);
            }
        }
        names.retain(|process, _| seen.contains(process));
        meters
            .apps
            .sort_by_key(|(name, _)| name.name.to_lowercase());
        Ok(meters)
    }

    fn add(
        &mut self,
        output: &IMMDevice,
        names: &mut HashMap<u32, Name>,
        seen: &mut Vec<u32>,
    ) -> windows::core::Result<()> {
        // SAFETY: the interfaces are valid as long as their values live.
        self.outputs
            .push(unsafe { output.Activate(CLSCTX_ALL, None) }?);
        // SAFETY: as above.
        let manager: IAudioSessionManager2 = unsafe { output.Activate(CLSCTX_ALL, None) }?;
        // SAFETY: as above.
        let sessions = unsafe { manager.GetSessionEnumerator() }?;
        // SAFETY: as above.
        for number in 0..unsafe { sessions.GetCount() }? {
            // SAFETY: as above.
            let session = unsafe { sessions.GetSession(number) }?;
            let session: IAudioSessionControl2 = session.cast()?;
            // SAFETY: as above.
            let expired = unsafe { session.GetState() }? == AudioSessionStateExpired;
            // SAFETY: as above.
            if expired || unsafe { session.IsSystemSoundsSession() } == S_OK {
                continue;
            }
            // SAFETY: as above.
            let Ok(process) = (unsafe { session.GetProcessId() }) else {
                continue;
            };
            let name = match names.entry(process) {
                Entry::Occupied(known) => known.into_mut(),
                Entry::Vacant(unknown) => match name(process) {
                    Some(name) => unknown.insert(name),
                    None => continue,
                },
            };
            seen.push(process);
            let meter = session.cast()?;
            let same = |(known, _): &&mut (Name, Vec<_>)| known.file == name.file;
            match self.apps.iter_mut().find(same) {
                Some((_, meters)) => meters.push(meter),
                None => self.apps.push((name.clone(), vec![meter])),
            }
        }
        Ok(())
    }

    fn read(&self) -> Heard {
        let apps = self.apps.iter().map(|(name, meters)| App {
            file: name.file.clone(),
            name: name.name.clone(),
            level: loudest(meters),
        });
        Heard {
            all: loudest(&self.outputs),
            apps: apps.collect(),
        }
    }
}

fn loudest(meters: &[IAudioMeterInformation]) -> f64 {
    // SAFETY: the interfaces are valid as long as their values live.
    let levels = meters.iter().map(|meter| unsafe { meter.GetPeakValue() });
    // An error means that the sound is gone.
    levels.flatten().fold(0.0, f32::max).min(1.0).into()
}

fn name(process: u32) -> Option<Name> {
    named(&path(process)?)
}

fn named(path: &str) -> Option<Name> {
    let file = Path::new(path);
    let stem = file.file_stem()?.to_string_lossy().into_owned();
    // The sound engine of Windows plays what the programs give it.
    if stem.eq_ignore_ascii_case("audiodg") {
        return None;
    }
    Some(Name {
        file: file.file_name()?.to_string_lossy().to_lowercase(),
        name: description(path).unwrap_or(stem),
    })
}

/// The program that a process runs.
fn path(process: u32) -> Option<String> {
    let access = PROCESS_QUERY_LIMITED_INFORMATION;
    // SAFETY: the function takes numbers only.
    let process = unsafe { OpenProcess(access, false, process) }.ok()?;
    let mut path = [0; 1024];
    let mut length = path.len() as u32;
    let start = PWSTR(path.as_mut_ptr());
    // SAFETY: the function writes within the slice, whose length it gets.
    let named =
        unsafe { QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, start, &mut length) };
    // SAFETY: nothing uses the handle after this.
    let _ = unsafe { CloseHandle(process) };
    named.ok()?;
    Some(String::from_utf16_lossy(path.get(..length as usize)?))
}

/// The name that a program gives itself, which the mixer of Windows shows too.
fn description(path: &str) -> Option<String> {
    let path = HSTRING::from(path);
    // SAFETY: the path is a valid string.
    let size = unsafe { GetFileVersionInfoSizeW(&path, None) };
    if size == 0 {
        return None;
    }
    // Aligned for everything that is inside.
    let mut block = vec![0_u64; (size as usize).div_ceil(8)];
    let start: *mut c_void = block.as_mut_ptr().cast();
    // SAFETY: the function writes within the block, whose length it gets.
    unsafe { GetFileVersionInfoW(&path, None, size, start) }.ok()?;
    // SAFETY: it is the same memory, whose length in letters is four times as much.
    let inside = unsafe { slice::from_raw_parts(start.cast::<u16>(), block.len() * 4) };
    // `letters` turns the length that Windows gives into a number of letters.
    let query = |name: &str, letters: fn(usize) -> usize| -> Option<&[u16]> {
        let (mut value, mut length) = (ptr::null_mut(), 0);
        // SAFETY: the block is what Windows wrote, and both pointers are valid for a write.
        let found = unsafe { VerQueryValueW(start, &HSTRING::from(name), &mut value, &mut length) };
        if !found.as_bool() {
            return None;
        }
        // A file that lies about its lengths gets no further than its own block.
        let place = value.addr().checked_sub(start.addr())? / 2;
        inside.get(place..place.checked_add(letters(length as usize))?)
    };
    // The first language that the program has. Only this length is in bytes.
    let languages = query(r"\VarFileInfo\Translation", |bytes| bytes / 2)?;
    let [language, letters, ..] = languages else {
        return None;
    };
    let name = format!("\\StringFileInfo\\{language:04x}{letters:04x}\\FileDescription");
    let text = String::from_utf16_lossy(query(&name, |letters| letters)?);
    let text = text.trim_end_matches('\0').trim();
    (!text.is_empty()).then(|| text.to_owned())
}

#[cfg(test)]
mod tests {
    use windows::Win32::Media::Audio::{
        AUDCLNT_SHAREMODE_SHARED, IAudioClient, IAudioRenderClient, eConsole,
    };
    use windows::Win32::System::Com::CoTaskMemFree;

    use super::*;

    fn app(file: &str, level: f64) -> App {
        App {
            file: file.into(),
            name: file.to_uppercase(),
            level,
        }
    }

    #[test]
    fn the_loudest_moment_stays_until_somebody_asks() {
        let before = Heard {
            all: 0.5,
            apps: vec![app("left.exe", 1.0), app("music.exe", 0.4)],
        };
        let now = Heard {
            all: 0.7,
            apps: vec![app("music.exe", 0.1), app("new.exe", 0.3)],
        };
        let expected = Heard {
            all: 0.7,
            apps: vec![app("music.exe", 0.4), app("new.exe", 0.3)],
        };
        assert_eq!(louder(&before, now), expected);
        let quiet = louder(&before, Heard::default());
        assert_eq!((quiet.all, quiet.apps.len()), (0.5, 0));
    }

    #[test]
    fn a_program_has_a_file_and_a_name() {
        let own = path(std::process::id()).unwrap();
        let program = std::env::current_exe().unwrap();
        assert!(own.eq_ignore_ascii_case(program.to_str().unwrap()), "{own}");
        let name = name(std::process::id()).unwrap();
        // A test has no description: the name of its file does.
        let stem = program.file_stem().unwrap().to_str().unwrap();
        assert_eq!(name.name, stem);
        assert_eq!(name.file, format!("{}.exe", stem.to_lowercase()));
        assert_eq!(path(0), None);

        let explorer = crate::folder().join("explorer.exe");
        let description = description(explorer.to_str().unwrap()).unwrap();
        assert!(description.len() > 5 && !description.contains('\0'));
        assert!(!description.contains(".exe"), "{description}");
    }

    /// A sound of this process on the default output, far too low for anybody to hear it.
    struct Whisper {
        client: IAudioClient,
        samples: IAudioRenderClient,
        channels: usize,
        _com: Com,
    }

    impl Whisper {
        const LEVEL: f32 = 0.0005;

        /// Gives nothing on a machine without an output, such as the one of the CI.
        fn play() -> Option<Self> {
            let com = Com::start();
            // SAFETY: COM is started on this thread, and the format is freed once, after its use.
            unsafe {
                let devices: IMMDeviceEnumerator =
                    CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
                let output = devices.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
                let client: IAudioClient = output.Activate(CLSCTX_ALL, None).ok()?;
                let format = client.GetMixFormat().ok()?;
                let (channels, bits) = ((*format).nChannels.into(), (*format).wBitsPerSample);
                assert_eq!(bits, 32, "Windows mixes floating numbers");
                let ready =
                    client.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 1_000_000, 0, format, None);
                CoTaskMemFree(Some(format.cast_const().cast()));
                ready.ok()?;
                let samples = client.GetService().ok()?;
                client.Start().ok()?;
                Some(Self {
                    client,
                    samples,
                    channels,
                    _com: com,
                })
            }
        }

        fn go_on(&self) {
            // SAFETY: Windows gives a buffer for these frames, each with a number per channel.
            unsafe {
                let size = self.client.GetBufferSize().unwrap();
                let frames = size - self.client.GetCurrentPadding().unwrap();
                if frames == 0 {
                    // The buffer is full: there is nowhere to write.
                    return;
                }
                let buffer = self.samples.GetBuffer(frames).unwrap().cast::<f32>();
                slice::from_raw_parts_mut(buffer, frames as usize * self.channels)
                    .fill(Self::LEVEL);
                self.samples.ReleaseBuffer(frames, 0).unwrap();
            }
        }
    }

    #[test]
    fn the_sound_engine_of_windows_is_not_a_program() {
        let system = crate::folder().join("System32");
        let named = |file: &str| named(system.join(file).to_str().unwrap());
        assert_eq!(named("AudioDG.exe"), None);
        assert_eq!(
            named("mspaint-of-old.exe").unwrap().file,
            "mspaint-of-old.exe"
        );
    }

    #[test]
    fn a_program_that_plays_is_heard() {
        let Some(whisper) = Whisper::play() else {
            return;
        };
        // The second time, the buffer is still full.
        whisper.go_on();
        whisper.go_on();
        let own = name(std::process::id()).unwrap();
        let mut ear = Ear::default();
        let start = Instant::now();
        let (app, all) = loop {
            whisper.go_on();
            let heard = ear.hear();
            let mut apps = heard.apps.into_iter();
            if let Some(app) = apps.find(|app| app.file == own.file && app.level > 0.0) {
                break (app, heard.all);
            }
            assert!(start.elapsed() < Duration::from_secs(5), "it was not heard");
            thread::sleep(LISTEN);
        };
        assert_eq!(app.name, own.name);
        let level = f64::from(Whisper::LEVEL);
        assert!(app.level <= level * 1.1, "{}", app.level);
        assert!((0.0..=1.0).contains(&all), "{all}");
    }

    #[test]
    fn nobody_listens_when_nobody_asks() {
        let mut ear = Ear::default();
        ear.hear();
        let first = ear.0.clone().unwrap();
        ear.hear();
        assert!(Arc::ptr_eq(&first, ear.0.as_ref().unwrap()));
        lock(&first).asked = Instant::now().checked_sub(UNUSED).unwrap();
        let start = Instant::now();
        while !lock(&first).ended {
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "it still listens"
            );
            thread::sleep(LISTEN);
        }
        ear.hear();
        assert!(
            !Arc::ptr_eq(&first, ear.0.as_ref().unwrap()),
            "it listens again"
        );
    }

    #[test]
    fn looking_for_programs_leaves_no_handle_open() {
        let _com = Com::start();
        let mut names = HashMap::new();
        for _ in 0..10 {
            let _ = Meters::find(&mut names);
        }
        let before = crate::handles::count();
        for _ in 0..100 {
            let _ = Meters::find(&mut names).map(|meters| meters.read());
        }
        let after = crate::handles::count();
        assert!(after < before + 50, "{before} then {after}");
    }
}
