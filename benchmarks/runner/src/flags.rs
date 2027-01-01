//! The command line. A flag has one dash or two, and its value is the next
//! argument or follows a `=`. The first argument that is no flag ends them.

use std::num::IntErrorKind;

#[derive(Clone, Debug, PartialEq)]
pub struct Flags {
    pub runs: i64,
    pub warmup: i64,
    /// Empty for every benchmark.
    pub only: String,
    pub out: String,
    pub check: bool,
    /// Empty for the one that is built from this checkout.
    pub nomi: String,
}

impl Default for Flags {
    fn default() -> Flags {
        Flags {
            runs: 5,
            warmup: 1,
            only: String::new(),
            out: "benchmarks/RESULTS.md".to_string(),
            check: false,
            nomi: String::new(),
        }
    }
}

/// Why a command line gives no flags to run with.
#[derive(Debug, PartialEq)]
pub enum Stop {
    Help,
    Wrong(String),
}

pub fn usage() -> String {
    let Flags {
        runs, warmup, out, ..
    } = Flags::default();
    format!(
        "Usage of benchmarks/run:
  -check
    \tcheck each program's output and time nothing
  -nomi string
    \ttime this nomi binary instead of one built from this checkout
  -only string
    \trun only the benchmarks whose name matches this regexp
  -out string
    \tthe results file, \"-\" for stdout (default {out:?})
  -runs int
    \ttimed runs per measurement; the median is reported (default {runs})
  -warmup int
    \tuntimed runs before the timed ones (default {warmup})
"
    )
}

impl Flags {
    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Flags, Stop> {
        let mut flags = Flags::default();
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            if arg == "-" || arg == "--" || !arg.starts_with('-') {
                break;
            }
            let flag = arg.strip_prefix("--").unwrap_or(&arg[1..]);
            if flag.starts_with(['-', '=']) {
                return Err(Stop::Wrong(format!("bad flag syntax: {arg}")));
            }
            let (name, given) = match flag.split_once('=') {
                Some((name, value)) => (name, Some(value.to_string())),
                None => (flag, None),
            };
            let mut value = || {
                let next = given.clone().or_else(|| args.next());
                next.ok_or_else(|| Stop::Wrong(format!("flag needs an argument: -{name}")))
            };
            match name {
                "runs" => flags.runs = int(name, &value()?)?,
                "warmup" => flags.warmup = int(name, &value()?)?,
                "only" => flags.only = value()?,
                "out" => flags.out = value()?,
                "nomi" => flags.nomi = value()?,
                "check" => flags.check = given.map_or(Ok(true), |x| bool(name, &x))?,
                "h" | "help" => return Err(Stop::Help),
                _ => {
                    let why = format!("flag provided but not defined: -{name}");
                    return Err(Stop::Wrong(why));
                }
            }
        }
        Ok(flags)
    }
}

fn int(name: &str, value: &str) -> Result<i64, Stop> {
    value.parse().map_err(|why: std::num::ParseIntError| {
        let why = match why.kind() {
            IntErrorKind::PosOverflow | IntErrorKind::NegOverflow => "value out of range",
            _ => "parse error",
        };
        Stop::Wrong(format!("invalid value {value:?} for flag -{name}: {why}"))
    })
}

fn bool(name: &str, value: &str) -> Result<bool, Stop> {
    match value {
        "1" | "t" | "T" | "true" | "TRUE" | "True" => Ok(true),
        "0" | "f" | "F" | "false" | "FALSE" | "False" => Ok(false),
        _ => Err(Stop::Wrong(format!(
            "invalid boolean value {value:?} for -{name}: parse error"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> Result<Flags, Stop> {
        Flags::parse(line.split_whitespace().map(str::to_string))
    }

    #[test]
    fn each_flag_is_read() {
        assert_eq!(parse(""), Ok(Flags::default()));
        let all = Flags {
            runs: 3,
            warmup: 0,
            only: "^n-body$".to_string(),
            out: "-".to_string(),
            check: true,
            nomi: "bin/nomi".to_string(),
        };
        let apart = "-runs 3 -warmup 0 -only ^n-body$ -out - -check -nomi bin/nomi";
        let joined = "--runs=3 --warmup=0 -only=^n-body$ -out=- -check=true --nomi=bin/nomi";
        assert_eq!(parse(apart), Ok(all.clone()));
        assert_eq!(parse(joined), Ok(all));
    }

    #[test]
    fn a_value_can_be_empty_or_have_an_equals_sign() {
        assert_eq!(parse("-only=").unwrap().only, "");
        assert_eq!(parse("-only=a=b").unwrap().only, "a=b");
        assert_eq!(parse("-runs -1").unwrap().runs, -1);
        assert!(!parse("-check -check=false").unwrap().check);
    }

    #[test]
    fn the_first_argument_that_is_no_flag_ends_the_flags() {
        for end in ["fasta", "-", "--"] {
            let flags = parse(&format!("-runs 2 {end} -nope")).unwrap();
            assert_eq!(flags.runs, 2, "{end}");
        }
    }

    #[test]
    fn a_wrong_command_line_says_why() {
        for (line, why) in [
            ("-nope", "flag provided but not defined: -nope"),
            ("--nope=1", "flag provided but not defined: -nope"),
            ("-only", "flag needs an argument: -only"),
            ("-=x", "bad flag syntax: -=x"),
            ("---runs", "bad flag syntax: ---runs"),
            ("-runs x", "invalid value \"x\" for flag -runs: parse error"),
            (
                "-warmup 99999999999999999999",
                "invalid value \"99999999999999999999\" for flag -warmup: value out of range",
            ),
            (
                "-check=x",
                "invalid boolean value \"x\" for -check: parse error",
            ),
        ] {
            assert_eq!(parse(line), Err(Stop::Wrong(why.to_string())), "{line}");
        }
        assert_eq!(parse("-h"), Err(Stop::Help));
        assert_eq!(parse("-runs 2 --help"), Err(Stop::Help));
    }
}
