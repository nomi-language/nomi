//! The edit of `nomi.toml` that allows what its lists refuse, or that writes
//! an entry they require, for a tool to offer.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use nomi_project::manifest::Effects;
use nomi_project::Settings;
use nomi_text::quote::quote;

use crate::lists::{List, Refusal};
use crate::program::Program;
use crate::write::written;

/// A line and a column, both from 1.
type At = (u32, u32);

/// The text between two places of the file at `path` replaced by `text`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fix {
    pub title: String,
    pub path: PathBuf,
    pub start: At,
    pub end: At,
    pub text: String,
}

impl Fix {
    /// The fix that makes `new` of `old`, the text of the file at `path`. None
    /// when they are the same.
    pub fn between(path: &Path, title: &str, old: &str, new: &str) -> Option<Fix> {
        let (start, end, text) = edit(old, new)?;
        Some(Fix {
            title: title.to_string(),
            path: path.to_path_buf(),
            start,
            end,
            text,
        })
    }
}

/// The fixes of a program's refusals. Those of one list and one effect are the
/// same, and it is made once.
#[derive(Default)]
pub(crate) struct Fixes(HashMap<(List, String), Option<Fix>>);

impl Fixes {
    /// The fix that adds what the help of `x` says to add, to each list of the
    /// project that `x` is over.
    pub fn of(&mut self, program: &Program, x: &Refusal) -> Option<Fix> {
        let name = &x.call.name;
        let entry = x.entry.as_deref().unwrap_or_default();
        let in_tests = if x.is_tests { " in tests" } else { "" };
        let who = match x.list {
            List::Declared => return None,
            List::Own if x.is_tests => "this package's tests".to_string(),
            List::Own => "this package".to_string(),
            List::OwnEntry => entry.to_string(),
            List::Entry => format!("{}{in_tests}", x.call.home.through.first()?),
            List::Dependencies => format!("dependencies{in_tests}"),
        };
        let title = format!("Allow {name} for {who} in nomi.toml");
        let made = self.0.entry((x.list, title));
        let make = |(_, title): &(List, String)| program.fix(title, &allowing(x, program.lists()?));
        made.or_insert_with_key(make).clone()
    }
}

/// `lists` with the effect of `x` in each that `x` is over.
fn allowing(x: &Refusal, lists: &Effects) -> Effects {
    let mut out = lists.clone();
    let add = |to: &mut Vec<String>| {
        if !to.contains(&x.call.name) {
            to.push(x.call.name.clone());
        }
    };
    let own = out.own.get_or_insert_default();
    let of = out.dependencies.get_or_insert_default();
    if let (List::OwnEntry, Some(key)) = (x.list, &x.entry) {
        let modules = own.modules.get_or_insert_default();
        add(modules.entry(key.clone()).or_default());
    }
    if let (List::Entry, Some(key)) = (x.list, x.call.home.through.first()) {
        let entries = match x.is_tests {
            true => &mut of.entries_in_tests,
            false => &mut of.entries,
        };
        add(entries.entry(key.clone()).or_default());
    }
    let is_entry = matches!(x.list, List::OwnEntry | List::Entry);
    if !is_entry || x.ceiling_denies {
        add(match (x.list, x.is_tests) {
            (List::Own | List::OwnEntry, false) => &mut own.effects,
            (List::Own | List::OwnEntry, true) => &mut own.effects_in_tests,
            (_, false) => of.effects.get_or_insert_default(),
            (_, true) => &mut of.effects_in_tests,
        });
    }
    // A table that nothing was added to stays out.
    out.own = out
        .own
        .filter(|x| lists.own.is_some() || *x != Default::default());
    let is_there = lists.dependencies.is_some();
    out.dependencies = out
        .dependencies
        .filter(|x| is_there || *x != Default::default());
    out
}

/// `names` as `nomi.toml` has them in a list.
fn listed(names: &[String]) -> String {
    let names: Vec<String> = names.iter().map(|x| quote(x.as_bytes())).collect();
    names.join(", ")
}

