//! A `phrase` and a `noun`: what one lacks, its text or a translation, and
//! what one that lacks nothing stands for ([`Given`]).
//!
//! What its text and each translation say is nomi-phrase's to check, which
//! needs to know the locales ([`Sources::set_locale_data`]). A place in a text
//! is one of the file, or of the catalog that holds it.
//!
//! [`Sources::set_locale_data`]: crate::source::Sources::set_locale_data

use std::collections::BTreeMap;

use nomi_phrase::{Declared, Kind, Param as Written, Problem as Misworded, Span, Use};
use nomi_syntax::ast::{KeywordDecl, Node, NodeKind, Param, VariantKind};
use nomi_syntax::token::Pos;

use crate::arena::{DeclId, FileId, TypeId};
use crate::declare::Declaring;
use crate::diagnostic::{Diagnostic, Problem};
use crate::infer::Infer;
use crate::known::Item;
use crate::made::{Given, Takes};
use crate::print::spelled;
use crate::program::{Meaning, Program, Shape};
use crate::scope::head_name;
use crate::source::{Extent, Locale, Locales, Package, Sources};
use crate::table::HashSet;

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
    /// A noun of a language whose nouns have a gender.
    GenderedNoun {
        name: Box<str>,
        language: Box<str>,
    },
    /// A parameter whose type is another name of `ty`, one a phrase takes in
    /// a way of its own.
    Renamed {
        param: Box<str>,
        ty: Box<str>,
    },
    /// A parameter of a type `name` that is not std's.
    NotStds {
        name: Box<str>,
        /// The module that has std's, when it is not in the prelude.
        module: Option<&'static str>,
    },
    /// What a text or a catalog says.
    Text {
        message: Box<str>,
        hints: Vec<String>,
    },
    /// An entry of a catalog that translates nothing.
    Stray {
        locale: Box<str>,
        name: Box<str>,
        /// The Nomi file's name.
        file: Box<str>,
    },
    /// A catalog in the directory of a locale that none is read for.
    Unlisted {
        locale: Box<str>,
        /// The locale's directory, from the package's root.
        dir: Box<str>,
        /// Whether it is the locale of the declarations' own text.
        is_source: bool,
    },
    /// A catalog for the Nomi file `source`, which is none.
    Orphaned {
        locale: Box<str>,
        source: Box<str>,
    },
}

impl From<Misworded> for Unworded {
    fn from(x: Misworded) -> Unworded {
        Unworded::Text {
            message: x.message.into(),
            hints: x.hints,
        }
    }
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
            Unworded::GenderedNoun { name, language } => format!(
                "`noun {name}` is declared in {language}, whose nouns have a grammatical gender, \
                 which a `noun` declaration has no place to give"
            ),
            Unworded::Renamed { param, ty } => format!(
                "write `${param}`'s type as `{ty}`: a phrase reads the types of its parameters \
                 as they are written"
            ),
            Unworded::NotStds { name, module } => {
                let stds = match module {
                    Some(module) => format!("{module}'s `{name}`"),
                    None => format!("std's `{name}`"),
                };
                format!(
                    "this `{name}` is not {stds}, which a phrase parameter written `{name}` must \
                     be"
                )
            }
            Unworded::Text { message, .. } => message.to_string(),
            Unworded::Stray { locale, name, file } => {
                format!("{locale}: `{name}` is not a phrase or noun of {file}")
            }
            Unworded::Unlisted {
                locale, is_source, ..
            } => {
                let why = match is_source {
                    true => "is the source locale, whose text is in the `phrase` declarations",
                    false => "is not a locale `[i18n]` lists",
                };
                format!("{locale} {why}: its catalog directory is read by nothing")
            }
            Unworded::Orphaned { locale, source } => {
                format!("{locale}: this catalog is for {source}, which does not exist")
            }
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
            Unworded::GenderedNoun { .. } => {
                vec![
                    "declare nouns in a project whose `[i18n].source_locale` is a language \
                      without grammatical gender, such as English"
                        .to_string(),
                ]
            }
            Unworded::Stray { .. } => {
                vec![
                    "a catalog holds the translations of its Nomi file's `phrase` and `noun` \
                      declarations; remove the entry, or declare it"
                        .to_string(),
                ]
            }
            Unworded::Unlisted {
                locale,
                dir,
                is_source: false,
            } => vec![format!(
                "list {locale} in `locales` or `partial_locales`, or remove {dir}"
            )],
            Unworded::Orphaned { .. } => vec![
                "a catalog holds the translations of the Nomi file at its own path under the \
                 catalog directory"
                    .to_string(),
            ],
            Unworded::Text { hints, .. } => hints.clone(),
            Unworded::Returns { .. }
            | Unworded::Renamed { .. }
            | Unworded::NotStds { .. }
            | Unworded::Unlisted { .. } => Vec::new(),
        }
    }
}

