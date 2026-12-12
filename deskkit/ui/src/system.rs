//! What the machine reads: CPU, memory and battery, from `/proc` and `/sys`.

use std::{fs, path::Path};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Battery {
    pub percent: u8,
    /// On the charger, whether or not it still takes charge.
    pub plugged: bool,
}

/// `None` on a machine without a battery.
pub fn battery() -> Option<Battery> {
    read_from(Path::new("/sys/class/power_supply"))
}

/// Several batteries are shown as their average.
fn read_from(supplies: &Path) -> Option<Battery> {
    let (mut total, mut count, mut plugged) = (0u32, 0u32, true);
    for supply in fs::read_dir(supplies).ok()?.flatten() {
        let read = |name: &str| fs::read_to_string(supply.path().join(name)).unwrap_or_default();
        // The scope of a mouse's or headset's battery is `Device`.
        if read("type").trim() != "Battery" || read("scope").trim() == "Device" {
            continue;
        }
        let Ok(percent) = read("capacity").trim().parse::<u32>() else {
            continue;
        };
        total += percent.min(100);
        count += 1;
        plugged &= read("status").trim() != "Discharging";
    }
    (count > 0).then(|| Battery { percent: (total / count) as u8, plugged })
}

/// What the stats show.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    /// Busy share of the processors since the last reading, 0 to 1.
    pub cpu: f32,
    /// Memory in use and in total, in kibibytes.
    pub ram_used: u64,
    pub ram_total: u64,
    /// `None` on a machine without a battery.
    pub battery: Option<Battery>,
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
            battery: battery(),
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

    #[test]
    fn only_the_machines_batteries_count() {
        let root = std::env::temp_dir().join(format!("battery-test-{}", std::process::id()));
        let supply = |name: &str, files: &[(&str, &str)]| {
            let dir = root.join(name);
            fs::create_dir_all(&dir).unwrap();
            for (file, text) in files {
                fs::write(dir.join(file), text).unwrap();
            }
        };
        supply("AC", &[("type", "Mains\n")]);
        supply("mouse", &[("type", "Battery"), ("scope", "Device"), ("capacity", "5")]);
        assert_eq!(read_from(&root), None);

        let battery = |capacity, status| [("type", "Battery"), ("capacity", capacity), ("status", status)];
        supply("BAT0", &battery("30\n", "Discharging\n"));
        supply("BAT1", &battery("50\n", "Not charging\n"));
        let found = read_from(&root);
        fs::remove_dir_all(&root).unwrap();
        let expected = Battery { percent: 40, plugged: false };
        assert_eq!(found, Some(expected));
    }
}
