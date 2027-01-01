//! How a manifest's text lays out a table, for what writes one again: its
//! lines, with what each is of.
//!
//! What is written again keeps the comments and the blank lines that are there.

use std::ops::Range;

use nomi_text::quote::quote;

use crate::lines::{parts, without_comment};

/// How long a line may be that has a whole list.
const WIDTH: usize = 80;

/// Lines that follow each other in a table, or in a list that has each element
/// on a line of its own: an entry with the comments right above it, or comments
/// and blank lines that are no entry's.
pub struct Run {
    pub lines: Range<usize>,
    pub key: Option<Key>,
}

pub struct Key {
    /// Its parts, or the text of an element.
    pub names: Vec<String>,
    /// The line that it is on.
    pub line: usize,
    /// Where the value starts on that line, and where it ends on the run's
    /// last.
    pub value: Range<usize>,
    /// The elements of a list that has each on a line of its own, between the
    /// line that opens it and the one that closes it.
    pub elements: Option<Vec<Run>>,
}

/// Where a text has a table: the line of its header, the line after its last
/// one, and what is between. A comment above the next table is not in this
/// one.
pub struct Table {
    pub header: usize,
    pub end: usize,
    pub body: Vec<Run>,
}

/// The table whose header has the names of `path`.
pub fn find(lines: &[&str], path: &[&str]) -> Option<Table> {
    let mut found: Option<(usize, usize)> = None;
    for (at, line) in lines.iter().enumerate() {
        let text = without_comment(line).trim();
        match &mut found {
            _ if text.is_empty() => {}
            None => {
                let is_it = text.starts_with('[') && parts(text.trim_matches(['[', ']'])) == path;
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
        body: runs(lines, header + 1..end, false).unwrap_or_default(),
    })
}

/// What is before the first table: the keys of a `nomi-workspace.toml`.
pub fn top(lines: &[&str]) -> Vec<Run> {
    let is_header = |x: &&str| without_comment(x).trim().starts_with('[');
    let end = lines.iter().position(is_header).unwrap_or(lines.len());
    runs(lines, 0..end, false).unwrap_or_default()
}

/// The lines `of` as runs of keys, or of the elements of a list. None when a
/// line of a list has more than one text.
fn runs(lines: &[&str], of: Range<usize>, is_list: bool) -> Option<Vec<Run>> {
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
        if is_list {
            out.push(Run {
                lines: first..at + 1,
                key: Some(element(raw, at)?),
            });
            at += 1;
            free = at;
            continue;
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
        let is_spread = last > at && text.ends_with('[') && end.trim() == "]";
        let elements = is_spread.then(|| runs(lines, at + 1..last, true));
        out.push(Run {
            lines: first..last + 1,
            key: Some(Key {
                names: parts(text.split('=').next().unwrap_or_default()),
                line: at,
                value: start..end.len(),
                elements: elements.flatten(),
            }),
        });
        at = last + 1;
        free = at;
    }
    if free < of.end {
        let lines = free..of.end;
        out.push(Run { lines, key: None });
    }
    Some(out)
}

/// The text that is alone on `line`, the one at `at`, with its comma.
fn element(line: &str, at: usize) -> Option<Key> {
    let start = line.len() - line.trim_start_matches([' ', '\t']).len();
    let quote = line[start..]
        .chars()
        .next()
        .filter(|x| ['"', '\''].contains(x))?;
    let mut end = None;
    let mut chars = line[start + 1..].char_indices();
    while let Some((x, c)) = chars.next() {
        match c {
            '\\' if quote == '"' => _ = chars.next(),
            c if c == quote => {
                end = Some(start + 1 + x);
                break;
            }
            _ => {}
        }
    }
    let end = end?;
    let after = without_comment(&line[end + 1..]).trim();
    if !["", ","].contains(&after) {
        return None;
    }
    let inside = &line[start + 1..end];
    let name = match quote {
        '"' => unquoted(inside)?,
        _ => inside.to_string(),
    };
    Some(Key {
        names: vec![name],
        line: at,
        value: start..end + 1,
        elements: None,
    })
}

/// What the text of a string says. None when it has an escape, which no name
/// of an effect needs.
fn unquoted(text: &str) -> Option<String> {
    (!text.contains('\\')).then(|| text.to_string())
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

pub fn is_blank(line: &str) -> bool {
    line.trim().is_empty()
}

/// The line at `at`, with no carriage return.
pub fn line<'t>(lines: &[&'t str], at: usize) -> &'t str {
    lines[at].strip_suffix('\r').unwrap_or(lines[at])
}

