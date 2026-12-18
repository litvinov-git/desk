//! How a notification's time is written for the center: the card's time ("now", "3 m", "14:06") and the group it is
//! listed under ("Today", "Yesterday", a date). The hub computes them, not the daemon (which sends the unix time) and not
//! deskkit (which shows the text it is given); they are made again on the hub's minute, which redraws anyway.

use std::ffi::CStr;

/// What the text depends on: the clock and the calendar of the user's zone. A test gives its own.
pub trait Zone {
    /// Seconds since the epoch now.
    fn now(&self) -> i64;
    /// The local calendar day of `unix`, as a number that grows by one a day.
    fn day(&self, unix: i64) -> i64;
    /// The local time in `strftime` notation.
    fn format(&self, format: &CStr, unix: i64) -> String;
}

/// The zone the machine is in (`base`).
pub struct Local;

impl Zone for Local {
    fn now(&self) -> i64 {
        base::now()
    }

    fn day(&self, unix: i64) -> i64 {
        base::local_day(unix)
    }

    fn format(&self, format: &CStr, unix: i64) -> String {
        base::local_time_at(format, unix)
    }
}

/// The card's time and the group of a notification that arrived at `unix`, seen at `zone.now()`.
pub fn said(zone: &dyn Zone, unix: u64) -> (String, String) {
    let (now, then) = (zone.now(), unix as i64);
    let age = (now - then).max(0);
    let time = match age {
        0..60 => "now".to_string(),
        60..3600 => format!("{} m", age / 60),
        _ => zone.format(c"%H:%M", then),
    };
    let group = match zone.day(now) - zone.day(then) {
        ..=0 => "Today".to_string(),
        1 => "Yesterday".to_string(),
        _ => zone.format(c"%-d %B", then),
    };
    (time, group)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// UTC, at a time of day of the test's choice.
    struct Utc(i64);

    impl Zone for Utc {
        fn now(&self) -> i64 {
            self.0
        }

        fn day(&self, unix: i64) -> i64 {
            unix.div_euclid(86_400)
        }

        fn format(&self, format: &CStr, unix: i64) -> String {
            // The two formats `said` asks for, in UTC.
            let minutes = unix.rem_euclid(86_400) / 60;
            match format.to_bytes() {
                b"%H:%M" => format!("{:02}:{:02}", minutes / 60, minutes % 60),
                _ => format!("day {}", self.day(unix)),
            }
        }
    }

    #[test]
    fn the_time_is_now_then_minutes_then_the_clock() {
        // 15:30 on day 20000.
        let now = 20_000 * 86_400 + 15 * 3600 + 30 * 60;
        let zone = Utc(now);
        let at = |ago: i64| said(&zone, (now - ago) as u64);
        assert_eq!(at(0), ("now".into(), "Today".into()));
        assert_eq!(at(59).0, "now");
        assert_eq!(at(60).0, "1 m");
        assert_eq!(at(3 * 60 + 20).0, "3 m");
        assert_eq!(at(59 * 60 + 59).0, "59 m");
        assert_eq!(at(3600), ("14:30".into(), "Today".into()));
        // Before midnight: yesterday, with its clock time.
        assert_eq!(at(16 * 3600), ("23:30".into(), "Yesterday".into()));
        assert_eq!(at(40 * 3600), ("23:30".into(), "day 19998".into()));
        // A clock that went back is not a negative age.
        assert_eq!(said(&zone, (now + 100) as u64).0, "now");
    }
}
