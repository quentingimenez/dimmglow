//! Lets a window without rights ask a helper that has them, one line of JSON at a time.
//!
//! Only the helper is root on Linux, or administrator on Windows. It takes a [`Job`] and nothing
//! else, whose types can name neither another chip than a lighting controller nor another register than its settings.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::machine::{Blocked, Job, Report};

/// The longest line that either side takes.
const MAX_LINE: u64 = 64 * 1024;
/// The temperature does not change much faster.
const PERIOD: Duration = Duration::from_secs(1);

/// The helper: answers each job until the window closes its end.
pub fn serve(
    jobs: impl Read,
    mut reports: impl Write,
    mut answer: impl FnMut(&Job) -> Report,
) -> io::Result<()> {
    let mut jobs = BufReader::new(jobs);
    while let Some(line) = read_line(&mut jobs)? {
        let job = serde_json::from_slice(&line)?;
        write_line(&mut reports, &answer(&job))?;
    }
    Ok(())
}

/// The end of the window.
pub struct Client<R, W> {
    reports: BufReader<R>,
    jobs: W,
}

impl<R: Read, W: Write> Client<R, W> {
    pub fn new(reports: R, jobs: W) -> Self {
        Self {
            reports: BufReader::new(reports),
            jobs,
        }
    }

    /// Fails when the helper is gone, which happens when the user refuses to give it the rights.
    pub fn ask(&mut self, job: &Job) -> io::Result<Report> {
        write_line(&mut self.jobs, job)?;
        let line = read_line(&mut self.reports)?.ok_or(io::ErrorKind::UnexpectedEof)?;
        Ok(serde_json::from_slice(&line)?)
    }
}

/// Asks the helper that `start` gives, and starts another one after a failure.
pub fn ask<R: Read, W: Write>(
    client: &mut Option<Client<R, W>>,
    start: impl FnOnce() -> io::Result<Client<R, W>>,
    job: &Job,
) -> Report {
    let answer = match client {
        Some(client) => client.ask(job),
        None => start().and_then(|new| client.insert(new).ask(job)),
    };
    answer.unwrap_or_else(|error| {
        *client = None;
        Report::Blocked(match error.kind() {
            io::ErrorKind::UnexpectedEof | io::ErrorKind::BrokenPipe => Blocked::NoRights,
            _ => Blocked::Other(error.to_string()),
        })
    })
}

/// One helper for the jobs of the window and for its thermometer, which ask from two threads.
pub struct Shared<R, W> {
    client: Mutex<Option<Client<R, W>>>,
    /// The last temperature, and when the helper gave it.
    felt: Mutex<Option<(Instant, Option<f64>)>>,
}

impl<R, W> Default for Shared<R, W> {
    fn default() -> Self {
        Self {
            client: Mutex::new(None),
            felt: Mutex::new(None),
        }
    }
}

impl<R: Read, W: Write> Shared<R, W> {
    /// Like [`ask`].
    pub fn ask(&self, start: impl FnOnce() -> io::Result<Client<R, W>>, job: &Job) -> Report {
        let mut client = self.client.lock().unwrap_or_else(PoisonError::into_inner);
        ask(&mut client, start, job)
    }

    /// The temperature of the processor. It never starts a helper, which could ask the user for
    /// rights, and gives the last answer while the helper is busy.
    pub fn temperature(&self) -> Option<f64> {
        let mut felt = self.felt.lock().unwrap_or_else(PoisonError::into_inner);
        let last = felt.and_then(|(_, last)| last);
        if felt.is_some_and(|(at, _)| at.elapsed() < PERIOD) {
            return last;
        }
        let Ok(mut client) = self.client.try_lock() else {
            return last;
        };
        if client.is_none() {
            return None;
        }
        let gone = || Err(io::ErrorKind::NotConnected.into());
        let now = match ask(&mut client, gone, &Job::Feel) {
            Report::Felt(now) => now,
            _ => None,
        };
        *felt = Some((Instant::now(), now));
        now
    }
}

fn write_line(to: &mut impl Write, message: &impl serde::Serialize) -> io::Result<()> {
    let mut line = serde_json::to_vec(message)?;
    line.push(b'\n');
    to.write_all(&line)?;
    to.flush()
}

/// The next line, or `None` at the end.
fn read_line(from: &mut impl BufRead) -> io::Result<Option<Vec<u8>>> {
    let mut line = Vec::new();
    from.take(MAX_LINE).read_until(b'\n', &mut line)?;
    match line.last() {
        None => Ok(None),
        Some(b'\n') => Ok(Some(line)),
        Some(_) => Err(io::ErrorKind::InvalidData.into()),
    }
}

#[cfg(test)]
mod tests {
    use dimmglow_core::bus::Address;
    use dimmglow_core::effect::{Color, Effect, Mode, Speed};
    use dimmglow_core::ene::{Controller, Storage};
    use proptest::prelude::*;

