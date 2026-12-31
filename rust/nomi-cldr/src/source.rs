//! What CLDR says of no one locale: its plural rules, the parents of its
//! locales, the digits of its numbering systems and the currencies.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::LazyLock;

use nomi_locale::Data;
use serde_json::{Map, Value};

use crate::{header, load, RELEASE};

pub(crate) type Object = Map<String, Value>;

/// The plural categories, in the order that records name them.
pub(crate) const COUNTS: [&str; 6] = ["zero", "one", "two", "few", "many", "other"];

/// The minor digits of a currency that no record names.
const DEFAULT_DIGITS: usize = 2;

/// The sources that are not each locale's.
#[derive(Debug)]
pub struct Supplement {
    /// The rules of each locale, in the order of their categories.
    pub cardinal: BTreeMap<String, Vec<PluralRule>>,
    pub ordinal: BTreeMap<String, Vec<PluralRule>>,
    /// The lines that say the parents of locales.
    parents: String,
    digits: BTreeMap<String, String>,
    currencies: BTreeMap<String, usize>,
}

/// When a number is of a category.
#[derive(Debug)]
pub struct PluralRule {
    pub category: &'static str,
    /// The condition, which is "" for `other`.
    pub condition: String,
    /// The numbers that CLDR gives as examples: `1.5`, or `2~16` for a range,
    /// and `…` for those it does not name.
    pub samples: Vec<String>,
}

impl Supplement {
    pub fn read(dir: &Path) -> Result<Supplement, String> {
        let rules = |name: &str, kind: &str| {
            let of = &supplemental(dir, name)?[kind];
            let rules = object(of).iter().map(|(tag, rules)| {
                let rules = plural_rules(rules).map_err(|why| format!("{name}: {tag}: {why}"))?;
                Ok((tag.clone(), rules))
            });
            rules.collect::<Result<_, String>>()
        };
        Ok(Supplement {
            cardinal: rules("plurals.json", "plurals-type-cardinal")?,
            ordinal: rules("ordinals.json", "plurals-type-ordinal")?,
            parents: parent_lines(dir)?,
            digits: digits(dir)?,
            currencies: currencies(dir)?,
        })
    }

    /// `root.cldr` without its collation.
    pub(crate) fn bundle(&self) -> String {
        let mut out = header() + &self.parents;
        out += &rule_lines("cardinal", &self.cardinal);
        out += &rule_lines("ordinal", &self.ordinal);
        for (system, digits) in &self.digits {
            out += &format!("digits\t{system}\t{digits}\n");
        }
        let codes: Vec<&str> = self.currencies.keys().map(String::as_str).collect();
        out += &format!("currencies\t{}\n", codes.join(","));
        let mut by_digits: BTreeMap<usize, Vec<&str>> = BTreeMap::new();
        for (code, digits) in &self.currencies {
            by_digits.entry(*digits).or_default().push(code);
        }
        by_digits.remove(&DEFAULT_DIGITS);
        for (digits, codes) in by_digits {
            out += &format!("currency-digits\t{digits}\t{}\n", codes.join(","));
        }
        out
    }
}

/// The parents alone of the locales that the sources in `dir` are of.
pub(crate) fn parents(dir: &Path) -> Result<Data, String> {
    Data::decode((header() + &parent_lines(dir)?).as_bytes())
}

fn parent_lines(dir: &Path) -> Result<String, String> {
    let of = &supplemental(dir, "parentLocales.json")?["parentLocales"];
    let lines = |kind: &str, component: &str| -> String {
        let parents = object(&of[component]).iter();
        let lines = parents.map(|(tag, parent)| format!("{kind}\t{tag}\t{}\n", text(parent)));
        lines.collect()
    };
    let nonlikely = match text(&of["_localeRules"]["parentLocale"]["nonlikelyScript"]) {
        "" => String::new(),
        "root" => "nonlikely-script-parent\tund\n".to_string(),
        parent => format!("nonlikely-script-parent\t{parent}\n"),
    };
    Ok([
        lines("parent", "parentLocale"),
        lines("plural-parent", "plurals"),
        nonlikely,
        lines("collation-parent", "collations"),
    ]
    .concat())
}

fn plural_rules(rules: &Value) -> Result<Vec<PluralRule>, String> {
    let mut out = Vec::new();
    for (key, rule) in object(rules) {
        let name = key.strip_prefix("pluralRule-count-");
        let category = COUNTS.iter().find(|count| Some(**count) == name);
        let category = *category.ok_or_else(|| format!("unknown key {key:?}"))?;
        let mut parts = text(rule).split('@');
        let condition: Vec<&str> = parts.next().unwrap_or("").split_whitespace().collect();
        if (category == "other") != condition.is_empty() {
            return Err(format!("{category} is {condition:?}"));
        }
        let mut samples = Vec::new();
        for part in parts {
            let (kind, list) = part.split_once(' ').unwrap_or((part, ""));
            if !matches!(kind, "integer" | "decimal") {
                return Err(format!("{category}: unknown kind of sample {kind:?}"));
            }
            let list = list.split(',').map(str::trim).filter(|x| !x.is_empty());
            samples.extend(list.map(str::to_string));
        }
        out.push(PluralRule {
            category,
            condition: condition.join(" "),
            samples,
        });
    }
    out.sort_by_key(|rule| COUNTS.iter().position(|count| *count == rule.category));
    Ok(out)
}

