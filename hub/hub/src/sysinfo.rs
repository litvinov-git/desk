//! CPU, memory and battery, read from `/proc` and `/sys`.

use std::{fs, path::Path};

/// What the stats show.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    /// Busy share of the processors since the last reading, 0 to 1.
    pub cpu: f32,
    /// Memory in use and in total, in kibibytes.
    pub ram_used: u64,
    pub ram_total: u64,
    /// Charge 0 to 100 and whether it is charging; `None` without a battery.
    pub battery: Option<(u8, bool)>,
}

/// Keeps the previous CPU counters, since the load is a difference between two readings.
#[derive(Default)]
pub struct Sampler {
    last: Option<(u64, u64)>,
}

impl Sampler {
    pub fn read(&mut self) -> Reading {
        let now = fs::read_to_string("/proc/stat").ok().and_then(|t| parse_cpu(&t));
        let cpu = match (self.last, now) {
            (Some((idle0, total0)), Some((idle, total))) if total > total0 => {
                1.0 - (idle - idle0) as f32 / (total - total0) as f32
            }
            _ => 0.0,
        };
        if now.is_some() {
            self.last = now;
        }
        let (total, available) =
            fs::read_to_string("/proc/meminfo").ok().and_then(|t| parse_meminfo(&t)).unwrap_or((0, 0));
        Reading {
            cpu: cpu.clamp(0.0, 1.0),
            ram_used: total.saturating_sub(available),
            ram_total: total,
            battery: battery(Path::new("/sys/class/power_supply")),
        }
    }
}

/// Idle and total jiffies from the first line of `/proc/stat`.
pub fn parse_cpu(text: &str) -> Option<(u64, u64)> {
    let line = text.lines().next()?.strip_prefix("cpu")?;
    let fields: Vec<u64> = line.split_whitespace().map_while(|f| f.parse().ok()).collect();
    if fields.len() < 4 {
        return None;
    }
    // user nice system idle iowait irq softirq steal: idle time includes waiting for I/O.
    let idle = fields[3] + fields.get(4).copied().unwrap_or(0);
    // guest time is already counted in user and nice.
    let total = fields.iter().take(8).sum();
    Some((idle, total))
}

/// Total and available memory in kibibytes.
pub fn parse_meminfo(text: &str) -> Option<(u64, u64)> {
    let find = |key: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(key)?.strip_prefix(':')?.split_whitespace().next()?.parse::<u64>().ok())
    };
    Some((find("MemTotal")?, find("MemAvailable")?))
}

/// The first battery under `root` (a `power_supply` directory).
pub fn battery(root: &Path) -> Option<(u8, bool)> {
    let mut entries: Vec<_> = fs::read_dir(root).ok()?.flatten().map(|e| e.path()).collect();
    entries.sort();
    entries.into_iter().find_map(|dir| {
        let read = |name: &str| fs::read_to_string(dir.join(name)).ok().map(|t| t.trim().to_string());
        (read("type")? == "Battery").then_some(())?;
        let level: u8 = read("capacity")?.parse().ok()?;
        let charging = matches!(read("status").as_deref(), Some("Charging" | "Full"));
        Some((level.min(100), charging))
    })
}

/// A size in kibibytes as "5.1 GB" or "640 MB".
pub fn human(kib: u64) -> String {
    let gb = kib as f64 / (1024.0 * 1024.0);
    if gb >= 1.0 { format!("{gb:.1} GB") } else { format!("{} MB", kib / 1024) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_line_gives_idle_and_total() {
        let text = "cpu  100 0 50 800 50 0 0 0 0 0\ncpu0 1 2 3 4\n";
        assert_eq!(parse_cpu(text), Some((850, 1000)));
        assert_eq!(parse_cpu("intr 1 2 3"), None);
    }

    #[test]
    fn meminfo_gives_total_and_available() {
        let text = "MemTotal:       16000000 kB\nMemFree:  1 kB\nMemAvailable:    4000000 kB\n";
        assert_eq!(parse_meminfo(text), Some((16000000, 4000000)));
    }

    #[test]
    fn sizes_read_naturally() {
        assert_eq!(human(5 * 1024 * 1024), "5.0 GB");
        assert_eq!(human(640 * 1024), "640 MB");
    }
}
