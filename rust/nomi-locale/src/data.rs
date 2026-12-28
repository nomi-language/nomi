//! A program's CLDR data: what its bundle holds, and how a record is looked
//! up for a locale.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use crate::collator::Collators;
use crate::locale::{chain, Inheritance};
use crate::plural::Rules;

/// The minor digits of a currency the bundle names no digits for.
pub(crate) const DEFAULT_CURRENCY_DIGITS: i64 = 2;

/// The locale every lookup ends at.
pub(crate) const ROOT: &str = "und";

/// The version of the format.
pub(crate) const VERSION: &str = "7";

/// A decoded CLDR bundle. The bundle is the one an image carries, which
/// internal/cldrdata writes and whose package doc gives the format.
#[derive(Debug, Default)]
pub struct Data {
    /// The release of CLDR.
    release: String,
    pub(crate) parents: BTreeMap<String, String>,
    pub(crate) plural_parents: BTreeMap<String, String>,
    pub(crate) collation_parents: BTreeMap<String, String>,
    /// The parent of a language in a script that is not its likely one, which
    /// is root, or "" when it has none of its own.
    pub(crate) nonlikely_script_parent: String,
    /// The fields of each record of plural rules.
    pub(crate) plural_sets: Vec<Vec<String>>,
    pub(crate) cardinal: HashMap<String, Arc<Rules>>,
    pub(crate) ordinal: HashMap<String, Arc<Rules>>,
    /// The ten digits of each numbering system, from zero.
    pub(crate) digits: HashMap<String, [char; 10]>,
    pub(crate) currencies: BTreeMap<String, i64>,
    /// The locales the program lists, when the bundle says.
    pub(crate) available: Option<Vec<String>>,
    /// The locales of a browser build whose records are in files of their
    /// own.
    pub(crate) remote: Vec<String>,
    /// The program's own locale, which one it does not carry formats as.
    source: Option<String>,
    sections: BTreeMap<String, Section>,
    pub(crate) collation_root: Vec<u8>,
    pub(crate) collators: Collators,
}

/// The records of one locale.
#[derive(Debug, Default)]
struct Section {
    /// The fields after a record's key, by the key: its kind and the fields
    /// that tell it from others of the kind (`symbols\tlatn`).
    records: HashMap<String, String>,
    /// The collation tables by their type.
    tailorings: HashMap<String, Vec<u8>>,
}

/// How many fields a record of a locale has after its kind, and how many of
/// them are part of its key.
fn shape(kind: &str) -> Option<(usize, usize)> {
    Some(match kind {
        "min-grouping" | "genders" | "cases" | "collation-default" => (1, 0),
        "numbering" => (2, 0),
        "gmt" => (3, 0),
        "currency-unit" => (6, 0),
        "decimal" | "percent" | "currency-symbol" | "currency-narrow" | "date-format"
        | "time-format" | "datetime-format" | "skeleton" | "collation" => (2, 1),
        "day-periods" | "eras" => (3, 1),
        "list" | "currency-pattern" => (5, 1),
        "relative" => (6, 1),
        "currency-names" | "relative-future" | "relative-past" | "duration-unit" => (7, 1),
        "symbols" | "days" => (8, 1),
        "months" => (13, 1),
        _ => return None,
    })
}

impl Data {
    /// Reads a bundle. An image with no bundle has an empty one, which reads
    /// as empty data.
    pub fn decode(bundle: &[u8]) -> Result<Data, String> {
        let mut data = Data::default();
        if !bundle.is_empty() {
            data.read(bundle)?;
        }
        Ok(data)
    }

