//! `nomi.toml` with other lists.
//!
//! Every line outside the tables of the lists stays as it is, and in one so
//! does a key whose names do not change, with its comments. The keys of
//! `[dependencies]` are written as `nomi add` writes that table.

use std::collections::BTreeMap;
use std::path::Path;

use nomi_project::layout::{find, is_blank, is_spaced, kept, line, whole, Key, Run, Table};
use nomi_project::manifest::{Effects, Manifest, Requirement};
use nomi_project::packages::table;
use nomi_project::Settings;
use nomi_text::quote::quote;

use crate::lists::{changes, quoted};
use crate::names::WIDTH;

/// A key of a table, with the names that its list has now and had.
struct Row {
    path: String,
    /// It as the table writes it where it is new.
    text: String,
    names: Vec<String>,
    was: Vec<String>,
    /// It stays as the file has it, and is added to none.
    is_kept: bool,
}

/// `text`, which is the manifest at `path`, with `to` as its lists, and the
/// tables of those alone.
pub fn written(
    path: &Path,
    text: &str,
    to: &Effects,
    settings: &Settings,
) -> Result<(String, String), String> {
    let hand = "edit its [effects] tables by hand";
    let read = |text: &str| Manifest::parse(path, text, settings);
    let was = read(text).map_err(|x| format!("the file does not parse ({x}); {hand}"))?;
    let (edited, entries) = with_entries(path, text, (&was.dependencies, to), settings)?;
    let was = was.effects.unwrap_or_default();
    let end = if edited.contains("\r\n") { "\r" } else { "" };
    let lines: Vec<&str> = edited.split('\n').collect();
    let tables = tables(&lines, &was, to);
    let blank = || vec![String::new()];
    let joined = |a: Vec<String>, b: Vec<String>| match a.is_empty() || b.is_empty() {
        true => [a, b].concat(),
        false => [a, blank(), b].concat(),
    };
    // A table that the file does not have goes after the one before it, or
    // before the first that the file has.
    let mut all = entries;
    let mut pending = Vec::new();
    let mut placed: Vec<(&Table, Vec<String>)> = Vec::new();
    for (at, text) in &tables {
        all = joined(all, text.clone());
        match (at, placed.last_mut()) {
            (Some(at), None) => {
                placed.push((at, joined(std::mem::take(&mut pending), text.clone())))
            }
            (Some(at), Some(_)) => placed.push((at, text.clone())),
            (None, None) => pending = joined(pending, text.clone()),
            (None, Some(last)) => last.1 = joined(std::mem::take(&mut last.1), text.clone()),
        }
    }
    let ended = |x: Vec<String>| x.into_iter().map(|x| x + end).collect::<Vec<_>>();
    let mut lines: Vec<String> = lines.iter().map(|x| x.to_string()).collect();
    if !pending.is_empty() {
        let mut out = edited.clone();
        if !out.is_empty() {
            let is_ended = out.ends_with('\n');
            out += &format!("{end}\n").repeat(if is_ended { 1 } else { 2 });
        }
        out += &format!("{}\n", ended(pending).join("\n"));
        lines = out.split('\n').map(str::to_string).collect();
    }
    // The last first, so that the lines of the others stay where they are.
    placed.sort_by_key(|x| std::cmp::Reverse(x.0.header));
    for (at, text) in placed {
        let mut start = at.header;
        while text.is_empty() && start > 0 && is_blank(&lines[start - 1]) {
            start -= 1;
        }
        lines.splice(start..at.end, ended(text));
    }
    let edited = lines.join("\n");
    let read = read(&edited);
    let read = read.map_err(|x| format!("the edited file does not parse ({x}); {hand}"))?;
    if !changes(read.effects.as_ref(), to).is_empty() {
        return Err(format!(
            "the edited file does not hold the tables written; {hand}"
        ));
    }
    Ok((edited, format!("{}\n", all.join("\n"))))
}

/// `text` with the lists of `to` on the entries of its `[dependencies]`, and
/// that table when it changes. A list that has the names it had keeps their
/// order.
fn with_entries(
    path: &Path,
    text: &str,
    (was, to): (&[Requirement], &Effects),
    settings: &Settings,
) -> Result<(String, Vec<String>), String> {
    let none = BTreeMap::new();
    let of = to.dependencies.as_ref();
    let of = of.map_or([&none, &none], |x| [&x.entries, &x.entries_in_tests]);
    let is_there = |key: &&String| was.iter().any(|x| x.name == **key);
    if let Some(key) = of.iter().flat_map(|x| x.keys()).find(|x| !is_there(x)) {
        return Err(format!(
            "[dependencies] has no entry {key} to hold its effects; add it with nomi add"
        ));
    }
    let set = |list: &BTreeMap<String, Vec<String>>, key: &str, had: &Option<Vec<String>>| {
        let names = list.get(key)?;
        let had = had.as_ref().filter(|x| is_same(x, names));
        Some(had.unwrap_or(names).clone())
    };
    let entry = |x: &Requirement| Requirement {
        effects: set(of[0], &x.name, &x.effects),
        effects_in_tests: set(of[1], &x.name, &x.effects_in_tests),
        ..x.clone()
    };
    let now: Vec<Requirement> = was.iter().map(entry).collect();
    if now == *was {
        return Ok((text.to_string(), Vec::new()));
    }
    let edited = table::write(path, text, (was, &now), settings)?;
    let lines: Vec<&str> = edited.split('\n').collect();
    let at = find(&lines, &[table::TABLE]);
    let at = at.map_or_else(Vec::new, |x| whole(&lines, x.header..x.end));
    Ok((edited, at))
}

