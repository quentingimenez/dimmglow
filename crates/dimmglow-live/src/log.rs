//! What the resident did, for when something goes wrong. It only says what changed.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::PathBuf;

/// The longest that the file gets, in bytes.
const LIMIT: usize = 256 * 1024;

pub struct Log {
    path: PathBuf,
    last: String,
}

impl Log {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            last: String::new(),
        }
    }

    /// Adds a line, unless it says the same as the one before. `now` is in seconds since 1970. A
    /// full disk must not stop the lighting, so failures are left out.
    pub fn write(&mut self, now: f64, text: &str) {
        if self.last == text {
            return;
        }
        text.clone_into(&mut self.last);
        let line = format!("{} {}\n", date(now), text.replace('\n', " "));
        let _ = self.add(&line);
    }
}

impl Log {
    fn add(&self, line: &str) -> io::Result<()> {
        let mut file = File::options().append(true).create(true).open(&self.path)?;
        let length = file.metadata()?.len() as usize;
        if length + line.len() <= LIMIT {
            return file.write_all(line.as_bytes());
        }
        let old = fs::read(&self.path)?;
        let recent = &old[old.len() / 2..];
        // From the start of a line.
        let start = recent.iter().position(|&byte| byte == b'\n');
        let recent = start.map_or(&[][..], |end| &recent[end + 1..]);
        let mut text = recent.to_vec();
        text.extend(line.bytes().take(LIMIT - recent.len()));
        fs::write(&self.path, text)
    }
}

/// The date and the time of Greenwich, such as `2026-01-31 12:00:00`.
fn date(now: f64) -> String {
    let seconds = now as u64;
    let (hours, minutes) = (seconds / 3600 % 24, seconds / 60 % 60);
    // Years that begin in March, so that the odd day comes last, in eras of 400 years.
    let days = seconds / 86400 + 719_468;
    let (era, day) = (days / 146_097, days % 146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let day = day - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    let year = era * 400 + year + u64::from(month <= 2);
    let second = seconds % 60;
    format!("{year:04}-{month:02}-{day:02} {hours:02}:{minutes:02}:{second:02}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::folder::scratch::Scratch;

    #[test]
    fn dates_are_right() {
        for (now, expected) in [
            (0.0, "1970-01-01 00:00:00"),
            (951_782_399.9, "2000-02-28 23:59:59"),
            (951_782_400.0, "2000-02-29 00:00:00"),
            (951_868_800.0, "2000-03-01 00:00:00"),
            (1_767_225_599.0, "2025-12-31 23:59:59"),
            (1_767_225_600.0, "2026-01-01 00:00:00"),
            (1_709_208_000.0, "2024-02-29 12:00:00"),
            (4_107_542_400.0, "2100-03-01 00:00:00"),
        ] {
            assert_eq!(date(now), expected);
        }
    }

    #[test]
    fn each_line_has_its_date_and_is_not_repeated() {
        let scratch = Scratch::new();
        fs::create_dir(scratch.0.path()).unwrap();
        let mut log = Log::new(scratch.0.log());
        for text in ["started", "no bus", "no bus", "stopped\nor not", "no bus"] {
            log.write(0.0, text);
        }
        let expected = ["started", "no bus", "stopped or not", "no bus"]
            .map(|text| format!("1970-01-01 00:00:00 {text}\n"))
            .concat();
        assert_eq!(fs::read_to_string(scratch.0.log()).unwrap(), expected);
        // Another resident adds to it.
        Log::new(scratch.0.log()).write(60.0, "started");
        let text = fs::read_to_string(scratch.0.log()).unwrap();
        assert_eq!(text, expected + "1970-01-01 00:01:00 started\n");
    }

    #[test]
    fn a_full_log_loses_its_oldest_lines() {
        let scratch = Scratch::new();
        fs::create_dir(scratch.0.path()).unwrap();
        let mut log = Log::new(scratch.0.log());
        let long = "x".repeat(1000);
        let (mut largest, mut last, mut cuts) = (0, 0, 0);
        for number in 0..600 {
            log.write(0.0, &format!("{number} {long}"));
            let length = fs::metadata(scratch.0.log()).unwrap().len();
            largest = largest.max(length);
            cuts += u32::from(length < last);
            last = length;
        }
        assert!((200 * 1024..=256 * 1024).contains(&largest), "{largest}");
        assert!((2..=4).contains(&cuts), "written again {cuts} times");
        let text = fs::read_to_string(scratch.0.log()).unwrap();
        assert!(text.len() > 100 * 1024, "{}", text.len());
        let numbers: Vec<u32> = text
            .lines()
            .map(|line| line.split(' ').nth(2).unwrap().parse().unwrap())
            .collect();
        assert_eq!(numbers.last(), Some(&599));
        assert!(numbers.windows(2).all(|pair| pair[0] + 1 == pair[1]));
        assert!(text.lines().all(|line| line.starts_with("1970-01-01 ")));
        // A line that is too long alone does not get in either.
        log.write(0.0, &"y".repeat(LIMIT));
        assert!(fs::metadata(scratch.0.log()).unwrap().len() <= 256 * 1024);
    }

    #[test]
    fn a_folder_that_is_gone_stops_nothing() {
        let scratch = Scratch::new();
        Log::new(scratch.0.log()).write(0.0, "started");
        assert!(!scratch.0.path().exists());
    }
}
