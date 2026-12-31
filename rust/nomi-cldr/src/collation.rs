//! Compiles CLDR's collations: the root order, and what each locale changes of
//! it (the crate's documentation, "Collation").

mod builder;
mod encode;
mod fractional;
mod rules;
mod weights;

use std::collections::BTreeMap;
use std::path::Path;

use nomi_locale::collation::{Element, Table, TERTIARY_BITS};

use crate::load;
use builder::Builder;
use fractional::Fractional;

/// The types of collation that are compiled. The private ones are for others
/// to import. Left out are `search` and `searchjl`, which are for matching;
/// `unihan` and `private-unihan`, which need Unihan's index; `zhuyin`, which is
/// 287 KB and longer than ICU's; `eor` and `emoji`, which are other root
/// orders; and what has an `alt`.
pub const COLLATION_TYPES: [&str; 11] = [
    "standard",
    "phonebook",
    "traditional",
    "pinyin",
    "stroke",
    "dictionary",
    "phonetic",
    "compat",
    "digits-after",
    "private-pinyin",
    "private-kana",
];

/// The compiled tables. Locales are by their tags.
pub(crate) struct Collations {
    pub root: Vec<u8>,
    /// Those of each locale, by `collation` and a tab and their type.
    pub tailorings: BTreeMap<String, BTreeMap<String, Vec<u8>>>,
    /// The type of each locale whose own is not `standard`.
    pub defaults: BTreeMap<String, String>,
}

/// The mappings of the texts that start with one code point: the elements of
/// each text, after another when that is not empty.
type Mappings = BTreeMap<(String, String), Vec<Element>>;

pub(crate) fn compile(dir: &Path) -> Result<Collations, String> {
    let dir = dir.join("collation");
    let fractional = Fractional::read(&load(&dir.join("FractionalUCA_SHORT.txt"))?)?;
    let rules = Rules::read(&load(&dir.join("rules.txt"))?)?;
    let mut out = Collations {
        root: encode::root(&fractional.root, &fractional.mappings)?,
        tailorings: BTreeMap::new(),
        defaults: BTreeMap::new(),
    };
    let own = rules
        .defaults
        .iter()
        .filter(|(_, kind)| *kind != "standard");
    for (locale, kind) in own {
        out.defaults.insert(tag(locale), kind.clone());
    }
    for (locale, kind) in rules.rules.keys() {
        if kind.starts_with("private-") {
            continue;
        }
        let table = Builder::compile(&fractional, &rules, locale, kind);
        let table = table.map_err(|why| format!("collation {locale} {kind}: {why}"))?;
        let of = out.tailorings.entry(tag(locale)).or_default();
        of.insert(format!("collation\t{kind}"), table);
    }
    Ok(out)
}

/// The tag of a locale as CLDR names its file: `zh-Hant` for `zh_Hant`.
fn tag(locale: &str) -> String {
    match locale {
        "root" => "und".to_string(),
        locale => locale.replace('_', "-"),
    }
}

/// `rules.txt`: `@default <locale> <type>` is the type a locale uses, and
/// `@rules <locale> <type>` starts the rules of a type.
#[derive(Debug)]
pub struct Rules {
    /// The type of each locale that names one.
    pub defaults: BTreeMap<String, String>,
    /// The rules of each locale's types, by the locale and the type.
    pub rules: BTreeMap<(String, String), String>,
}

impl Rules {
    pub fn read(text: &str) -> Result<Rules, String> {
        let mut defaults = BTreeMap::new();
        let mut rules: BTreeMap<_, String> = BTreeMap::new();
        let mut of = None;
        for line in text.lines() {
            let fields: Vec<&str> = line.split_whitespace().collect();
            let named = |locale: &str, kind: &str| (locale.to_string(), kind.to_string());
            match (&fields[..], &of) {
                (["@default", locale, kind], _) => {
                    defaults.extend([named(locale, kind)]);
                }
                (["@rules", locale, kind], _) => {
                    let key = named(locale, kind);
                    rules.insert(key.clone(), String::new());
                    of = Some(key);
                }
                (["@default" | "@rules", ..], _) => return Err(format!("rules.txt: bad {line:?}")),
                (_, Some(key)) => {
                    let rules = rules.entry(key.clone()).or_default();
                    rules.push_str(line);
                    rules.push('\n');
                }
                _ if line.starts_with('#') => {}
                _ => return Err(format!("rules.txt: {line:?} is of no collation")),
            }
        }
        Ok(Rules { defaults, rules })
    }
}

/// The levels at which two texts can differ, the strongest first.
const PRIMARY: u32 = 0;
const SECONDARY: u32 = 1;
const TERTIARY: u32 = 2;
const QUATERNARY: u32 = 3;
/// The strength of a difference at no level.
const IDENTICAL: u32 = nomi_locale::collation::IDENTICAL as u32;

/// The secondary and tertiary weight that most elements have.
const COMMON: u32 = 0x0500;

fn made(primary: u32, secondary: u32, low: u32) -> Element {
    u64::from(primary) << 32 | u64::from(secondary) << 16 | u64::from(low)
}

fn primary(element: Element) -> u32 {
    (element >> 32) as u32
}

fn secondary(element: Element) -> u32 {
    (element as u32) >> 16
}

fn tertiary(element: Element) -> u32 {
    element as u32 & TERTIARY_BITS
}

/// The strongest level at which an element has a weight.
fn strength(element: Element) -> u32 {
    match element {
        _ if primary(element) != 0 => PRIMARY,
        _ if secondary(element) != 0 => SECONDARY,
        0 => IDENTICAL,
        _ => TERTIARY,
    }
}

/// Gives a table the mappings of the texts that start with a code point.
fn set(table: &mut Table, first: char, mappings: &Mappings) {
    let mappings = mappings.iter();
    let mappings = mappings.map(|((text, after), of)| (after.as_str(), text.as_str(), &of[..]));
    table.set(first, mappings);
}
