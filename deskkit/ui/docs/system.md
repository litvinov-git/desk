# `deskkit/ui/src/system.rs`

What the machine reads, from `/proc` and `/sys` (and `statvfs`). Nothing of egui.

- `battery() -> Option<Battery { percent, plugged }>`: the machine's batteries averaged; peripherals' (scope `Device`)
  are left out, and `None` means there is none.
- `Sampler::read() -> Reading`: processors (total and each, frequency, package temperature, load), memory and swap,
  disks (each `/dev` device once, the root first, no `/boot` or loop devices), disk and network rates (physical devices
  only), battery with watts and time left, the 16 busiest processes, task count and uptime. Loads and rates are
  differences to the call before, so the first are 0. Only the processor's temperature is read: asking a sleeping GPU or
  disk may wake it. One reading took under 3 ms on the development laptop.
- `Status { wifi, bluetooth, output, input, brightness }`: the links and levels `monitor` shows. A Bluetooth device is `Device { name, battery, kind }`; `DeviceKind::from_icon` reads BlueZ's `Icon`. Only the types: the
  application reads them (`hub/hub/src/status.rs`), so the lock screen and the prompt do not carry D-Bus.
- `ProcessOrder` (`Cpu`, `Memory`) and `compare`. `Reading::processes` holds the first 16 by each, so either can be
  listed without reading again.
- `History::push(&reading)`: the last `HISTORY` (60) values of CPU and network, for graphs.
- `parse_cpu`, `parse_meminfo`, `parse_process`, `human` (`5.1 GB`, `640 MB`, `38 KB`).
