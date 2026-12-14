//! What the machine reads: processors, memory, disks, network, battery and processes, from `/proc` and `/sys`.

use std::{
    collections::{HashMap, VecDeque},
    ffi::CString,
    fs,
    path::Path,
    time::Instant,
};

use crate::{glyph::Glyph, text};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Battery {
    pub percent: u8,
    /// On the charger, whether or not it still takes charge.
    pub plugged: bool,
}

/// At or under this percentage a battery is low, the machine's or a device's.
pub const LOW: u8 = 15;

impl Battery {
    /// Low and not on the charger.
    pub fn low(self) -> bool {
        !self.plugged && self.percent <= LOW
    }

    /// What goes with the figure: the time `left`, or that it is on the charger.
    pub fn state(self, left: Option<u64>) -> Option<String> {
        match left {
            Some(secs) => Some(format!("{} left", text::duration(secs))),
            None => self.plugged.then(|| "plugged in".into()),
        }
    }

    /// "82%", "82% · 1 h 5 m left" or "82% · plugged in".
    pub fn says(self, left: Option<u64>) -> String {
        match self.state(left) {
            Some(state) => format!("{}% · {state}", self.percent),
            None => format!("{}%", self.percent),
        }
    }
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

/// The machine's links and levels: what a dock or a phone's quick settings show. `None` is what the machine does not
/// have (or cannot be asked about). The application reads it; `monitor` shows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub wifi: Option<Wifi>,
    pub bluetooth: Option<Bluetooth>,
    pub output: Option<Volume>,
    pub input: Option<Volume>,
    /// The screen's brightness, 0 to 1.
    pub brightness: Option<f32>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wifi {
    /// The radio is not blocked.
    pub on: bool,
    /// The network it is connected to.
    pub network: Option<String>,
    /// In dBm.
    pub signal: Option<i8>,
    /// In MHz.
    pub frequency: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bluetooth {
    pub on: bool,
    /// The connected devices.
    pub devices: Vec<Device>,
}

/// A connected Bluetooth device.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Device {
    pub name: String,
    /// In percent, where the device says.
    pub battery: Option<u8>,
    pub kind: DeviceKind,
}

/// What a Bluetooth device is, for its glyph.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum DeviceKind {
    Headphones,
    Speaker,
    Mouse,
    Keyboard,
    Gamepad,
    Phone,
    Computer,
    #[default]
    Other,
}

impl DeviceKind {
    /// From the icon name BlueZ gives a device.
    pub fn from_icon(name: &str) -> Self {
        match name {
            "audio-headset" | "audio-headphones" => Self::Headphones,
            n if n.starts_with("audio-") => Self::Speaker,
            "input-mouse" | "input-tablet" => Self::Mouse,
            "input-keyboard" => Self::Keyboard,
            "input-gaming" => Self::Gamepad,
            "phone" => Self::Phone,
            "computer" => Self::Computer,
            _ => Self::Other,
        }
    }

    pub(crate) fn glyph(self) -> Glyph {
        match self {
            Self::Headphones => Glyph::Headphones,
            Self::Speaker => Glyph::Volume,
            Self::Mouse => Glyph::Mouse,
            Self::Keyboard => Glyph::Keyboard,
            Self::Gamepad => Glyph::Gamepad,
            Self::Phone => Glyph::Phone,
            Self::Computer => Glyph::Screen,
            Self::Other => Glyph::Bluetooth,
        }
    }

    /// Plays or records sound.
    pub fn is_sound(self) -> bool {
        matches!(self, Self::Headphones | Self::Speaker)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Volume {
    /// 0 to 1, more where amplified.
    pub level: f32,
    pub muted: bool,
}

/// A mounted filesystem.
#[derive(Clone, Debug, PartialEq)]
pub struct Disk {
    pub mount: String,
    /// In kibibytes.
    pub used: u64,
    pub total: u64,
}

/// A process, by what it took since the last reading.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Process {
    pub pid: u32,
    /// When it started, in the kernel's ticks: with the pid it names one process, after the pid is used again.
    pub started: u64,
    pub name: String,
    /// Share of all the processors, 0 to 1.
    pub cpu: f32,
    /// Resident memory in kibibytes.
    pub memory: u64,
}

/// What the processes are listed by, the most first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProcessOrder {
    Cpu,
    #[default]
    Memory,
}

