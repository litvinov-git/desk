# Docs and specs for mpdgrid: what exists, what fits, what to change

Written 2026-12-10 against commit `778e7e5`. A proposal only: nothing in the repo was changed apart from adding this file.

## The short version

1. Your **structure is already good**, better than most solo projects: a spec of intent (`UI.md`), a map of the code (`docs/`), agent
   instructions (`CLAUDE.md`), a roadmap, a public README. The weakness is that **nothing checks any of it**.
2. The cost to cut is **duplication**: the same behaviour is written in several places, and prose that retells code must be
   rewritten whenever the code moves.
3. Do **not** adopt a big spec-driven framework. Take its one good idea (a short change proposal before a big feature).
4. The best return is: **one `just check` command**, **module docs in the code instead of `docs/`**, and **turning some of
   `UI.md` into tests**.

## 1. What you have today

| File | Lines | Role | Kind of truth | Checked by |
| --- | --- | --- | --- | --- |
| `UI.md` | 303 | what the interface should be | intent | your eyes |
| `CLAUDE.md` | 132 | agent instructions, build, architecture, gotchas, history | mixed | nothing |
| `docs/*.md` | about 460 | one page per source file | description of code | nothing |
| `docs/architecture.html` | 17 KB | hand-drawn diagram | description of code | nothing |
| `ROADMAP.md` | 64 | what comes next | plan | you |
| `README.md` | 62 | public face | description of behaviour | nothing |
| `BENCHMARKS.md` | 171 | egui / Qt / Slint comparison | a dated record | n/a |
| `//!` and `///` in `src/` | | the same descriptions again, shorter | description of code | the compiler (presence not enforced) |

### What I measured
- **Names are in sync.** I ran a throwaway script that looks up the backticked identifiers in the Markdown in `src/` and
  `Cargo.toml`. The misses were key letters, library or planned names, and removed config keys mentioned on purpose. I found no
  renamed or deleted function still being referenced.
- **Meaning drifts where names do not.** `src/playbar.rs:2` says a click on the song name "opens / closes the Now playing page".
  `UI.md` section 7 and `docs/playbar.md` say it switches the focus. No name check can catch this kind of error.
- **Doc changes are wide.** 12 of 43 commits touched five or more Markdown files.
- **The "`///` on every item" rule is not met**: clippy's `missing_docs_in_private_items` reports 90 gaps (61 fields, 27
  variants, 2 modules). The rule is only a sentence, so nothing enforces it.
- **rustdoc builds** with `--document-private-items` and no warnings showed up, so generated code docs are available today for free.
- No CI, no git hooks, no `justfile`.

Caveat: the whole history is two days old, so this shows how the repo is being built, not how it ages.

### Where one fact lives more than once
| Fact | Written in |
| --- | --- |
| The key bindings | `UI.md` §13, `README.md`, `CLAUDE.md`, `docs/config.md`, `config.rs` (defaults and template), the `?` pane |
| Focus / view model | `UI.md` §3-4, `CLAUDE.md`, `docs/view.md`, `docs/app.md`, `docs/input.md` |
| Config options | the commented default config, `docs/config.md`, `UI.md` §14, `README.md` |
| What a module is for | `//!` in the file, `docs/<file>.md`, `CLAUDE.md` architecture, the diagram |

## 2. The classic practices

