//! What the declarations that start with a keyword lack: a `phrase` and a
//! `noun` a text and its translations, and an `embed` patterns that can name
//! files.
//!
//! What a text says is not checked here, nor what a catalog's entries hold:
//! only that there is one for each locale the package lists.

use nomi_syntax::ast::{EmbedDecl, KeywordDecl, Node, NodeKind};
use nomi_syntax::token::Pos;

use crate::arena::FileId;
use crate::declare::Declaring;
use crate::diagnostic::Problem;
use crate::print::spelled;
use crate::source::{Locale, Locales};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unworded {
    UnknownKeyword {
        keyword: Box<str>,
        name: Box<str>,
    },
    /// `noun` or `phrase` without its text, in the package's own language.
    NoText {
        keyword: &'static str,
        name: Box<str>,
        language: Box<str>,
    },
    Untranslated {
        noun: bool,
        name: Box<str>,
        locale: Box<str>,
        /// The locale's catalog, from the package's root.
        path: Box<str>,
        /// Whether there is one.
        found: bool,
        /// Whether the language's nouns have a gender.
        gendered: bool,
    },
    /// `phrase hello() -> String`
    Returns {
        keyword: &'static str,
        ty: Box<str>,
    },
    NounWithParams {
        name: Box<str>,
    },
    Pattern {
        text: Box<str>,
        bad: BadPattern,
    },
}

/// Why a pattern of an `embed` names no files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BadPattern {
    Empty,
    FromTheSystemRoot,
    EndsWithSlash,
    Backslash,
    EmptyName,
    Here,
    Above,
    StarStar,
    EmptyClass(Box<str>),
    OpenClass,
    BadRange,
}

impl Unworded {
    pub(crate) fn code(&self) -> &'static str {
        match self {
            Unworded::Untranslated { .. } => "missing-translation",
            _ => "",
        }
    }

    pub(crate) fn args(&self) -> Vec<String> {
        match self {
            Unworded::Untranslated { locale, name, .. } => {
                vec![locale.to_string(), name.to_string()]
            }
            _ => Vec::new(),
        }
    }

    pub(crate) fn message(&self) -> String {
        match self {
            Unworded::UnknownKeyword { keyword, .. } => {
                format!("unknown declaration keyword `{keyword}`")
            }
            Unworded::NoText { keyword, name, .. } => format!("`{keyword} {name}` has no text"),
            Unworded::Untranslated { name, locale, .. } => {
                format!("{locale}: `{name}` has no translation")
            }
            Unworded::Returns { keyword, ty } => {
                let is = match *keyword {
                    "noun" => "is a `Noun`",
                    _ => "returns a `Phrase`",
                };
                format!("a `{keyword}` declaration {is}, so it is written with no `-> {ty}`")
            }
            Unworded::NounWithParams { name } => format!("`noun {name}` takes no parameters"),
            Unworded::Pattern { text, bad } => bad.message(text),
        }
    }

    pub(crate) fn hints(&self) -> Vec<String> {
        match self {
            Unworded::UnknownKeyword { keyword, name } if &**keyword == "message" => vec![format!(
                "text a person reads is declared with `phrase`: `phrase {name}(...)`"
            )],
            Unworded::UnknownKeyword { .. } => vec![
                "a declaration that starts with a keyword and a name is written with a keyword \
                 Nomi knows: `phrase`, `noun` or `embed`"
                    .to_string(),
            ],
            Unworded::NoText {
                keyword: "noun",
                language,
                ..
            } => vec![format!(
                "write its {language} form in backticks, MessageFormat 2 over `$count`: \
                 `.input {{$count :integer}} .match $count one {{{{book}}}} * {{{{books}}}}`"
            )],
            Unworded::NoText { language, .. } => vec![format!(
                "write its {language} text, MessageFormat 2, in backticks after its parameters"
            )],
            Unworded::Untranslated {
                noun,
                name,
                locale,
                path,
                found,
                gendered,
            } => {
                let (kind, what) = match (noun, gendered) {
                    (false, _) => ("phrase", "its `source` and `text`"),
                    (true, true) => (
                        "noun",
                        "its `source`, its `gender` and its `nominative` form",
                    ),
                    (true, false) => ("noun", "its `source` and its `nominative` form"),
                };
                let write = match found {
                    true => format!("add `[{name}]` with {what} to {path}"),
                    false => format!("write {path}, with a `[{name}]` entry holding {what}"),
                };
                let or = format!(
                    "or list {locale} in `[i18n].partial_locales`, where a {kind} may be left \
                     untranslated"
                );
                vec![write, or]
            }
            Unworded::NounWithParams { .. } => vec!["its forms read one value, `$count`, how \
                                                     many things the text names, which a phrase \
                                                     gives with `:nomi:noun count=...`"
                .to_string()],
            Unworded::Pattern { bad, .. } => bad.hint().map(str::to_string).into_iter().collect(),
            Unworded::Returns { .. } => Vec::new(),
        }
    }
}

