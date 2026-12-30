//! What completes in a catalog (internal/lsp, catalogs.go and
//! catalog_nouns.go): the name of a phrase or a noun in a table's header, a
//! parameter after `$`, the keys of a variant of a `.match`, a case after
//! `case=`, and the keys and the gender of a noun.

use nomi_check::arena::FileId;
use nomi_check::program::Program;
use nomi_check::source::{Locales, Sources};
use nomi_locale::Data;
use nomi_phrase::{asked_cases, selectors, By, Catalog, Language, Param, Selector, GENDER};
use nomi_syntax::ast::{KeywordDecl, Node, NodeKind};
use nomi_syntax::token::Pos;

use crate::text::{is_word, word_start, Offsets};
use crate::{Item, ItemKind};

/// A place in the catalog that `file`, of a checked program, has for `locale`.
#[derive(Clone, Copy)]
pub struct InCatalog<'a> {
    pub program: &'a Program,
    pub sources: &'a Sources,
    pub file: FileId,
    pub locale: &'a str,
    pub data: &'a Data,
    pub text: &'a str,
    pub pos: Pos,
    /// The texts of the package's catalogs for that locale, this one too.
    pub all: &'a [String],
}

impl<'a> InCatalog<'a> {
    /// The declarations of the file that start with `keyword` and have a
    /// text.
    pub fn declared(&self, keyword: &str) -> Vec<(&'a Node, &'a KeywordDecl)> {
        let of = |x: &'a Node| match &x.kind {
            NodeKind::KeywordDecl(of) if &*of.keyword == keyword => Some((x, &**of)),
            _ => None,
        };
        let all = self.sources[self.file].tree.iter().filter_map(of);
        all.filter(|x| x.1.body.is_some()).collect()
    }

    /// What the phrase that `node` declares takes.
    pub fn params(&self, node: &Node) -> Vec<Param> {
        self.program.phrase_params(self.file, node)
    }

    /// The phrase that `node`, `decl`, declares, as a signature.
    pub fn signature(&self, node: &Node, decl: &KeywordDecl) -> String {
        let params = self.params(node);
        let params = params
            .iter()
            .map(|x| format!("{}: {}", x.name, x.type_name));
        let params: Vec<String> = params.collect();
        format!("phrase {}({})", decl.name, params.join(", "))
    }

    /// The genders that the nouns of the locale's catalogs have.
    pub fn genders(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for text in self.all {
            let catalog = Catalog::read(text);
            let genders = catalog.entries().iter().filter_map(|x| x.field(GENDER));
            out.extend(genders.map(|x| x.text.clone()));
        }
        out
    }

    /// The cases of the language that the phrases of the locale's catalogs ask
    /// for, each once and the nominative first.
    pub fn asked_cases(&self) -> Vec<String> {
        let mut out = vec!["nominative".to_string()];
        let language = Language::of(self.data, self.locale);
        for text in self.all {
            let catalog = Catalog::read(text);
            let texts = catalog.entries().iter().filter_map(|x| x.text.as_ref());
            for case in texts.flat_map(|x| asked_cases(&x.text)) {
                if language.has_case(&case) && !out.contains(&case) {
                    out.push(case);
                }
            }
        }
        out
    }
}

/// The items at a place, the best first.
pub fn catalog(asked: &InCatalog) -> Vec<Item> {
    let Some(at) = Offsets::new(asked.text).of(asked.pos) else {
        return Vec::new();
    };
    let place = Place {
        at,
        cursor: Cursor::of(asked.text, at),
        language: Language::of(asked.data, asked.locale),
        asked,
    };
    let mut items = place.items();
    items.sort_by_key(|x| x.0);
    items.into_iter().map(|x| x.1).collect()
}

/// An item, with what it is sorted by: which come first, and the order of
/// those.
type Ranked = ((u8, usize), Item);

/// What holds a place of a catalog.
#[derive(Debug, Default, PartialEq)]
struct Cursor<'a> {
    /// Whether that is a `[name]`, after its bracket.
    is_header: bool,
    /// The table that it is in, or that it names.
    table: &'a str,
    /// The key whose string it is in, and where the text of that is.
    key: &'a str,
    text: (usize, usize),
}

