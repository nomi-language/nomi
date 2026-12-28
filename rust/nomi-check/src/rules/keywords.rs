//! A `phrase` and a `noun`: what one lacks, its text or a translation, and
//! what one that lacks nothing stands for ([`Given`]).
//!
//! What a text says is not checked here, nor what a catalog's entries hold:
//! only that there is one for each locale the package lists.

use nomi_phrase::{Declared, Kind, Param as Written, Use};
use nomi_syntax::ast::{KeywordDecl, Node, Param, VariantKind};
use nomi_syntax::token::Pos;

use crate::arena::{DeclId, FileId, TypeId};
use crate::declare::Declaring;
use crate::diagnostic::Problem;
use crate::infer::Infer;
use crate::known::Item;
use crate::made::{Given, Takes};
use crate::print::spelled;
use crate::program::{Meaning, Program, Shape};
use crate::scope::head_name;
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
            Unworded::Returns { .. } => Vec::new(),
        }
    }
}

/// Reports what a declaration that starts with a keyword lacks, or notes what
/// it stands for.
pub(crate) fn worded(declared: &mut Declaring<'_>, file: FileId, node: &Node, x: &KeywordDecl) {
    let mut out = Vec::new();
    lacking(declared, file, node.head.pos, x, &mut out);
    let decl = declared.by_node.get(&(file, node.head.id)).copied();
    if let (true, Some(decl), Some(body)) = (out.is_empty(), decl, &x.body) {
        if let Some(given) = given(declared, file, decl, x, &body.kind.value) {
            declared.program.given.insert(decl, given);
        }
    }
    for (pos, what) in out {
        let problem = Problem::Unworded(Box::new(what));
        declared.report(file, pos, 0, problem);
    }
}

/// What a phrase or a noun with this text stands for. None for one of a
/// type that is not worked out.
fn given(
    declared: &mut Declaring<'_>,
    file: FileId,
    decl: DeclId,
    x: &KeywordDecl,
    text: &str,
) -> Option<Given> {
    let sources = declared.sources;
    let english = Locales::default();
    let locales = sources.package(file).map_or(&english, |x| &x.locales);
    let name = format!("{}.{}", sources[file].short_name(), x.name);
    let catalogs = locales.listed.iter();
    let catalogs = catalogs.filter_map(|x| Some((&*x.tag, sources.catalog(file, &x.tag)?)));
    let of = Declared {
        qualified: &name,
        source: &locales.source,
        text,
        catalogs: catalogs.collect(),
    };
    let program = &mut *declared.program;
    let types = match program.meaning(decl) {
        Meaning::Function(of) => program.types.as_func(of.ty)?.params.to_vec(),
        _ => {
            let table = of.noun().into();
            let name = name.into();
            return Some(Given::Noun { name, table });
        }
    };
    let phrase = of.phrase();
    let takes = x.params.iter().map(|x| takes(x, phrase.uses(&x.name)));
    let takes = takes.collect();
    let params = x.params.iter().zip(types);
    let params = params.map(|(x, ty)| param(program, &x.name, ty)).collect();
    let table = phrase.table(params).into();
    let name = name.into();
    Some(Given::Phrase { name, table, takes })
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

/// What a text that is read while the program runs is held to.
fn param(program: &mut Program, name: &str, ty: TypeId) -> Written {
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

type Found = Vec<(Pos, Unworded)>;

fn lacking(declared: &Declaring<'_>, file: FileId, pos: Pos, x: &KeywordDecl, out: &mut Found) {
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
        catalog.map(|x| x.has(&name()))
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
