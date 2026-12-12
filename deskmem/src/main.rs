//! `deskmem`: the memory of the desktop's processes, RAM and graphics buffers, with snapshots to compare.
//! What the columns mean and where they are approximate is in `deskmem/README.md`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

/// The desktop's processes, by executable name. The compositor comes first: the rest are its clients.
const DESKTOP: [&str; 6] = ["compositor", "hub", "mpdgrid", "desk-screenshot", "desk-lock", "desk-prompt"];
/// Used by the desktop but not part of it: shown, not counted against the target.
const EXTRA: [&str; 1] = ["mpd"];
const TARGET_KIB: u64 = 350 * 1024;
const USAGE: &str = "usage: deskmem [-p NAME|PID]... [--save NAME] [--compare NAME]";

/// One measured process. `None` is a figure that could not be read, never zero.
#[derive(Clone, Debug, Default, PartialEq)]
struct Row {
    name: String,
    pid: u32,
    ram: Option<u64>,
    gpu: Option<u64>,
    vram: Option<u64>,
    counted: bool,
}

/// The graphics memory of one DRM client, in KiB.
#[derive(Debug, Default, PartialEq)]
struct Drm {
    client: String,
    system: u64,
    system_shared: u64,
    device: u64,
    /// The driver reported at least one memory key.
    reported: bool,
}

/// A size as fdinfo writes it (`12 KiB`, `32 MiB`, or bytes), in KiB.
fn kib(value: &str) -> Option<u64> {
    let mut words = value.split_whitespace();
    let number: u64 = words.next()?.parse().ok()?;
    match words.next() {
        None => Some(number / 1024),
        Some("KiB") => Some(number),
        Some("MiB") => Some(number * 1024),
        Some("GiB") => Some(number * 1024 * 1024),
        Some(_) => None,
    }
}

/// Parses one fdinfo file; `None` if it is not a DRM one.
fn parse_fdinfo(text: &str) -> Option<Drm> {
    let fields: HashMap<&str, &str> =
        text.lines().filter_map(|l| l.split_once(':')).map(|(k, v)| (k, v.trim())).collect();
    fields.get("drm-driver")?;
    let mut drm = Drm {
        client: format!("{} {}", fields.get("drm-pdev").unwrap_or(&""), fields.get("drm-client-id").unwrap_or(&"")),
        ..Drm::default()
    };
    // `drm-resident-*` is the standard key; `drm-memory-*` is the older amdgpu one.
    let prefix = if fields.keys().any(|k| k.starts_with("drm-resident-")) { "drm-resident-" } else { "drm-memory-" };
    for (key, value) in &fields {
        if let (Some(region), Some(size)) = (key.strip_prefix(prefix), kib(value)) {
            drm.reported = true;
            if region.starts_with("vram") || region.starts_with("local") {
                drm.device += size;
            } else {
                drm.system += size;
                drm.system_shared +=
                    fields.get(format!("drm-shared-{region}").as_str()).and_then(|v| kib(v)).unwrap_or(0);
            }
        }
    }
    Some(drm)
}

/// PSS in KiB of each shared-memory file a process maps (`memfd`, `/dev/shm`), by device and inode.
fn parse_shm(smaps: &str) -> HashMap<String, u64> {
    let mut pools = HashMap::new();
    let mut current = None;
    for line in smaps.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        if words.first().is_some_and(|w| !w.ends_with(':')) {
            // A mapping's header: range, permissions, offset, device, inode, path.
            let shm = words.len() >= 6
                && words[1].ends_with('s')
                && (words[5].starts_with("/memfd:") || words[5].starts_with("/dev/shm/"));
            current = shm.then(|| format!("{} {}", words[3], words[4]));
        } else if words.first() == Some(&"Pss:")
            && let (Some(key), Some(Ok(size))) = (&current, words.get(1).map(|w| w.parse::<u64>()))
        {
            *pools.entry(key.clone()).or_insert(0) += size;
        }
    }
    pools
}

