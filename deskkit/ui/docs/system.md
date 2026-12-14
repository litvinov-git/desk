# `deskkit/ui/src/system.rs`

What the machine reads, from `/proc` and `/sys` (and `statvfs`). Nothing of egui.

- `battery() -> Option<Battery { percent, plugged }>`: the machine's batteries averaged; peripherals' (scope `Device`)
  are left out, and `None` means there is none.
  `Battery::low` (15% or less on battery), `state` ("2 h left", "plugged in") and `says` ("82% · 2 h left") are how every
  screen words it.
- `Sampler::read() -> Reading`: processors (total and each, frequency, package temperature, load), memory and swap,
  disks (each `/dev` device once, the root first, no `/boot` or loop devices), disk and network rates (physical devices
  only), battery with watts and time left, every process that holds memory (with its pid and start time), task count and uptime. Loads and rates are
  differences to the call before, so the first are 0. Only the processor's temperature is read: asking a sleeping GPU or
  disk may wake it. One reading took under 3 ms on the development laptop.
- `Status { wifi, bluetooth, output, input, brightness }`: the links and levels `monitor` shows. A Bluetooth device is `Device { name, battery, kind }`; `DeviceKind::from_icon` reads BlueZ's `Icon`. Only the types: the
  application reads them (`hub/hub/src/status.rs`; `DeviceKind` is also the Bluetooth tool's kind), so the lock screen and the prompt do not carry D-Bus.
- `ProcessOrder` (`Cpu`, `Memory`) and `compare`.
- `split(&[(pid, start)], apart) -> Split { apart, libraries, own }`: each process's PSS, from `smaps_rollup`; `apart`,
  from `smaps`, the PSS of the shared libraries (files named `*.so*`) by library and of the rest by process, so the two
  add up with nothing counted twice. Only the user's own processes can be read. Libraries under 1 MB are one row
  together. Tens of milliseconds, well over a hundred with the libraries apart: a thread's work.
- `History::push(&reading)`: the last `HISTORY` (60) values of CPU and network, for graphs.
- `parse_cpu`, `parse_meminfo`, `parse_process`.
