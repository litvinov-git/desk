//! The machine's own battery, as the kernel reports it.

use std::{fs, path::Path};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Battery {
    pub percent: u8,
    /// On the charger, whether or not it still takes charge.
    pub plugged: bool,
}

/// `None` on a machine without a battery.
pub fn read() -> Option<Battery> {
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
    (count > 0).then(|| Battery {
        percent: (total / count) as u8,
        plugged,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
        supply(
            "mouse",
            &[("type", "Battery"), ("scope", "Device"), ("capacity", "5")],
        );
        assert_eq!(read_from(&root), None);

        let battery = |capacity, status| {
            [
                ("type", "Battery"),
                ("capacity", capacity),
                ("status", status),
            ]
        };
        supply("BAT0", &battery("30\n", "Discharging\n"));
        supply("BAT1", &battery("50\n", "Not charging\n"));
        let found = read_from(&root);
        fs::remove_dir_all(&root).unwrap();
        let expected = Battery {
            percent: 40,
            plugged: false,
        };
        assert_eq!(found, Some(expected));
    }
}