/// Reports what is wrong with a declaration that starts with a keyword, or
/// notes what it stands for.
pub(crate) fn worded(declared: &mut Declaring<'_>, file: FileId, node: &Node, x: &KeywordDecl) {
    let mut found = Found {
        file,
        said: Vec::new(),
    };
    let decl = declared.program.by_node.get(&(file, node.head.id)).copied();
    if let Some(given) = found.declaration(declared, node, x) {
        if let (true, Some(decl)) = (found.said.is_empty(), decl) {
            declared.program.given.insert(decl, given);
        }
    }
    declared.program.diagnostics.extend(found.said);
}

/// What is wrong with a declaration of `file`.
struct Found {
    file: FileId,
    said: Vec<Diagnostic>,
}

impl Found {
    fn say(&mut self, at: impl Into<Extent>, what: impl Into<Unworded>) {
        let problem = Problem::Unworded(Box::new(what.into()));
        self.said.push(Diagnostic::new(self.file, at, problem));
    }

    /// Says what is wrong in the file's catalog for `locale`.
    fn say_in(&mut self, sources: &Sources, locale: &str, span: Span, what: impl Into<Unworded>) {
        let text = sources.catalog_text(self.file, locale).unwrap_or_default();
        let at = Extent {
            start: place_in(text, span.start),
            end: place_in(text, span.end.max(span.start + 1)),
        };
        let problem = Problem::Unworded(Box::new(what.into()));
        let found = Diagnostic::new(self.file, at, problem);
        let path = sources.catalog_path(self.file, locale);
        self.said.push(found.in_catalog(&path));
    }

    /// Says which catalogs of `package` nothing reads. Those of a locale that it
    /// does not list are one mistake.
    fn unread(&mut self, package: &Package) {
        let locales = &package.locales;
        let mut unlisted: HashSet<&str> = HashSet::default();
        for x in package.unread.iter().filter(|_| !package.fetched) {
            let locale = x.locale.clone();
            let what = match locales.listed.iter().any(|y| y.tag == locale) {
                true => Unworded::Orphaned {
                    locale,
                    source: x.source.clone(),
                },
                false if !unlisted.insert(&x.locale) => continue,
                false => Unworded::Unlisted {
                    dir: format!("{}/{locale}", locales.dir).into(),
                    is_source: locale == locales.source,
                    locale,
                },
            };
            let start = Pos::new(1, 1);
            let end = start.right(1);
            let problem = Problem::Unworded(Box::new(what));
            let found = Diagnostic::new(self.file, Extent { start, end }, problem);
            self.said.push(found.in_catalog(&x.path));
        }
    }

