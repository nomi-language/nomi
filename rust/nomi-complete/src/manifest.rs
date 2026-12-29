//! What completes in a `nomi.toml` and in a `nomi-workspace.toml`
//! (internal/lsp, manifest.go and manifest_workspace.go).
//!
//! In a manifest that is the names of the effect lists, the entries of
//! `[effects.self.modules]`, and the `effects` key of an entry of
//! `[dependencies]`.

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
    pub reach: &'a dyn Fn() -> Option<Reach>,
}

/// The items at a place, in order.
pub fn manifest(asked: &InManifest) -> Vec<Item> {
    let Some(place) = Place::of(asked) else {
        return Vec::new();
    };
    if asked.is_workspace {
        return place.workspace_keys(asked.text);
    }
    match (&place.table()[..], &*place.key) {
        (["effects", "self" | "dependencies"], "effects" | "effects_in_tests") => place.names(),
        (["effects", "self", "modules"], "") => match place.before().contains('=') {
            true => Vec::new(),
            false => place.modules(asked),
        },
        (["effects", "self", "modules"], _) => place.names(),
        (["dependencies", _], "effects" | "effects_in_tests") => place.names(),
        (["dependencies"], entry) if !entry.is_empty() => match inline_key(place.before()) {
            "effects" | "effects_in_tests" => place.names(),
            _ => place.effects_key(entry, asked).into_iter().collect(),
        },
        _ => Vec::new(),
    }
}

/// Where the cursor is, by the lines of the text.
struct Place<'a> {
    line: &'a str,
    /// The cursor, in the line.
    at: usize,
    /// Where the line starts.
    start: usize,
    /// None before the first header.
    table: Option<Vec<String>>,
    /// The key whose value the cursor is in, or "".
    key: String,
}

impl<'a> Place<'a> {
    fn of(asked: &InManifest<'a>) -> Option<Place<'a>> {
        let row = asked.pos.line as usize;
        let start = Offsets::new(asked.text).of(Pos::new(asked.pos.line, 1))?;
        let line = asked.text[start..].split('\n').next()?;
        let at = (asked.pos.col as usize - 1).min(line.len());
        let all: Vec<&str> = asked.text.split('\n').collect();
        let table = lines::table_at(asked.text, asked.pos.line);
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
        Some(Place {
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
