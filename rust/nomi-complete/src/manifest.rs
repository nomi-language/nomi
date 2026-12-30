//! What completes in a `nomi.toml` and in a `nomi-workspace.toml`
//! (internal/lsp, manifest.go and manifest_workspace.go).
//!
//! In a manifest that is the names of the effect lists, the entries of
//! `[effects.self.modules]`, and the `effects` key of an entry of
//! `[dependencies]`.

use std::ops::Range;
use std::sync::Arc;

use nomi_effects::lists::key;
use nomi_effects::{std_names, Reach};
use nomi_project::layout::{self, Run};
use nomi_project::lines;
use nomi_syntax::token::Pos;
use nomi_text::quote::quote;

use crate::text::Offsets;
use crate::{Item, ItemKind};

/// A place in a manifest.
#[derive(Clone, Copy)]
pub struct InManifest<'a> {
    pub text: &'a str,
    pub pos: Pos,
    /// Whether it is a `nomi-workspace.toml`.
    pub is_workspace: bool,
    /// What the programs of the project reach, when they check. It is asked
    /// for only where an item says it.
    pub reach: &'a dyn Fn() -> Option<Arc<Reach>>,
}

/// The items at a place, in order.
pub fn manifest(asked: &InManifest) -> Vec<Item> {
    let Some(place) = ManifestPlace::of(asked.text, asked.pos) else {
        return Vec::new();
    };
    if asked.is_workspace {
        return place.workspace_keys(asked.text);
    }
    if place.list().is_some() {
        return place.names();
    }
    if place.is_module() {
        return place.modules(asked);
    }
    match (&place.table()[..], &*place.key) {
        (["dependencies"], entry) if !entry.is_empty() => {
            place.effects_key(entry, asked).into_iter().collect()
        }
        _ => Vec::new(),
    }
}

/// Where a place in a manifest is, by the lines of its text.
pub struct ManifestPlace<'a> {
    pub line: &'a str,
    /// The cursor, in the line.
    at: usize,
    /// Where the line starts.
    start: usize,
    /// None before the first header.
    table: Option<Vec<String>>,
    /// The key whose value the cursor is in, or "".
    key: String,
}

impl<'a> ManifestPlace<'a> {
    pub fn of(text: &'a str, pos: Pos) -> Option<ManifestPlace<'a>> {
        let row = pos.line as usize;
        let start = Offsets::new(text).of(Pos::new(pos.line, 1))?;
        let line = text[start..].split('\n').next()?;
        let at = (pos.col as usize).saturating_sub(1).min(line.len());
        let all: Vec<&str> = text.split('\n').collect();
        let table = lines::table_at(text, pos.line);
        let body = match &table {
            Some(path) => {
                let path: Vec<&str> = path.iter().map(String::as_str).collect();
                layout::find(&all, &path).map_or(Vec::new(), |x| x.body)
            }
            None => layout::top(&all),
        };
        let holds = |run: &Run| {
            let key = run.key.as_ref()?;
            let [name] = &key.names[..] else {
                return None;
            };
            let is_first = row == key.line + 1;
            // A key that has no `=` yet has no value.
            let is_after = key.value.start > 0 && at > key.value.start;
            let is_in = is_first && is_after || key.line + 1 < row && row <= run.lines.end;
            is_in.then(|| name.clone())
        };
        Some(ManifestPlace {
            line,
            at,
            start,
            key: body
                .iter()
                .filter_map(holds)
                .next_back()
                .unwrap_or_default(),
            table,
        })
    }

    /// The list of effects that it is in, one of [`key`], and the entry that
    /// the list is of, or "".
    pub fn list(&self) -> Option<(&'static str, &str)> {
        let of_entry = |name: &str| match name {
            "effects" => Some(key::ENTRY),
            "effects_in_tests" => Some(key::ENTRY_IN_TESTS),
            _ => None,
        };
        match (&self.table()[..], &*self.key) {
            (["effects", "self"], "effects") => Some((key::OWN_EFFECTS, "")),
            (["effects", "self"], "effects_in_tests") => Some((key::OWN_IN_TESTS, "")),
            (["effects", "dependencies"], "effects") => Some((key::DEPENDENCIES_EFFECTS, "")),
            (["effects", "dependencies"], "effects_in_tests") => {
                Some((key::DEPENDENCIES_IN_TESTS, ""))
            }
            (["effects", "self", "modules"], module) if !module.is_empty() => {
                Some((key::MODULES, module))
            }
            (["dependencies"], entry) if !entry.is_empty() => {
                Some((of_entry(inline_key(self.before()))?, &self.key))
            }
            (["dependencies", entry], name) => Some((of_entry(name)?, entry)),
            _ => None,
        }
    }

    /// Whether it is where `[effects.self.modules]` names a module.
    pub fn is_module(&self) -> bool {
        let is_there = self.table()[..] == ["effects", "self", "modules"];
        is_there && self.key.is_empty() && !self.before().contains('=')
    }

    /// The key before the first table whose value it is in, or None below
    /// that.
    pub fn top_key(&self) -> Option<&str> {
        self.table.is_none().then_some(&*self.key)
    }

    /// The string on its line that it is in, and where that is there with its
    /// quotes.
    pub fn quoted(&self) -> Option<(&'a str, Range<usize>)> {
        let mut from = 0;
        loop {
            let start = from + self.line[from..].find(['"', '\'', '#'])?;
            let mark = self.line[start..].chars().next()?;
            if mark == '#' {
                return None;
            }
            let end = start + 1 + self.line[start + 1..].find(mark)?;
            if start <= self.at && self.at <= end {
                return Some((&self.line[start + 1..end], start..end + 1));
            }
            from = end + 1;
        }
    }

    fn table(&self) -> Vec<&str> {
        let names = self.table.iter().flatten();
        names.map(String::as_str).collect()
    }

    fn before(&self) -> &'a str {
        &self.line[..self.at]
    }

