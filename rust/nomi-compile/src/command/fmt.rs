//! `nomi fmt`: formats files (cmd/nomi/fmt_cmd.go).

use std::io::Read;
use std::path::Path;

use nomi_syntax::diagnostic::Failure;
use nomi_text::diff::unified;
use nomi_text::quote::quote;
use nomi_vm::write_standard;

use super::{files, say, Ended, Standard};

pub const USAGE: &str = "usage: nomi fmt [-w|-l|-d|-check] [paths...]

fmt formats each file, and each .nomi file under each directory, to
standard output, and with no path formats standard input.
  -w      write each file in place
  -l      list the files that would change
  -d      print a unified diff of each file that would change
  -check  list the files that would change, and exit 1 if any would";

/// What is done with a file that is not as the formatter writes it.
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Write,
    List,
    Diff,
    Check,
}

const MODES: [(&str, Mode); 4] = [
    ("w", Mode::Write),
    ("l", Mode::List),
    ("d", Mode::Diff),
    ("check", Mode::Check),
];

/// Reads the flags as Go's `flag` package does: with one or two hyphens, up to
/// the first word that is none, and a value after `=`. Answers the modes that
/// are set and the paths.
fn options(args: &[String]) -> Result<(Vec<Mode>, &[String]), String> {
    let mut modes = Vec::new();
    let mut rest = args;
    while let Some((word, after)) = rest.split_first() {
        if !super::is_flag(word) {
            break;
        }
        rest = after;
        if word == "--" {
            break;
        }
        let flag = word.strip_prefix("--").unwrap_or(&word[1..]);
        if flag.is_empty() || flag.starts_with(['-', '=']) {
            return Err(format!("bad flag syntax: {word}"));
        }
        let (name, value) = flag.split_once('=').unwrap_or((flag, "true"));
        let Some((_, mode)) = MODES.iter().find(|x| x.0 == name) else {
            return Err(match name {
                "help" | "h" => "flag: help requested".into(),
                _ => format!("flag provided but not defined: -{name}"),
            });
        };
        modes.retain(|x| x != mode);
        match value {
            "1" | "t" | "T" | "true" | "TRUE" | "True" => modes.push(*mode),
            "0" | "f" | "F" | "false" | "FALSE" | "False" => {}
            _ => {
                let value = quote(value.as_bytes());
                return Err(format!(
                    "invalid boolean value {value} for -{name}: parse error"
                ));
            }
        }
    }
    Ok((modes, rest))
}

pub fn fmt(args: &[String]) -> Ended {
    let (modes, paths) = options(args).inspect_err(|why| {
        // Go's `flag` says it too.
        match why.starts_with("flag: ") {
            true => say(Standard::Error, USAGE),
            false => say(Standard::Error, &format!("{why}\n{USAGE}")),
        }
    })?;
    if modes.len() > 1 {
        return Err("conflicting flags: at most one of -w, -l, -d, -check may be set".into());
    }
    let mode = modes.first().copied();
    // A mode with no path at a workspace's root is for its members.
    let here = [".".to_string()];
    let paths = match paths.is_empty() && mode.is_some() && files::is_workspace(Path::new(".")) {
        true => &here,
        false => paths,
    };
    if paths.is_empty() {
        return standard_input();
    }
    let mut all = Vec::new();
    for path in paths {
        let found = files::formatted(Path::new(path));
        all.extend(found.map_err(|why| format!("nomi fmt: {why}"))?);
    }
    let (mut failed, mut listed) = (false, false);
    for file in &all {
        match one(file, mode) {
            Ok(changes) => listed |= changes && mode == Some(Mode::Check),
            Err(why) => {
                say(Standard::Error, &why);
                failed = true;
            }
        }
    }
    Ok((failed || listed).into())
}

fn standard_input() -> Ended {
    let mut text = Vec::new();
    let read = std::io::stdin().read_to_end(&mut text);
    read.map_err(|why| files::refusal("read", Path::new("/dev/stdin"), &why))?;
    let out = nomi_format::format(&text).map_err(|why| why.to_string())?;
    write_standard(Standard::Output, &out);
    Ok(0)
}

/// Formats `file`, and answers whether that changes it.
fn one(file: &Path, mode: Option<Mode>) -> Result<bool, String> {
    let name = file.display().to_string();
    let of_system = |what: &str, why: &std::io::Error| {
        let why = nomi_host::words(why);
        format!("{name}: {what} {name}: {why}")
    };
    let text = match file.is_dir() {
        true => Err(std::io::Error::from(std::io::ErrorKind::IsADirectory)),
        false => std::fs::read(file),
    };
    let text = text.map_err(|why| match why.kind() {
        std::io::ErrorKind::IsADirectory => of_system("read", &why),
        _ => of_system("open", &why),
    })?;
    let out = nomi_format::format(&text).map_err(|why| refused(&name, why))?;
    if text == out {
        return Ok(false);
    }
    match mode {
        Some(Mode::List | Mode::Check) => say(Standard::Output, &name),
        Some(Mode::Write) => {
            std::fs::write(file, &out).map_err(|why| of_system("open", &why))?;
        }
        Some(Mode::Diff) => write_standard(Standard::Output, &unified(&name, &text, &out)),
        None => write_standard(Standard::Output, &out),
    }
    Ok(true)
}

/// The error of a text that does not parse, and a line for each hint.
fn refused(name: &str, why: Failure) -> String {
    match why {
        Failure::At(why) => files::error_lines(name, &why),
        Failure::Unplaced(why) => format!("{name}: {why}"),
    }
}
