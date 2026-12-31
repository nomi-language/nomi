//! The part of the data that a program carries: what the locales it lists
//! reach (`Data.Select` of internal/cldrdata, with every part).

use std::collections::{BTreeMap, BTreeSet, HashSet};

use crate::data::{Data, Records, DEFAULT_CURRENCY_DIGITS, FORMAT_VERSION, ROOT};
use crate::locale::{chain, Inheritance};

/// The value of a record: its fields after its key, or the bytes of a table.
enum Held<'a> {
    Fields(&'a str),
    Table(&'a [u8]),
}

impl Data {
    /// The bundle of a program that lists `locales`, whose own is `source`.
    ///
    /// The section of each holds every record that it reaches, so it needs no
    /// other beside it, and root's follows them. The parents are whole, since
    /// the parents of any tag are looked up.
    pub fn select(&self, locales: &[String], source: &str) -> Vec<u8> {
        let mut out = Vec::new();
        let mut line = |fields: &[&str]| {
            out.extend(fields.join("\t").as_bytes());
            out.push(b'\n');
        };
        line(&["nomi-cldr", FORMAT_VERSION]);
        line(&["cldr", self.release()]);
        if locales.iter().any(|x| x == source) {
            line(&["source", source]);
        }
        line(&["available", &locales.join(",")]);
        for (kind, parents) in [
            ("parent", &self.parents),
            ("plural-parent", &self.plural_parents),
        ] {
            for (tag, parent) in parents {
                line(&[kind, tag, parent]);
            }
        }
        if !self.nonlikely_script_parent.is_empty() {
            line(&["nonlikely-script-parent", &self.nonlikely_script_parent]);
        }
        let mut plurals: HashSet<String> = HashSet::from([ROOT.to_string()]);
        for tag in locales {
            plurals.extend(chain(self, tag, Inheritance::Plural));
        }
        for kind in ["cardinal", "ordinal"] {
            for set in self.plural_sets.iter().filter(|x| x[0] == kind) {
                let tags = set[1].split(',').filter(|x| plurals.contains(*x));
                let tags = tags.collect::<Vec<_>>().join(",");
                if !tags.is_empty() {
                    let rules = set[2..].iter().map(String::as_str);
                    line(&[&[kind, &tags][..], &rules.collect::<Vec<_>>()].concat());
                }
            }
        }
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
        for (tag, parent) in &self.collation_parents {
            line(&["collation-parent", tag, parent]);
        }
        let table = |out: &mut Vec<u8>, key: &str, table: &[u8]| {
            out.extend(format!("{key}\t{}\n", table.len()).as_bytes());
            out.extend(table);
            out.push(b'\n');
        };
        if !self.collation_root.is_empty() {
            table(&mut out, "collation-root", &self.collation_root);
        }
        let mut systems = BTreeSet::new();
        let root = Some(ROOT).filter(|x| !locales.iter().any(|y| y == x));
        for tag in locales.iter().map(String::as_str).chain(root) {
            out.extend(format!("locale\t{tag}\n").as_bytes());
            for (key, held) in self.reached(tag) {
                systems.extend(key.strip_prefix("symbols\t").map(String::from));
                match held {
                    Held::Fields(x) => out.extend(format!("{key}\t{x}\n").as_bytes()),
                    Held::Table(x) => table(&mut out, &key, x),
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
        const DEFAULT: &str = "collation-default";
        let main = Records::along(self, &chain(self, tag, Inheritance::Main));
        let collation = Records::along(self, &chain(self, tag, Inheritance::Collation));
        let fields = main.each().filter(|x| x.0 != DEFAULT);
        let default = collation.find(DEFAULT).map(|x| (DEFAULT, x));
        let fields = fields.chain(default);
        let mut out: BTreeMap<_, _> = fields
            .map(|(key, x)| (key.to_string(), Held::Fields(x)))
            .collect();
        let tables = collation.tailorings().into_iter();
        out.extend(tables.map(|(kind, x)| (format!("collation\t{kind}"), Held::Table(x))));
        out
    }
}