fn is_same(a: &[String], b: &[String]) -> bool {
    a.len() == b.len() && a.iter().all(|x| b.contains(x))
}

/// Each table of the lists in order: where the file has it, and its lines, of
/// which there are none when it goes.
fn tables(lines: &[&str], was: &Effects, to: &Effects) -> Vec<(Option<Table>, Vec<String>)> {
    let row = |path: &str, was: &[String], names: &[String]| Row {
        path: path.to_string(),
        text: path.to_string(),
        names: names.to_vec(),
        was: was.to_vec(),
        is_kept: false,
    };
    let required = || Row {
        is_kept: true,
        ..row("entries_required", &[], &[])
    };
    let in_tests = |was: &[String], names: &[String]| {
        let row = row("effects_in_tests", was, names);
        Some(row).filter(|_| !names.is_empty())
    };
    let mut out = Vec::new();
    let mut add = |path: &[&str], rows: Option<Vec<Row>>, is_needed: bool| {
        let at = find(lines, path);
        let rows = rows.filter(|_| is_needed || at.is_some());
        let header = format!("[{}]", path.join("."));
        let text = rows.map(|x| table_lines(lines, at.as_ref(), header, &x));
        out.push((at, text.unwrap_or_default()));
    };
    let had = was.own.clone().unwrap_or_default();
    let own = to.own.as_ref().map(|to| {
        let mut rows = vec![required(), row("effects", &had.effects, &to.effects)];
        rows.extend(in_tests(&had.effects_in_tests, &to.effects_in_tests));
        rows
    });
    add(&["effects", "self"], own, true);
    let modules = to.own.as_ref().map(|to| {
        let all = to.modules.iter().flatten();
        let had = had.modules.unwrap_or_default();
        let row = |(key, names): (&String, &Vec<String>)| Row {
            text: quote(key.as_bytes()),
            ..row(key, had.get(key).map_or(&[], |x| x), names)
        };
        all.map(row).collect()
    });
    let is_needed = to.own.as_ref().is_some_and(|x| x.modules.is_some());
    add(&["effects", "self", "modules"], modules, is_needed);
    let had = was.dependencies.clone().unwrap_or_default();
    let deps = to.dependencies.as_ref();
    let is_needed = deps.is_some_and(|x| {
        x.effects.is_some() || !x.effects_in_tests.is_empty() || x.entries_required
    });
    let deps = deps.map(|to| {
        let mut rows = vec![required()];
        let ceiling = to.effects.as_ref();
        let was = had.effects.unwrap_or_default();
        rows.extend(ceiling.map(|x| row("effects", &was, x)));
        rows.extend(in_tests(&had.effects_in_tests, &to.effects_in_tests));
        rows
    });
    add(&["effects", "dependencies"], deps, is_needed);
    out
}

/// The lines of the table `at` with `rows`. A key that is not among them goes,
/// and those that the file does not have follow the others.
fn table_lines(lines: &[&str], at: Option<&Table>, header: String, rows: &[Row]) -> Vec<String> {
    let body = at.map_or(&[][..], |x| &x.body);
    let mut out = vec![at.map_or(header, |x| line(lines, x.header).to_string())];
    let mut there = Vec::new();
    out.extend(kept(lines, body, &mut |run, key| {
        let [name] = &key.names[..] else { return None };
        let row = rows.iter().find(|x| x.path == *name)?;
        there.push(name.clone());
        if row.is_kept || is_same(&row.was, &row.names) {
            return Some(whole(lines, run.lines.clone()));
        }
        Some(value_lines(lines, run, key, row))
    }));
    let added = rows
        .iter()
        .filter(|x| !x.is_kept && !there.contains(&x.path));
    let added: Vec<_> = added
        .flat_map(|x| list_lines(&format!("{} = ", x.text), &x.names, ""))
        .collect();
    if is_spaced(lines, body) && !added.is_empty() && out.len() > 1 {
        out.push(String::new());
    }
    [out, added].concat()
}

/// The lines of a key with another list. One that has a line for each element
/// keeps those that stay, with their comments, and gets the others at its end.
/// Any other is written whole.
fn value_lines(lines: &[&str], run: &Run, key: &Key, row: &Row) -> Vec<String> {
    let mut out = whole(lines, run.lines.start..key.line);
    let added = row.names.iter().filter(|x| !row.was.contains(x));
    let (first, last) = (line(lines, key.line), line(lines, run.lines.end - 1));
    if let Some(elements) = &key.elements {
        let mut indent = "    ";
        out.push(first.to_string());
        out.extend(kept(lines, elements, &mut |run, key| {
            if !key.names.iter().all(|x| row.names.contains(x)) {
                return None;
            }
            indent = &lines[key.line][..key.value.start];
            Some(whole(lines, run.lines.clone()))
        }));
        out.extend(added.map(|x| format!("{indent}{},", quote(x.as_bytes()))));
        out.push(last.to_string());
        return out;
    }
    let names = row.was.iter().filter(|x| row.names.contains(x));
    let names: Vec<String> = names.chain(added).cloned().collect();
    let (before, after) = (&first[..key.value.start], &last[key.value.end..]);
    out.extend(list_lines(before, &names, after));
    out
}

/// A list between `before` and `after`: on one line where it fits, or else
/// with each name on its own, and `after` on the first.
fn list_lines(before: &str, names: &[String], after: &str) -> Vec<String> {
    let one = format!("{before}[{}]{after}", quoted(names));
    if one.len() <= WIDTH || names.len() < 2 {
        return vec![one];
    }
    let mut out = vec![format!("{before}[{after}")];
    out.extend(
        names
            .iter()
            .map(|x| format!("    {},", quote(x.as_bytes()))),
    );
    out.push("]".to_string());
    out
}