fn read(pid: u32, file: &str) -> Option<String> {
    fs::read_to_string(format!("/proc/{pid}/{file}")).ok()
}

/// The executable's name; the `comm` name where the executable cannot be read.
fn process_name(pid: u32) -> Option<String> {
    let exe = fs::read_link(format!("/proc/{pid}/exe")).ok();
    match exe.as_ref().and_then(|p| p.file_name()) {
        Some(name) => Some(name.to_string_lossy().trim_end_matches(" (deleted)").to_string()),
        None => read(pid, "comm").map(|c| c.trim().to_string()),
    }
}

/// Graphics memory of `pid` as (system, device). `seen` holds the DRM clients already counted, since one client
/// can be open on several descriptors.
fn gpu(pid: u32, compositor: bool, seen: &mut HashSet<String>) -> (Option<u64>, Option<u64>) {
    let Ok(entries) = fs::read_dir(format!("/proc/{pid}/fdinfo")) else { return (None, None) };
    let (mut system, mut device, mut silent) = (0, 0, false);
    for entry in entries.flatten() {
        let Some(drm) = fs::read_to_string(entry.path()).ok().as_deref().and_then(parse_fdinfo) else { continue };
        if !seen.insert(drm.client.clone()) {
            continue;
        }
        silent |= !drm.reported;
        system += if compositor { drm.system.saturating_sub(drm.system_shared) } else { drm.system };
        device += drm.device;
    }
    if silent { (None, None) } else { (Some(system), Some(device)) }
}

/// Measures the processes. Also returns the KiB of other clients' buffers left out of the compositor's figure.
fn measure(targets: &[(u32, String, bool)]) -> (Vec<Row>, u64) {
    let mut seen = HashSet::new();
    let mut rows = Vec::new();
    for (pid, name, counted) in targets {
        let ram = read(*pid, "smaps_rollup").and_then(|text| {
            text.lines().find_map(|l| l.strip_prefix("Pss:")).and_then(|v| v.split_whitespace().next()?.parse().ok())
        });
        let (system, device) = gpu(*pid, name == DESKTOP[0], &mut seen);
        rows.push(Row { name: name.clone(), pid: *pid, ram, gpu: system, vram: device, counted: *counted });
    }

    let pools: Vec<HashMap<String, u64>> =
        rows.iter().map(|r| read(r.pid, "smaps").map(|s| parse_shm(&s)).unwrap_or_default()).collect();
    let mut others = 0;
    if let Some(comp) = rows.iter().position(|r| r.name == DESKTOP[0]) {
        for (key, &size) in &pools[comp] {
            let owner = (0..rows.len()).find(|&i| i != comp && pools[i].contains_key(key));
            if let Some(ram) = rows[comp].ram.as_mut() {
                *ram = ram.saturating_sub(size);
            }
            match owner.and_then(|i| rows[i].ram.as_mut()) {
                Some(ram) => *ram += size,
                None => others += size,
            }
        }
    }
    (rows, others)
}

/// All processes as (pid, name).
fn processes() -> Vec<(u32, String)> {
    let Ok(entries) = fs::read_dir("/proc") else { return Vec::new() };
    let mut all: Vec<(u32, String)> = entries
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.parse().ok())
        .filter_map(|pid| Some((pid, process_name(pid)?)))
        .collect();
    all.sort();
    all
}

/// The processes to measure: the desktop's, or only those asked for.
fn targets(asked: &[String]) -> Result<Vec<(u32, String, bool)>, String> {
    let all = processes();
    let mut found = Vec::new();
    if asked.is_empty() {
        for (names, counted) in [(&DESKTOP[..], true), (&EXTRA[..], false)] {
            for wanted in names {
                found.extend(all.iter().filter(|p| p.1 == *wanted).map(|p| (p.0, p.1.clone(), counted)));
            }
        }
    } else {
        for wanted in asked {
            let pid = wanted.parse::<u32>().ok();
            let before = found.len();
            found.extend(
                all.iter().filter(|p| pid.map_or(p.1 == *wanted, |pid| p.0 == pid)).map(|p| (p.0, p.1.clone(), true)),
            );
            if found.len() == before {
                return Err(format!("no process '{wanted}'"));
            }
        }
        // The compositor first, whatever the order asked.
        found.sort_by_key(|t| t.1 != DESKTOP[0]);
    }
    Ok(found)
}