impl<'a> Cursor<'a> {
    /// Reads `text` line by line as far as `at`. A text that is being typed
    /// may not read as a catalog.
    fn of(text: &'a str, at: usize) -> Cursor<'a> {
        let name = |x: &'a str| x.trim().trim_matches(['"', '\'']);
        let line_end = |from: usize| text[from..].find('\n').map_or(text.len(), |x| from + x);
        let (mut table, mut start) = ("", 0);
        while start < text.len() && start <= at {
            let mut end = line_end(start);
            let line = &text[start..end];
            let line = line.trim_start_matches([' ', '\t']);
            let first = end - line.len();
            if let Some(rest) = line.strip_prefix('[') {
                let close = rest.find(']');
                let named = name(&rest[..close.unwrap_or(rest.len())]);
                let last = close.map_or(end, |x| first + 1 + x);
                if first < at && at <= last {
                    return Cursor {
                        is_header: true,
                        table: named,
                        ..Cursor::default()
                    };
                }
                table = named;
            } else if let Some((key, value)) =
                line.split_once('=').filter(|_| !line.starts_with('#'))
            {
                let value = value.trim_start_matches([' ', '\t']);
                let quotes = ["'''", "\"\"\"", "'", "\""];
                let quote = quotes.into_iter().find(|x| value.starts_with(x));
                if let Some(quote) = quote {
                    let is_long = quote.len() == 3;
                    let mut body = end - value.len() + quote.len();
                    body += usize::from(is_long && text[body..].starts_with('\n'));
                    let limit = if is_long { text.len() } else { end };
                    let found = text[body..limit].find(quote);
                    let stop = found.map_or(limit, |x| body + x);
                    if (body..=stop).contains(&at) {
                        return Cursor {
                            is_header: false,
                            table,
                            key: name(key),
                            text: (body, stop),
                        };
                    }
                    end = line_end(stop);
                }
            }
            start = end + 1;
        }
        Cursor {
            table,
            ..Cursor::default()
        }
    }
}

/// A place, and what is known there.
struct Place<'a> {
    asked: &'a InCatalog<'a>,
    at: usize,
    cursor: Cursor<'a>,
    language: Language<'a>,
}

impl<'a> Place<'a> {
    fn items(&self) -> Vec<Ranked> {
        if self.cursor.is_header {
            return self.headers();
        }
        let named = |x: &&(&Node, &KeywordDecl)| &*x.1.name == self.cursor.table;
        if self.asked.declared("noun").iter().any(|x| named(&x)) {
            return self.of_noun();
        }
        if self.cursor.key.is_empty() {
            return Vec::new();
        }
        let phrases = self.asked.declared("phrase");
        phrases
            .iter()
            .find(named)
            .map_or(Vec::new(), |x| self.of_phrase(x.0, x.1))
    }

    /// An item that is written over the word before the cursor.
    fn item(&self, label: &str, kind: ItemKind, detail: String) -> Item {
        let start = word_start(self.asked.text.as_bytes(), self.at);
        Item {
            detail,
            ..Item::plain(label, kind, start, self.at)
        }
    }

    /// The declarations with no entry yet, and the one whose entry this is.
    fn headers(&self) -> Vec<Ranked> {
        let catalog = Catalog::read(self.asked.text);
        let is_new = |x: &str| x == self.cursor.table || !catalog.has(x);
        let mut out = Vec::new();
        for (i, (node, x)) in self.asked.declared("phrase").into_iter().enumerate() {
            let detail = self.asked.signature(node, x);
            let mut item = self.item(&x.name, ItemKind::Function, detail);
            item.doc = x.doc.to_string();
            out.push(((0, i), item));
        }
        for (i, (_, x)) in self.asked.declared("noun").into_iter().enumerate() {
            let detail = format!("noun {}", x.name);
            let mut item = self.item(&x.name, ItemKind::Constant, detail);
            item.doc = x.doc.to_string();
            out.push(((1, i), item));
        }
        out.retain(|x| is_new(&x.1.label));
        out
    }

