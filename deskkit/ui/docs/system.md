# `deskkit/ui/src/system.rs`

What the machine reads, from `/proc` and `/sys`. Nothing of egui.

- `battery() -> Option<Battery { percent, plugged }>`: the machine's batteries averaged; peripherals' (scope `Device`)
  are left out, and `None` means there is none.
- `Sampler::read() -> Reading { cpu, ram_used, ram_total, battery }`: CPU is the busy share since the last call, so the
  first is 0.
- `parse_cpu`, `parse_meminfo`, `human` (`5.1 GB`, `640 MB`).