    /// Checks a declaration. None is for one without what the rest is about.
    fn declaration(
        &mut self,
        declared: &mut Declaring<'_>,
        node: &Node,
        x: &KeywordDecl,
    ) -> Option<Given> {
        let file = self.file;
        let noun = match &*x.keyword {
            "phrase" => false,
            "noun" => true,
            _ => {
                let (keyword, name) = (x.keyword.clone(), x.name.clone());
                self.say(node.head.pos, Unworded::UnknownKeyword { keyword, name });
                return None;
            }
        };
        let types = &declared.program.elaboration.types;
        // A noun takes none, whatever it is written with.
        let written: &[Param] = if noun { &[] } else { &x.params };
        let mut params = written.iter().filter_map(|x| x.type_annotation.as_ref());
        if !params.all(|x| types.contains_key(&(file, x.head.id))) {
            return None;
        }
        let sources = declared.sources;
        let english = Locales::default();
        let locales = sources.package(file).map_or(&english, |x| &x.locales);
        let decl = declared.program.by_node.get(&(file, node.head.id)).copied();
        let text = x.body.as_ref().map(|x| &*x.kind.value);
        let name = format!("{}.{}", sources[file].short_name(), x.name);
        let of = texts_of(sources, file, locales, &name, text.unwrap_or_default());
        let phrase = of.phrase();
        let takes: Vec<Takes> = written
            .iter()
            .map(|x| takes(x, phrase.uses(&x.name)))
            .collect();
        let program = &mut declared.program;
        let types = match decl.map(|x| program.meaning(x)) {
            Some(Meaning::Function(of)) => program.types.as_func(of.ty).map(|x| x.params.to_vec()),
            _ => None,
        };
        let params = written.iter().zip(types.unwrap_or_default());
        let params = params.map(|(x, ty)| param(program, &x.name, ty));
        let params: Vec<Written> = params.collect();
        for (i, param) in params.iter().enumerate() {
            let ty = written[i].type_annotation.as_deref();
            if let (Some(ty), Some(what)) = (ty, miswritten(&written[i], &takes[i], param)) {
                self.say(ty.head.pos, what);
            }
        }
        let name_of = || x.name.clone();
        if noun && x.has_params {
            let name = name_of();
            self.say(x.name_pos, Unworded::NounWithParams { name });
        }
        let keyword = if noun { "noun" } else { "phrase" };
        if let Some(of) = &x.return_type_expr {
            let ty = spelled(of).into();
            self.say(of.head.pos, Unworded::Returns { keyword, ty });
        }
        let Some(body) = &x.body else {
            let (name, language) = (name_of(), locales.language.clone());
            let what = Unworded::NoText {
                keyword,
                name,
                language,
            };
            self.say(x.name_pos, what);
            return None;
        };
        let data = sources.locale_data();
        let read = (!noun).then_some(&params[..]);
        if let Some(data) = data {
            if noun
                && !nomi_locale::grammar(data, &locales.source)
                    .genders
                    .is_empty()
            {
                let (name, language) = (name_of(), locales.language.clone());
                self.say(node.head.pos, Unworded::GenderedNoun { name, language });
            }
            for problem in of.check_text(data, read) {
                let at = body_place(x, body.head.pos, problem.span.start);
                let end = body_place(x, body.head.pos, problem.span.end);
                let end = end.max(at.right(1));
                self.say(Extent { start: at, end }, problem);
            }
        }
        let falls_back =
            |locale: &Locale| locales.falls_back(locale, |x| of.is_translated(x, noun));
        for locale in &locales.listed {
            let catalog = sources.catalog(file, &locale.tag);
            let found = catalog.map(|catalog| catalog.has(&x.name));
            if found == Some(true) {
                let problems = data.map(|data| of.check_entry(data, read, &locale.tag));
                for problem in problems.into_iter().flatten() {
                    self.say_in(sources, &locale.tag, problem.span, problem);
                }
            } else if !locale.partial && !falls_back(locale) {
                let what = Unworded::Untranslated {
                    noun,
                    name: name_of(),
                    locale: locale.tag.clone(),
                    path: sources.catalog_path(file, &locale.tag).into(),
                    found: found.is_some(),
                    gendered: locale.gendered,
                };
                self.say(x.name_pos, what);
            }
        }
        Some(match noun {
            true => Given::Noun {
                table: of.noun().into(),
                name: name.as_str().into(),
            },
            false => Given::Phrase {
                table: phrase.table(params).into(),
                name: name.as_str().into(),
                takes,
            },
        })
    }
}

