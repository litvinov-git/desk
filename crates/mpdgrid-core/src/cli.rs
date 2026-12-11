//! Command line: `mpdgrid [CONFIG]`, `--help`, `--version`. Anything else is rejected.

use std::ffi::OsString;
use std::path::PathBuf;

/// The text of `--help`.
pub const USAGE: &str = "\
An album-focused MPD frontend.

USAGE:
    mpdgrid [OPTIONS] [CONFIG]

ARGS:
    CONFIG    Path to the config file
              (default: ~/.config/mpdgrid/config.toml, created on first run)

OPTIONS:
    -h, --help       Print this help
    -V, --version    Print the version
";

/// What the command line asks for.
#[derive(Debug, PartialEq)]
pub enum Cli {
    Run { config: Option<PathBuf> },
    Help,
    Version,
}

/// What every app's `main` starts with: reads the command line and the config. `--help` and `--version` print and exit,
/// a bad command line exits with status 2 and a bad config with status 1.
pub fn config_or_exit() -> crate::config::Config {
    let config = match parse(std::env::args_os().skip(1)) {
        Ok(Cli::Run { config }) => config,
        Ok(Cli::Help) => {
            print!("mpdgrid {}\n{USAGE}", env!("CARGO_PKG_VERSION"));
            std::process::exit(0)
        }
        Ok(Cli::Version) => {
            println!("mpdgrid {}", env!("CARGO_PKG_VERSION"));
            std::process::exit(0)
        }
        Err(e) => {
            eprintln!("mpdgrid: {e}\nTry 'mpdgrid --help'.");
            std::process::exit(2)
        }
    };
    crate::config::Config::load(config).unwrap_or_else(|e| {
        eprintln!("config error: {e}");
        std::process::exit(1)
    })
}

/// Reads the arguments (without the program name); unknown flags and extra arguments are errors.
pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Cli, String> {
    let mut config = None;
    let mut only_paths = false; // after `--`, dashes no longer mean flags
    for arg in args {
        match arg.to_str() {
            Some("--") if !only_paths => only_paths = true,
            Some("-h" | "--help") if !only_paths => return Ok(Cli::Help),
            Some("-V" | "--version") if !only_paths => return Ok(Cli::Version),
            Some(flag) if !only_paths && flag.starts_with('-') && flag != "-" => {
                return Err(format!("unknown option '{flag}'"));
            }
            _ if config.is_some() => return Err(format!("unexpected argument '{}'", arg.to_string_lossy())),
            _ => config = Some(PathBuf::from(arg)),
        }
    }
    Ok(Cli::Run { config })
}

#[cfg(test)]
mod tests {
    use super::{Cli, parse};

    fn p(args: &[&str]) -> Result<Cli, String> {
        parse(args.iter().map(|a| a.into()))
    }

    #[test]
    fn parses() {
        assert_eq!(p(&[]), Ok(Cli::Run { config: None }));
        assert_eq!(p(&["my.toml"]), Ok(Cli::Run { config: Some("my.toml".into()) }));
        assert_eq!(p(&["-h"]), Ok(Cli::Help));
        assert_eq!(p(&["--help"]), Ok(Cli::Help));
        assert_eq!(p(&["--version"]), Ok(Cli::Version));
        assert_eq!(p(&["--", "--odd-name.toml"]), Ok(Cli::Run { config: Some("--odd-name.toml".into()) }));
    }

    #[test]
    fn rejects() {
        assert!(p(&["--bogus"]).unwrap_err().contains("unknown option '--bogus'"));
        assert!(p(&["-x"]).is_err());
        assert!(p(&["a.toml", "b.toml"]).unwrap_err().contains("unexpected argument 'b.toml'"));
    }
}