    /// Adds what a bundle holds to the data.
    pub fn read(&mut self, bundle: &[u8]) -> Result<(), String> {
        let (header, mut rest) = cut(bundle, b'\n');
        if header != format!("nomi-cldr\t{VERSION}").as_bytes() {
            return Err(format!("not a version {VERSION} CLDR blob"));
        }
        let mut released = false;
        // The locale the records are of.
        let mut locale: Option<String> = None;
        let mut n = 1;
        while !rest.is_empty() {
            n += 1;
            let line;
            (line, rest) = cut(rest, b'\n');
            let line = String::from_utf8_lossy(line);
            let fields: Vec<&str> = line.split('\t').collect();
            let bad = |why: String| format!("CLDR blob, line {n}: {why}");
            let mut table: &[u8] = b"";
            if let ["collation-root" | "collation", .., size] = fields[..] {
                // Its last field counts the bytes that follow the line,
                // before a line break of their own.
                let size: usize = size
                    .parse()
                    .ok()
                    .filter(|&size| rest.get(size) == Some(&b'\n'))
                    .ok_or_else(|| bad(format!("bad length of {}", fields[0])))?;
                (table, rest) = (&rest[..size], &rest[size + 1..]);
            }
            if let Some((count, keys)) = shape(fields[0]) {
                let section = locale.as_ref().and_then(|tag| self.sections.get_mut(tag));
                let Some(section) = section else {
                    return Err(bad(format!("{} outside a locale section", fields[0])));
                };
                if fields.len() != count + 1 {
                    return Err(bad(format!("{} takes {count} fields", fields[0])));
                }
                section.record(&fields, keys, table);
            } else if let ["locale", tag] = fields[..] {
                if tag.is_empty() {
                    return Err(bad("locale takes one field".to_string()));
                }
                self.sections.entry(tag.to_string()).or_default();
                locale = Some(tag.to_string());
            } else {
                self.record(&fields, table).map_err(bad)?;
                released |= fields[0] == "cldr";
            }
            n += table.iter().filter(|&&b| b == b'\n').count();
        }
        if !released {
            return Err("the data names no CLDR release".to_string());
        }
        Ok(())
    }

    /// Reads a record that is of no locale.
    fn record(&mut self, fields: &[&str], table: &[u8]) -> Result<(), String> {
        match *fields {
            ["cldr", release] => self.release = release.to_string(),
            ["build", _] => {}
            ["parent", tag, parent] => {
                self.parents.insert(tag.to_string(), parent.to_string());
            }
            ["plural-parent", tag, parent] => {
                let parents = &mut self.plural_parents;
                parents.insert(tag.to_string(), parent.to_string());
            }
            ["collation-parent", tag, parent] => {
                let parents = &mut self.collation_parents;
                parents.insert(tag.to_string(), parent.to_string());
            }
            ["nonlikely-script-parent", parent] => {
                self.nonlikely_script_parent = parent.to_string();
            }
            [kind @ ("cardinal" | "ordinal"), tags, ref rules @ ..] => {
                let set = fields.iter().map(|x| x.to_string());
                self.plural_sets.push(set.collect());
                let rules = Arc::new(Rules::parse(rules)?);
                let sets = match kind {
                    "cardinal" => &mut self.cardinal,
                    _ => &mut self.ordinal,
                };
                for tag in tags.split(',') {
                    sets.insert(tag.to_string(), rules.clone());
                }
            }
            ["digits", system, digits] => {
                let digits: Vec<char> = digits.chars().collect();
                let digits = digits
                    .try_into()
                    .map_err(|digits: Vec<char>| format!("{system} has {} digits", digits.len()))?;
                self.digits.insert(system.to_string(), digits);
            }
            ["currencies", codes] => {
                for code in codes.split(',') {
                    self.currencies
                        .entry(code.to_string())
                        .or_insert(DEFAULT_CURRENCY_DIGITS);
                }
            }
            ["currency-digits", digits, codes] => {
                let digits = digits
                    .parse()
                    .ok()
                    .filter(|digits| *digits >= 0)
                    .ok_or_else(|| format!("bad digits {digits:?}"))?;
                for code in codes.split(',') {
                    self.currencies.insert(code.to_string(), digits);
                }
            }
            ["available", tags] => self.available = Some(tag_list(tags)),
            ["remote", tags] => self.remote = tag_list(tags),
            ["source", tag] if !tag.is_empty() => self.source = Some(tag.to_string()),
            ["collation-root", _] => self.collation_root = table.to_vec(),
            ["parent" | "plural-parent" | "collation-parent" | "digits" | "currency-digits", ..] => {
                return Err(format!("{} takes two fields", fields[0]));
            }
            ["cardinal" | "ordinal", ..] => return Err(format!("{} names no locale", fields[0])),
            ["cldr"
            | "build"
            | "nonlikely-script-parent"
            | "currencies"
            | "available"
            | "remote"
            | "source"
            | "collation-root"
            | "locale", ..] => return Err(format!("{} takes one field", fields[0])),
            _ => return Err(format!("unknown record {:?}", fields[0])),
        }
        Ok(())
    }

