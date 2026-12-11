# Benchmarks and framework comparison

mpdgrid exists in three versions with the same features, one per branch:

| Branch | UI toolkit |
| --- | --- |
| `main` | egui 0.38 (eframe, glow renderer) with FastFrame components |
| `qt` | Qt 6.12 Quick Controls (Fusion) through Qt Bridge (`qtbridge` 0.4) |
| `slint` | Slint 1.19 (femtovg renderer, `fluent-dark` widgets) |

Measured in December 2026 on one laptop (i5-10210U, Intel integrated graphics, AC power, `performance` governor, Linux) with
a silent test MPD. These are numbers for this app on this machine, not for the toolkits in general.

## Summary
| | egui | Qt | Slint |
| --- | --- | --- | --- |
| Window appears | **fastest** | slowest | middle |
| Memory | low | highest | low |
| Idle CPU, paused | very low (fixed since, see below) | very low | very low |
| First run with no thumbnails | **cheapest** | most CPU | middle |
| Large libraries (startup) | fine | fine | fine |
| Code | most lines | fewest lines | middle |
| Grid view | FastFrame | built in | written by hand |
| Adding new screens | more code | least code | groundwork first |

## Startup, memory and idle (all three)
In an off-screen `sway` session at 1920×1080, app zoom 1.2, 128 albums. Medians of 7 warm runs and 3 cold ones.

| | egui | Qt | Slint |
| --- | --- | --- | --- |
| Window appears | 109 ms | 277 ms | 173 ms |
| Covers drawn | 257 ms | 354 ms | 236 ms |
| CPU time, first 5 s | 176 ms | 404 ms | 213 ms |
| Busiest 100 ms of startup | 84% of a core | 113% | 108% |
| Private memory | 46 MB | 77 MB | 42 MB |
| PSS | 66 MB | 106 MB | 67 MB |
| RSS | 275 MB | 349 MB | 289 MB |
| GPU buffers | 38 MB | 82–122 MB | 57–123 MB |
| Threads | 15 | 14 | 11 |
| Idle CPU, stopped | 0.52% | 0.03% | 0.02% |
| Idle CPU, playing | 0.52% | 0.28% | 0.38% |
| Idle GPU, stopped | 1.4% | 0% | 0% |
| Idle GPU, playing | 1.4% | 0.8% | 0.9% |

egui's idle cost comes from `main` asking for a repaint on every 300 ms poll, even when nothing changed. It is a property of
this app's code, not of egui. **Fixed on `main` since these tables were made:** re-measured, stopped and paused are now
0.02% CPU and no GPU (from 0.47% and 1.4%); playing is unchanged, because the progress line moves.

### First run (empty cache directory)
The cache directory holds the thumbnails and also the GPU driver's shader cache.

| | egui | Qt | Slint |
| --- | --- | --- | --- |
| Window appears | 117 ms | 286 ms | 522 ms |
| Covers drawn | 293 ms | 353 ms | 832 ms |
| CPU time, first 8 s | 1.1 s | 2.6 s | 1.9 s |
| Busiest 100 ms | 393% | 483% | 434% |
| Private memory | 48 MB | 96 MB | 88 MB |

With only the thumbnails missing and the shader cache kept (5 runs), the window appears after 110 / 237 / **141** ms and
covers after 276 / 301 / 470 ms (egui / Qt / Slint). So Slint's slow first window is mostly shader compilation.

## Interaction (egui and Qt only)
On the real display (1920×1080 at 60 Hz, zoom 1.2). CPU time per action, busiest 100 ms, GPU time. Repeated actions, so
thumbnails are already made. **Slint has not been measured here.**

| Action | egui CPU / peak / GPU | Qt CPU / peak / GPU |
| --- | --- | --- |
| Search | 47 ms / 6% / 78 ms | 119 ms / 38% / 51 ms |
| Sort ×4 | 66 ms / 8% / 119 ms | 145 ms / 47% / 48 ms |
| Scroll (50 steps) | 257 ms / 12% / 428 ms | 383 ms / 25% / 321 ms |
| Open options | 58 ms / 10% / 121 ms | 18 ms / 11% / 9 ms |
| Play an album | 22 ms / 7% / 39 ms | 40 ms / 34% / 27 ms |
| Switch view | 26 ms / 5% / 46 ms | 101 ms / 86% / 40 ms |
| Move in the queue | 65 ms / 7% / 121 ms | 81 ms / 7% / 122 ms |

The first sort or scroll through albums with no thumbnail yet costs far more in both (peaks of 150–460%).

## Scalability

### Library size
Startup with synthetic libraries (one short track and one 600×600 cover per album), thumbnails already made, medians of 5.

| Albums | | egui | Qt | Slint |
| --- | --- | --- | --- | --- |
| 1,000 | window / covers | 110 / 237 ms | 245 / 346 ms | 167 / 259 ms |
| 1,000 | CPU, first 5 s | 192 ms | 354 ms | 207 ms |
| 1,000 | private memory | 50 MB | 79 MB | 43 MB |
| 5,000 | window / covers | 111 / 407 ms | 229 / 358 ms | 129 / 349 ms |
| 5,000 | CPU, first 5 s | 317 ms | 450 ms | 252 ms |
| 5,000 | private memory | 57 MB | 85 MB | 44 MB |