| Practice | Idea | For you |
| --- | --- | --- |
| **Docs as code** | docs in the repo, reviewed and checked like code | You do the first half. Add the checks. |
| **Doc comments** (rustdoc, Javadoc) | describe code next to the code | **Yes.** The native answer to `docs/`. |
| **Diátaxis** | keep tutorial, how-to, reference and explanation apart | Useful as a test: "which kind is this page?" Not worth a restructure. |
| **ADR** (Architecture Decision Record) | one short numbered note per decision: context, choice, consequences | **Yes, lightly.** Your "Decisions and gotchas" section is this already. |
| **RFC / design doc** | write the proposal, agree, then build | **Yes, for big features** (playlists, second backend). |
| **C4 model / arc42** | standard levels of architecture diagrams and chapters | Too big. One component diagram is enough here. |
| **SRS / requirements** (IEEE style) | numbered "the system shall" statements | Borrow only the numbering, so tests can cite a rule. |
| **EARS** | "When X, the system shall Y" sentences | A nice style for behaviour rules in `UI.md`. |
| **BDD / Gherkin** (cucumber-rs) | specs written as Given/When/Then that run as tests | Not worth the glue code; plain Rust tests with good names do it. |
| **Doctests / executable specs** | examples in docs that must compile and pass | Limited: this is a binary crate, and doctests run only for libraries. |
| **Traceability** (e.g. OpenFastTrace) | tools linking requirement IDs to code and tests | Overkill; a `// UI 7.2` comment and `grep` is enough. |
| **Changelog** (Keep a Changelog, git-cliff) | what changed per release | Skip until you publish releases. |

## 3. Automatic and semi-automatic workflows

### 3.1 Generated from code (cannot drift)
| Tool | Produces |
| --- | --- |
| `cargo doc --document-private-items` | browsable API and module docs from `//!` and `///` |
| `#![doc = include_str!("../x.md")]` | a Markdown file shown as a module's rustdoc |
| `cargo-modules` | module tree and dependency graph (text or Graphviz; `dot` is installed) |
| `cargo-depgraph`, `cargo tree` | crate dependency graph |
| a small test of your own | the key table or default config printed from `Keys`, compared with the Markdown |
| `egui_kittest` snapshots | screenshots rendered by a test, usable in the README |

Generation is good for **structure and tables**. It cannot say *why*.

### 3.2 Checked automatically (humans write, a machine verifies)
| Check | Tool |
| --- | --- |
| missing doc comments | `missing_docs_in_private_items` (clippy) |
| broken links between docs and rustdoc | `rustdoc::broken_intra_doc_links`, `lychee` for Markdown |
| typos | `typos` |
| Markdown consistency | `markdownlint-cli2` |
| prose style, banned words, terms ("Invert", not "flip") | `Vale` |
| names in docs that no longer exist | a 15-line script, or tools such as `repowise doc-drift` (young, evaluate first) |
| UI behaviour | `egui_kittest` tests (0.38.0 exists, matching your egui) |
| output unchanged | `insta` snapshot tests (text), kittest (images) |

### 3.3 Triggered (so you do not have to remember)
| Trigger | Tool | Use |
| --- | --- | --- |
| on demand | `just` (installed) | `just check` = fmt, clippy, test, doc checks |
| before commit / push | a git hook in `.githooks/`, or `lefthook` | run `just check` |
| during an agent session | **Claude Code hooks** | after edits or on Stop, run a script: "`src/x.rs` changed, did you check its docs?" |
| per path | **`.claude/rules/*.md`** with `paths:` | UI rules load only when `src/pages/**` is touched |
| on push | GitHub Actions | the same `just check` on a clean machine |

A hook is deterministic; a line in `CLAUDE.md` is only advice.

### 3.4 AI-assisted
- **A doc review before commit**: ask the agent to compare the diff with `UI.md` and the docs and list contradictions. This is
  the only practical way to catch the `playbar.rs` kind of drift. Make it a project skill (`.claude/skills/check-docs/`).
- **LLM drift checkers in CI** (docs-drive, docdrift and similar): mostly new hobby projects. Your own skill does the job.
- **Generated wikis** (DeepWiki and the like): good for understanding a stranger's repo, not a source of truth for yours.

### 3.5 Spec-driven development (SDD) frameworks
The spec is written first and the agent builds from it.

