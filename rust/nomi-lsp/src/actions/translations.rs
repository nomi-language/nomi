//! What an editor offers for the catalogs of translations (internal/lsp,
//! catalogs.go, catalog_nouns.go and code_action_plural.go).

use std::fs;
use std::ops::Range;
use std::path::Path;

use nomi_check::diagnostic::Problem;
use nomi_check::rules::keywords::{texts_of, Unworded};
use nomi_complete::InCatalog as Asking;
use nomi_phrase::{
    block, edited, fit_arms, language_name, literal, set_source, Catalog, Entry, Language,
    Translation,
};
use nomi_syntax::ast::NodeKind;
use serde_json::{json, Value};

use super::{Action, Asked, Doc, Shown, QUICK_FIX, REWRITE};
use crate::catalogs::Of;
use crate::checker::root_of;
use crate::position::{Lines, Range as Shows};
use crate::uri;

/// A catalog that a request is of.
pub struct InCatalog<'c, 'a> {
    asked: &'c Asking<'a>,
    uri: &'c str,
    lines: &'c Lines<'c>,
    catalog: Catalog,
}

impl<'c, 'a> InCatalog<'c, 'a> {
    pub fn new(asked: &'c Asking<'a>, uri: &'c str, lines: &'c Lines<'c>) -> InCatalog<'c, 'a> {
        InCatalog {
            asked,
            uri,
            lines,
            catalog: Catalog::read(asked.text),
        }
    }

    fn action<'r>(
        &self,
        title: String,
        kind: &'static str,
        of: Vec<&'r Value>,
        edits: impl IntoIterator<Item = (Range<usize>, String)>,
    ) -> Action<'r> {
        let one = |(place, text): (Range<usize>, String)| {
            let range = { self.lines }.range(self.lines.at(place.start), self.lines.at(place.end));
            json!({"range": range.json(), "newText": text})
        };
        let edits: Vec<Value> = edits.into_iter().map(one).collect();
        Action {
            title,
            kind,
            of,
            is_preferred: None,
            edit: json!({"changes": {self.uri: edits}}),
        }
    }

    /// The fixes of the entries that `range` touches.
    pub fn fixes<'r>(&self, range: &Range<usize>, shown: &[Shown<'r>]) -> Vec<Action<'r>> {
        let entries = self.catalog.entries();
        let mut out = Vec::new();
        for (i, entry) in entries.iter().enumerate() {
            let end = entries.get(i + 1);
            let end = end.map_or(self.asked.text.len(), |x| x.span.start);
            if range.end < entry.span.start || range.start > end {
                continue;
            }
            let Some(of) = Of::new(self.asked, &entry.name) else {
                continue;
            };
            let is_in = |x: &&Shown| {
                let at = self.lines.offset(x.start);
                entry.span.start <= at && at <= end
            };
            let related: Vec<_> = shown.iter().filter(is_in).map(|x| x.json).collect();
            out.extend(self.marked(entry, &of, &related));
            out.extend(match of.is_noun() {
                true => self.formed(entry, &of, related),
                false => self.fitted(entry, &of, related),
            });
        }
        out
    }

    /// Marks a translation current.
    fn marked<'r>(&self, entry: &Entry, of: &Of, related: &[&'r Value]) -> Option<Action<'r>> {
        let has_text = of.is_noun() || entry.text.is_some();
        if !has_text || of.is_current(entry) {
            return None;
        }
        let (name, locale, text) = (&entry.name, self.asked.locale, self.asked.text);
        let new = set_source(text, name, of.text).ok()?;
        let title = format!("Mark the {locale} translation of `{name}` current");
        let edit = difference(text, &new);
        let mut out = self.action(title, QUICK_FIX, related.to_vec(), [edit]);
        out.is_preferred = Some(true);
        Some(out)
    }

    /// Gives a phrase's text the arms that the locale's language needs.
    fn fitted<'r>(&self, entry: &Entry, of: &Of, related: Vec<&'r Value>) -> Option<Action<'r>> {
        let text = entry.text.as_ref()?;
        let body = text.body?;
        let params: Vec<_> = { of.params.iter().flatten() }
            .map(|x| x.0.clone())
            .collect();
        let language = Language::of(self.asked.data, self.asked.locale);
        let edits = fit_arms(&text.text, &params, &language, &self.asked.genders());
        if edits.is_empty() {
            return None;
        }
        let (name, locale) = (&entry.name, self.asked.locale);
        let language = language_name(locale);
        let title = format!("Give the {locale} translation of `{name}` the arms {language} needs");
        let edits = edits.into_iter();
        let edits = edits.map(|(x, text)| (body + x.start..body + x.end, text));
        Some(self.action(title, QUICK_FIX, related, edits))
    }

    /// Gives a noun the forms that the locale's phrases ask for, each a copy of
    /// its nominative for a translator to decline.
    fn formed<'r>(&self, entry: &Entry, of: &Of, related: Vec<&'r Value>) -> Option<Action<'r>> {
        let copied = entry.field("nominative").map_or(of.text, |x| &x.text);
        let mut missing = self.asked.asked_cases();
        missing.retain(|x| entry.field(x).is_none());
        let what = match &missing[..] {
            [] => return None,
            [one] => format!("`{one}` form"),
            _ => "forms".to_string(),
        };
        let ends = entry.values().map(|x| x.span.end);
        let end = ends.fold(entry.span.end, usize::max);
        let one = |x: &String| format!("\n{x} = {}", block(copied));
        let added = missing.iter().map(one).collect();
        let (name, locale) = (&entry.name, self.asked.locale);
        let title =
            format!("Give the {locale} translation of `{name}` the {what} its phrases ask for");
        Some(self.action(title, QUICK_FIX, related, [(end..end, added)]))
    }

    /// For the translation at the byte `at`, its text with an arm for each
    /// plural category of the locale's language, by each parameter that is an
    /// `Int`.
    pub fn plurals<'r>(&self, at: usize) -> Vec<Action<'r>> {
        let mut out = Vec::new();
        for entry in self.catalog.entries() {
            let Some(of) = Of::new(self.asked, &entry.name) else {
                continue;
            };
            let its = of.translations(entry);
            for value in its.filter(|x| x.key.start <= at && at <= x.span.end) {
                let forms = of
                    .translated(value, self.asked)
                    .plural_forms(self.asked.data);
                for (name, text) in forms {
                    let language = language_name(self.asked.locale);
                    let title = format!("Add {language} plural forms for `${name}`");
                    let edit = (value.span.start..value.span.end, literal(&(text + "\n")));
                    out.push(self.action(title, REWRITE, Vec::new(), [edit]));
                }
            }
        }
        out
    }
}

