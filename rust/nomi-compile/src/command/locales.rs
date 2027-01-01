//! What of the locale data a built program carries: the parts that the host
//! functions it reaches read, for the currencies and the date fields that it
//! has.
//!
//! A `Currency` is opaque, and only std's own `Currency.parse` makes one of an
//! ISO code. The handler of its literal calls that with the literal's text. So
//! a program that calls it nowhere else has the currencies of its literals
//! alone. A `Money` literal names its currency after its amount. The fields of
//! a date, `DateFields"yMMMd"`, are of literals in the same way.
//!
//! [`split`] leaves some of the locales out of the image of a page.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use nomi_cache::hex;
use nomi_image::{
    CalleeForm, ConstKind, Func, Image, Instr, MakeKind, RefKind, Symbol, SymbolId, Temp,
};
use nomi_locale::{locale_fallbacks, Parts, Selection};
use nomi_phrase::{split_noun, split_phrase};
use nomi_project::Manifest;
use nomi_vm::phrase_tables;

use crate::std::{locale_data, locales_of_a_file, locales_read};
use crate::Compiled;

const FORMATS_MONEY: &str = "money/format.money_format_raw";
/// What `Money.format` reads only to write a currency's name.
const NAMES: [Parts; 2] = [Parts::CURRENCY_NAMES, Parts::PLURALS];

/// What `Catalog.load` calls.
const LOADS: &str = "phrase/format.load_raw";

/// Whether a function of `image` loads a catalog, which is held to the phrases
/// of the functions that the image carries.
pub(super) fn loads_catalogs(image: &Image) -> bool {
    let mut symbols = image.symbols.iter();
    symbols.any(|x| image[x.name] == *LOADS.as_bytes())
}

/// What of the data the program in `image` reads, which can call the host
/// functions `called`.
pub(super) fn read_by(image: &Image, called: &BTreeSet<&str>) -> Selection {
    let [names, plurals] = NAMES;
    let names = names | plurals;
    let mut parts = Parts::default();
    for name in called {
        parts |= match *name {
            FORMATS_MONEY => Parts::read_by(name).without(names),
            name => Parts::read_by(name),
        };
    }
    if called.contains(FORMATS_MONEY) && writes_names(image) {
        parts |= names;
    }
    let mut skeletons = Vec::new();
    let loads = called.contains(LOADS);
    if called.contains("phrase/format.format_raw") {
        for table in phrase_tables(image)[0].iter() {
            let (read, fields) = nomi_phrase::reads(table);
            parts |= read;
            skeletons.extend(fields);
        }
        if loads {
            parts |= nomi_phrase::reads_of_a_catalog();
        }
    }
    let mut fields = None;
    if !loads && (parts.has(Parts::SKELETONS) || !skeletons.is_empty()) {
        fields = field_literals(image);
        parts |= Parts::SKELETONS;
    }
    if let Some(fields) = fields {
        parts = parts.without(Parts::SKELETONS);
        skeletons.extend(fields);
    }
    let has_amounts = parts.has(Parts::CURRENCIES | Parts::CURRENCY_NAMES);
    Selection {
        skeletons: (!parts.has(Parts::SKELETONS)).then_some(skeletons),
        currencies: has_amounts.then(|| currency_literals(image)).flatten(),
        parts,
    }
}

/// Leaves out of the program in `made`, which reads what `of` says, the texts
/// of the locales that its package lists and does not embed in a page's module,
/// and answers the data that its image is to carry. The files of those locales
/// go into `made`.
pub(super) fn split(made: &mut Compiled, manifest: Option<&Manifest>, of: &Selection) -> Vec<u8> {
    let carried = manifest.and_then(Manifest::carried_locales);
    let mut remote = carried.unwrap_or_default();
    let embedded = manifest.and_then(Manifest::web_locales);
    remote.retain(|x| embedded.iter().all(|all| !all.contains(x)));
    if remote.is_empty() || !of.parts.has_files() {
        return locales_read(manifest, &[], of);
    }
    let texts = split_tables(&mut made.image, &remote);
    let mut image = locales_read(manifest, &remote, of);
    let files = remote.iter().map(|tag| {
        // Those above it come with it, so that it is written as it is with all
        // of them in the image.
        let mut chain = locale_fallbacks(locale_data(), tag);
        chain.retain(|x| remote.contains(x));
        let mut file = locales_of_a_file(&chain, of);
        for tag in &chain {
            if let Some(texts) = texts.get(tag) {
                file.extend(format!("locale\t{tag}\n{texts}").as_bytes());
            }
        }
        (tag.clone(), file)
    });
    let mut files: Vec<_> = files.collect();
    // A file of another build may have other texts, or lack a part.
    let mut whole = [&nomi_image::encode(&made.image)[..], &image].concat();
    for (tag, file) in &files {
        whole.extend([tag.as_bytes(), file].concat());
    }
    let build = hex(&nomi_crypto::sha256(&whole)[..8]);
    for bundle in files.iter_mut().map(|x| &mut x.1).chain([&mut image]) {
        bundle.extend(format!("build\t{build}\n").as_bytes());
    }
    made.locale_files = files;
    image
}