    use super::*;
    use crate::machine::{Change, Failure};

    fn change() -> Job {
        let color = Color {
            red: 1,
            green: 2,
            blue: 3,
        };
        let effect = |mode, colors, speed| Effect::new(mode, colors, speed, false).unwrap();
        Job::Change(Change {
            effects: vec![
                (
                    Address::new(0x70).unwrap(),
                    effect(Mode::Static, vec![color; 8], None),
                ),
                (
                    Address::new(0x71).unwrap(),
                    effect(Mode::Rainbow, vec![], Some(Speed::Slowest)),
                ),
            ],
            storage: Storage::Stored,
            accept_untested: true,
        })
    }

    fn every_report() -> Vec<Report> {
        let controller = Controller {
            address: Address::new(0x72).unwrap(),
            name: "AUDA0-E6K5-0101".into(),
            leds: 8,
            direct: false,
            mode: 5,
            speed: 2,
            direction: 1,
            colors: vec![Color::BLACK; 8],
            double_fade: true,
        };
        vec![
            Report::Found {
                controllers: vec![controller],
                untested: Some("line\nbreak".into()),
                live: crate::live::tests::playing(dimmglow_core::live::LiveMode::Audio),
            },
            Report::Blocked(Blocked::NoGskill),
            Report::Changed(vec![(Address::new(0x70).unwrap(), 1234)]),
            Report::Heard(vec![(Address::new(0x71).unwrap(), 42)]),
            Report::Felt(Some(51.5)),
            Report::Felt(None),
            Report::Failed(Failure::Rival),
            Report::Failed(Failure::Other("é".into())),
        ]
    }

    #[test]
    fn jobs_and_reports_cross_unchanged() {
        let listen = Job::Listen(vec![Address::new(0x70).unwrap()]);
        let sent = [Job::Look, change(), listen];
        let mut lines = Vec::new();
        for job in &sent {
            write_line(&mut lines, job).unwrap();
        }
        let mut received = Vec::new();
        let mut answers = every_report().into_iter();
        let mut reports = Vec::new();
        serve(&lines[..], &mut reports, |job| {
            received.push(job.clone());
            answers.next().unwrap()
        })
        .unwrap();
        assert_eq!(received, sent);

        for report in every_report() {
            let mut line = Vec::new();
            write_line(&mut line, &report).unwrap();
            let mut jobs = Vec::new();
            let mut client = Client::new(&line[..], &mut jobs);
            assert_eq!(client.ask(&Job::Look).unwrap(), report);
            assert_eq!(jobs, lines[..jobs.len()], "the job was sent");
        }
    }