impl Program<'_> {
    /// The fix that writes the entry of `module` in `[effects.self.modules]`,
    /// with what `tightest` has for it.
    pub(crate) fn fix_of_module(&self, module: &str, tightest: &Effects) -> Option<Fix> {
        let of = tightest.own.as_ref()?.modules.as_ref()?;
        let names = of.get(module).cloned().unwrap_or_default();
        let (key, list) = (quote(module.as_bytes()), listed(&names));
        let title = format!("Write {key} = [{list}] under [effects.self.modules]");
        let mut to = self.lists()?.clone();
        let modules = to
            .own
            .get_or_insert_default()
            .modules
            .get_or_insert_default();
        modules.insert(module.to_string(), names);
        self.fix(&title, &to)
    }

    /// The fix that writes the `effects` of the entry `key` of
    /// `[dependencies]`, with what `tightest` has for it.
    pub(crate) fn fix_of_entry(&self, key: &str, tightest: &Effects) -> Option<Fix> {
        let of = tightest.dependencies.as_ref()?;
        let names = of.entries.get(key).cloned().unwrap_or_default();
        let mut title = format!(
            "Write effects = [{}] on {key} under [dependencies]",
            listed(&names)
        );
        let mut to = self.lists()?.clone();
        let deps = to.dependencies.get_or_insert_default();
        deps.entries.insert(key.to_string(), names);
        if let Some(names) = of.entries_in_tests.get(key).filter(|x| !x.is_empty()) {
            title += &format!(", with effects_in_tests = [{}]", listed(names));
            deps.entries_in_tests.insert(key.to_string(), names.clone());
        }
        self.fix(&title, &to)
    }

    /// The fix that writes `to` as the lists of the project. None when that
    /// changes nothing, or when the text has to be edited by hand.
    fn fix(&self, title: &str, to: &Effects) -> Option<Fix> {
        let path = &self.project.own().manifest.as_ref()?.path;
        let text = self.settings.text(path).ok()?;
        fix(path, &text, title, to, self.settings)
    }
}

/// The fix that writes `to` as the lists of `text`, the manifest at `path`.
pub(crate) fn fix(
    path: &Path,
    text: &str,
    title: &str,
    to: &Effects,
    settings: &Settings,
) -> Option<Fix> {
    let (edited, _) = written(path, text, to, settings).ok()?;
    Fix::between(path, title, text, &edited)
}

/// The one edit that makes `new` of `old`: the lines from the first that
/// differs to the last.
fn edit(old: &str, new: &str) -> Option<(At, At, String)> {
    let lines = |x: &'_ str| -> Vec<String> {
        // What follows the last line break is a line, if an empty one.
        let all = x.split_inclusive('\n').map(str::to_string);
        let last = (x.is_empty() || x.ends_with('\n')).then(String::new);
        all.chain(last).collect()
    };
    let (a, b) = (lines(old), lines(new));
    let first = a.iter().zip(&b).take_while(|x| x.0 == x.1).count();
    let most = a.len().min(b.len()) - first;
    let same = a.iter().rev().zip(b.iter().rev()).take(most);
    let same = same.take_while(|x| x.0 == x.1).count();
    if old == new {
        return None;
    }
    let (ends, with) = (a.len() - same, b[first..b.len() - same].concat());
    let end = match a.last() {
        // The text's last line has no line break to end the edit after.
        Some(last) if same == 0 => (ends as u32, last.len() as u32 + 1),
        _ => (ends as u32 + 1, 1),
    };
    Some(((first as u32 + 1, 1), end, with))
}

#[cfg(test)]
mod tests {
    use super::edit;

    #[test]
    fn an_edit_is_of_the_lines_that_differ() {
        let of = |old, new| edit(old, new).map(|x| (x.0, x.1, x.2));
        let some = |start, end, text: &str| Some((start, end, text.to_string()));
        assert_eq!(of("a\nb\n", "a\nb\n"), None);
        assert_eq!(of("a\nb\nc\n", "a\nx\nc\n"), some((2, 1), (3, 1), "x\n"));
        assert_eq!(of("a\nc\n", "a\nb\nc\n"), some((2, 1), (2, 1), "b\n"));
        assert_eq!(of("a\nb\nc\n", "a\nc\n"), some((2, 1), (3, 1), ""));
        assert_eq!(of("a\nb", "a\nx\n"), some((2, 1), (2, 2), "x\n"));
    }
}
