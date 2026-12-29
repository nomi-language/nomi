//! What is said of an input's file, in the words of who typed the input: its
//! own lines, and no name that the session made.

use nomi_check::diagnostic::Severity;
use nomi_check::render::Report;

use super::file::{Origin, Source, PROBE};

const EARLIER: &str = " (an earlier input's declaration)";
const TYPED: &str = "repl.nomi:";

/// `all` of the file `module`, each on a line of its own with its hints.
pub(super) fn reports(all: &[Report], module: &str) -> String {
    let own = format!("{module}.nomi");
    let one = |x: &Report| {
        let (line, col) = (x.pos.line, x.pos.col);
        if x.path != own {
            return format!("{}:{line}:{col}: {}", x.path, x.message);
        }
        if x.severity != Severity::Error {
            return format!("line {line}, col {col}: warning: {}", x.message);
        }
        let hints = x.hints.iter().filter(|_| !x.message.contains(PROBE));
        let hints: String = hints.map(|x| format!("\n  help: {x}")).collect();
        format!("line {line}, col {col}: {}{hints}", x.message)
    };
    all.iter().map(one).collect::<Vec<_>>().join("\n")
}

/// What a check says of the file of the input `number`. `above` is how many
/// lines another file has before its input's first.
pub(super) fn checked(
    text: &str,
    number: u32,
    source: &Source,
    above: &dyn Fn(u32) -> u32,
) -> String {
    let text = named(text, number, &|file, line| {
        line.saturating_sub(above(file)).max(1)
    });
    let text = lines(&text, "line ", source);
    lines(&text, TYPED, source)
}

/// What a run of it says, whose lines are the input's.
pub(super) fn ran(text: &str, number: u32) -> String {
    named(text, number, &|_, line| line)
}

fn named(text: &str, number: u32, line_of: &dyn Fn(u32, u32) -> u32) -> String {
    // What is wrong with a name that the session made is wrong with the
    // input's own too.
    let kept = text.split('\n').filter(|x| !x.contains(PROBE));
    let text = kept.collect::<Vec<_>>().join("\n");
    numbered(&text, "repl_in", |input, rest| {
        if let Some(rest) = rest.strip_prefix(".nomi:") {
            let count = digits(rest);
            let line = line_of(input, rest[..count].parse().ok()?);
            let earlier = if input == number { "" } else { EARLIER };
            return Some((format!("{TYPED}{line}{earlier}"), ".nomi:".len() + count));
        }
        // Two types of one name are told apart by their inputs.
        let name = rest.strip_prefix('.')?;
        let is_part = |c: char| c == '_' || c.is_ascii_alphanumeric();
        let end = name.find(|c| !is_part(c)).unwrap_or(name.len());
        let is_type = name.starts_with(|c: char| c.is_ascii_uppercase());
        is_type.then(|| (format!("{} (input {input})", &name[..end]), 1 + end))
    })
}

/// The lines of the file that follow `before` in `text`, as the input's.
fn lines(text: &str, before: &str, source: &Source) -> String {
    numbered(text, before, |line, rest| {
        if rest.starts_with(EARLIER) {
            return None;
        }
        let at = (line as usize).checked_sub(1)?;
        match source.origins.get(at)? {
            Origin::Typed(line) => Some((format!("{before}{line}"), 0)),
            Origin::Earlier => Some((format!("{before}{line}{EARLIER}"), 0)),
            Origin::Made => None,
        }
    })
}

fn digits(text: &str) -> usize {
    text.find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len())
}

/// `text` with each `before` that a number follows as `new` says it, from the
/// number and what is after it. `new` answers how much of that it takes.
fn numbered(
    text: &str,
    before: &str,
    new: impl Fn(u32, &str) -> Option<(String, usize)>,
) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(before) {
        let (start, after) = rest.split_at(at + before.len());
        let count = digits(after);
        let found = after[..count].parse().ok();
        match found.and_then(|n| new(n, &after[count..])) {
            Some((said, taken)) => {
                out.push_str(&rest[..at]);
                out.push_str(&said);
                rest = &after[count + taken..];
            }
            None => {
                out.push_str(start);
                rest = after;
            }
        }
    }
    out + rest
}