/// Takes the texts in the locales of `remote` out of the tables of an image, and
/// answers them as records of each locale.
fn split_tables(image: &mut Image, remote: &[String]) -> BTreeMap<String, String> {
    let mut texts = BTreeMap::new();
    let mut left = BTreeMap::new();
    let [phrases, nouns] = phrase_tables(image);
    let mut take = |table: &str, rest: Option<String>| {
        left.extend(rest.map(|rest| (table.as_bytes().to_vec(), rest)));
    };
    for table in phrases {
        take(table, split_phrase(table, remote, &mut texts));
    }
    for table in nouns {
        take(table, split_noun(table, remote, &mut texts));
    }
    for string in &mut image.strings {
        if let Some(rest) = left.remove(&**string) {
            *string = rest.into_bytes().into();
        }
    }
    texts
}

/// Functions that make a value of a text, and the handlers of the literals that
/// call them.
#[derive(Default)]
struct Makers {
    /// Each, with the functions that may call it with another's text.
    makers: Vec<(HashSet<SymbolId>, HashSet<SymbolId>)>,
    handlers: HashSet<SymbolId>,
}

/// The codes of the literals of a `Currency` and of `Money`, or `None` when the
/// program may make a currency of another text.
fn currency_literals(image: &Image) -> Option<Vec<String>> {
    let currency = "std/currency.nomi";
    let isos = image.of_std(currency, |x| is_of(image, x, "Currency", "", "iso"));
    let parses = calling(image, currency, ["Currency", "", "parse"], &isos);
    let handlers = calling(image, currency, FROM_CURRENCY, &parses);
    let money = "std/money.nomi";
    let reads = calling(image, money, ["Money", "", "parse"], &parses);
    let money_handlers = calling(image, money, FROM_MONEY, &reads);
    let codes = Makers {
        makers: vec![
            (isos, parses.clone()),
            (parses, &handlers | &reads),
            (reads, money_handlers.clone()),
        ],
        handlers: &handlers | &money_handlers,
    };
    let texts = codes.texts(image)?.into_iter();
    // A custom currency, which has its digits after a colon, has no name in any
    // locale.
    let codes = texts.map(|x| x.rsplit(' ').next().unwrap_or_default().to_string());
    Some(codes.filter(|x| !x.contains(':')).collect())
}

const FROM_CURRENCY: [&str; 3] = ["Currency", "Literal", "from_fragments"];
const FROM_MONEY: [&str; 3] = ["Money", "Literal", "from_fragments"];

/// The skeletons of the literals of a date's fields, or `None` when the program
/// may make one of another text.
fn field_literals(image: &Image) -> Option<Vec<String>> {
    let calendar = "std/calendar.nomi";
    let checks = image.symbols.iter().zip(0..);
    let checks = checks.filter(|(x, _)| image[x.name] == *b"calendar.fields_check");
    let checks = checks.map(|x| SymbolId(x.1)).collect();
    let parses = calling(image, calendar, ["", "", "parse"], &checks);
    let handlers = calling(image, calendar, ["", "Literal", "from_fragments"], &parses);
    let fields = Makers {
        makers: vec![(parses, handlers.clone())],
        handlers,
    };
    fields.texts(image)
}

