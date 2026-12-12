# deskmem: what the desktop costs in memory

```
just mem                          the running desktop, against the 350 MiB target
just mem --save before            also keep a snapshot (target/deskmem/before.tsv)
just mem --compare before         the change since that snapshot
just mem -p hub-test -p 1234      only these processes (name or pid), for experiments
```

A name with a `/` is used as a file path, so a snapshot can be kept outside `target/`.

## Columns
- **ram**: PSS (`/proc/<pid>/smaps_rollup`): private pages plus this process's share of shared ones.
- **gpu**: graphics buffers in system RAM, from the `drm-resident-*` keys of `/proc/<pid>/fdinfo`. PSS does not
  include them. The compositor's figure leaves out shared buffers (its clients' windows), which are counted under
  the client.
- **vram**: the same for regions named `vram*` or `local*` (device memory). Not part of the total. On an APU, VRAM is
  carved out of system RAM, so read this column there too.

Shared memory buffers of CPU-drawing clients are mapped by the compositor too. The compositor's share of a measured
app's buffer is counted under the app; other clients' buffers are left out and shown in a note.

## Limits
- GPU figures depend on the driver. i915, xe and amdgpu report them (region names differ); a driver that reports
  nothing shows `?` and the total is marked as a lower bound. Tested only on i915.
- A driver that maps buffers as ordinary shared memory would have them counted in both columns.
- "Resident minus shared" for the compositor is approximate: a buffer of its own that it exported is left out.
- A process that is not dumpable (the lock, the grant prompt) cannot be read; it shows `?`.
- It is one instant. Compare runs in the same state: same windows, same page, after the same actions.
