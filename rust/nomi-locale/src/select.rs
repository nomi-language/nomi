//! The part of the data that a program carries: what it reads, of the locales
//! that it lists or of every one (`Data.Select` of internal/cldrdata).

use std::collections::{BTreeMap, BTreeSet, HashSet};

use crate::data::{shape, Data, Records, DEFAULT_CURRENCY_DIGITS, FORMAT_VERSION, ROOT};
use crate::locale::{chain, Inheritance};
use crate::parts::Parts;
use crate::skeleton::resolve;

/// What of the data a program reads.
#[derive(Clone, Debug)]
pub struct Selection {
    pub parts: Parts,
    /// The skeletons that it writes dates with, when they are all known. Each
    /// locale has their patterns, and without [`Parts::SKELETONS`] no formats
    /// to match another skeleton with.
    pub skeletons: Option<Vec<String>>,
    /// The codes of the currencies that it writes amounts in, when they are all
    /// known. A locale has the symbols and the names of those alone.
    pub currencies: Option<Vec<String>>,
}

impl Selection {
    /// All of it.
    pub const WHOLE: Selection = Selection {
        parts: Parts::ALL,
        skeletons: None,
        currencies: None,
    };

    /// Whether the record of this key is read.
    fn takes(&self, key: &str) -> bool {
        let (kind, rest) = key.split_once('\t').unwrap_or((key, ""));
        let is_read = shape(kind).is_some_and(|(.., part)| self.parts.has(part));
        let is_of_one = matches!(
            kind,
            "currency-symbol" | "currency-narrow" | "currency-names"
        );
        let mut codes = self.currencies.iter().filter(|_| is_of_one);
        is_read && codes.all(|x| x.iter().any(|code| code == rest))
    }
}