    /// Where the word that is typed starts, after the last of `marks`.
    fn word(&self, marks: &[char]) -> usize {
        self.before().rfind(marks).map_or(0, |x| x + 1)
    }

    fn item(&self, label: &str, kind: ItemKind, from: usize, to: usize) -> Item {
        Item::plain(label, kind, self.start + from, self.start + to)
    }

    /// The word of a list or of a key, and whether a quote is before it.
    fn quoted_word(&self) -> (usize, bool) {
        let start = self.word(&['"', '[', ',', ' ', '\t']);
        (start, self.line[..start].ends_with('"'))
    }

    /// The modules of std, in a list of effects.
    fn names(&self) -> Vec<Item> {
        let (start, is_quoted) = self.quoted_word();
        let item = |name| {
            let mut out = self.item(name, ItemKind::Module, start, self.at);
            if !is_quoted {
                out.text = quote(name.as_bytes());
            }
            out
        };
        std_names().map(item).collect()
    }

    /// The modules of the project that `[effects.self.modules]` has no entry
    /// for, each with the effects that its files have.
    fn modules(&self, asked: &InManifest) -> Vec<Item> {
        let (mut start, is_quoted) = self.quoted_word();
        let mut end = self.at;
        let is_whole = !self.line[self.at..].contains('=');
        if is_whole && is_quoted {
            start -= 1;
            end += usize::from(self.line[end..].starts_with('"'));
        }
        let of = (asked.reach)().map(|x| x.of_modules()).unwrap_or_default();
        let is_new = |name: &str| {
            let path = ["effects", "self", "modules", name];
            lines::of_key(asked.text, &path).is_none()
        };
        let new = of.into_iter().filter(|x| is_new(&x.0));
        let item = |(name, effects): (String, Vec<String>)| {
            let mut out = self.item(&name, ItemKind::Folder, start, end);
            let quoted = quote(name.as_bytes());
            if is_whole {
                out.text = layout::list(&format!("{quoted} = "), &effects, "").join("\n");
                let mark = if is_quoted { "\"" } else { "" };
                out.filter = Some(format!("{mark}{name}"));
            } else if !is_quoted {
                out.text = quoted;
            }
            out
        };
        new.map(item).collect()
    }

    /// The key `effects` with what `entry` reaches, where the inline table of
    /// that has a place for a key and none by that name.
    fn effects_key(&self, entry: &str, asked: &InManifest) -> Option<Item> {
        let before = self.before().trim_end_matches([' ', '\t']);
        let rest = without_key(before);
        let is_key = rest.trim_end_matches([' ', '\t']).ends_with(['{', ',']);
        if !is_key || has_effects(self.line) {
            return None;
        }
        let entries = (asked.reach)()?.of_entries();
        let of = entries.into_iter().find(|x| x.key == entry)?;
        let effects: Vec<String> = of.effects.iter().map(|x| quote(x.as_bytes())).collect();
        let text = format!("effects = [{}]", effects.join(", "));
        let mut out = self.item("effects", ItemKind::Property, rest.len(), before.len());
        out.detail.clone_from(&text);
        out.text = text;
        Some(out)
    }

