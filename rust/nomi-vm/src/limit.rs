//! What a test that runs past its time limit fails with: where it was
//! (`TimedOut` in internal/vm/caselimit.go).

use std::time::Duration;

use nomi_image::{FuncId, Pos};

use crate::debug::shown_name;
use crate::frame::{Seen, Stack};
use crate::machine::site;
use crate::program::Program;
use crate::schedule::place;

/// How many of the innermost and of the outermost calls of a deep stack are
/// shown.
const INNER: usize = 8;
const OUTER: usize = 2;

/// What to do about a test that needs longer (`TestTimeoutHint` in vmhost).
const HINT: &str = "`nomi test --timeout <duration>` sets how long a case may run (10s unless given), and `--timeout 0` removes the limit";

/// A call that was in progress.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Called {
    name: String,
    pos: Pos,
    /// The line of the program's own call that led here and left no frame.
    entry_line: Option<i32>,
}

/// The calls of a stack, the innermost first.
pub(crate) fn called(program: &Program, stack: &Stack) -> Vec<Called> {
    let calls = stack.seen().into_iter().filter_map(|seen| match seen {
        Seen::Nomi(at, _) => Some(Called {
            name: shown_name(program, at.func),
            pos: site(program, at),
            entry_line: at.entered.map(|(_, line)| line),
        }),
        _ => None,
    });
    calls.collect()
}

/// The failure of the test `test`, which `limit` stopped where `stack` says.
pub(crate) fn reached(
    program: &Program,
    test: FuncId,
    limit: Duration,
    stack: &[Called],
) -> String {
    let own = program.image[test].pos.file;
    // The line of its own file that it stood at, and a line for each call.
    let mut line = None;
    let mut calls = Vec::new();
    for call in stack {
        if !call.pos.stdlib && call.pos.file == own && call.pos.line > 0 {
            line.get_or_insert(call.pos.line);
        }
        calls.push(format!("{} in {}", place(program, call.pos), call.name));
        if let Some(at) = call.entry_line {
            line.get_or_insert(at);
            let pos = Pos {
                line: at,
                file: own,
                ..Pos::default()
            };
            calls.push(place(program, pos));
        }
    }
    let mut out = line.map_or(String::new(), |line| format!("line {line}: "));
    let limit = spelled(limit);
    out += &format!("did not finish within {limit}, so it was stopped");
    if !calls.is_empty() {
        out += "\nit was running:";
    }
    let more = calls.len().saturating_sub(INNER + OUTER);
    if more > 1 {
        calls.splice(INNER..INNER + more, [format!("... {more} more")]);
    }
    for call in calls {
        out += &format!("\n  {call}");
    }
    out + "\nhelp: " + HINT
}

/// A duration as Go writes it: `200ms`, `1.5s`, `1m0s`.
fn spelled(time: Duration) -> String {
    let nanos = time.as_nanos();
    let part = |unit: u128, name: &str| {
        let digits = unit.ilog10() as usize;
        let rest = format!("{:0digits$}", nanos % unit);
        let rest = rest.trim_end_matches('0');
        let dot = if rest.is_empty() || digits == 0 {
            ""
        } else {
            "."
        };
        let rest = if digits == 0 { "" } else { rest };
        (nanos / unit, format!("{dot}{rest}{name}"))
    };
    let (unit, name) = match nanos {
        0 => return "0s".to_owned(),
        1..1_000 => (1, "ns"),
        1_000..1_000_000 => (1_000, "µs"),
        1_000_000..1_000_000_000 => (1_000_000, "ms"),
        _ => (1_000_000_000, "s"),
    };
    let (whole, rest) = part(unit, name);
    match whole {
        _ if name != "s" => format!("{whole}{rest}"),
        0..60 => format!("{whole}{rest}"),
        60..3_600 => format!("{}m{}{rest}", whole / 60, whole % 60),
        _ => format!("{}h{}m{}{rest}", whole / 3_600, whole / 60 % 60, whole % 60),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_limit_is_written_as_go_writes_a_duration() {
        for (nanos, want) in [
            (0, "0s"),
            (7, "7ns"),
            (1_500, "1.5µs"),
            (200_000_000, "200ms"),
            (1_050_000_000, "1.05s"),
            (10_000_000_000, "10s"),
            (60_000_000_000, "1m0s"),
            (5_400_500_000_000, "1h30m0.5s"),
        ] {
            assert_eq!(spelled(Duration::from_nanos(nanos)), want);
        }
    }
}