impl BadPattern {
    fn message(&self, text: &str) -> String {
        let what: &str = match self {
            BadPattern::Empty => return "an `embed` pattern after `all:` is empty".into(),
            BadPattern::FromTheSystemRoot => "starts with `/`",
            BadPattern::EndsWithSlash => "ends with `/`",
            BadPattern::Backslash => "holds `\\`",
            BadPattern::EmptyName => "has an empty name between two `/`",
            BadPattern::Here => "names `.`",
            BadPattern::Above => "names `..`",
            BadPattern::StarStar => "holds `**`",
            BadPattern::EmptyClass(class) => {
                &format!("is not a valid pattern: the class `{class}` is empty")
            }
            BadPattern::OpenClass => "is not a valid pattern: a `[` has no `]` to close its class",
            BadPattern::BadRange => {
                "is not a valid pattern: a `-` in a class does not join two characters into a \
                 range"
            }
        };
        format!("the `embed` pattern `{text}` {what}")
    }

    fn hint(&self) -> Option<&'static str> {
        Some(match self {
            BadPattern::FromTheSystemRoot => {
                "a pattern names files from the package root; remove the `/`"
            }
            BadPattern::EndsWithSlash => {
                "a directory's name embeds every file under it; remove the `/`"
            }
            BadPattern::Backslash => "names in a pattern are separated by `/` on every system",
            BadPattern::Here => "a pattern names files from the package root; leave out `./`",
            BadPattern::Above => {
                "an `embed` reads only files in its own package, named from the package root"
            }
            BadPattern::StarStar => {
                "a directory's name embeds every file under it: write the directory"
            }
            _ => return None,
        })
    }

    /// What is wrong with the pattern `text`, without its `all:`.
    fn of(text: &str) -> Option<BadPattern> {
        if text.is_empty() {
            return Some(BadPattern::Empty);
        }
        if text.starts_with('/') {
            return Some(BadPattern::FromTheSystemRoot);
        }
        if text.ends_with('/') {
            return Some(BadPattern::EndsWithSlash);
        }
        if text.contains('\\') {
            return Some(BadPattern::Backslash);
        }
        let bad = |name| match name {
            "" => Some(BadPattern::EmptyName),
            "." => Some(BadPattern::Here),
            ".." => Some(BadPattern::Above),
            _ => name.contains("**").then_some(BadPattern::StarStar),
        };
        text.split('/').find_map(bad).or_else(|| bad_class(text))
    }
}

