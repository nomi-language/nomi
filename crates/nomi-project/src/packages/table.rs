//! A manifest's text with other entries in `[dependencies]`.
//!
//! The text is edited line by line. Every line outside the table stays as it
//! is, and in it so does an entry that does not change, with its comments. An
//! entry that changes keeps its comments and what follows its value on its
//! last line, and one that goes takes its comments along.

use std::collections::BTreeMap;
use std::path::Path;

use nomi_text::quote::quote;

use crate::layout::{find, is_blank, is_spaced, kept, line, whole, Run, Table};
use crate::manifest::{Needs, Requirement};
use crate::problem::Problem;
use crate::version::is_commit;
use crate::Settings;

/// The name of the table that is written.
pub const TABLE: &str = "dependencies";

/// `text`, which is the manifest at `path`, with `now` as its dependencies in
/// place of `was`.
pub fn write(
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

/// `text` with `now` in the table in place of `was`. A new entry goes last,
/// after a blank line where blank lines are between the others. A new table
/// goes after `[package]`, and one that is left with nothing goes. The lines
/// that are written end as the file's do.
fn edit(text: &str, was: &[Entry], now: &[Entry]) -> Result<String, String> {
    let end = if text.contains("\r\n") { "\r" } else { "" };
    let lines: Vec<&str> = text.split('\n').collect();
    let table = find(&lines, &[TABLE]);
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
    let mut body = kept(&lines, runs, &mut |run, key| {
        let [name] = &key.names[..] else {
            return Some(whole(&lines, run.lines.clone()));
        };
        let now = wanted.get(name)?;
        if old.get(name) == Some(now) {
            return Some(whole(&lines, run.lines.clone()));
        }
        let (first, last) = (line(&lines, key.line), line(&lines, run.lines.end - 1));
        let (start, rest) = (&first[..key.value.start], &last[key.value.end..]);
        let mut out = whole(&lines, run.lines.start..key.line);
        out.push(format!("{start}{now}{rest}"));
        Some(out)
    });
    let added = now.iter().filter(|x| !old.contains_key(&x.name));
    let added: Vec<_> = added.map(|x| format!("{} = {}", x.name, x.value)).collect();
    if is_spaced(&lines, runs) && !added.is_empty() && !body.is_empty() {
        body.push(String::new());
    }
    body.extend(added);
    if !body.is_empty() {
        let header = table.as_ref().map(|x| line(&lines, x.header).to_string());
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
        None => match find(&lines, &["package"]) {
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