    /// In the table of a noun, the keys that it lacks, or its gender.
    fn of_noun(&self) -> Vec<Ranked> {
        let (cursor, language) = (&self.cursor, &self.language);
        let speaks = &language.name;
        if cursor.key == "gender" {
            let had = self.asked.genders();
            let all = language.genders().iter().enumerate();
            let item = |(i, x): (usize, &String)| {
                let is_had = had.contains(x);
                let more = if is_had {
                    ", which a noun has already"
                } else {
                    ""
                };
                let detail = format!("a gender in {speaks}{more}");
                let item = self.item(x, ItemKind::EnumMember, detail);
                ((u8::from(!is_had), i), item)
            };
            return all.map(item).collect();
        }
        if !cursor.key.is_empty() {
            return self.cases().unwrap_or_default();
        }
        let text = &self.asked.text[..self.at];
        let line = &text[text.rfind('\n').map_or(0, |x| x + 1)..];
        let is_key = |x: char| x.is_ascii_lowercase() || x == '_';
        if !line.trim_end_matches(is_key).trim().is_empty() {
            return Vec::new();
        }
        let catalog = Catalog::read(self.asked.text);
        let has = |key: &str| catalog.value(cursor.table, key).is_some();
        let mut out = Vec::new();
        if !has("gender") && !language.genders().is_empty() {
            let detail = format!("the noun's gender in {speaks}");
            out.push(((0, 0), self.item("gender", ItemKind::Property, detail)));
        }
        let asked = self.asked.asked_cases();
        for (i, case) in language.cases().into_iter().enumerate() {
            if has(case) {
                continue;
            }
            let (rank, detail) = match asked.iter().any(|x| x == case) {
                true => (1, "a case the locale's phrases ask for".to_string()),
                false => (2, format!("a case in {speaks}")),
            };
            out.push(((rank, i), self.item(case, ItemKind::Property, detail)));
        }
        out
    }

    /// The cases of the language after a `case=`, or None elsewhere.
    fn cases(&self) -> Option<Vec<Ranked>> {
        let before = &self.asked.text[self.cursor.text.0..self.at];
        let word = before.trim_end_matches(|x: char| x.is_ascii() && is_word(x as u8));
        word.ends_with("case=").then(|| {
            let cases = self.language.cases().into_iter().enumerate();
            let detail = format!("a case in {}", self.language.name);
            let item = |x| self.item(x, ItemKind::EnumMember, detail.clone());
            cases.map(|(i, x)| ((0, i), item(x))).collect()
        })
    }

    /// In a text of the phrase `node`.
    fn of_phrase(&self, node: &Node, decl: &KeywordDecl) -> Vec<Ranked> {
        if let Some(cases) = self.cases() {
            return cases;
        }
        let text = self.asked.text;
        let params = self.asked.params(node);
        if text[..word_start(text.as_bytes(), self.at)].ends_with('$') {
            let item = |(i, x): (usize, &Param)| {
                let of = self.item(&x.name, ItemKind::Variable, x.type_name.clone());
                ((0, i), of)
            };
            return params.iter().enumerate().map(item).collect();
        }
        let (start, end) = self.cursor.text;
        let before = &text[start..self.at];
        let line = before.rfind('\n').map_or(0, |x| x + 1);
        if before[line..].contains('{') || !before.contains(".match") {
            return Vec::new();
        }
        let (body, source) = (&text[start..end], decl.body.as_ref());
        let source = source.map_or("", |x| &*x.kind.value);
        match self.cursor.key {
            "source" => {
                let english = Locales::default();
                let of = self.asked.sources.package(self.asked.file);
                let tag = &of.map_or(&english, |x| &x.locales).source;
                let language = Language::of(self.asked.data, tag);
                self.keys(body, source, &params, &language, &[])
            }
            _ => self.keys(body, source, &params, &self.language, &self.asked.genders()),
        }
    }