impl ProcessOrder {
    /// Compares two rows' (processor share, memory). The other of the two decides between equals.
    pub fn compare(self, a: (f32, u64), b: (f32, u64)) -> std::cmp::Ordering {
        let cpu = b.0.total_cmp(&a.0);
        let memory = b.1.cmp(&a.1);
        match self {
            Self::Cpu => cpu.then(memory),
            Self::Memory => memory.then(cpu),
        }
    }
}

/// A shared library's memory, all the processes that have it together. In kibibytes.
#[derive(Clone, Debug, PartialEq)]
pub struct Library {
    pub name: String,
    pub memory: u64,
    /// How many processes have it; 0 for the row of the small ones together.
    pub users: usize,
}

/// The processes' memory with every page that several have divided among them (the kernel's PSS), so that the figures add
/// up without counting anything twice; and, if asked for `apart`, with the shared libraries taken out of it and counted
/// on their own.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Split {
    /// The libraries are apart: `own` is without them.
    pub apart: bool,
    pub libraries: Vec<Library>,
    /// What each process holds (besides libraries, if they are apart), by (pid, start). Those that may not be looked
    /// into (another user's) are missing.
    pub own: HashMap<(u32, u64), u64>,
}

/// Libraries under this are listed together.
const SMALL: u64 = 1024;

/// Reads the memory of these processes, as (pid, start). It walks every page of each, for a desktop's worth some tens of
/// milliseconds, and well over a hundred with the libraries `apart`: call it on a thread of its own, and seldom.
pub fn split(processes: &[(u32, u64)], apart: bool) -> Split {
    // The rollup is the same figures, already added up: enough where no mapping has to be told from another.
    let file = if apart { "smaps" } else { "smaps_rollup" };
    let read = |&(pid, started): &(u32, u64)| {
        fs::read_to_string(format!("/proc/{pid}/{file}")).ok().map(|maps| ((pid, started), maps))
    };
    Split { apart, ..split_maps(processes.iter().filter_map(read)) }
}

fn split_maps(maps: impl Iterator<Item = ((u32, u64), String)>) -> Split {
    let mut own = HashMap::new();
    let mut libraries: HashMap<String, (u64, usize)> = HashMap::new();
    for (process, text) in maps {
        let mut mine = 0;
        // What this process has of each library: several mappings are one of each.
        let mut theirs: HashMap<&str, u64> = HashMap::new();
        let mut library = None;
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("Pss:") {
                let kib: u64 = rest.split_whitespace().next().and_then(|v| v.parse().ok()).unwrap_or(0);
                match library {
                    Some(path) => *theirs.entry(path).or_default() += kib,
                    None => mine += kib,
                }
            } else if line.split_whitespace().next().is_some_and(|first| !first.ends_with(':')) {
                library = library_of(line);
            }
        }
        // An empty file is a process that ended or holds nothing: it is left as it was read elsewhere.
        if text.is_empty() {
            continue;
        }
        own.insert(process, mine);
        for (path, kib) in theirs {
            let all = libraries.entry(path.to_string()).or_default();
            (all.0, all.1) = (all.0 + kib, all.1 + 1);
        }
    }
    let (mut small, mut rest) = (0, 0);
    let mut listed = Vec::new();
    for (path, (memory, users)) in libraries {
        if memory < SMALL {
            (small, rest) = (small + 1, rest + memory);
            continue;
        }
        let name = path.rsplit('/').next().unwrap_or(&path).to_string();
        listed.push(Library { name, memory, users });
    }
    listed.sort_by(|a, b| b.memory.cmp(&a.memory).then_with(|| a.name.cmp(&b.name)));
    if small > 0 {
        listed.push(Library { name: format!("small libraries ({small})"), memory: rest, users: 0 });
    }
    Split { apart: true, libraries: listed, own }
}

/// The path of the shared library a mapping's line (`address perms offset device inode path`) is of, if it is of one.
fn library_of(line: &str) -> Option<&str> {
    let path = line[line.find('/')?..].trim_end_matches(" (deleted)");
    let name = path.rsplit('/').next()?;
    (name.ends_with(".so") || name.contains(".so.")).then_some(path)
}