/// A declaration of `file` with the catalogs of the locales the package
/// lists.
pub fn texts_of<'a>(
    sources: &'a Sources,
    file: FileId,
    locales: &'a Locales,
    qualified: &'a str,
    text: &'a str,
) -> Declared<'a> {
    let listed = locales.listed.iter();
    let catalogs = listed.filter_map(|x| Some((&*x.tag, sources.catalog(file, &x.tag)?)));
    let partial = locales.listed.iter().filter(|x| x.partial);
    Declared {
        qualified,
        source: &locales.source,
        text,
        catalogs: catalogs.collect(),
        partial: partial.map(|x| &*x.tag).collect(),
    }
}

/// Where the byte `at` of the text of `x` is. A text in triple backticks
/// starts on the line after them, and each line of it at one column.
pub fn body_place(x: &KeywordDecl, start: Pos, at: usize) -> Pos {
    let Some(body) = &x.body else {
        return start;
    };
    let at = at.min(body.kind.value.len());
    if !body.kind.triple {
        return start.right(1 + at);
    }
    let place = place_in(&body.kind.value, at);
    Pos::new(start.line + place.line, x.body_col + place.col - 1)
}

/// The line and the column of the byte `at` of a text.
fn place_in(text: &str, at: usize) -> Pos {
    let before = &text.as_bytes()[..at.min(text.len())];
    let line = before.iter().filter(|x| **x == b'\n').count();
    let col = before.iter().rev().take_while(|x| **x != b'\n').count();
    Pos::new(line as u32 + 1, col as u32 + 1)
}

/// Whether the type that the parameter `x` is written with is not the one a
/// phrase `takes` it for, by what it is, `of`.
fn miswritten(x: &Param, takes: &Takes, of: &Written) -> Option<Unworded> {
    let is_scalar = |x: &Kind| matches!(x, Kind::Int | Kind::Float | Kind::Decimal | Kind::String);
    let (kind, module) = match takes {
        Takes::Integer => (Some(Kind::Int), None),
        Takes::Float => (Some(Kind::Float), None),
        Takes::Decimal => (Some(Kind::Decimal), None),
        Takes::Text => (Some(Kind::String), None),
        Takes::Nested => (Some(Kind::Phrase), Some("std/phrase")),
        Takes::Noun => (Some(Kind::Noun), Some("std/phrase")),
        Takes::Money => (Some(Kind::Money), Some("std/money")),
        Takes::Date => (Some(Kind::Date), Some("std/calendar")),
        Takes::Time => (Some(Kind::Time), Some("std/calendar")),
        Takes::Moment => (Some(Kind::DateTime), Some("std/calendar")),
        _ => (None, None),
    };
    if kind == Some(of.kind) {
        return None;
    }
    if is_scalar(&of.kind) {
        return Some(Unworded::Renamed {
            param: x.name.clone(),
            ty: of.type_name.as_str().into(),
        });
    }
    kind?;
    let name = x.type_annotation.as_deref().and_then(head_name)?.1;
    Some(Unworded::NotStds {
        name: name.into(),
        module,
    })
}

/// Reports what is wrong in the catalogs of `file` that no declaration's own
/// check says: what is no catalog, an entry that names nothing there, and with
/// the first file of a package, each catalog of it that nothing reads.
pub(crate) fn catalogs(declared: &mut Declaring<'_>, file: FileId) {
    let sources = declared.sources;
    let Some(package) = sources.package(file) else {
        return;
    };
    let words = words(sources, file);
    let names: HashSet<&str> = words.iter().map(|x| &*x.name).collect();
    let mut found = Found {
        file,
        said: Vec::new(),
    };
    for locale in &package.locales.listed {
        let Some(catalog) = sources.catalog(file, &locale.tag) else {
            continue;
        };
        let tag = &locale.tag;
        for problem in catalog.problems() {
            let mut problem = problem.clone();
            problem.message = format!("{tag}: {}", problem.message);
            found.say_in(sources, tag, problem.span, problem);
        }
        let strays = catalog
            .entries()
            .iter()
            .filter(|x| !names.contains(&*x.name));
        for x in strays {
            let what = Unworded::Stray {
                locale: tag.clone(),
                name: (&*x.name).into(),
                file: sources[file].file_name().into(),
            };
            found.say_in(sources, tag, x.span, what);
        }
    }
    let of_package = |x: &FileId| sources[*x].package == sources[file].package;
    if sources.ids().find(of_package) == Some(file) {
        found.unread(package);
    }
    declared.program.diagnostics.extend(found.said);
}