/// The part of `old` that differs from `new`, and what `new` has there.
fn difference(old: &str, new: &str) -> (Range<usize>, String) {
    let same = |x: &((usize, char), char)| x.0 .1 == x.1;
    let both = old.char_indices().zip(new.chars());
    let from = both.take_while(same).map(|x| x.0 .0 + x.0 .1.len_utf8());
    let from = from.last().unwrap_or_default();
    let both = old[from..].chars().rev().zip(new[from..].chars().rev());
    let after = both.take_while(|x| x.0 == x.1).map(|x| x.0.len_utf8());
    let after: usize = after.sum();
    let text = &new[from..new.len() - after];
    (from..old.len() - after, text.to_string())
}

/// For each phrase in the range, the entry that each locale lacks of it, whose
/// text is the source's, with the arms that the locale's language needs, for a
/// translator to translate.
pub fn missing<'r>(doc: &Doc<'r>, shown: &[Shown<'r>], asked: &Asked) -> Vec<Action<'r>> {
    let (sources, program) = (&doc.view.sources, &doc.view.program);
    let Some(package) = sources.package(doc.file) else {
        return Vec::new();
    };
    let Some(data) = sources.locale_data() else {
        return Vec::new();
    };
    let locales = &package.locales;
    let line = |x: &str| super::position(&asked.range[x]).line + 1;
    let mut out = Vec::new();
    for node in doc.nodes {
        let NodeKind::KeywordDecl(decl) = &node.kind else {
            continue;
        };
        let Some(body) = decl.body.as_ref().filter(|_| &*decl.keyword == "phrase") else {
            continue;
        };
        let (first, last) = (node.head.pos.line, node.head.span.end.line);
        if line("end") < first || line("start") > last.max(decl.name_pos.line) {
            continue;
        }
        let (name, source) = (&*decl.name, &*body.kind.value);
        let texts = texts_of(sources, doc.file, locales, name, source);
        for locale in &locales.listed {
            let is_translated = |x: &str| texts.is_translated(x, false);
            let is_missing = matches!(texts.translation(&locale.tag, false), Translation::Missing);
            if !is_missing || locale.partial || locales.falls_back(locale, is_translated) {
                continue;
            }
            let params = program.phrase_params(doc.file, node);
            let text = source.trim_matches('\n');
            let language = Language::of(data, &locale.tag);
            let fitted = edited(text, &fit_arms(text, &params, &language, &[]));
            let entry = format!(
                "[{name}]\nsource = {}\ntext = {}\n",
                block(source),
                block(&fitted)
            );
            let place = sources.catalog_path(doc.file, &locale.tag);
            let path = root_of(sources, doc.file, doc.path).join(&place);
            let Some(edit) = written(&path, &entry, asked) else {
                continue;
            };
            let is_it = |x: &Problem| match x {
                Problem::Unworded(x) => {
                    matches!(&**x, Unworded::Untranslated { name: of, locale: at, .. }
                    if **of == *name && **at == *locale.tag)
                }
                _ => false,
            };
            let its: Vec<_> = { doc.problems() }
                .filter(|x| is_it(&x.problem))
                .map(|x| (x.pos, x.problem.message(program)))
                .collect();
            let related = shown
                .iter()
                .filter(|x| its.iter().any(|y| x.is_of(y.0, &y.1)));
            out.push(Action {
                title: format!("Add the {} translation of `{name}` to {place}", locale.tag),
                kind: QUICK_FIX,
                of: related.map(|x| x.json).collect(),
                is_preferred: None,
                edit,
            });
        }
    }
    out
}

/// The `WorkspaceEdit` that adds `entry` to the catalog at `path`. None when it
/// has to make the file, and the editor does not.
fn written(path: &Path, entry: &str, asked: &Asked) -> Option<Value> {
    let uri = uri::of(path);
    let open = asked.inputs.iter().find(|x| x.path == path);
    let text = open.map(|x| Ok(x.text.clone()));
    let Ok(text) = text.unwrap_or_else(|| fs::read_to_string(path)) else {
        let edit = json!({"range": Shows::default().json(), "newText": entry});
        let made = json!([
            {"kind": "create", "uri": uri},
            {"textDocument": {"uri": uri, "version": null}, "edits": [edit]},
        ]);
        return asked.makes_files.then(|| json!({"documentChanges": made}));
    };
    let before = match &*text {
        "" => "",
        x if x.ends_with("\n\n") => "",
        x if x.ends_with('\n') => "\n",
        _ => "\n\n",
    };
    let end = Lines::new(&text).whole().end;
    let end = Shows { start: end, end };
    let edit = json!({"range": end.json(), "newText": format!("{before}{entry}")});
    Some(json!({"changes": {uri: [edit]}}))
}