/// What the machine reads now. Sizes are in kibibytes, rates in bytes a second.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reading {
    /// Busy share of the processors since the last reading, 0 to 1.
    pub cpu: f32,
    /// The same for each processor.
    pub cores: Vec<f32>,
    /// Their average frequency in MHz, and the package's temperature in degrees Celsius, where the machine says.
    pub frequency: Option<u32>,
    pub temperature: Option<f32>,
    /// The load average of the last minute.
    pub load: f32,
    pub ram_used: u64,
    pub ram_total: u64,
    pub swap_used: u64,
    pub swap_total: u64,
    /// The filesystems on block devices, each device once.
    pub disks: Vec<Disk>,
    pub disk_read: u64,
    pub disk_write: u64,
    /// Traffic of the physical network interfaces.
    pub net_down: u64,
    pub net_up: u64,
    /// `None` on a machine without a battery.
    pub battery: Option<Battery>,
    /// What the battery gives or takes, and the seconds it lasts while it discharges.
    pub watts: Option<f32>,
    pub seconds_left: Option<u64>,
    /// Every process that holds memory, in no one order.
    pub processes: Vec<Process>,
    pub tasks: usize,
    /// Seconds since the boot.
    pub uptime: u64,
}

/// How many readings the graphs keep.
pub const HISTORY: usize = 60;

/// The past of what is drawn as a graph, newest last.
#[derive(Clone, Default)]
pub struct History {
    pub cpu: VecDeque<f32>,
    pub down: VecDeque<u64>,
    pub up: VecDeque<u64>,
}

impl History {
    pub fn push(&mut self, r: &Reading) {
        fn push<T>(q: &mut VecDeque<T>, v: T) {
            if q.len() == HISTORY {
                q.pop_front();
            }
            q.push_back(v);
        }
        push(&mut self.cpu, r.cpu);
        push(&mut self.down, r.net_down);
        push(&mut self.up, r.net_up);
    }
}

/// Keeps the previous counters, since loads and rates are differences between two readings.
#[derive(Default)]
pub struct Sampler {
    /// Idle and total jiffies: all processors, then each.
    cpu: Vec<(u64, u64)>,
    /// Jiffies each process has used.
    processes: HashMap<u32, u64>,
    /// Bytes read, written, received and sent, and when.
    counters: Option<([u64; 4], Instant)>,
}

impl Sampler {
    pub fn read(&mut self) -> Reading {
        self.read_with(true)
    }

    /// `read`, looking at each process only if they are `listed`: that is most of what a reading costs. Without it
    /// there are no processes and no count of them, and the first reading with them again says nothing of what they took.
    pub fn read_with(&mut self, listed: bool) -> Reading {
        let text = |path: &str| fs::read_to_string(path).unwrap_or_default();
        let stat = text("/proc/stat");
        let now: Vec<(u64, u64)> = stat.lines().take_while(|l| l.starts_with("cpu")).filter_map(parse_cpu).collect();
        let busy = |i: usize| match (self.cpu.get(i), now.get(i)) {
            (Some(&(idle0, total0)), Some(&(idle, total))) if total > total0 => {
                (1.0 - idle.saturating_sub(idle0) as f32 / (total - total0) as f32).clamp(0.0, 1.0)
            }
            _ => 0.0,
        };
        let (cpu, cores) = (busy(0), (1..now.len()).map(busy).collect());
        let elapsed_jiffies = match (self.cpu.first(), now.first()) {
            (Some(a), Some(b)) => b.1.saturating_sub(a.1),
            _ => 0,
        };
        if !now.is_empty() {
            self.cpu = now;
        }

        let meminfo = text("/proc/meminfo");
        let (ram_total, available) = parse_meminfo(&meminfo).unwrap_or((0, 0));
        let swap_total = field(&meminfo, "SwapTotal").unwrap_or(0);
        let swap_used = swap_total.saturating_sub(field(&meminfo, "SwapFree").unwrap_or(0));

        let (read, written) = disk_bytes();
        let (received, sent) = net_bytes();
        let counters = ([read, written, received, sent], Instant::now());
        let rates = match self.counters.replace(counters) {
            Some((before, then)) => {
                let secs = (counters.1 - then).as_secs_f64().max(0.001);
                std::array::from_fn(|i| (counters.0[i].saturating_sub(before[i]) as f64 / secs) as u64)
            }
            None => [0; 4],
        };

        let (processes, tasks) = if listed {
            self.processes(elapsed_jiffies)
        } else {
            // What they had used by then is not what they use between two readings now.
            self.processes.clear();
            (Vec::new(), 0)
        };
        let (watts, seconds_left) = power(Path::new("/sys/class/power_supply"));
        let first = |s: String| s.split_whitespace().next().and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
        Reading {
            cpu,
            cores,
            frequency: frequency(),
            temperature: temperature(),
            load: first(text("/proc/loadavg")),
            ram_used: ram_total.saturating_sub(available),
            ram_total,
            swap_used,
            swap_total,
            disks: disks(&text("/proc/mounts")),
            disk_read: rates[0],
            disk_write: rates[1],
            net_down: rates[2],
            net_up: rates[3],
            battery: battery(),
            watts,
            seconds_left,
            processes,
            tasks,
            uptime: first(text("/proc/uptime")) as u64,
        }
    }