    /// The release of CLDR that the data is of.
    pub fn release(&self) -> &str {
        &self.release
    }

    /// Whether the bundle has a section for the locale.
    pub fn has(&self, tag: &str) -> bool {
        self.sections.contains_key(tag)
    }

    /// The locales the bundle has a section for, in order.
    pub(crate) fn locales(&self) -> impl Iterator<Item = &String> {
        self.sections.keys()
    }

    /// The program's own locale, when a lookup along `chain` falls back to
    /// it: when the program carries no locale of the chain. It does not carry
    /// one whose records are in a file.
    pub(crate) fn source_of(&self, chain: &[String]) -> Option<&str> {
        let carried = |tag| self.sections.contains_key(tag) && !self.remote.contains(tag);
        let source = self.source.as_deref();
        source.filter(|_| !chain.iter().any(carried))
    }
}

impl Section {
    /// Adds a record whose first `keys` fields after its kind are its key.
    fn record(&mut self, fields: &[&str], keys: usize, table: &[u8]) {
        if let ["collation", kind, _] = *fields {
            self.tailorings.insert(kind.to_string(), table.to_vec());
            return;
        }
        let (key, value) = fields.split_at(keys + 1);
        self.records.insert(key.join("\t"), value.join("\t"));
    }
}

/// The records of a locale: its own, then those of its parents, then root's.
/// A locale the program does not carry has the program's own locale's before
/// root's.
#[derive(Clone)]
pub(crate) struct Records<'a> {
    sections: Vec<&'a Section>,
}

impl<'a> Records<'a> {
    pub fn of(data: &'a Data, locale: &str) -> Records<'a> {
        Records::along(data, &chain(data, locale, Inheritance::Main))
    }

    pub fn along(data: &'a Data, chain: &[String]) -> Records<'a> {
        let tags = chain.iter().map(String::as_str);
        let tags = tags.chain(data.source_of(chain)).chain([ROOT]);
        Records {
            sections: tags.filter_map(|tag| data.sections.get(tag)).collect(),
        }
    }

    /// The nearest record of a key, or "" when there is none.
    pub fn get(&self, key: &str) -> &'a str {
        self.find(key).unwrap_or("")
    }

    pub fn find(&self, key: &str) -> Option<&'a str> {
        let mut found = self.sections.iter().filter_map(|s| s.records.get(key));
        found.next().map(String::as_str)
    }

    pub fn tailoring(&self, kind: &str) -> Option<&'a [u8]> {
        let mut found = self.sections.iter().filter_map(|s| s.tailorings.get(kind));
        found.next().map(Vec::as_slice)
    }

    /// The nearest record of each key, in no order.
    pub fn each(&self) -> impl Iterator<Item = (&'a str, &'a str)> {
        let mut out = HashMap::new();
        for (key, value) in self.sections.iter().flat_map(|s| &s.records) {
            out.entry(key.as_str()).or_insert(value.as_str());
        }
        out.into_iter()
    }

    /// The nearest collation table of each type.
    pub fn tailorings(&self) -> BTreeMap<&'a str, &'a [u8]> {
        let mut out = BTreeMap::new();
        for (kind, table) in self.sections.iter().flat_map(|s| &s.tailorings) {
            out.entry(kind.as_str()).or_insert(table.as_slice());
        }
        out
    }

    /// The nearest record of each key of a kind, by the rest of the key.
    pub fn all(&self, kind: &str) -> BTreeMap<&'a str, &'a str> {
        let mut out = BTreeMap::new();
        for (key, value) in self.sections.iter().flat_map(|s| &s.records) {
            if let Some((_, rest)) = key.split_once('\t').filter(|(of, _)| *of == kind) {
                out.entry(rest).or_insert(value.as_str());
            }
        }
        out
    }
}

/// The tags or the names of a record, which are none when it is empty.
pub(crate) fn tag_list(tags: &str) -> Vec<String> {
    tags.split(',')
        .filter(|_| !tags.is_empty())
        .map(str::to_string)
        .collect()
}

fn cut(s: &[u8], at: u8) -> (&[u8], &[u8]) {
    match s.iter().position(|&b| b == at) {
        Some(i) => (&s[..i], &s[i + 1..]),
        None => (s, b""),
    }
}
