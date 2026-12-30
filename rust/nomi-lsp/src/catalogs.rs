//! What a catalog of translations says in an editor (internal/lsp,
//! catalogs.go, catalog_nouns.go and phrase_tokens.go): what each entry
//! translates and whether it is current, and the parts of its texts.

use nomi_complete::InCatalog;
use nomi_hover::param_doc;
use nomi_phrase::{is_same, language_name, Catalog, Entry, Language, Param, Text, Value, GENDER};
use nomi_query::{message_tokens, Token};
use nomi_syntax::ast::KeywordDecl;
use serde_json::{json, Value as Json};

use crate::position::Lines;

/// What an entry translates.
pub struct Of<'a> {
    pub decl: &'a KeywordDecl,
    /// Its text in the source.
    pub text: &'a str,
    pub signature: String,
    /// A phrase's parameters, each with what the comments around it say. A
    /// noun has none.
    pub params: Option<Vec<(Param, String)>>,
}

impl<'a> Of<'a> {
    /// The declaration that the entries `name` of `asked` are of.
    pub fn new(asked: &InCatalog<'a>, name: &str) -> Option<Of<'a>> {
        let find = |keyword: &str| {
            let all = asked.declared(keyword).into_iter();
            { all }.find(|x| &*x.1.name == name)
        };
        let noun = find("noun");
        let is_noun = noun.is_some();
        let (node, decl) = noun.or_else(|| find("phrase"))?;
        let params = || {
            let docs = decl.params.iter().map(param_doc);
            asked.params(node).into_iter().zip(docs).collect()
        };
        Some(Of {
            decl,
            text: decl.body.as_ref().map_or("", |x| &x.kind.value),
            signature: match is_noun {
                true => format!("noun {}: Noun", decl.name),
                false => asked.signature(node, decl),
            },
            params: (!is_noun).then(params),
        })
    }

    pub fn is_noun(&self) -> bool {
        self.params.is_none()
    }

    fn text<'t>(&'t self, text: &'t str, locale: &'t str) -> Text<'t> {
        Text {
            text,
            name: &self.decl.name,
            params: self.params.as_deref(),
            locale,
        }
    }

    /// The text of `value`, a translation, as [`Text`].
    pub fn translated<'t>(&'t self, value: &'t Value, asked: &InCatalog<'t>) -> Text<'t> {
        self.text(&value.text, asked.locale)
    }

    /// Whether `entry` was made from the text there is now.
    pub fn is_current(&self, entry: &Entry) -> bool {
        let source = entry.source.as_ref();
        source.is_some_and(|x| is_same(&x.text, self.text))
    }

    /// The translations in `entry`: a phrase's text, or a noun's forms.
    pub fn translations<'e>(&self, entry: &'e Entry) -> impl Iterator<Item = &'e Value> {
        let is_noun = self.is_noun();
        let text = entry.text.iter().filter(move |_| !is_noun);
        let forms = entry.fields.iter();
        let forms = forms.filter(move |x| is_noun && x.0 != GENDER);
        text.chain(forms.map(|x| &x.1))
    }
}

/// The locale of the texts that the catalog translates.
fn source_locale<'a>(asked: &InCatalog<'a>) -> &'a str {
    let package = asked.sources.package(asked.file);
    package.map_or("en", |x| &x.locales.source)
}

/// The parts of the texts, by where they are in the catalog. A text that is
/// not written there as it is has none.
pub fn tokens(asked: &InCatalog) -> Vec<Token> {
    let lines = Lines::new(asked.text);
    let mut out = Vec::new();
    for entry in Catalog::read(asked.text).entries() {
        let of = Of::new(asked, &entry.name);
        let is_param = |name: &str| match of.as_ref().map(|x| &x.params) {
            Some(Some(params)) => params.iter().any(|x| x.0.name == name),
            // How many of a noun there are is what its text reads.
            Some(None) => name == "count",
            None => false,
        };
        let texts: Vec<&Value> = match &of {
            Some(of) => entry.source.iter().chain(of.translations(entry)).collect(),
            None => entry.source.iter().chain(&entry.text).collect(),
        };
        for value in texts {
            if let Some(body) = value.body {
                let place = |at: usize| lines.at(body + at);
                out.extend(message_tokens(&value.text, &is_param, &place));
            }
        }
    }
    out
}

/// The answer to `textDocument/hover` in a catalog.
pub fn hover(asked: &InCatalog) -> Option<Json> {
    let lines = Lines::new(asked.text);
    let at = lines.offset(asked.pos);
    let catalog = Catalog::read(asked.text);
    let entry = catalog.entries().iter().rfind(|x| x.span.start <= at)?;
    let of = Of::new(asked, &entry.name)?;
    let hover = |markdown: &str, start: usize, end: usize| {
        let range = lines.range(lines.at(start), lines.at(end));
        json!({"contents": {"kind": "markdown", "value": markdown}, "range": range.json()})
    };
    let source = source_locale(asked);
    let texts = entry.source.iter().map(|x| (x, source));
    let mut texts = texts.chain(of.translations(entry).map(|x| (x, asked.locale)));
    let own = texts.find_map(|(x, locale)| {
        let from = at.checked_sub(x.body?)?;
        (from <= x.text.len()).then_some((x, locale, from))
    });
    // The words of a text are the entry's.
    let help = own.and_then(|(value, locale, from)| {
        let (markdown, span) = of.text(&value.text, locale).help(asked.data, from)?;
        Some((markdown, value.placed(span)))
    });
    if let Some((markdown, span)) = help {
        return Some(hover(&markdown, span.start, span.end));
    }
    let markdown = said(asked, &of, entry, &language_name(source));
    Some(hover(&markdown, entry.span.start, entry.span.end))
}

/// What an entry translates, and whether it is of the text there is now.
fn said(asked: &InCatalog, of: &Of, entry: &Entry, language: &str) -> String {
    let mut out = format!("```nomi\n{}\n```\n", of.signature);
    if !of.decl.doc.is_empty() {
        out += &format!("\n{}\n", of.decl.doc);
    }
    let genders = Language::of(asked.data, asked.locale).genders().to_vec();
    if of.is_noun() && !genders.is_empty() {
        let genders: Vec<String> = genders.iter().map(|x| format!("`{x}`")).collect();
        let (language, genders) = (language_name(asked.locale), genders.join(", "));
        out += &format!("\n{language} nouns are {genders}.\n");
    }
    let what = if of.is_noun() { "entry" } else { "translation" };
    let fence = |text: &str| format!("\n```\n{}\n```\n", text.trim());
    out += &match &entry.source {
        None => format!(
            "\nThis {what} does not record the {language} text it was translated from. The text now:\n{}",
            fence(of.text)
        ),
        Some(source) if !of.is_current(entry) => format!(
            "\nThis {what} was made from an older {language} text.\n\nIt was translated from:\n{}\nThe text now:\n{}",
            fence(&source.text),
            fence(of.text)
        ),
        Some(_) => format!(
            "\nThis {what} is current: it was made from the {language} text as it is now.\n"
        ),
    };
    out.trim_end_matches('\n').to_string()
}