    /// The keys that a variant of `body` can have, those that no variant has
    /// first.
    fn keys(
        &self,
        body: &str,
        source: &str,
        params: &[Param],
        language: &Language,
        genders: &[String],
    ) -> Vec<Ranked> {
        let at = self.at - self.cursor.text.0;
        let all = self.selectors(body, at, source, |x| {
            selectors(x, params, language, genders)
        });
        let Some(all) = all else {
            return Vec::new();
        };
        let variants = body.lines().filter(|x| !x.trim_start().starts_with('.'));
        let variants = variants.filter_map(|x| x.split_once("{{"));
        let had: Vec<&str> = variants.flat_map(|x| x.0.split_whitespace()).collect();
        let speaks = &language.name;
        let mut out: Vec<Ranked> = Vec::new();
        for of in &all {
            for key in &of.needed {
                let detail = match of.by {
                    By::Name => format!("a variant of `${}`", of.name),
                    By::Category => {
                        let some = match &language.examples(key)[..] {
                            [] => "fractions".to_string(),
                            some => some.join(", "),
                        };
                        format!("a plural category in {speaks}: {some}")
                    }
                    By::Gender => format!("a gender a noun has in {speaks}"),
                };
                self.key(key, u8::from(had.contains(&&**key)), detail, &mut out);
            }
            let others = of.known.iter().filter(|_| of.by == By::Gender);
            for key in others {
                let detail = format!("a gender in {speaks}, which no noun has yet");
                self.key(key, 1, detail, &mut out);
            }
        }
        let detail = "the catch-all, which MessageFormat 2 requires".to_string();
        self.key("*", 2, detail, &mut out);
        out
    }

    /// Adds a key that is not there yet.
    fn key(&self, key: &str, rank: u8, detail: String, to: &mut Vec<Ranked>) {
        if !to.iter().any(|x| x.1.label == key) {
            let item = self.item(key, ItemKind::EnumMember, detail);
            to.push(((rank, to.len()), item));
        }
    }

    /// The selectors of a text whose line at `at` may be half typed: its own,
    /// or its own without that line, or those of the text that it translates.
    /// The last is for a `.match` with no variant yet.
    fn selectors(
        &self,
        body: &str,
        at: usize,
        source: &str,
        read: impl Fn(&str) -> Option<Vec<Selector>>,
    ) -> Option<Vec<Selector>> {
        let start = body[..at].rfind('\n').map_or(0, |x| x + 1);
        let end = body[at..].find('\n').map_or(body.len(), |x| at + x + 1);
        let (before, after) = (&body[..start], &body[end..]);
        let without = format!("{before}{after}");
        let texts = [body, &without, source];
        let found = texts.into_iter().find_map(&read);
        found.or_else(|| read(&format!("{before}* {{{{}}}}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cursor_is_found_in_a_text_that_does_not_read() {
        let of = |text: &str| {
            let (before, after) = text.split_once('|').expect("a cursor");
            let whole = format!("{before}{after}");
            let found = Cursor::of(&whole, before.len());
            let (start, end) = found.text;
            let text = whole[start..end].to_string();
            (
                found.is_header,
                found.table.to_string(),
                found.key.to_string(),
                text,
            )
        };
        let is = |header, table: &str, key: &str, text: &str| {
            (header, table.to_string(), key.to_string(), text.to_string())
        };
        assert_eq!(of("[ca|"), is(true, "ca", "", ""));
        assert_eq!(of("[ca]rt|"), is(false, "ca", "", ""));
        assert_eq!(of("[cart]\n|"), is(false, "cart", "", ""));
        assert_eq!(of("[a]\ntext = 'x|y' # z\n"), is(false, "a", "text", "xy"));
        assert_eq!(of("[a]\ntext = \"x|y\n[b]"), is(false, "a", "text", "xy"));
        let long = "[a]\nsource = '''\n[b]\n'''\n";
        let text = format!("{long}text = '''\nx|\n[c]\n");
        assert_eq!(of(&text), is(false, "a", "text", "x\n[c]\n"));
        assert_eq!(of("[a]\n# k = '|'"), is(false, "a", "", ""));
    }
}