    /// The processes with what they took since the last reading, and how many there are.
    fn processes(&mut self, elapsed: u64) -> (Vec<Process>, usize) {
        // Safety: sysconf only reads a constant of the system.
        let page_kib = unsafe { libc::sysconf(libc::_SC_PAGESIZE) }.max(4096) as u64 / 1024;
        let mut seen = HashMap::with_capacity(self.processes.len());
        let mut all = Vec::new();
        for entry in fs::read_dir("/proc").into_iter().flatten().flatten() {
            let Some(pid) = entry.file_name().to_str().and_then(|n| n.parse::<u32>().ok()) else { continue };
            let Ok(stat) = fs::read_to_string(entry.path().join("stat")) else { continue };
            let Some(Stat { name, jiffies, pages, started }) = parse_process(&stat) else { continue };
            let used = self.processes.get(&pid).map_or(0, |&before| jiffies.saturating_sub(before));
            seen.insert(pid, jiffies);
            let cpu = if elapsed > 0 { (used as f32 / elapsed as f32).min(1.0) } else { 0.0 };
            all.push(Process { pid, started, name: name.to_string(), cpu, memory: pages * page_kib });
        }
        self.processes = seen;
        // Kernel threads and the dead hold no memory, and there is nothing to kill in them.
        let tasks = all.len();
        all.retain(|p| p.memory > 0);
        (all, tasks)
    }
}

/// What is read of a process.
#[derive(Debug, PartialEq)]
pub struct Stat<'a> {
    pub name: &'a str,
    /// The processor time it has used.
    pub jiffies: u64,
    /// Its resident pages.
    pub pages: u64,
    pub started: u64,
}

/// A process's `Stat`, from `/proc/<pid>/stat`.
pub fn parse_process(stat: &str) -> Option<Stat<'_>> {
    // The name is in parentheses and may hold any of them.
    let (head, tail) = stat.rsplit_once(')')?;
    let name = head.split_once('(')?.1;
    let fields: Vec<&str> = tail.split_whitespace().collect();
    let number = |i: usize| fields.get(i)?.parse::<u64>().ok();
    // Fields 14, 15, 22 and 24 of proc(5); the first after the name is field 3.
    Some(Stat { name, jiffies: number(11)? + number(12)?, pages: number(21)?, started: number(19)? })
}

/// The average current frequency of the processors, in MHz.
fn frequency() -> Option<u32> {
    let (mut sum, mut count) = (0u64, 0u64);
    for cpu in 0.. {
        let path = format!("/sys/devices/system/cpu/cpu{cpu}/cpufreq/scaling_cur_freq");
        let Ok(text) = fs::read_to_string(path) else { break };
        if let Ok(khz) = text.trim().parse::<u64>() {
            sum += khz;
            count += 1;
        }
    }
    (count > 0).then(|| (sum / count / 1000) as u32)
}