    #[test]
    fn the_helper_stops_at_what_it_does_not_understand() {
        let address = |address: u8| {
            let line = serde_json::to_string(&change()).unwrap();
            line.replacen("112", &address.to_string(), 1) + "\n"
        };
        let served = |line: &str| {
            let mut count = 0;
            let result = serve(line.as_bytes(), io::sink(), |_| {
                count += 1;
                Report::Changed(vec![])
            });
            (result.is_ok(), count)
        };
        assert_eq!(served(&address(0x70)), (true, 1));
        assert_eq!(served(&address(0x77)), (true, 1));
        assert_eq!(served(&address(0x50)), (false, 0), "a chip without LEDs");
        assert_eq!(served(&address(0x78)), (false, 0));
        let colors = r#"{"Change":{"effects":[[112,{"mode":"Rainbow","speed":"Normal",
            "reverse":false,"colors":[{"red":1,"green":1,"blue":1}]}]],"storage":"Stored",
            "accept_untested":false}}"#;
        assert_eq!(served(&(colors.replace('\n', "") + "\n")), (false, 0));
        let speed = r#"{"Change":{"effects":[[112,{"mode":"Off","speed":"Fast","reverse":false,
            "colors":[]}]],"storage":"Stored","accept_untested":false}}"#;
        let line = speed.replace('\n', "") + "\n";
        assert_eq!(served(&line), (false, 0), "an effect without a speed");
        assert_eq!(served(&line.replace("Fast", "Normal")), (true, 1));
        assert_eq!(served("{\"Listen\":[112,113]}\n"), (true, 1));
        assert_eq!(served("{\"Listen\":[112,80]}\n"), (false, 0));
        assert_eq!(served("\"Look\"\n"), (true, 1));
        assert_eq!(served("\"Look\""), (false, 0), "cut short");
        assert_eq!(served(&(" ".repeat(70_000) + "\"Look\"\n")), (false, 0));
        assert_eq!(served(""), (true, 0));
    }

    #[test]
    fn the_longest_change_goes_through() {
        let color = Color {
            red: 255,
            green: 255,
            blue: 255,
        };
        let fixed = Effect::new(Mode::Static, vec![color; 10], None, false).unwrap();
        let effects = (0x70..=0x77).map(|address| (Address::new(address).unwrap(), fixed.clone()));
        let job = Job::Change(Change {
            effects: effects.collect(),
            storage: Storage::Temporary,
            accept_untested: false,
        });
        let mut line = Vec::new();
        write_line(&mut line, &job).unwrap();
        let mut count = 0;
        serve(&line[..], io::sink(), |received| {
            assert_eq!(*received, job);
            count += 1;
            Report::Changed(vec![])
        })
        .unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn a_helper_that_goes_away_is_started_again() {
        let line = |report: &Report| {
            let mut line = Vec::new();
            write_line(&mut line, report).unwrap();
            line
        };
        let refused: &[u8] = &[];
        let works = line(&Report::Changed(vec![]));
        let mut client = None;
        let start = |answers| Ok(Client::new(answers, io::sink()));
        let mut job = |answers| ask(&mut client, || start(answers), &Job::Look);
        assert_eq!(job(refused), Report::Blocked(Blocked::NoRights));
        assert_eq!(job(&works), Report::Changed(vec![]));
        assert_eq!(job(&works), Report::Blocked(Blocked::NoRights), "it ended");
        assert_eq!(job(&works), Report::Changed(vec![]));

        let mut none: Option<Client<&[u8], io::Sink>> = None;
        let missing = || Err(io::Error::from(io::ErrorKind::NotFound));
        assert!(matches!(
            ask(&mut none, missing, &Job::Look),
            Report::Blocked(Blocked::Other(_))
        ));
    }

    proptest! {
        /// Whatever reaches the helper, it only ever touches the settings of the lighting.
        #[test]
        fn any_line_is_harmless(line in prop_oneof![
            any::<Vec<u8>>(),
            (any::<u8>(), "Rainbow|Wave|Off|Static|[A-Z][a-z]{0,8}", any::<bool>()).prop_map(|(address, mode, reverse)| {
                format!(
                    "{{\"Change\":{{\"effects\":[[{address},{{\"mode\":\"{mode}\",\"speed\":\"Fast\",\
                     \"reverse\":{reverse},\"colors\":[]}}]],\"storage\":\"Stored\",\
                     \"accept_untested\":true}}}}\n"
                )
                .into_bytes()
            }),
        ]) {
            let _ = serve(&line[..], io::sink(), |job| {
                if let Job::Change(change) = job {
                    for (address, _) in &change.effects {
                        assert!((0x70..=0x77).contains(&address.get()));
                    }
                }
                Report::Changed(vec![])
            });
        }
    }

    #[test]
    fn the_thermometer_shares_the_helper() {
        let lines = |reports: &[Report]| {
            let mut lines = Vec::new();
            for report in reports {
                write_line(&mut lines, report).unwrap();
            }
            io::Cursor::new(lines)
        };
        let shared = Shared::default();
        assert_eq!(shared.temperature(), None, "there is no helper yet");
        let start = || {
            let reports = [
                Report::Changed(vec![]),
                Report::Felt(Some(51.5)),
                Report::Changed(vec![]),
                Report::Felt(Some(60.0)),
            ];
            Ok(Client::new(lines(&reports), io::sink()))
        };
        let work = || shared.ask(start, &Job::Look);
        let wait = || {
            let mut felt = shared.felt.lock().unwrap();
            let (at, _) = felt.as_mut().unwrap();
            *at = at.checked_sub(PERIOD).unwrap();
        };
        assert_eq!(work(), Report::Changed(vec![]));
        assert_eq!(shared.temperature(), Some(51.5));
        assert_eq!(shared.temperature(), Some(51.5), "asked once per second");
        assert_eq!(work(), Report::Changed(vec![]), "nothing else was asked");
        wait();
        let busy = shared.client.lock().unwrap();
        assert_eq!(shared.temperature(), Some(51.5), "it does not wait");
        drop(busy);
        assert_eq!(shared.temperature(), Some(60.0));
        wait();
        assert_eq!(shared.temperature(), None, "the helper is gone");
        assert!(shared.client.lock().unwrap().is_none());
    }

    #[test]
    fn nothing_waits_in_a_buffer() {
        // A pipe would block here if the job stayed on the side of the window.
        let (reader, writer) = io::pipe().unwrap();
        let (answers, reports) = io::pipe().unwrap();
        let helper = std::thread::spawn(move || {
            serve(reader, reports, |_| {
                std::thread::sleep(Duration::from_millis(5));
                Report::Changed(vec![])
            })
        });
        let mut client = Client::new(answers, writer);
        assert_eq!(client.ask(&Job::Look).unwrap(), Report::Changed(vec![]));
        assert_eq!(client.ask(&change()).unwrap(), Report::Changed(vec![]));
        drop(client);
        helper.join().unwrap().unwrap();
    }
}