All three only create the rows or cells in view. Not measured: searching, sorting and scrolling at these sizes. What the
code does there:
- **egui** redraws only what is visible; search and sort rebuild a list of indices.
- **Qt** hands the whole album list to QML as JSON when the library loads, and each search or sort returns a new index list.
- **Slint** rebuilds the model of every row, with its strings, on each search, sort or column change. This is the first thing
  likely to show at large sizes.

### Memory while browsing
Worked out from the code, not measured. egui and Slint keep every cover they have shown in memory and never drop one: at
256 px that is about 0.2 MB per album, so scrolling through 5,000 albums would hold about 1 GB. Qt leaves this to its image
cache, which has a limit. Both could be fixed with a bounded cache.

## Complexity

| | egui | Qt | Slint |
| --- | --- | --- | --- |
| Lines (Rust + UI, with tests) | 2,688 | 2,073 | 2,225 |
| Without blanks and comments | 2,177 | 1,758 | 1,867 |
| UI written in | Rust | QML and JavaScript | `.slint` markup |
| State lives in | Rust | split between QML and Rust | Rust |
| Packages in `Cargo.lock` (all platforms) | 393 | 106 | 557 |
| Binary | 25 MB | 4 MB plus system Qt | 32 MB |
| Needs | Rust | Rust, C++ compiler, Qt 6.10+ | Rust 1.95+ |
| Licence of the toolkit | MIT or Apache-2.0 | LGPL-3.0, GPL or commercial | GPL-3.0, royalty-free with attribution, or paid |

The first Qt build took about 10 minutes; later Qt and Slint rebuilds take 10–20 seconds.

### What each one made easy or hard
- **egui:** everything is Rust and draws immediately, so behaviour is easy to follow. Layout, focus and widgets that look
  right are your own work (or FastFrame's), hence the most code.
- **Qt:** grid view, popups, shortcuts, controls and image loading come ready, hence the least code. The costs are two
  languages, JSON between them, a C++ toolchain, a young Rust binding (QML only) and the most memory.
- **Slint:** typed properties and callbacks, no JavaScript, easy to test off-screen. It has no grid view (the grid is a list
  of rows cut to the column count) and no zoom (done through the window's scale factor), and elements created under `if`
  cannot be reached from outside, so scrolling and focus go through counters.

## Feature scalability
How well each version would take the work in `ROADMAP.md`. This is judgement from reading the three codebases; none of these
features has been built.

### Where each codebase starts
| | egui (`main`) | Qt (`qt`) | Slint (`slint`) |
| --- | --- | --- | --- |
| UI code | one file per page in `src/pages/` | one `Main.qml` (815 lines) | one `main.slint` (439 lines) |
| State and keys | `app.rs` (383) plus each page's own | `Main.qml`, with data in `app.rs` (320) | all in `app.rs` (779) |
| Pages assumed | two | two | two |

All three are built around exactly two pages (albums and now playing), so a third one, such as playlists, means reworking
focus, view and Tab in any of them. The single large files in `qt` and `slint` come from how they were ported, not from the
toolkits: both can be split into more modules and components, and `slint` in particular should be before it grows much.

### By roadmap item
| Feature | egui | Qt | Slint |
| --- | --- | --- | --- |
| **Fonts and cosmetics** | Sizes and some shapes are set and drawn by hand | Easiest: styled controls and one place per component | Easy in markup, but fewer ready-made controls to adjust |
| **MPRIS / media keys** | A FastFrame crate for it exists (`fastframe-now-playing`) | Needs a Rust MPRIS crate | Needs a Rust MPRIS crate |
| **Playlists page** (grid, list, rename, delete, reorder) | A new page module; the grid and lists can be reused | Most is ready made: grid, list, dialogs, menus | Most work: the grid is hand-built and would first have to become a component |
| **Live library refresh** (MPD `idle`) | Backend only, same in all three | Backend only | Backend only |
| **More backends** | `mpd` types reach the pages and have to be removed first | QML only sees plain data, so the UI barely changes | `.slint` only sees its own structs, so the markup barely changes; `app.rs` does |
| **Android** | Possible, with touch behaviour and platform work left to you | Supported by Qt; building Rust with Qt Bridge for it is untried here | Supported by Slint; untried here |

MPRIS, live refresh and backends are mostly Rust work behind the UI, so the toolkit matters little for them. It matters for
new screens.

### In short
- **Qt** should be the cheapest to add screens to, because the widgets already exist and behave as expected. The risks are
  outside your code: a young binding that reaches only QML, and a build that needs a C++ toolchain and a matching Qt.
- **egui** grows predictably: one language, and pages already separated. Each new screen costs the most code, since layout,
  focus and keyboard behaviour are yours (or FastFrame's, which ties you to its releases).
- **Slint** needs the most groundwork first (splitting `app.rs`, making the grid reusable, generalising focus). After that,
  simple screens are cheap, but anything the widget set lacks has to be built from basic elements.

For a roadmap that is mostly new screens, Qt has the edge if its memory use is acceptable. If staying in Rust alone matters
more, egui is the safer base today, and Slint is worth it mainly for its low memory and idle use.

## Limits of these numbers
- One machine, one session each; small differences are noise.
- The off-screen compositor is not a real desktop. The two real-display tables and the off-screen ones should not be mixed.
- The Slint version has not been used much on a real desktop yet, and its scrolling there is unmeasured.