/// The lines at `of`, each with no carriage return.
pub fn whole(lines: &[&str], of: Range<usize>) -> Vec<String> {
    of.map(|x| line(lines, x).to_string()).collect()
}

/// Whether a blank line is between the entries of `runs`.
pub fn is_spaced(lines: &[&str], runs: &[Run]) -> bool {
    let mut free = runs.iter().filter(|x| x.key.is_none());
    free.any(|x| x.lines.clone().any(|x| is_blank(lines[x])))
}

/// The lines of `runs` with each entry as `write` has it, and without what it
/// has nothing for. Of the blank lines that an entry's going brings together,
/// the first stay, and none stay at the end.
pub fn kept(
    lines: &[&str],
    runs: &[Run],
    write: &mut dyn FnMut(&Run, &Key) -> Option<Vec<String>>,
) -> Vec<String> {
    let mut out = Vec::new();
    // Blank lines that stay when another line follows, and where they end.
    let (mut blank, mut ends) = (Vec::new(), 0);
    for run in runs {
        if let Some(key) = &run.key {
            if let Some(made) = write(run, key) {
                out.append(&mut blank);
                out.extend(made);
            }
            continue;
        }
        for at in run.lines.clone() {
            let text = line(lines, at);
            if !is_blank(text) {
                out.append(&mut blank);
                out.push(text.to_string());
            } else if blank.is_empty() || ends == at {
                blank.push(text.to_string());
                ends = at + 1;
            }
        }
    }
    out
}

/// The lines of `run`, whose value is the list `was`, with the list `names`.
/// One that has a line for each element keeps those that stay, with their
/// comments, and gets the others at its end. Any other is written whole.
pub fn with_list(lines: &[&str], run: &Run, was: &[String], names: &[String]) -> Vec<String> {
    let Some(key) = &run.key else {
        return whole(lines, run.lines.clone());
    };
    let mut out = whole(lines, run.lines.start..key.line);
    let added = names.iter().filter(|x| !was.contains(x));
    let (first, last) = (line(lines, key.line), line(lines, run.lines.end - 1));
    if let Some(elements) = &key.elements {
        let mut indent = "    ";
        out.push(first.to_string());
        out.extend(kept(lines, elements, &mut |run, key| {
            if !key.names.iter().all(|x| names.contains(x)) {
                return None;
            }
            indent = &lines[key.line][..key.value.start];
            Some(whole(lines, run.lines.clone()))
        }));
        out.extend(added.map(|x| format!("{indent}{},", quote(x.as_bytes()))));
        out.push(last.to_string());
        return out;
    }
    let stay = was.iter().filter(|x| names.contains(x));
    let names: Vec<String> = stay.chain(added).cloned().collect();
    let (before, after) = (&first[..key.value.start], &last[key.value.end..]);
    out.extend(list(before, &names, after));
    out
}

/// A list between `before` and `after`: on one line where it fits, or else
/// with each name on its own, and `after` on the first.
pub fn list(before: &str, names: &[String], after: &str) -> Vec<String> {
    let names: Vec<String> = names.iter().map(|x| quote(x.as_bytes())).collect();
    let one = format!("{before}[{}]{after}", names.join(", "));
    if one.len() <= WIDTH || names.len() < 2 {
        return vec![one];
    }
    let mut out = vec![format!("{before}[{after}")];
    out.extend(names.iter().map(|x| format!("    {x},")));
    out.push("]".to_string());
    out
}
