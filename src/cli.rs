//! Command line parsing. See `README.md` for the specification.

/// What the command line asks the program to do.
#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    /// Play, with an optional fixed seed and start level.
    Run { seed: Option<u64>, level: u32 },
    /// Print the usage text and exit with status 0.
    Help,
    /// Print the version and exit with status 0.
    Version,
}

pub const USAGE: &str = "\
Usage:
  tetris [--seed <u64>] [--level <1-20>]
  tetris --help
  tetris --version";

pub const HELP: &str = "\
tetris: a terminal Tetris

Usage:
  tetris [--seed <u64>] [--level <1-20>]
  tetris --help
  tetris --version

Options:
  --seed <u64>    Fix the random seed (default: taken from the system clock)
  --level <1-20>  Start level (default: 1)
  --help          Print this help and exit
  --version       Print the version and exit

Keys:
  left/right or a/d   move          down or s   soft drop
  space               hard drop     up or w, x  rotate clockwise
  z                   rotate counterclockwise
  c                   hold          p           pause
  r                   restart       q, esc, ctrl-c  quit";

/// Parses arguments (without the program name). `--help` and `--version`
/// take effect as soon as they are reached, so an error after them is not seen.
pub fn parse<I, S>(args: I) -> Result<Command, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut seed: Option<u64> = None;
    let mut level: Option<u32> = None;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let arg = arg.as_ref();
        let (name, inline) = match arg.split_once('=') {
            Some((n, v)) if n.starts_with("--") => (n, Some(v.to_string())),
            _ => (arg, None),
        };
        match name {
            "--help" | "--version" if inline.is_some() => {
                return Err(format!("option {name} does not take a value"));
            }
            "--help" => return Ok(Command::Help),
            "--version" => return Ok(Command::Version),
            "--seed" | "--level" => {
                let value = match inline {
                    Some(v) => v,
                    None => args
                        .next()
                        .map(|v| v.as_ref().to_string())
                        .ok_or_else(|| format!("option {name} needs a value"))?,
                };
                if name == "--seed" {
                    if seed.is_some() {
                        return Err("option --seed given more than once".to_string());
                    }
                    seed = Some(
                        value
                            .parse::<u64>()
                            .map_err(|_| format!("invalid seed '{value}': expected a u64"))?,
                    );
                } else {
                    if level.is_some() {
                        return Err("option --level given more than once".to_string());
                    }
                    let n = value
                        .parse::<u32>()
                        .map_err(|_| format!("invalid level '{value}': expected 1 to 20"))?;
                    if !(1..=20).contains(&n) {
                        return Err(format!("invalid level '{value}': expected 1 to 20"));
                    }
                    level = Some(n);
                }
            }
            _ if name.starts_with('-') => return Err(format!("unknown option '{name}'")),
            _ => return Err(format!("unexpected argument '{arg}'")),
        }
    }
    Ok(Command::Run {
        seed,
        level: level.unwrap_or(1),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(args: &[&str]) -> Result<Command, String> {
        parse(args.iter().copied())
    }

    #[test]
    fn no_arguments_use_the_defaults() {
        assert_eq!(
            run(&[]),
            Ok(Command::Run {
                seed: None,
                level: 1
            })
        );
    }

    #[test]
    fn seed_and_level_are_read_in_either_order_and_form() {
        let want = Ok(Command::Run {
            seed: Some(42),
            level: 7,
        });
        assert_eq!(run(&["--seed", "42", "--level", "7"]), want);
        assert_eq!(run(&["--level=7", "--seed=42"]), want);
    }

    #[test]
    fn the_seed_accepts_the_whole_u64_range() {
        assert_eq!(
            run(&["--seed", "0"]),
            Ok(Command::Run {
                seed: Some(0),
                level: 1
            })
        );
        assert_eq!(
            run(&["--seed", "18446744073709551615"]),
            Ok(Command::Run {
                seed: Some(u64::MAX),
                level: 1
            })
        );
        assert!(run(&["--seed", "18446744073709551616"]).is_err());
        assert!(run(&["--seed", "-1"]).is_err());
        assert!(run(&["--seed", "abc"]).is_err());
    }

    #[test]
    fn the_level_must_be_1_to_20() {
        assert!(run(&["--level", "0"]).is_err());
        assert!(run(&["--level", "21"]).is_err());
        assert!(run(&["--level", "x"]).is_err());
        assert!(run(&["--level", "-3"]).is_err());
        assert_eq!(
            run(&["--level", "1"]),
            Ok(Command::Run {
                seed: None,
                level: 1
            })
        );
        assert_eq!(
            run(&["--level", "20"]),
            Ok(Command::Run {
                seed: None,
                level: 20
            })
        );
    }

    #[test]
    fn a_missing_value_is_an_error() {
        assert!(run(&["--seed"]).is_err());
        assert!(run(&["--level"]).is_err());
    }

    #[test]
    fn unknown_options_and_stray_arguments_are_errors() {
        assert!(run(&["--bogus"]).is_err());
        assert!(run(&["-h"]).is_err());
        assert!(run(&["play"]).is_err());
        assert!(run(&["--seed", "1", "extra"]).is_err());
    }

    #[test]
    fn repeating_an_option_is_an_error() {
        assert!(run(&["--seed", "1", "--seed", "2"]).is_err());
        assert!(run(&["--level", "1", "--level", "2"]).is_err());
    }

    #[test]
    fn help_and_version_win_when_reached() {
        assert_eq!(run(&["--help"]), Ok(Command::Help));
        assert_eq!(run(&["--version"]), Ok(Command::Version));
        assert_eq!(run(&["--seed", "1", "--help"]), Ok(Command::Help));
        assert_eq!(run(&["--help", "--bogus"]), Ok(Command::Help));
        assert!(run(&["--bogus", "--help"]).is_err());
        assert!(run(&["--help=1"]).is_err());
    }
}
