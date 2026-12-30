//! The window of DimmGlow.

#![forbid(unsafe_code)]

pub mod clock;
pub mod helper;
pub mod live;
pub mod look;
pub mod machine;
pub mod model;
pub mod preview;
pub mod text;
pub mod view;

use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::Instant;

use eframe::egui::{self, IconData, ViewportBuilder, vec2};

use live::Sensed;
use machine::{Job, Report};
use text::Language;
use view::{View, Wish};

/// Opens the window. `work` runs on a thread of its own, and gives what answers the jobs there, one
/// after the other. So does `sense` with what tells how loud and how warm the PC is. `open` shows the page at an address to the user.
pub fn run<A: FnMut(&Job) -> Report, S: FnMut() -> Sensed>(
    language: Language,
    font: Option<Vec<u8>>,
    work: impl FnOnce() -> A + Send + 'static,
    sense: impl FnOnce() -> S + Send + 'static,
    open: impl Fn(&str) + 'static,
) -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("DimmGlow")
            .with_icon(icon())
            .with_inner_size(vec2(900.0, 620.0))
            .with_min_inner_size(vec2(820.0, 560.0)),
        ..eframe::NativeOptions::default()
    };
    let start = move |context: &eframe::CreationContext<'_>| {
        look::install(&context.egui_ctx, font);
        let window = Window::new(language, context.egui_ctx.clone(), work, sense, open);
        Ok(Box::new(window) as Box<dyn eframe::App>)
    };
    eframe::run_native("dimmglow", options, Box::new(start))
}

struct Window {
    view: View,
    jobs: Sender<Job>,
    /// What came back, and when.
    reports: Receiver<(Report, Instant)>,
    /// Asks what the PC feels, and whether an answer is on its way.
    curious: Sender<()>,
    sensed: Receiver<Sensed>,
    sensing: bool,
    open: Box<dyn Fn(&str)>,
}