/// The phrases and the nouns of a file.
fn words(sources: &Sources, file: FileId) -> Vec<&KeywordDecl> {
    let nodes = sources[file].tree.iter().filter_map(|x| match &x.kind {
        NodeKind::KeywordDecl(x) => Some(&**x),
        _ => None,
    });
    nodes
        .filter(|x| matches!(&*x.keyword, "phrase" | "noun"))
        .collect()
}

/// A phrase or a noun of a file, with its file's name and its own.
type Word<'a> = (FileId, &'a Locales, &'a KeywordDecl, String);

fn read_of<'a>(sources: &'a Sources, x: &'a Word<'a>) -> Declared<'a> {
    let (file, locales, decl, name) = x;
    let text = decl.body.as_ref().map_or("", |x| &x.kind.value);
    texts_of(sources, *file, locales, name, text)
}

/// What the agreement of nouns and phrases reads of a parameter.
fn noun_or_other(x: &Param) -> Written {
    Written {
        name: x.name.to_string(),
        kind: match takes(x, None) {
            Takes::Noun => Kind::Noun,
            _ => Kind::Other,
        },
        ..Written::default()
    }
}

/// Holds every noun of the program to every phrase, since a phrase may be
/// given any: what does not fit, by the file it is said of.
pub(crate) fn agreement(sources: &Sources) -> BTreeMap<FileId, Vec<Diagnostic>> {
    let mut out: BTreeMap<FileId, Vec<Diagnostic>> = BTreeMap::new();
    let Some(locale_data) = sources.locale_data else {
        return out;
    };
    let english = Locales::default();
    let mut files: Vec<FileId> = sources.ids().filter(|&x| !sources.is_std(x)).collect();
    files.sort_by_key(|&x| &sources[x].module);
    let mut all: Vec<Word> = Vec::new();
    for file in files {
        let locales = sources.package(file).map_or(&english, |x| &x.locales);
        for x in words(sources, file)
            .into_iter()
            .filter(|x| x.body.is_some())
        {
            let name = format!("{}.{}", sources[file].short_name(), x.name);
            all.push((file, locales, x, name));
        }
    }
    let (nouns, phrases): (Vec<_>, Vec<_>) = all.iter().partition(|x| &*x.2.keyword == "noun");
    if phrases.is_empty() {
        return out;
    }
    let data = locale_data();
    let read: Vec<Declared> = nouns.iter().map(|x| read_of(sources, x)).collect();
    let mut said = HashSet::default();
    for x in phrases {
        let params: Vec<Written> = x.2.params.iter().map(noun_or_other).collect();
        for found in read_of(sources, x).disagreements(data, &params, &read) {
            let file = found.noun.map_or(x.0, |i| nouns[i].0);
            let at = (file, found.locale.clone(), found.problem.span.start);
            if !said.insert((at, found.problem.message.clone())) {
                continue;
            }
            let mut one = Found {
                file,
                said: Vec::new(),
            };
            one.say_in(sources, &found.locale, found.problem.span, found.problem);
            out.entry(file).or_default().extend(one.said);
        }
    }
    out
}