/// A line for each set of rules, naming the locales that share it, in the
/// order of their first locales.
fn rule_lines(kind: &str, by_locale: &BTreeMap<String, Vec<PluralRule>>) -> String {
    let mut sets: Vec<(String, Vec<&str>)> = Vec::new();
    for (tag, rules) in by_locale {
        let rules = rules.iter().filter(|rule| rule.category != "other");
        let rules = rules.map(|rule| format!("\t{} {}", rule.category, rule.condition));
        let rules: String = rules.collect();
        match sets.iter_mut().find(|(set, _)| *set == rules) {
            Some((_, tags)) => tags.push(tag),
            None => sets.push((rules, vec![tag])),
        }
    }
    let line = |(rules, tags): (String, Vec<&str>)| format!("{kind}\t{}{rules}\n", tags.join(","));
    sets.into_iter().map(line).collect()
}

/// The ten digits of each numbering system that has digits.
fn digits(dir: &Path) -> Result<BTreeMap<String, String>, String> {
    let name = "numberingSystems.json";
    let systems = &supplemental(dir, name)?["numberingSystems"];
    let numeric = object(systems)
        .iter()
        .filter(|(_, system)| system["_type"] == "numeric");
    let digits = numeric.map(|(system, of)| {
        let digits = text(&of["_digits"]);
        match digits.chars().count() {
            10 => Ok((system.clone(), digits.to_string())),
            n => Err(format!("{name}: {system} has {n} digits")),
        }
    });
    digits.collect()
}

/// The minor digits of every currency: of the codes that regions have used,
/// that a locale names, and that CLDR has digits for.
fn currencies(dir: &Path) -> Result<BTreeMap<String, usize>, String> {
    let name = "currencyData.json";
    let data = json(&dir.join(name))?;
    check_release(name, &data["_cldrVersion"])?;
    let locales = own_values(dir, "currencies.json")?;
    let used = data["codes"].as_array().into_iter().flatten().map(text);
    let named = locales
        .values()
        .flat_map(|of| object(of).keys().map(String::as_str));
    let minor = object(&data["digits"]);
    let minor = minor.iter().filter(|(code, _)| *code != "DEFAULT");
    let codes = used
        .chain(named)
        .chain(minor.clone().map(|(code, _)| &**code));
    let codes: BTreeSet<&str> = codes.collect();
    let is_code = |x: &&str| x.len() == 3 && x.bytes().all(|b| b.is_ascii_uppercase());
    if let Some(code) = codes.iter().find(|code| !is_code(code)) {
        return Err(format!("{code:?} is no ISO 4217 code"));
    }
    let codes = codes.iter().map(|code| (code.to_string(), DEFAULT_DIGITS));
    let mut out: BTreeMap<String, usize> = codes.collect();
    for (code, digits) in minor {
        let digits = text(digits).parse().ok().filter(|n| *n <= 18);
        let digits = digits.ok_or_else(|| format!("{name}: bad digits of {code}"))?;
        out.insert(code.clone(), digits);
    }
    Ok(out)
}

/// The values of each locale in a file that leaves out what its parents give
/// it.
pub(crate) fn own_values(dir: &Path, name: &str) -> Result<Object, String> {
    let mut read = json(&dir.join(name))?;
    check_release(name, &read["_cldrVersion"])?;
    match read["main"].take() {
        Value::Object(main) if main.contains_key("und") => Ok(main),
        _ => Err(format!("{name} has no root locale (und)")),
    }
}

/// Fails for a file of a release that is not [`RELEASE`]. A file may name its
/// major version alone.
fn check_release(name: &str, version: &Value) -> Result<(), String> {
    match text(version) {
        version if version == RELEASE || version == major() => Ok(()),
        version => Err(format!("{name} is of CLDR {version:?}, and not {RELEASE}")),
    }
}

pub(crate) fn major() -> &'static str {
    RELEASE.split('.').next().unwrap_or(RELEASE)
}

/// What a file of `cldr-core` holds.
pub(crate) fn supplemental(dir: &Path, name: &str) -> Result<Value, String> {
    let read = json(&dir.join(name))?["supplemental"].take();
    check_release(name, &read["version"]["_cldrVersion"])?;
    Ok(read)
}

pub(crate) fn json(path: &Path) -> Result<Value, String> {
    serde_json::from_str(&load(path)?).map_err(|why| format!("{}: {why}", path.display()))
}

/// The text of a value, "" for a value that is none. A pattern that writes some
/// of its numbers in another system (`{"_value": "d/M/yy", "_numbers":
/// "M=romanlow"}`, of Hawaiian's months) is the pattern alone.
pub(crate) fn text(value: &Value) -> &str {
    value
        .get("_value")
        .unwrap_or(value)
        .as_str()
        .unwrap_or_default()
}

/// The fields of a value, none for a value that is no object.
pub(crate) fn object(value: &Value) -> &Object {
    static NONE: LazyLock<Object> = LazyLock::new(Object::new);
    value.as_object().unwrap_or(&NONE)
}