| Tool | Shape | Verdict for mpdgrid |
| --- | --- | --- |
| **GitHub Spec Kit** | CLI and prompts: constitution, spec, plan, tasks, implement | Popular and agent-neutral, but heavy: several files per feature for a 3,600-line app. |
| **OpenSpec** | lighter: living specs plus a folder per change, merged when done | **Closest to your habits.** Copy the idea; install only if you want the commands. |
| **Kiro** (AWS) | an IDE and agent with requirements, design and tasks files built in | Means changing your tool. No. |
| **BMad and similar** | many agent roles imitating a team | No. |
| **Tessl** | began as spec-as-source, since repositioned (reports disagree) | Not something to build on now. |
| Plain **plan mode** in Claude Code | propose, approve, build | Already enough for small changes. |

SDD's known risks: long generated specs nobody reads, and specs that rot after the feature ships. Your `UI.md` already avoids
the second by being a **living** spec. Keep that.

### 3.6 Doc sites and diagrams
| Option | Note |
| --- | --- |
| **mdBook** | the Rust standard; worth it only if outsiders should browse the docs |
| MkDocs Material, Docusaurus, Starlight, Sphinx | for larger public docs. Not needed. |
| **Mermaid** | diagrams as text, rendered by GitHub. **Recommended** instead of the hand-drawn HTML. |
| D2, Graphviz, PlantUML | prettier or more powerful, but need a render step |
| Excalidraw, draw.io | hand-drawn sketches; same upkeep problem as now |

GitHub shows `docs/architecture.html` as source, not as a page, and it needs hand-placed coordinates for every change.

## 4. What fits your habits, and what to change

### Keep
- **`UI.md` as "what must be true on screen"**, separate from how the code does it. This is the best document in the repo.
- "If code and spec disagree, one of them is a bug."
- Propose, then do. Verify by looking. Say what was not checked.
- Recording gotchas with their cause (the Vulkan one, `TCP_NODELAY`).

### Change
| Habit | Instead | Why |
| --- | --- | --- |
| A `docs/` page mirroring every source file | `//!` and `///` in the file; keep Markdown only for what spans files | The mirror is the largest upkeep and the least information. Agents read the source anyway. |
| Behaviour retold in `CLAUDE.md`, `docs/`, `README.md` | **one owner per fact**, others link | Fewer places to forget. |
| `CLAUDE.md` as manual + architecture + history | rules and commands only, about 60 lines, with pointers | It is loaded into every session; long files get followed less. |
| A "bring the docs up to date" sweep after a batch | docs and tests in the same commit as the change | The sweep is where errors like `playbar.rs` survive. |
| Verifying every UI rule by screenshot | tests for the measurable rules, eyes for taste | Frees your attention for what only you can judge. |
| Rules stated in prose ("clippy at zero", "run fmt") | a command and a hook | Enforced, not remembered. |

### Proposed layout
```
README.md              what it is, install, keys (public)
CLAUDE.md              short: commands, hard rules, where things are
UI.md                  the behaviour spec, rules numbered
ROADMAP.md             what next
docs/architecture.md   one Mermaid diagram, boundaries, data flow
docs/decisions.md      ADR-lite: decision, why, date (glow, folders as albums, one highlight)
docs/testing.md        Hyprland recipes, MPD safety, screenshots
docs/changes/          proposals for big features, deleted once shipped
BENCHMARKS.md          unchanged
src/**                 module docs live here
```
Before deleting `docs/<file>.md`, move the **why** and the gotchas into the code. Only the retelling goes.

### Which file owns what
| Question | Owner |
| --- | --- |
| What should the user see and press? | `UI.md` |
| Why is it built this way? | `docs/decisions.md`, or a comment at the spot |
| What does this file do? | its `//!` |
| How do the parts connect? | `docs/architecture.md` |
| What must an agent never do? | `CLAUDE.md` |

## 5. A feature workflow (try it on playlists)

1. **Roadmap line**: one sentence.
2. **Proposal** `docs/changes/playlists.md`, one or two screens: goal, what changes in `UI.md` (written as the new rules),
   open questions (a third page or a mode?), what is out of scope, how to check it.