/// How a phrase takes the parameter `x`. The type as it is written says it,
/// and for any other than std's own, how the texts use it.
fn takes(x: &Param, by: Option<&Use>) -> Takes {
    let with = |function: &str| by.is_some_and(|x| x.functions.contains(function));
    let written = x.type_annotation.as_deref().and_then(head_name);
    match written.as_ref().map_or("", |x| &x.1) {
        "Int" => Takes::Integer,
        "Float" => Takes::Float,
        "Decimal" => Takes::Decimal,
        "String" => Takes::Text,
        "Phrase" => Takes::Nested,
        "Noun" => Takes::Noun,
        "List" if with("nomi:list") => Takes::List,
        "Date" => Takes::Date,
        "Time" => Takes::Time,
        "NaiveDateTime" | "DateTime" => Takes::Moment,
        "Money" => Takes::Money,
        _ if !with("string") => Takes::Localized,
        _ if by.is_some_and(|x| x.bare) => Takes::LocalizedVariant,
        _ => Takes::Variant,
    }
}

impl Program {
    /// What the phrase that `decl`, a declaration of `file`, writes takes, as
    /// far as a text says something of it. Whether a type implements
    /// `Localize` is left out.
    pub fn phrase_params(&self, file: FileId, decl: &Node) -> Vec<Written> {
        let NodeKind::KeywordDecl(x) = &decl.kind else {
            return Vec::new();
        };
        let of = self.by_node.get(&(file, decl.head.id));
        let types = match of.map(|x| self.meaning(*x)) {
            Some(Meaning::Function(of)) => self.types.as_func(of.ty).map(|x| &x.params[..]),
            _ => None,
        };
        let types = types.unwrap_or_default();
        let params = x.params.iter().enumerate();
        let of = |(i, x): (usize, &Param)| match types.get(i) {
            Some(ty) => param_of(self, &x.name, *ty),
            None => Written {
                name: x.name.to_string(),
                ..Written::default()
            },
        };
        params.map(of).collect()
    }
}

/// What a text that is read while the program runs is held to.
fn param(program: &mut Program, name: &str, ty: TypeId) -> Written {
    let mut out = param_of(program, name, ty);
    let own = [
        Kind::Int,
        Kind::Float,
        Kind::Decimal,
        Kind::String,
        Kind::Phrase,
        Kind::Noun,
    ];
    let localize = program.known.get(Item::Localize);
    out.localize = own.contains(&out.kind)
        || localize.is_some_and(|x| Infer::default().implements(program, ty, x, &mut Vec::new()));
    out
}

/// A parameter of a phrase, but for whether its type implements `Localize`.
pub fn param_of(program: &Program, name: &str, ty: TypeId) -> Written {
    let mut out = Written {
        name: name.into(),
        kind: Kind::Other,
        type_name: program.display(ty),
        variants: Vec::new(),
        localize: false,
    };
    let named = program.types.as_named(ty).map(|x| (x.0, x.1.to_vec()));
    let item = named.as_ref().and_then(|x| program.known.item(x.0));
    out.kind = match item {
        Some(Item::Int) => Kind::Int,
        Some(Item::Float) => Kind::Float,
        Some(Item::Decimal) => Kind::Decimal,
        Some(Item::String) => Kind::String,
        Some(Item::Phrase) => Kind::Phrase,
        Some(Item::Noun) => Kind::Noun,
        Some(Item::Date) => Kind::Date,
        Some(Item::Time) => Kind::Time,
        Some(Item::NaiveDateTime | Item::DateTime) => Kind::DateTime,
        Some(Item::Money) => Kind::Money,
        _ => Kind::Other,
    };
    if let (Some(Item::List), Some((_, args))) = (item, &named) {
        if args.iter().all(|&x| program.is_item(x, Item::String)) {
            out.kind = Kind::List;
        }
    }
    let of = named.filter(|x| x.1.is_empty());
    let of = of.and_then(|x| program.type_decl(x.0));
    if let Some(Shape::Enum { variants }) = of.map(|x| &x.shape) {
        let of = |x: &DeclId| match program.meaning(*x) {
            Meaning::Variant(of) => of.kind == VariantKind::Bare,
            _ => false,
        };
        if variants.iter().all(of) {
            out.kind = Kind::Enum;
            let names = variants.iter();
            let names = names.map(|&x| program.text(program.decls[x].name).to_string());
            out.variants = names.collect();
        }
    }
    out
}