/// The processor package's temperature. Only the processor's sensor is read: asking a sleeping GPU or disk may wake it.
fn temperature() -> Option<f32> {
    for hwmon in fs::read_dir("/sys/class/hwmon").ok()?.flatten() {
        let name = fs::read_to_string(hwmon.path().join("name")).unwrap_or_default();
        if ["coretemp", "k10temp", "zenpower", "cpu_thermal"].contains(&name.trim()) {
            let milli = fs::read_to_string(hwmon.path().join("temp1_input")).ok()?;
            return milli.trim().parse::<f32>().ok().map(|m| m / 1000.0);
        }
    }
    None
}

/// Total and free space of each block device mounted, the root first.
fn disks(mounts: &str) -> Vec<Disk> {
    let mut devices = Vec::new();
    let mut disks = Vec::new();
    for line in mounts.lines() {
        let mut words = line.split(' ');
        let (Some(device), Some(mount)) = (words.next(), words.next()) else { continue };
        // Loop devices hold images (snaps), always full. The boot partition is of no interest.
        if !device.starts_with("/dev/") || device.starts_with("/dev/loop") || mount.starts_with("/boot") {
            continue;
        }
        if devices.contains(&device) {
            continue;
        }
        devices.push(device);
        // `/proc/mounts` writes a space as \040.
        let mount = mount.replace("\\040", " ");
        let Ok(path) = CString::new(mount.clone()) else { continue };
        // Safety: the path is a C string and the structure is plain numbers that the call fills in.
        let stat = unsafe {
            let mut stat: libc::statvfs = std::mem::zeroed();
            (libc::statvfs(path.as_ptr(), &mut stat) == 0).then_some(stat)
        };
        let Some(stat) = stat else { continue };
        let kib = |blocks: u64| blocks.saturating_mul(stat.f_frsize) / 1024;
        let (total, free) = (kib(stat.f_blocks), kib(stat.f_bavail));
        if total > 0 {
            disks.push(Disk { mount, used: total.saturating_sub(free), total });
        }
    }
    disks.sort_by_key(|d| d.mount != "/");
    disks.truncate(3);
    disks
}

/// Bytes read and written by the physical disks since the boot.
fn disk_bytes() -> (u64, u64) {
    let text = fs::read_to_string("/proc/diskstats").unwrap_or_default();
    let (mut read, mut written) = (0, 0);
    for line in text.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let Some(name) = fields.get(2) else { continue };
        // Partitions have no directory here, and virtual devices (dm, zram, loop) no `device`.
        if !Path::new("/sys/block").join(name).join("device").exists() {
            continue;
        }
        let sectors = |i: usize| fields.get(i).and_then(|f| f.parse::<u64>().ok()).unwrap_or(0);
        read += sectors(5) * 512;
        written += sectors(9) * 512;
    }
    (read, written)
}

/// Bytes received and sent by the physical network interfaces since they came up.
fn net_bytes() -> (u64, u64) {
    let (mut received, mut sent) = (0, 0);
    for entry in fs::read_dir("/sys/class/net").into_iter().flatten().flatten() {
        // Loopback, bridges and tunnels would count the same bytes again.
        if !entry.path().join("device").exists() {
            continue;
        }
        let read = |name: &str| {
            let text = fs::read_to_string(entry.path().join("statistics").join(name)).unwrap_or_default();
            text.trim().parse::<u64>().unwrap_or(0)
        };
        received += read("rx_bytes");
        sent += read("tx_bytes");
    }
    (received, sent)
}

/// The battery's power in watts and, while it discharges, the seconds it lasts at that.
fn power(supplies: &Path) -> (Option<f32>, Option<u64>) {
    let (mut power, mut energy, mut discharging) = (0.0, 0.0, false);
    for supply in fs::read_dir(supplies).into_iter().flatten().flatten() {
        let read = |name: &str| fs::read_to_string(supply.path().join(name)).unwrap_or_default();
        if read("type").trim() != "Battery" || read("scope").trim() == "Device" {
            continue;
        }
        // Millionths of W and Wh, or of A, Ah and V.
        let number = |name: &str| read(name).trim().parse::<f64>().ok().map(|v| v.abs() / 1e6);
        let volts = number("voltage_now").unwrap_or(0.0);
        power += number("power_now").unwrap_or_else(|| number("current_now").unwrap_or(0.0) * volts);
        energy += number("energy_now").unwrap_or_else(|| number("charge_now").unwrap_or(0.0) * volts);
        discharging |= read("status").trim() == "Discharging";
    }
    let watts = (power > 0.05).then_some(power as f32);
    let left = (discharging && watts.is_some() && energy > 0.0).then(|| (energy / power * 3600.0) as u64);
    (watts, left)
}