3. **You edit and approve.** This is the cheap moment to change your mind.
4. **Build in slices**, each with its tests and its doc changes.
5. **Look at it**; adjust. Visual iteration stays as free as now: change the code, then fold the result into `UI.md` before the commit.
6. **Merge** the rules into `UI.md`, put any lasting decision in `decisions.md`, delete the proposal. Git keeps it.

Small fixes skip all this: change, test, update the one owner.

## 6. Turning `UI.md` into tests

Good candidates, because they are measurable:

| `UI.md` rule | Test idea |
| --- | --- |
| §2 page margin 15 pt, facing gaps equal | assert on panel rects at several window sizes and scales |
| §3 panel no wider than its cover | already partly done (`the_panel_fits_its_cover`) |
| §4 Esc closes, then drops the highlight | send keys, check state |
| §5 covers stretch, no gap at the right | column math for many widths |
| §8 two Escapes for search | already tested |
| §13 keys table | compare with `Keys::default()` |

Two levels: **plain unit tests** on layout and routing (cheap, do these first), then **`egui_kittest`** for the whole UI:
headless, finds widgets through AccessKit, can compare images. Costs: a dev-dependency (image snapshots also need `wgpu`),
hand-painted items need accessible names before a test can find them, and a fake `Source` is needed so tests never touch your
real MPD. That fake is also a first proof of the backend boundary on your roadmap. I have not tried kittest in this repo.

## 7. A starting `justfile` (a sketch, not added to the repo)

```make
# cargo is capped so the machine stays usable
cargo := "nice -n 19 cargo"

check:
    cargo fmt --check
    {{cargo}} clippy --release -j 3 -- -D warnings
    {{cargo}} test --release -j 3
    RUSTDOCFLAGS="-D warnings" {{cargo}} doc --release --no-deps --document-private-items -j 3

docs:
    {{cargo}} doc --release --no-deps --document-private-items -j 3 --open
```
Add `typos` and `lychee --offline '**/*.md'` once installed.

## 8. Order of adoption

| Step | Work | Effort | Payoff |
| --- | --- | --- | --- |
| 1 | fix the `playbar.rs` line; add `justfile` and a pre-commit hook | under an hour | rules enforce themselves |
| 2 | `check-docs` skill: diff against `UI.md` and docs | under an hour | catches meaning drift |
| 3 | trim `CLAUDE.md`; add `decisions.md` and `testing.md` | 1-2 hours | shorter sessions, clearer owners |
| 4 | fold `docs/<file>.md` into module docs; Mermaid diagram | a few hours | about 400 fewer lines to maintain |
| 5 | try the proposal workflow on playlists | with the feature | learn if it suits you |
| 6 | layout tests, then a fake `Source` and kittest | a day or more | the spec starts checking itself |

If you only do two: **1 and 4**.

## 9. Not worth it here
A docs website, a full SDD framework, Gherkin, C4/arc42, traceability tools, and paid doc platforms. All solve problems of
teams or large public APIs.

## Sources
Web results consulted for the current state of tools. Several are blogs or very new projects, so check before adopting.
- [Spec-driven development (Wikipedia)](https://en.wikipedia.org/wiki/Spec-driven_development)
- [SDD tool comparison (RSMuthu)](https://github.com/RSMuthu/SDD-comparison)
- [Spec-driven development tools compared (Stuart Leo)](https://stuartleo.com/articles/spec-driven-development-tools-compared)
- [7 SDD tools (Security Boulevard)](https://securityboulevard.com/2026/06/7-spec-driven-development-tools-spec-kit-kiro-openspec-tessl-more/)
- [Documentation drift tools (Repowise, a vendor)](https://repowise.dev/blog/comparisons/best-documentation-drift-detection-tools)
- [egui_kittest docs](https://docs.rs/egui_kittest)
- [Claude Code hooks](https://code.claude.com/docs/en/hooks)

The rest (classic practices, rustdoc and diagram tools) is from general knowledge, not looked up.