impl Makers {
    /// The text of each literal, or `None` when a text is not a literal's.
    fn texts(&self, image: &Image) -> Option<Vec<String>> {
        // A call through the interface may be of any handler.
        let rows = image.modules.iter().flat_map(|x| x.impls.iter());
        let rows = rows.filter(|x| self.handlers.contains(&x.func));
        let methods: HashSet<SymbolId> = rows.map(|x| x.method).collect();
        let mut out = BTreeSet::new();
        for (func, instr) in instrs(image) {
            let Some(sym) = named(image, instr) else {
                continue;
            };
            if self.handlers.contains(&sym) {
                // One that is called in any other way may be given any text.
                let args = match instr {
                    Instr::Call(x) if x.form == CalleeForm::Direct => &x.args,
                    _ => return None,
                };
                out.insert(literal_text(image, func, *args.first()?)?);
            }
            let may = |(makers, by): &(HashSet<_>, HashSet<_>)| {
                !makers.contains(&sym) || func.sym.is_some_and(|x| by.contains(&x))
            };
            if methods.contains(&sym) || !self.makers.iter().all(may) {
                return None;
            }
        }
        Some(out.into_iter().collect())
    }
}

/// The function that `instr` calls or makes a value of.
fn named(image: &Image, instr: &Instr) -> Option<SymbolId> {
    match instr {
        Instr::Call(x) => x.callee,
        Instr::Defer(x) => x.call.callee,
        Instr::Ref(x) if x.kind == RefKind::Func => Some(x.sym),
        Instr::FuncValue(x) => image[x.body].sym,
        _ => None,
    }
}

/// The text of a literal's fragments, when each is one of its own text.
fn literal_text(image: &Image, func: &Func, temp: Temp) -> Option<String> {
    let made = |temp, kind| match func.writer_of(temp)? {
        Instr::Make(x) if x.kind == kind => Some(x),
        _ => None,
    };
    let list = made(temp, MakeKind::List).filter(|x| x.tail == Temp::NONE)?;
    let fragment = |&temp: &Temp| {
        let fragment = made(temp, MakeKind::Variant)?;
        let is_static = image[fragment.text] == *b"Static";
        image.string_at(func, *fragment.ops.first().filter(|_| is_static)?)
    };
    list.ops.iter().map(fragment).collect()
}

/// Whether the program can have `Money.format` write a currency's name: it makes
/// a `CurrencyDisplay.Name`, or gives std's `format` the number of a display
/// that may be that one's.
fn writes_names(image: &Image) -> bool {
    let formats = image.of_std("std/money/format.nomi", |x| image[x.name] == *b"format");
    let money = image.of_std("std/money.nomi", |_| true);
    const NAME: i64 = 3;
    instrs(image).any(|(func, instr)| match instr {
        Instr::Make(x) if x.kind == MakeKind::Variant && image[x.text] == *b"Name" => {
            let ty = x
                .typ
                .map(|x| String::from_utf8_lossy(&image[image[x].name]));
            ty.is_none_or(|x| x.rsplit('.').next() == Some("CurrencyDisplay"))
        }
        _ if func.sym.is_some_and(|x| money.contains(&x)) => false,
        instr if !named(image, instr).is_some_and(|x| formats.contains(&x)) => false,
        Instr::Call(x) => {
            let display = x.args.get(3).and_then(|&x| func.writer_of(x));
            !matches!(display, Some(Instr::Const(x)) if x.kind == ConstKind::Int && x.num != NAME)
        }
        _ => true,
    })
}

/// The functions of an impl in std's `file`, each of which calls one of `of`.
/// The impl is by its type, its interface and the function's name, of any type
/// when that is "".
fn calling(
    image: &Image,
    file: &str,
    [ty, interface, name]: [&str; 3],
    of: &HashSet<SymbolId>,
) -> HashSet<SymbolId> {
    let calls = |sym: SymbolId| {
        let mut all = instrs(image).filter(|x| x.0.sym == Some(sym));
        all.any(|x| named(image, x.1).is_some_and(|x| of.contains(&x)))
    };
    let mut all = image.of_std(file, |x| is_of(image, x, ty, interface, name));
    all.retain(|&x| calls(x));
    all
}

fn is_of(image: &Image, sym: &Symbol, ty: &str, interface: &str, name: &str) -> bool {
    let is = |id, text: &str| image[id] == *text.as_bytes();
    sym.imp.as_ref().is_some_and(|x| {
        (ty.is_empty() || is(x.ty, ty)) && is(x.interface, interface) && is(x.func, name)
    })
}

/// Each instruction, with the function that it is of.
fn instrs(image: &Image) -> impl Iterator<Item = (&Func, &Instr)> {
    let blocks = image.funcs.iter().flat_map(|x| {
        let instrs = x.blocks.iter().flat_map(|x| x.instrs.iter());
        instrs.map(move |y| (x, y))
    });
    blocks
}