/// What is wrong with the first `[…]` of `text` that is no class.
fn bad_class(text: &str) -> Option<BadPattern> {
    let mut rest = text;
    while let Some(at) = rest.find('[') {
        let from = &rest[at..];
        let inner = from[1..].strip_prefix('^').unwrap_or(&from[1..]);
        if inner.starts_with(']') {
            let class = &from[..from.len() - inner.len() + 1];
            return Some(BadPattern::EmptyClass(class.into()));
        }
        let mut chars = inner.chars();
        loop {
            match chars.next() {
                None => return Some(BadPattern::OpenClass),
                Some(']') => break,
                Some('-') => return Some(BadPattern::BadRange),
                Some(_) if chars.as_str().starts_with('-') => {
                    chars.next();
                    match chars.next() {
                        None => return Some(BadPattern::OpenClass),
                        Some(']' | '-') => return Some(BadPattern::BadRange),
                        Some(_) => {}
                    }
                }
                Some(_) => {}
            }
        }
        rest = chars.as_str();
    }
    None
}

/// Reports what the declaration `node` lacks, when it starts with a keyword.
pub(crate) fn keywords(declared: &mut Declaring<'_>, file: FileId, node: &Node) {
    let mut out = Vec::new();
    match &node.kind {
        NodeKind::KeywordDecl(x) => worded(declared, file, node.head.pos, x, &mut out),
        NodeKind::EmbedDecl(x) => patterns(x, &mut out),
        _ => {}
    }
    for (pos, what) in out {
        let problem = Problem::Unworded(Box::new(what));
        declared.report(file, pos, 0, problem);
    }
}

type Found = Vec<(Pos, Unworded)>;

fn patterns(x: &EmbedDecl, out: &mut Found) {
    for pattern in &x.patterns {
        let text = pattern.text.strip_prefix("all:").unwrap_or(&pattern.text);
        if let Some(bad) = BadPattern::of(text) {
            let text = text.into();
            out.push((pattern.pos, Unworded::Pattern { text, bad }));
        }
    }
}

fn worded(declared: &mut Declaring<'_>, file: FileId, pos: Pos, x: &KeywordDecl, out: &mut Found) {
    let name = || x.name.clone();
    let keyword = match &*x.keyword {
        "phrase" => "phrase",
        "noun" => "noun",
        _ => {
            let (keyword, name) = (x.keyword.clone(), name());
            out.push((pos, Unworded::UnknownKeyword { keyword, name }));
            return;
        }
    };
    let types = &declared.program.elaboration.types;
    let mut params = x.params.iter().filter_map(|x| x.type_annotation.as_ref());
    if !params.all(|x| types.contains_key(&(file, x.head.id))) {
        return;
    }
    let noun = keyword == "noun";
    if noun && x.has_params {
        out.push((x.name_pos, Unworded::NounWithParams { name: name() }));
    }
    if let Some(ty) = &x.return_type_expr {
        let pos = ty.head.pos;
        let ty = spelled(ty).into();
        out.push((pos, Unworded::Returns { keyword, ty }));
    }
    let sources = declared.sources;
    let english = Locales::default();
    let locales = sources.package(file).map_or(&english, |x| &x.locales);
    if x.body.is_none() {
        let (name, language) = (name(), locales.language.clone());
        let what = Unworded::NoText {
            keyword,
            name,
            language,
        };
        out.push((x.name_pos, what));
        return;
    }
    let module = &sources[file].module;
    let holds = |tag: &str| {
        let catalog = sources.catalog(file, tag);
        catalog.map(|x| x.iter().any(|x| **x == *name()))
    };
    let falls_back = |locale: &Locale| {
        let mut above = locale.above.iter();
        above.any(|x| *x == locales.source || holds(x) == Some(true))
    };
    for locale in &locales.listed {
        let found = holds(&locale.tag);
        if locale.partial || found == Some(true) || falls_back(locale) {
            continue;
        }
        let what = Unworded::Untranslated {
            noun,
            name: name(),
            locale: locale.tag.clone(),
            path: format!("{}/{}/{module}.toml", locales.dir, locale.tag).into(),
            found: found.is_some(),
            gendered: locale.gendered,
        };
        out.push((x.name_pos, what));
    }
}