    /// The keys of a workspace that `text` does not have.
    fn workspace_keys(&self, text: &str) -> Vec<Item> {
        if self.table.is_some() || !self.key.is_empty() || self.before().contains('=') {
            return Vec::new();
        }
        let start = self.word(&[' ', '\t', '[']);
        let start = start - usize::from(self.line[..start].ends_with('['));
        let new = nomi_project::workspace::keys().filter(|x| lines::of_key(text, &[*x]).is_none());
        let item = |name: &str| {
            let mut out = self.item(name, ItemKind::Property, start, self.at);
            out.text = format!("{name} = []");
            out
        };
        new.map(item).collect()
    }
}

/// `text` without the bare key that ends it.
fn without_key(text: &str) -> &str {
    text.trim_end_matches(|x: char| x.is_ascii_lowercase() || x == '_')
}

/// The key of an inline table whose list is open at the end of `before`, or
/// "".
fn inline_key(before: &str) -> &str {
    let list = before.rsplit_once('[').filter(|x| !x.1.contains(']'));
    let key = list.and_then(|x| x.0.trim_end_matches([' ', '\t']).strip_suffix('='));
    let key = key.unwrap_or_default().trim_end_matches([' ', '\t']);
    &key[without_key(key).len()..]
}

/// Whether `line` has a key `effects`.
fn has_effects(line: &str) -> bool {
    line.match_indices("effects").any(|(at, name)| {
        let before = line[..at].chars().next_back();
        let is_start = before.is_none_or(|x| x.is_whitespace() || "{,".contains(x));
        is_start && line[at + name.len()..].trim_start().starts_with('=')
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The items at the `|` of a text.
    fn at(text: &str, is_workspace: bool) -> Vec<Item> {
        let (before, after) = text.split_once('|').expect("a cursor");
        let text = format!("{before}{after}");
        let line = before.rsplit('\n').next().unwrap_or_default();
        let row = before.matches('\n').count();
        manifest(&InManifest {
            text: &text,
            pos: Pos::new(row as u32 + 1, line.len() as u32 + 1),
            is_workspace,
            reach: &|| None,
        })
    }

    #[test]
    fn a_list_of_effects_has_the_modules_of_std() {
        let has = |text: &str| {
            let all = at(text, false);
            let found = all.into_iter().find(|x| x.label == "std::fs");
            found.map(|x| (x.text, x.end - x.start))
        };
        let own = "[effects.self]\neffects = [";
        let quoted = Some(("std::fs".to_string(), 3));
        assert_eq!(has(&format!("{own}\"std|")), quoted);
        assert_eq!(has(&format!("{own}|]")), Some(("\"std::fs\"".into(), 0)));
        assert_eq!(has(&format!("{own}\n  \"std|\"\n]")), quoted);
        assert_eq!(has("[effects.self.modules]\nshop = [\"std|"), quoted);
        assert_eq!(has("[dependencies.sql]\neffects = [\"std|"), quoted);
        let inline = "[dependencies]\nsql = { dir = \"../sql\", effects = [\"std|";
        assert_eq!(has(inline), quoted);
        for other in ["[package]\nname = \"|\"", "[effects.self]\n|", "|"] {
            assert_eq!(has(other), None, "{other}");
        }
    }

    #[test]
    fn a_workspace_has_the_keys_that_it_lacks() {
        let labels = |text: &str| -> Vec<String> {
            let all = at(text, true).into_iter();
            all.map(|x| x.text).collect()
        };
        assert_eq!(labels("|"), ["members = []", "exclude = []"]);
        assert_eq!(labels("members = [\"a\"]\nex|"), ["exclude = []"]);
        assert!(labels("members = [|]").is_empty());
    }

    #[test]
    fn a_key_is_found_by_its_whole_name() {
        assert!(has_effects("a = { effects=[] }"));
        assert!(!has_effects("a = { effects_in_tests = [] }"));
        assert_eq!(inline_key("a = { effects = [\"x\", "), "effects");
        assert_eq!(inline_key("a = { effects = [] "), "");
    }
}
