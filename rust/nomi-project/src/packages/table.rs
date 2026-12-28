//! A manifest's text with other entries in `[dependencies]`.
//!
//! The text is edited line by line. Every line outside the table stays as it
//! is, and in it so does an entry that does not change, with its comments. An
//! entry that changes keeps its comments and what follows its value on its
//! last line, and one that goes takes its comments along.

use std::collections::BTreeMap;
use std::ops::Range;
use std::path::Path;

use nomi_text::quote::quote;

use crate::lines::{parts, without_comment};
use crate::manifest::{Needs, Requirement};
use crate::problem::Problem;
use crate::version::is_commit;
use crate::Settings;

const TABLE: &str = "dependencies";

/// `text`, which is the manifest at `path`, with `now` as its dependencies in
/// place of `was`.
pub(crate) fn write(
    path: &Path,
    text: &str,
    (was, now): (&[Requirement], &[Requirement]),
    settings: &Settings,
) -> Result<String, String> {
    let entries = |all: &[Requirement]| -> Vec<Entry> {
        let entry = |x: &Requirement| Entry {
            name: x.name.clone(),
            value: value(x),
        };
        all.iter().map(entry).collect()
    };
    let edited = edit(text, &entries(was), &entries(now))?;
    let hand = "edit its [dependencies] table by hand";
    let read = Needs::parse(path, &edited, settings).map_err(|why| {
        let why = match why {
            Problem::Manifest { message, .. } => message,
            other => other.to_string(),
        };
        format!("the edited file does not parse ({why}); {hand}")
    })?;
    let mut now = now.to_vec();
    now.sort_by(|x, y| x.name.cmp(&y.name));
    match read.dependencies == now {
        true => Ok(edited),
        false => Err(format!(
            "the edited file does not hold the dependencies written; {hand}"
        )),
    }
}

/// The value of an entry, on one line.
fn value(of: &Requirement) -> String {
    let version = match is_commit(&of.version) {
        true => "commit",
        false => "version",
    };
    let texts = [
        ("repo", &of.id.repo),
        ("subdir", &of.id.subdir),
        (version, &of.version),
        ("dir", &of.dir),
    ];
    let quoted = |x: &String| quote(x.as_bytes());
    let texts = texts.into_iter().filter(|x| !x.1.is_empty());
    let mut out: Vec<String> = texts
        .map(|(key, x)| format!("{key} = {}", quoted(x)))
        .collect();
    let lists = [
        ("effects", &of.effects),
        ("effects_in_tests", &of.effects_in_tests),
    ];
    for (key, names) in lists {
        if let Some(names) = names {
            let names: Vec<_> = names.iter().map(quoted).collect();
            out.push(format!("{key} = [{}]", names.join(", ")));
        }
    }
    format!("{{ {} }}", out.join(", "))
}

struct Entry {
    name: String,
    value: String,
}

/// Lines that follow each other in a table: an entry with the comments right
/// above it, or comments and blank lines that are no entry's.
struct Run {
    lines: Range<usize>,
    key: Option<Key>,
}

struct Key {
    names: Vec<String>,
    /// The line that the key is on.
    line: usize,
    /// Where the value starts on that line, and where it ends on the run's
    /// last.
    value: Range<usize>,
}

/// Where a text has a table: the line of its header, the line after its last
/// one, and what is between. A comment above the next table is not in this
/// one.
struct Table {
    header: usize,
    end: usize,
    body: Vec<Run>,
}

fn find(lines: &[&str], name: &str) -> Option<Table> {
    let mut found: Option<(usize, usize)> = None;
    for (at, line) in lines.iter().enumerate() {
        let text = without_comment(line).trim();
        match &mut found {
            _ if text.is_empty() => {}
            None => {
                let is_it = text.starts_with('[') && parts(text.trim_matches(['[', ']'])) == [name];
                found = is_it.then_some((at, at + 1));
            }
            Some(_) if text.starts_with('[') => break,
            Some((_, end)) => *end = at + 1,
        }
    }
    let (header, end) = found?;
    Some(Table {
        header,
        end,
        body: runs(lines, header + 1..end),
    })
}

fn runs(lines: &[&str], of: Range<usize>) -> Vec<Run> {
    let mut out = Vec::new();
    // The first line that is in no run yet, and the first of the comments
    // right above this one.
    let (mut free, mut comments) = (of.start, None);
    let mut at = of.start;
    while at < of.end {
        let raw = lines[at];
        let text = without_comment(raw).trim();
        if text.is_empty() {
            comments = match raw.trim().is_empty() {
                true => None,
                false => comments.or(Some(at)),
            };
            at += 1;
            continue;
        }
        let first = comments.take().unwrap_or(at);
        if free < first {
            let lines = free..first;
            out.push(Run { lines, key: None });
        }
        let mut last = at;
        let mut depth = opened(text);
        while depth > 0 && last + 1 < of.end {
            last += 1;
            depth += opened(without_comment(lines[last]));
        }
        let start = raw.find('=').map_or(0, |equals| {
            let rest = &raw[equals + 1..];
            raw.len() - rest.trim_start_matches([' ', '\t']).len()
        });
        let end = without_comment(lines[last]).trim_end_matches([' ', '\t', '\r']);
        out.push(Run {
            lines: first..last + 1,
            key: Some(Key {
                names: parts(text.split('=').next().unwrap_or_default()),
                line: at,
                value: start..end.len(),
            }),
        });
        at = last + 1;
        free = at;
    }
    if free < of.end {
        let lines = free..of.end;
        out.push(Run { lines, key: None });
    }
    out
}

