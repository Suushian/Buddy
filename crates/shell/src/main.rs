//! Buddy: a Dynamic Island for Windows 11.

mod format;
mod host;
mod island;
mod overlay_demo;

use std::process::ExitCode;

const USAGE: &str = "\
Buddy - a Dynamic Island for Windows 11

Usage:
  buddy                  Show the island
  buddy --selftest       Paint offscreen and check the platform and compositor stack
  buddy --demo-glass     Show the glass and painter in a demo window
  buddy --demo-overlay   Show the overlay preview with click-through, DPI and tray
  buddy --version        Print the version
  buddy --help           Show this help
";

/// What the command line asks Buddy to do.
#[derive(Debug, PartialEq, Eq)]
enum Command {
    /// Run the island.
    Show,
    /// Paint offscreen and check the platform and compositor stack.
    Selftest,
    /// Show the glass and painter in a demo window.
    DemoGlass,
    /// Show the overlay preview.
    DemoOverlay,
    /// Print the version.
    Version,
    /// Print the usage.
    Help,
    /// The first argument is not something Buddy knows.
    Unknown(String),
}

fn parse(args: &[String]) -> Command {
    match args.first().map(String::as_str) {
        None => Command::Show,
        Some("--version" | "-V") => Command::Version,
        Some("--help" | "-h") => Command::Help,
        Some("--selftest") => Command::Selftest,
        Some("--demo-glass") => Command::DemoGlass,
        Some("--demo-overlay") => Command::DemoOverlay,
        Some(other) => Command::Unknown(other.to_owned()),
    }
}

fn run_selftest() -> std::result::Result<Vec<&'static str>, String> {
    let mut checks = buddy_compose::selftest::run()?;
    checks.extend(buddy_platform::selftest::run().map_err(|error| error.to_string())?);
    Ok(checks)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match parse(&args) {
        Command::Show => match island::run() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("buddy: the island could not start: {error}");
                ExitCode::from(1)
            }
        },
        Command::Selftest => match run_selftest() {
            Ok(checks) => {
                println!("selftest: ok");
                for check in checks {
                    println!("  ok  {check}");
                }
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("selftest: failed: {error}");
                ExitCode::from(1)
            }
        },
        Command::DemoGlass => match buddy_compose::demo::demo_glass() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("buddy: the glass demo could not open: {error}");
                ExitCode::from(1)
            }
        },
        Command::DemoOverlay => match overlay_demo::run() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("buddy: the overlay demo could not open: {error}");
                ExitCode::from(1)
            }
        },
        Command::Version => {
            println!("buddy {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Command::Help => {
            print!("{USAGE}");
            ExitCode::SUCCESS
        }
        Command::Unknown(arg) => {
            eprintln!("buddy: unknown argument `{arg}`\n");
            eprint!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_str(args: &[&str]) -> Command {
        let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
        parse(&args)
    }

    #[test]
    fn no_arguments_shows_the_island() {
        assert_eq!(parse_str(&[]), Command::Show);
    }

    #[test]
    fn version_flags_are_recognised() {
        assert_eq!(parse_str(&["--version"]), Command::Version);
        assert_eq!(parse_str(&["-V"]), Command::Version);
    }

    #[test]
    fn help_flags_are_recognised() {
        assert_eq!(parse_str(&["--help"]), Command::Help);
        assert_eq!(parse_str(&["-h"]), Command::Help);
    }

    #[test]
    fn developer_flags_are_recognised() {
        assert_eq!(parse_str(&["--selftest"]), Command::Selftest);
        assert_eq!(parse_str(&["--demo-glass"]), Command::DemoGlass);
        assert_eq!(parse_str(&["--demo-overlay"]), Command::DemoOverlay);
    }

    #[test]
    fn unknown_arguments_are_reported() {
        assert_eq!(
            parse_str(&["--nope"]),
            Command::Unknown("--nope".to_owned())
        );
    }
}
