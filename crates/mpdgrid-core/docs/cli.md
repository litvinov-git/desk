# `crates/core/src/cli.rs`

The command line: `mpdgrid [CONFIG]`, `--help`/`-h`, `--version`/`-V`.

- `parse(args) -> Result<Cli, String>` where `Cli` is `Run { config: Option<PathBuf> }`, `Help` or `Version`.
- `--` ends the flags; an unknown `-x` flag and a second positional argument are errors.
- `USAGE` is the `--help` text.
- Unit tests: `parses` and `rejects`.

Why it exists: before it, `mpdgrid --help` treated `--help` as a config path and created a file of that name.