/// How many more brackets `text` opens than it closes, outside its strings.
fn opened(text: &str) -> i32 {
    let (mut depth, mut quote) = (0, None);
    let mut octets = text.bytes();
    while let Some(x) = octets.next() {
        match (x, quote) {
            (b'\\', Some(b'"')) => _ = octets.next(),
            (_, Some(open)) => quote = Some(open).filter(|open| *open != x),
            (b'"' | b'\'', None) => quote = Some(x),
            (b'[' | b'{', None) => depth += 1,
            (b']' | b'}', None) => depth -= 1,
            _ => {}
        }
    }
    depth
}

fn is_blank(line: &str) -> bool {
    line.trim().is_empty()
}

/// `text` with `now` in the table in place of `was`. A new entry goes last,
/// after a blank line where blank lines are between the others. A new table
/// goes after `[package]`, and one that is left with nothing goes. The lines
/// that are written end as the file's do.
fn edit(text: &str, was: &[Entry], now: &[Entry]) -> Result<String, String> {
    let end = if text.contains("\r\n") { "\r" } else { "" };
    let lines: Vec<&str> = text.split('\n').collect();
    let table = find(&lines, TABLE);
    let runs = table.as_ref().map_or(&[][..], |x| &x.body);
    let named = |all: &[Entry]| -> BTreeMap<String, String> {
        let all = all.iter().map(|x| (x.name.clone(), x.value.clone()));
        all.collect()
    };
    let (old, wanted) = (named(was), named(now));
    for (name, value) in &old {
        let is_it = |x: &Run| x.key.as_ref().is_some_and(|x| x.names == [&**name]);
        if !runs.iter().any(is_it) && wanted.get(name) != Some(value) {
            return Err(format!("nomi.toml writes dependency {name} as a table of its own or with dotted keys; edit its [{TABLE}] by hand"));
        }
    }
    let mut body = kept(&lines, runs, &old, &wanted);
    let line = |at: usize| lines[at].strip_suffix('\r').unwrap_or(lines[at]);
    let is_spaced = runs.iter().filter(|x| x.key.is_none());
    let is_spaced = is_spaced
        .flat_map(|x| x.lines.clone())
        .any(|x| is_blank(line(x)));
    let added = now.iter().filter(|x| !old.contains_key(&x.name));
    let added: Vec<_> = added.map(|x| format!("{} = {}", x.name, x.value)).collect();
    if is_spaced && !added.is_empty() && !body.is_empty() {
        body.push(String::new());
    }
    body.extend(added);
    if !body.is_empty() {
        let header = table.as_ref().map(|x| line(x.header).to_string());
        body.insert(0, header.unwrap_or_else(|| format!("[{TABLE}]")));
    }
    let made: Vec<String> = body.into_iter().map(|x| x + end).collect();
    let mut made: Vec<&str> = made.iter().map(String::as_str).collect();
    let (before, after) = match table {
        Some(Table { header, end, .. }) => {
            let mut start = header;
            while made.is_empty() && start > 0 && is_blank(lines[start - 1]) {
                start -= 1;
            }
            (&lines[..start], &lines[end..])
        }
        None if made.is_empty() => return Ok(text.to_string()),
        None => match find(&lines, "package") {
            Some(package) => {
                let (before, after) = lines.split_at(package.end);
                made.insert(0, end);
                if after.first().is_some_and(|x| !is_blank(x)) {
                    made.push(end);
                }
                (before, after)
            }
            None => {
                let mut out = text.to_string();
                if !text.is_empty() {
                    let is_ended = text.ends_with('\n');
                    out += &format!("{end}\n").repeat(if is_ended { 1 } else { 2 });
                }
                return Ok(format!("{out}{}{end}\n", made.join("\n")));
            }
        },
    };
    Ok([before, &made, after].concat().join("\n"))
}

/// The lines of the table's body without what goes, each with no carriage
/// return. Of the blank lines that an entry's going brings together, the first
/// stay, and none stay at the end.
fn kept(
    lines: &[&str],
    runs: &[Run],
    old: &BTreeMap<String, String>,
    wanted: &BTreeMap<String, String>,
) -> Vec<String> {
    let line = |at: usize| lines[at].strip_suffix('\r').unwrap_or(lines[at]);
    let mut out = Vec::new();
    // Blank lines that stay when another line follows, and where they end.
    let (mut blank, mut ends) = (Vec::new(), 0);
    for run in runs {
        let Some(key) = &run.key else {
            for at in run.lines.clone() {
                if !is_blank(line(at)) {
                    out.append(&mut blank);
                    out.push(line(at).to_string());
                } else if blank.is_empty() || ends == at {
                    blank.push(line(at).to_string());
                    ends = at + 1;
                }
            }
            continue;
        };
        let whole = |of: Range<usize>| of.map(|x| line(x).to_string());
        let made: Vec<String> = match &key.names[..] {
            [name] => match (wanted.get(name), old.get(name)) {
                (None, _) => continue,
                (Some(now), Some(was)) if now == was => whole(run.lines.clone()).collect(),
                (Some(now), _) => {
                    let (first, last) = (line(key.line), line(run.lines.end - 1));
                    let (start, rest) = (&first[..key.value.start], &last[key.value.end..]);
                    let changed = format!("{start}{now}{rest}");
                    let above = whole(run.lines.start..key.line);
                    above.chain([changed]).collect()
                }
            },
            _ => whole(run.lines.clone()).collect(),
        };
        out.append(&mut blank);
        out.extend(made);
    }
    out
}
