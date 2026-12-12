//! The local time and date as text.

use std::time::{SystemTime, UNIX_EPOCH};

const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// The broken down local time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Local {
    pub hour: u32,
    pub minute: u32,
    pub weekday: usize,
    pub day: u32,
    pub month: usize,
}

impl Local {
    pub fn now() -> Self {
        let secs = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()) as libc::time_t;
        // Safety: `localtime_r` fills the struct it is given and keeps no reference to it.
        let tm = unsafe {
            let mut tm: libc::tm = std::mem::zeroed();
            libc::localtime_r(&secs, &mut tm);
            tm
        };
        Self {
            hour: tm.tm_hour as u32,
            minute: tm.tm_min as u32,
            weekday: tm.tm_wday as usize % 7,
            day: tm.tm_mday as u32,
            month: tm.tm_mon as usize % 12,
        }
    }

    /// "14:07".
    pub fn time(&self) -> String {
        format!("{:02}:{:02}", self.hour, self.minute)
    }

    /// "Saturday, 12 December".
    pub fn date(&self) -> String {
        format!("{}, {} {}", DAYS[self.weekday], self.day, MONTHS[self.month])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_of_a_time() {
        let local = Local { hour: 7, minute: 5, weekday: 6, day: 12, month: 11 };
        assert_eq!((local.time().as_str(), local.date().as_str()), ("07:05", "Saturday, 12 December"));
    }
}