impl Window {
    fn new<A: FnMut(&Job) -> Report, S: FnMut() -> Sensed>(
        language: Language,
        ctx: egui::Context,
        work: impl FnOnce() -> A + Send + 'static,
        sense: impl FnOnce() -> S + Send + 'static,
        open: impl Fn(&str) + 'static,
    ) -> Self {
        let (jobs, inbox) = channel();
        let (outbox, reports) = channel();
        thread::spawn(move || {
            let mut answer = work();
            for job in inbox {
                if outbox.send((answer(&job), Instant::now())).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
        let (curious, questions) = channel();
        let (answers, sensed) = channel();
        thread::spawn(move || {
            let mut sense = sense();
            for () in questions {
                if answers.send(sense()).is_err() {
                    break;
                }
            }
        });
        let mut window = Self {
            view: View::new(language.texts()),
            jobs,
            reports,
            curious,
            sensed,
            sensing: false,
            open: Box::new(open),
        };
        let first = window.view.model.look();
        window.ask(first);
        window
    }

    fn ask(&self, job: Job) {
        // The other end only goes away with the window.
        let _ = self.jobs.send(job);
    }
}

impl eframe::App for Window {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let now = ui.input(|input| input.time);
        while let Ok((report, at)) = self.reports.try_recv() {
            self.view.receive(report, now - at.elapsed().as_secs_f64());
        }
        while let Ok(sensed) = self.sensed.try_recv() {
            self.sensing = false;
            self.view.sense(sensed);
        }
        if self.view.is_curious() && !self.sensing {
            self.sensing = self.curious.send(()).is_ok();
        }
        match self.view.show(ui) {
            Some(Wish::Do(job)) => self.ask(job),
            Some(Wish::Open(address)) => (self.open)(address),
            None => {}
        }
    }
}

/// Four modules that shine, one colour each.
fn icon() -> IconData {
    const SIZE: u32 = 32;
    const COLORS: [[u8; 3]; 4] = [
        [255, 60, 60],
        [255, 200, 40],
        [40, 210, 110],
        [50, 110, 255],
    ];
    let pixels = (0..SIZE * SIZE).flat_map(|pixel| {
        let (x, y) = (pixel % SIZE, pixel / SIZE);
        let [red, green, blue] = COLORS[(x / 8) as usize];
        let inside = (1..7).contains(&(x % 8)) && (2..30).contains(&y);
        [red, green, blue, if inside { 255 } else { 0 }]
    });
    IconData {
        rgba: pixels.collect(),
        width: SIZE,
        height: SIZE,
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;

    use super::*;
    use machine::Blocked;

    #[test]
    fn the_window_asks_shows_and_opens() {
        let jobs = Arc::new(Mutex::new(Vec::new()));
        let opened = Rc::new(RefCell::new(Vec::new()));
        let (seen, pages) = (jobs.clone(), opened.clone());
        let answer = move |job: &Job| {
            seen.lock().unwrap().push(job.clone());
            Report::Blocked(Blocked::NoDriver)
        };
        let open = move |address: &str| pages.borrow_mut().push(address.to_owned());
        let mut window = Harness::new_eframe(|context| {
            look::install(&context.egui_ctx, None);
            Window::new(
                Language::English,
                context.egui_ctx.clone(),
                || answer,
                || Sensed::default,
                open,
            )
        });
        let mut wait_for = |button: &str| {
            for _ in 0..500 {
                window.run_steps(1);
                if let Some(button) = window.query_by_label(button) {
                    button.click();
                    break;
                }
                thread::sleep(Duration::from_millis(5));
            }
            window.run_steps(2);
        };
        wait_for("Open the PawnIO website");
        assert_eq!(*opened.borrow(), [view::DRIVER_SITE]);
        assert_eq!(*jobs.lock().unwrap(), [Job::Look]);
        wait_for("Check again");
        wait_for("Open the PawnIO website");
        assert_eq!(opened.borrow().len(), 2);
        assert_eq!(*jobs.lock().unwrap(), [Job::Look, Job::Look]);
    }

    #[test]
    fn a_report_that_waited_is_not_taken_for_a_new_one() {
        use dimmglow_core::bus::Address;
        use dimmglow_core::effect::{Mode, Speed};
        use dimmglow_core::ene::Controller;

        let mut window = Harness::new_eframe(|context| {
            look::install(&context.egui_ctx, None);
            let silent = || |_: &Job| Report::Heard(vec![]);
            Window::new(
                Language::English,
                context.egui_ctx.clone(),
                silent,
                || Sensed::default,
                |_| (),
            )
        });
        let (reports, inbox) = channel();
        window.state_mut().reports = inbox;
        let playing = Controller {
            address: Address::new(0x70).unwrap(),
            name: "AUDA0-E6K5-0101".into(),
            leds: 8,
            direct: false,
            mode: Mode::SpectrumWave.number(),
            speed: Speed::Fastest as u8,
            direction: 0,
            colors: vec![],
            double_fade: false,
        };
        let found = Report::Found {
            controllers: vec![playing],
            untested: None,
            live: dimmglow_live::control::State::default(),
        };
        let now = Instant::now();
        reports.send((found, now)).unwrap();
        window.run_steps(5);
        // Read half a second ago, on the first of 50 steps of 40 ms.
        let heard = Report::Heard(vec![(Address::new(0x70).unwrap(), 0)]);
        let before = now.checked_sub(Duration::from_millis(500)).unwrap();
        reports.send((heard, before)).unwrap();
        window.run_steps(1);
        let time = window.ctx.input(|input| input.time);
        let played = window.state().view.model.played(0, time).unwrap();
        // The test itself takes some time too.
        let turn = played.rem_euclid(2.0);
        assert!((0.45..1.2).contains(&turn), "{turn}");
    }

    #[test]
    fn the_icon_shows_four_modules() {
        let icon = icon();
        assert_eq!((icon.width, icon.height, icon.rgba.len()), (32, 32, 4096));
        let line = |y: usize| -> String {
            let pixels = icon.rgba.chunks(4).skip(y * 32).take(32);
            let letter = |pixel: &[u8]| match pixel {
                [.., 0] => '.',
                [255, 60, 60, 255] => 'r',
                [255, 200, 40, 255] => 'y',
                [40, 210, 110, 255] => 'g',
                [50, 110, 255, 255] => 'b',
                _ => '?',
            };
            pixels.map(letter).collect()
        };
        let modules = ".rrrrrr..yyyyyy..gggggg..bbbbbb.";
        for y in 0..32 {
            let empty = !(2..30).contains(&y);
            assert_eq!(
                line(y),
                if empty {
                    ".".repeat(32)
                } else {
                    modules.into()
                }
            );
        }
    }

    #[test]
    fn it_listens_to_the_pc_only_for_the_second_tab() {
        use dimmglow_core::live::Heard;
        use std::sync::atomic::{AtomicU32, Ordering};

        let asked = Arc::new(AtomicU32::new(0));
        let count = asked.clone();
        let (go, gate) = channel::<()>();
        let sense = move || {
            move || {
                count.fetch_add(1, Ordering::Relaxed);
                // Nothing comes back before the test says so.
                let _ = gate.recv();
                Sensed {
                    sound: Heard::default(),
                    temperature: Some(52.0),
                }
            }
        };
        let mut window = Harness::new_eframe(|context| {
            look::install(&context.egui_ctx, None);
            Window::new(
                Language::English,
                context.egui_ctx.clone(),
                || |_: &Job| Report::Heard(vec![]),
                sense,
                |_| (),
            )
        });
        let rest = || thread::sleep(Duration::from_millis(50));
        let model = &mut window.state_mut().view.model;
        model.tab = model::Tab::Pc;
        window.run_steps(3);
        rest();
        assert_eq!(asked.load(Ordering::Relaxed), 0, "nothing shows yet");
        let model = &mut window.state_mut().view.model;
        (model.screen, model.tab) = (model::Screen::Ready, model::Tab::Chip);
        window.run_steps(3);
        rest();
        assert_eq!(
            asked.load(Ordering::Relaxed),
            0,
            "nobody asks on the first tab"
        );

        window.state_mut().view.model.tab = model::Tab::Pc;
        window.run_steps(5);
        go.send(()).unwrap();
        rest();
        window.run_steps(1);
        let temperature = window.state().view.model.live.temperature();
        assert_eq!(temperature, Some(52.0));
        rest();
        assert_eq!(asked.load(Ordering::Relaxed), 2, "one question at a time");
    }
}