/// The value of a record: its fields after its key, or the bytes of a table.
enum Held<'a> {
    Fields(&'a str),
    Table(&'a [u8]),
}

impl Data {
    /// The bundle of a program that lists `locales`, whose own is `source`, with
    /// all of the data that they reach.
    pub fn select(&self, locales: &[String], source: &str) -> Vec<u8> {
        self.cut(Some((locales, source)), &Selection::WHOLE)
    }

    /// The bundle of a program that reads what `of` says. It lists the locales
    /// that `listed` has, whose own is the source that comes with them, or it
    /// lists none and may read any.
    ///
    /// The section of a listed locale holds every record that it reaches, so it
    /// needs no other beside it, and root's follows them. A program that lists
    /// none has each section as it is. A section says that the program has the
    /// locale, so one is there for plural rules or for the locales' names, with
    /// no record.
    pub fn cut(&self, listed: Option<(&[String], &str)>, of: &Selection) -> Vec<u8> {
        let parts = of.parts;
        let mut out = Vec::new();
        if parts.is_empty() {
            return out;
        }
        let mut line = |fields: &[&str]| {
            out.extend(fields.join("\t").as_bytes());
            out.push(b'\n');
        };
        line(&["nomi-cldr", FORMAT_VERSION]);
        line(&["cldr", self.release()]);
        let has_sections = parts.has(Parts::OF_A_LOCALE | Parts::PLURALS);
        if let Some((locales, source)) = listed {
            if has_sections && locales.iter().any(|x| x == source) {
                line(&["source", source]);
            }
            if parts.has(Parts::AVAILABLE) {
                line(&["available", &locales.join(",")]);
            }
        }
        if parts.has(Parts::PARENTS | Parts::LISTED_PARENTS) {
            let listed = listed.filter(|_| !parts.has(Parts::PARENTS));
            let languages = listed.map(|x| x.0.iter().map(|x| language(x)).collect::<HashSet<_>>());
            let is_kept = |x: &(&String, &String)| {
                let languages = languages.as_ref();
                let of = |tag| languages.is_none_or(|all| all.contains(language(tag)));
                of(x.0) || of(x.1)
            };
            for (kind, parents) in [
                ("parent", &self.parents),
                ("plural-parent", &self.plural_parents),
            ] {
                for (tag, parent) in parents.iter().filter(is_kept) {
                    line(&[kind, tag, parent]);
                }
            }
            if !self.nonlikely_script_parent.is_empty() {
                line(&["nonlikely-script-parent", &self.nonlikely_script_parent]);
            }
        }
        if parts.has(Parts::PLURALS) {
            let kept = listed.map(|(locales, _)| {
                let chains = locales.iter().map(|x| chain(self, x, Inheritance::Plural));
                let chains = chains.flatten().chain([ROOT.to_string()]);
                chains.collect::<HashSet<String>>()
            });
            let is_kept = |x: &&str| kept.as_ref().is_none_or(|all| all.contains(*x));
            for kind in ["cardinal", "ordinal"] {
                for set in self.plural_sets.iter().filter(|x| x[0] == kind) {
                    let tags = set[1].split(',').filter(is_kept);
                    let tags = tags.collect::<Vec<_>>().join(",");
                    if !tags.is_empty() {
                        let rules = set[2..].iter().map(String::as_str);
                        line(&[&[kind, &tags][..], &rules.collect::<Vec<_>>()].concat());
                    }
                }
            }
        }
        if parts.has(Parts::CURRENCY_CODES) {
            let mut by_digits = BTreeMap::<i64, Vec<&str>>::new();
            for (code, digits) in &self.currencies {
                by_digits.entry(*digits).or_default().push(code);
            }
            by_digits.remove(&DEFAULT_CURRENCY_DIGITS);
            let codes: Vec<&str> = self.currencies.keys().map(String::as_str).collect();
            line(&["currencies", &codes.join(",")]);
            for (digits, codes) in by_digits {
                line(&["currency-digits", &digits.to_string(), &codes.join(",")]);
            }
        }
        let table = |out: &mut Vec<u8>, key: &str, table: &[u8]| {
            out.extend(format!("{key}\t{}\n", table.len()).as_bytes());
            out.extend(table);
            out.push(b'\n');
        };
        if parts.has(Parts::COLLATION) {
            for (tag, parent) in &self.collation_parents {
                line(&["collation-parent", tag, parent]);
            }
            if !self.collation_root.is_empty() {
                table(&mut out, "collation-root", &self.collation_root);
            }
        }
        if !has_sections && !parts.has(Parts::AVAILABLE) {
            return out;
        }
        let mut systems = BTreeSet::new();
        let tags: Vec<&String> = match listed {
            Some((locales, _)) => locales.iter().collect(),
            None => self.locales().filter(|x| *x != ROOT).collect(),
        };
        let tags = tags.into_iter().map(String::as_str);
        let root = Some(ROOT).filter(|_| !tags.clone().any(|x| x == ROOT));
        for tag in tags.chain(root) {
            out.extend(format!("locale\t{tag}\n").as_bytes());
            let mut held = match listed {
                Some(_) => self.reached(tag),
                None => all_of(&Records::own(self, tag)),
            };
            held.retain(|key, _| of.takes(key));
            for (key, held) in held {
                systems.extend(key.strip_prefix("symbols\t").map(String::from));
                match held {
                    Held::Fields(x) => out.extend(format!("{key}\t{x}\n").as_bytes()),
                    Held::Table(x) => table(&mut out, &key, x),
                }
            }
            let is_formatted = parts.has(Parts::DATES) && !parts.has(Parts::SKELETONS);
            let skeletons = of.skeletons.iter().filter(|_| is_formatted);
            for skeleton in skeletons.flatten().collect::<BTreeSet<_>>() {
                let pattern = resolve(&Records::of(self, tag), skeleton);
                if !pattern.is_empty() {
                    out.extend(format!("skeleton\t{skeleton}\t{pattern}\n").as_bytes());
                }
            }
        }
        for system in systems {
            if let Some(digits) = self.digits.get(&system) {
                let digits: String = digits.iter().collect();
                out.extend(format!("digits\t{system}\t{digits}\n").as_bytes());
            }
        }
        out
    }

    /// Every record that a locale reaches, by its key. Those of collation have
    /// parents of their own: `zh-Hant` orders as `zh` does.
    fn reached(&self, tag: &str) -> BTreeMap<String, Held<'_>> {
        let is_of_collation = |key: &str| {
            let kind = key.split('\t').next();
            let shape = kind.and_then(shape);
            shape.is_some_and(|(.., part)| part == Parts::COLLATION)
        };
        let along = |by| all_of(&Records::along(self, &chain(self, tag, by)));
        let mut out = along(Inheritance::Main);
        out.retain(|key, _| !is_of_collation(key));
        let collation = along(Inheritance::Collation).into_iter();
        out.extend(collation.filter(|(key, _)| is_of_collation(key)));
        out
    }
}

/// Each of `records` by its key, the collation tables among them.
fn all_of<'a>(records: &Records<'a>) -> BTreeMap<String, Held<'a>> {
    let fields = records.each();
    let fields = fields.map(|(key, x)| (key.to_string(), Held::Fields(x)));
    let tables = records.tailorings().into_iter();
    let tables = tables.map(|(kind, x)| (format!("collation\t{kind}"), Held::Table(x)));
    fields.chain(tables).collect()
}

/// The language that a tag starts with.
fn language(tag: &str) -> &str {
    tag.split('-').next().unwrap_or(tag)
}
