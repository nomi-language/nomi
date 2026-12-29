//! The names in the lists of a `nomi.toml`, for an editor that shows it
//! (internal/lsp, manifest_reach.go): the calls that need one, and those that
//! nothing needs.

use std::path::Path;

use nomi_project::manifest::Effects;
use nomi_project::{lines, Manifest, Settings};
use nomi_text::quote::quote;

use crate::fix::{fix, Fix};
use crate::lists::{changes, held, key, Change};
use crate::reach::{Reach, Why};

/// A name that a list holds and nothing needs there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unused {
    /// The line, and the columns that the name is between with its quotes,
    /// from 1.
    pub line: u32,
    pub start: u32,
    pub end: u32,
    pub message: String,
    /// What takes it out. None when the text has to be edited by hand.
    pub fix: Option<Fix>,
}

impl Reach {
    /// The names in `text`, the project's manifest at `path` as an editor has
    /// it, that `nomi effects --check` calls unused. There are none of one that
    /// does not read.
    pub fn unused(&self, path: &Path, text: &str, settings: &Settings) -> Vec<Unused> {
        let manifest = Manifest::parse(path, text, settings).ok();
        let Some(lists) = manifest.and_then(|x| x.effects) else {
            return Vec::new();
        };
        let tight = self.tightest_for(Some(&lists));
        let all = held(&changes(Some(&lists), &tight), Some(&lists));
        let gone = all.iter().filter(|x| !x.is_added && !x.name.is_empty());
        let one = |x: &Change| {
            let line = lines::of_entry(text, &x.name, &path_of(x))?;
            let held = text.split('\n').nth(line as usize - 1)?;
            let quoted = quote(x.name.as_bytes());
            let found = held.find(&quoted).map(|at| (at, at + quoted.len()));
            let (start, end) = found.unwrap_or((0, held.len()));
            let (message, title, to) = without(&lists, tight.clone(), x);
            Some(Unused {
                line,
                start: start as u32 + 1,
                end: end as u32 + 1,
                fix: fix(path, text, &title, &to, settings),
                message,
            })
        };
        gone.filter_map(one).collect()
    }

    /// The calls that the effect `name` is in `list` for, one of [`key`], or in
    /// its entry `entry`.
    pub fn needed_by(&self, list: &str, entry: &str, name: &str) -> Vec<Why> {
        let is_needed = |x: &Why| {
            let is_own = x.package == self.project;
            match list {
                key::OWN_EFFECTS | key::OWN_IN_TESTS => is_own,
                key::MODULES => is_own && x.import == entry,
                key::ENTRY | key::ENTRY_IN_TESTS => x.through.iter().any(|x| x == entry),
                _ => !is_own,
            }
        };
        let mut all = self.why(name).unwrap_or_default();
        all.retain(is_needed);
        all
    }
}

/// Says that [`Reach::needed_by`] is of no call.
pub fn nothing_has(list: &str, entry: &str, name: &str) -> String {
    match list {
        key::OWN_EFFECTS | key::OWN_IN_TESTS => {
            format!("nothing in this package's own code has the effect {name}")
        }
        key::MODULES => format!("nothing in {entry} has the effect {name}"),
        key::ENTRY | key::ENTRY_IN_TESTS => {
            format!("nothing the project reaches through {entry} has the effect {name}")
        }
        _ => format!("no dependency has the effect {name}"),
    }
}

/// The keys that lead to the list that `of` is in.
fn path_of(of: &Change) -> Vec<&str> {
    let entry = &*of.entry;
    match of.list {
        key::MODULES => vec!["effects", "self", "modules", entry],
        key::ENTRY => vec!["dependencies", entry, "effects"],
        key::ENTRY_IN_TESTS => vec!["dependencies", entry, "effects_in_tests"],
        list => list.split('.').collect(),
    }
}

/// What an editor says of `gone`, a name that `lists` hold and `tight` do not,
/// the title of its fix, and the lists that this writes. A name that the tests
/// alone need moves to the list that is for them.
fn without(lists: &Effects, mut tight: Effects, gone: &Change) -> (String, String, Effects) {
    let (name, entry) = (&gone.name, &gone.entry);
    let mut to = lists.clone();
    let mut message = nothing_has(gone.list, entry, name);
    if gone.list == key::MODULES {
        let modules = to.own.as_mut().and_then(|x| x.modules.as_mut());
        if let Some(names) = modules.and_then(|x| x.get_mut(entry)) {
            names.retain(|x| x != name);
        }
        let title = format!("Remove {name} from the entry for {entry}");
        return (message, title, to);
    }
    let list = gone.list.rsplit('.').next().unwrap_or_default();
    let mut title = format!("Remove {name} from {list}");
    if !entry.is_empty() {
        title += &format!(" of {entry}");
    }
    let (needed, needed_in_tests) = pair(&mut tight, gone);
    let (run, in_tests) = pair(&mut to, gone);
    if list == "effects_in_tests" {
        in_tests.retain(|x| x != name);
        if needed.contains(name) {
            message = format!("effects already allows {name} to the tests");
        }
    } else {
        run.retain(|x| x != name);
        if needed_in_tests.contains(name) {
            if !in_tests.contains(name) {
                in_tests.push(name.clone());
                title = format!("Move {name} to effects_in_tests");
            }
            message =
                format!("only the tests have the effect {name}, which effects_in_tests is for");
        }
    }
    let is_empty = in_tests.is_empty();
    if let Some(of) = to.dependencies.as_mut().filter(|_| is_empty) {
        of.entries_in_tests.remove(entry);
    }
    (message, title, to)
}

/// The list that `of` is in and the one beside it: what may be had, and what
/// the tests may have.
fn pair<'e>(lists: &'e mut Effects, of: &Change) -> (&'e mut Vec<String>, &'e mut Vec<String>) {
    if of.list.starts_with(key::OWN) {
        let own = lists.own.get_or_insert_default();
        return (&mut own.effects, &mut own.effects_in_tests);
    }
    let deps = lists.dependencies.get_or_insert_default();
    if of.entry.is_empty() {
        let effects = deps.effects.get_or_insert_default();
        return (effects, &mut deps.effects_in_tests);
    }
    let entry = || of.entry.clone();
    let run = deps.entries.entry(entry()).or_default();
    (run, deps.entries_in_tests.entry(entry()).or_default())
}