/// Idle and total jiffies from a `cpu` line of `/proc/stat` (all processors, or one).
pub fn parse_cpu(text: &str) -> Option<(u64, u64)> {
    let line = text.lines().next()?.strip_prefix("cpu")?.trim_start_matches(|c: char| c.is_ascii_digit());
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

/// A line of `/proc/meminfo`, in kibibytes.
fn field(text: &str, key: &str) -> Option<u64> {
    text.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix(':')?.split_whitespace().next()?.parse().ok())
}

/// Total and available memory in kibibytes.
pub fn parse_meminfo(text: &str) -> Option<(u64, u64)> {
    Some((field(text, "MemTotal")?, field(text, "MemAvailable")?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn libraries_are_taken_out_of_their_processes() {
        let maps = |heap: u64, llvm: u64| {
            format!(
                "5000-6000 r-xp 00000000 103:02 11 /usr/bin/app\nPss: 100 kB\n\
                 6000-7000 rw-p 00000000 00:00 0 [heap]\nSize: 9999 kB\nPss: {heap} kB\nVmFlags: rd wr\n\
                 7000-8000 r--p 00000000 103:02 12 /usr/lib/libLLVM.so.23.1\nPss: {llvm} kB\n\
                 8000-9000 r-xp 00001000 103:02 12 /usr/lib/libLLVM.so.23.1\nPss: {llvm} kB\n\
                 9000-a000 r-xp 00000000 103:02 13 /opt/a b/tiny.so (deleted)\nPss: 8 kB\n\
                 a000-b000 r--s 00000000 103:02 14 /usr/share/sounds.sofa\nPss: 4 kB\n"
            )
        };
        let split =
            split_maps([((1, 5), maps(50, 1000)), ((2, 6), maps(70, 3000)), ((3, 7), String::new())].into_iter());
        assert_eq!(split.own, HashMap::from([((1, 5), 154), ((2, 6), 174)]));
        let library = |name: &str, memory, users| Library { name: name.into(), memory, users };
        assert_eq!(split.libraries, [library("libLLVM.so.23.1", 8000, 2), library("small libraries (1)", 16, 0)]);
        // A rollup is one mapping of no file, so all of it is the process's.
        let rollup = "400000-7ffd ---p 00000000 00:00 0 [rollup]\nRss: 900 kB\nPss: 321 kB\nPss_Dirty: 9 kB\n";
        let whole = split_maps([((4, 8), rollup.to_string())].into_iter());
        assert_eq!((whole.own, whole.libraries.len()), (HashMap::from([((4, 8), 321)]), 0));
    }

    #[test]
    fn cpu_line_gives_idle_and_total() {
        let text = "cpu  100 0 50 800 50 0 0 0 0 0\ncpu0 1 2 3 4\n";
        assert_eq!(parse_cpu(text), Some((850, 1000)));
        assert_eq!(parse_cpu("cpu11 1 2 3 4"), Some((4, 10)));
        assert_eq!(parse_cpu("intr 1 2 3"), None);
    }

    #[test]
    fn meminfo_gives_total_and_available() {
        let text = "MemTotal:       16000000 kB\nMemFree:  1 kB\nMemAvailable:    4000000 kB\n";
        assert_eq!(parse_meminfo(text), Some((16000000, 4000000)));
    }

    #[test]
    fn a_process_name_may_hold_parentheses() {
        let stat = "42 (a) (b) S 1 2 3 4 5 6 7 8 9 10 30 12 0 0 20 0 1 0 100 1000 256 0";
        assert_eq!(parse_process(stat), Some(Stat { name: "a) (b", jiffies: 42, pages: 256, started: 100 }));
    }

    #[test]
    fn history_keeps_the_newest() {
        let mut history = History::default();
        for i in 0..HISTORY as u64 + 5 {
            history.push(&Reading { net_down: i, ..Default::default() });
        }
        assert_eq!((history.down.len(), history.down.front()), (HISTORY, Some(&5)));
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