fn mib(kib: Option<u64>) -> String {
    kib.map_or_else(|| "?".into(), |k| format!("{:.1}", k as f64 / 1024.0))
}

/// The counted rows' RAM plus graphics memory, and whether every figure in it could be read.
fn total(rows: &[Row]) -> (u64, bool) {
    rows.iter().filter(|r| r.counted).fold((0, true), |(sum, whole), r| {
        (sum + r.ram.unwrap_or(0) + r.gpu.unwrap_or(0), whole && r.ram.is_some() && r.gpu.is_some())
    })
}

fn report(rows: &[Row], others: u64, against_target: bool) {
    println!("{:<18}{:>8}{:>9}{:>9}{:>9}{:>9}   MiB", "process", "pid", "ram", "gpu", "total", "vram");
    let line = |r: &Row| {
        let sum = r.ram.zip(r.gpu).map(|(a, b)| a + b);
        let (ram, gpu, vram) = (mib(r.ram), mib(r.gpu), mib(r.vram));
        println!("{:<18}{:>8}{ram:>9}{gpu:>9}{:>9}{vram:>9}", r.name, r.pid, mib(sum));
    };
    rows.iter().filter(|r| r.counted).for_each(line);
    let (sum, whole) = total(rows);
    let bound = if whole { "" } else { "at least " };
    println!("total: {bound}{} MiB", mib(Some(sum)));
    if against_target {
        let over = sum as i64 - TARGET_KIB as i64;
        let side = if over > 0 { "over" } else { "under" };
        println!("target {} MiB: {} MiB {side}", TARGET_KIB / 1024, mib(Some(over.unsigned_abs())));
    }
    if rows.iter().any(|r| !r.counted) {
        println!("\nnot counted:");
        rows.iter().filter(|r| !r.counted).for_each(line);
    }
    if others > 0 {
        println!("\nleft out of the compositor: {} MiB of other clients' shared buffers", mib(Some(others)));
    }
}

fn encode(rows: &[Row]) -> String {
    let cell = |v: Option<u64>| v.map_or_else(|| "?".into(), |v| v.to_string());
    rows.iter()
        .map(|r| {
            let (ram, gpu, vram) = (cell(r.ram), cell(r.gpu), cell(r.vram));
            format!("{}\t{}\t{ram}\t{gpu}\t{vram}\t{}\n", r.name, r.pid, u8::from(r.counted))
        })
        .collect()
}

fn decode(text: &str) -> Option<Vec<Row>> {
    text.lines()
        .map(|line| {
            let f: Vec<&str> = line.split('\t').collect();
            let [name, pid, ram, gpu, vram, counted] = f[..] else { return None };
            Some(Row {
                name: name.into(),
                pid: pid.parse().ok()?,
                ram: ram.parse().ok(),
                gpu: gpu.parse().ok(),
                vram: vram.parse().ok(),
                counted: counted == "1",
            })
        })
        .collect()
}

/// Prints the change of the counted processes, summed by name, so restarts and extra instances line up.
fn compare(before: &[Row], after: &[Row]) {
    let mut names: BTreeMap<&str, [u64; 2]> = BTreeMap::new();
    for (side, rows) in [before, after].into_iter().enumerate() {
        for r in rows.iter().filter(|r| r.counted) {
            names.entry(&r.name).or_default()[side] += r.ram.unwrap_or(0) + r.gpu.unwrap_or(0);
        }
    }
    let change = |a: u64, b: u64| format!("{:+.1}", (b as f64 - a as f64) / 1024.0);
    println!("\n{:<18}{:>9}{:>9}{:>9}   MiB", "compared", "before", "now", "change");
    for (name, [a, b]) in &names {
        println!("{name:<18}{:>9}{:>9}{:>9}", mib(Some(*a)), mib(Some(*b)), change(*a, *b));
    }
    let ((a, whole_a), (b, whole_b)) = (total(before), total(after));
    println!("{:<18}{:>9}{:>9}{:>9}", "total", mib(Some(a)), mib(Some(b)), change(a, b));
    if !(whole_a && whole_b) {
        println!("some figures could not be read (counted as zero here)");
    }
}

fn snapshot_path(name: &str) -> PathBuf {
    if name.contains('/') { name.into() } else { format!("target/deskmem/{name}.tsv").into() }
}

fn run() -> Result<(), String> {
    let (mut asked, mut save, mut against) = (Vec::new(), None, None);
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or_else(|| USAGE.to_string());
        match arg.as_str() {
            "-p" => asked.push(value()?),
            "--save" => save = Some(snapshot_path(&value()?)),
            "--compare" => against = Some(snapshot_path(&value()?)),
            _ => return Err(USAGE.into()),
        }
    }
    // Read the earlier snapshot first: `--save` may write to the same file.
    let before = match against {
        Some(path) => {
            let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            Some(decode(&text).ok_or_else(|| format!("{}: not a snapshot", path.display()))?)
        }
        None => None,
    };
    let targets = targets(&asked)?;
    if targets.is_empty() {
        return Err("no desktop process is running".into());
    }
    let (rows, others) = measure(&targets);
    report(&rows, others, asked.is_empty());
    if let Some(before) = before {
        compare(&before, &rows);
    }
    if let Some(path) = save {
        let write = || -> std::io::Result<()> {
            if let Some(dir) = path.parent() {
                fs::create_dir_all(dir)?;
            }
            fs::write(&path, encode(&rows))
        };
        write().map_err(|e| format!("{}: {e}", path.display()))?;
        println!("\nsaved to {}", path.display());
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("deskmem: {message}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_have_units() {
        assert_eq!(kib("2048"), Some(2));
        assert_eq!(kib("5 KiB"), Some(5));
        assert_eq!(kib("32 MiB"), Some(32 * 1024));
        assert_eq!(kib("5 pages"), None);
    }

    #[test]
    fn i915_fdinfo() {
        let drm = parse_fdinfo(
            "drm-driver:\ti915\ndrm-client-id:\t14\ndrm-total-system0:\t400 KiB\ndrm-resident-system0:\t300 KiB\n\
             drm-shared-system0:\t1 MiB\ndrm-resident-stolen-system0:\t0\n",
        )
        .unwrap();
        assert_eq!((drm.system, drm.system_shared, drm.device, drm.reported), (300, 1024, 0, true));
    }

    #[test]
    fn older_amdgpu_fdinfo_and_silent_drivers() {
        let drm = parse_fdinfo("drm-driver: amdgpu\ndrm-memory-vram: 10 KiB\ndrm-memory-gtt: 4 KiB\n").unwrap();
        assert_eq!((drm.system, drm.device), (4, 10));
        assert!(!parse_fdinfo("drm-driver: other\n").unwrap().reported);
        assert_eq!(parse_fdinfo("pos: 0\n"), None);
    }

    #[test]
    fn only_shared_memory_files_are_pools() {
        let smaps = "a-b rw-s 0 00:01 7 /memfd:pool (deleted)\nPss: 8 kB\nVmFlags: rd\n\
                     c-d r--p 0 00:01 8 /memfd:table (deleted)\nPss: 4 kB\ne-f rw-p 0 00:00 0\nPss: 2 kB\n";
        assert_eq!(parse_shm(smaps), HashMap::from([("00:01 7".to_string(), 8)]));
    }

    #[test]
    fn snapshots_keep_unknown_figures() {
        let rows = vec![Row { name: "desk-lock".into(), pid: 3, ram: Some(5), counted: true, ..Row::default() }];
        assert_eq!(decode(&encode(&rows)), Some(rows.clone()));
        assert_eq!(total(&rows), (5, false));
    }
}
