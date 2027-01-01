//! What CLDR says of each locale: how it writes numbers, money, lists, dates
//! and lengths of time, as the records of its section.

use std::collections::BTreeMap;
use std::path::Path;

use nomi_locale::{check_number_pattern, locale_fallbacks, pieces, Data};
use serde_json::Value;

use crate::source::{json, object, own_values, parents, supplemental, text, Object, COUNTS};

/// The records of a locale: the fields of each after its key, by the key.
pub type Records = BTreeMap<String, String>;

/// Every record of each locale, the ones its parents give it with them.
#[derive(Debug)]
pub struct Sources(pub BTreeMap<String, Records>);

/// The symbols of a numbering system that a record has, in its order.
pub(crate) const SYMBOLS: [&str; 7] = [
    "decimal",
    "group",
    "percentSign",
    "plusSign",
    "minusSign",
    "infinity",
    "nan",
];

/// The types of list, in the order std's `ListStyle` and `ListWidth` declare
/// them.
const LISTS: [&str; 9] = [
    "standard",
    "standard-short",
    "standard-narrow",
    "or",
    "or-short",
    "or-narrow",
    "unit",
    "unit-short",
    "unit-narrow",
];

/// The units of a time from now, in the order std's `TimeUnit` declares them.
pub(crate) const RELATIVE_UNITS: [&str; 8] = [
    "second", "minute", "hour", "day", "week", "month", "quarter", "year",
];

/// The units of a length of time, the largest first.
pub(crate) const DURATION_UNITS: [&str; 6] = [
    "hour",
    "minute",
    "second",
    "millisecond",
    "microsecond",
    "nanosecond",
];

pub(crate) const UNIT_WIDTHS: [&str; 3] = ["long", "short", "narrow"];

/// The lengths of a date and of a time, as std's `DateStyle` and `TimeStyle`
/// declare them.
pub(crate) const STYLES: [&str; 4] = ["full", "long", "medium", "short"];

/// What a reader adds to a locale's records, of its values in a file.
type Reader = fn(&Object, &mut Records) -> Result<(), String>;

/// The files that hold each locale's own values, and what reads them.
const FILES: [(&str, Reader); 5] = [
    ("currencies.json", currencies),
    ("ca-gregorian.json", calendar),
    ("dateFields.json", relative),
    ("timeZoneNames.json", zone_names),
    ("units.json", units),
];

impl Sources {
    pub fn read(dir: &Path) -> Result<Sources, String> {
        let mut out = BTreeMap::new();
        let numbers = json(&dir.join("numbers.json"))?;
        let lists = json(&dir.join("listPatterns.json"))?;
        for (tag, values) in object(&numbers["main"]) {
            let mut records = Records::new();
            let of = numbers_of(values, &mut records);
            of.map_err(|why| format!("numbers.json: {tag}: {why}"))?;
            let of = lists_of(&lists["main"][tag], &mut records);
            of.map_err(|why| format!("listPatterns.json: {tag}: {why}"))?;
            out.insert(tag.clone(), records);
        }
        let mut sources = Sources(out);
        for tag in object(&lists["main"]).keys() {
            sources.of("listPatterns.json", tag)?;
        }
        sources.grammar(dir)?;
        let parents = parents(dir)?;
        for (file, read) in FILES {
            let values = own_values(dir, file)?;
            for tag in values.keys() {
                let resolved = resolved(&values, tag, &parents);
                let records = sources.of(file, tag)?;
                read(&resolved, records).map_err(|why| format!("{file}: {tag}: {why}"))?;
            }
        }
        Ok(sources)
    }

    fn of(&mut self, file: &str, tag: &str) -> Result<&mut Records, String> {
        let records = self.0.get_mut(tag);
        records.ok_or_else(|| format!("{file}: {tag} has no numbers"))
    }

    /// The locales in the order of their sections: root, whose records the
    /// others fall back to, and then the others.
    pub(crate) fn tags(&self) -> impl Iterator<Item = &str> {
        let others = self
            .0
            .keys()
            .map(String::as_str)
            .filter(|tag| *tag != "und");
        ["und"].into_iter().chain(others)
    }

    /// The records of a locale that its parents, which follow it in `chain`, do
    /// not give it.
    pub(crate) fn own<'a>(
        &'a self,
        tag: &'a str,
        chain: &'a [String],
    ) -> impl Iterator<Item = (&'a str, &'a str)> {
        let root = (tag != "und").then_some("und");
        let parents = chain.iter().skip(1).map(String::as_str);
        let parents: Vec<&str> = parents.filter(|_| root.is_some()).chain(root).collect();
        let inherited = move |key: &str| {
            let mut records = parents.iter().filter_map(|tag| self.0.get(*tag));
            records.find_map(|records| records.get(key))
        };
        let records = self.0.get(tag).into_iter().flatten();
        let own = records.filter(move |(key, value)| inherited(key) != Some(*value));
        own.map(|(key, value)| (key.as_str(), value.as_str()))
    }

    /// Adds the genders and the cases that a language's nouns take.
    fn grammar(&mut self, dir: &Path) -> Result<(), String> {
        let name = "grammaticalFeatures.json";
        let read = supplemental(dir, name)?;
        for (key, features) in object(&read["grammaticalData"]) {
            let Some(tag) = key.strip_suffix("-targets-nominal") else {
                continue;
            };
            let records = self.of(name, tag)?;
            for (feature, kind) in [
                ("grammaticalGender", "genders"),
                ("grammaticalCase", "cases"),
            ] {
                let values = features[feature].as_array().into_iter().flatten();
                let values: Vec<&str> = values.map(text).collect();
                let is_bad = |x: &&str| x.is_empty() || x.contains([',', '\t', '\n']);
                if values.iter().any(is_bad) {
                    return Err(format!("{name}: {tag}: bad {feature} {values:?}"));
                }
                if !values.is_empty() {
                    records.insert(kind.to_string(), values.join(","));
                }
            }
        }
        Ok(())
    }
}

/// The values of a locale and, below them, those of its parents and root's.
pub(crate) fn resolved(values: &Object, tag: &str, parents: &Data) -> Object {
    let mut out = object(&values["und"]).clone();
    if tag != "und" {
        for tag in locale_fallbacks(parents, tag).iter().rev() {
            if let Some(own) = values.get(tag) {
                merge(&mut out, object(own));
            }
        }
    }
    out
}

fn merge(into: &mut Object, from: &Object) {
    for (key, value) in from {
        match (into.get_mut(key), value) {
            (Some(Value::Object(into)), Value::Object(from)) => merge(into, from),
            _ => {
                into.insert(key.clone(), value.clone());
            }
        }
    }
}

/// The fields of a record, none of which may have a tab or a line break.
fn fields(of: &[&str]) -> Result<String, String> {
    match of.iter().find(|field| field.contains(['\t', '\n'])) {
        Some(field) => Err(format!("{field:?} has a tab or a line break")),
        None => Ok(of.join("\t")),
    }
}

/// The six forms of a pattern, whose keys are `prefix` and a category. `other`
/// must be there.
fn forms(of: &Value, prefix: &str) -> Result<String, String> {
    let forms = COUNTS.map(|count| text(&of[format!("{prefix}{count}")]));
    match forms {
        [.., ""] => Err(format!("{prefix}other is missing")),
        forms => fields(&forms),
    }
}

/// Whether a pattern has a place for each of two values.
fn joins(pattern: &str) -> bool {
    pattern.contains("{0}") && pattern.contains("{1}")
}

fn numbers_of(values: &Value, records: &mut Records) -> Result<(), String> {
    let default = text(&values["defaultNumberingSystem"]);
    let native = match text(&values["otherNumberingSystems"]["native"]) {
        "" => default,
        native => native,
    };
    let grouping = text(&values["minimumGroupingDigits"]);
    if default.is_empty() || grouping.is_empty() {
        return Err("no numbering system, or no minimumGroupingDigits".to_string());
    }
    records.insert("numbering".to_string(), format!("{default}\t{native}"));
    records.insert("min-grouping".to_string(), grouping.to_string());
    for (key, of) in object(values) {
        let Some((kind, system)) = key.split_once("-numberSystem-") else {
            continue;
        };
        let bad = |why: String| format!("{key}: {why}");
        let value = match kind {
            "symbols" => {
                let symbols = SYMBOLS.map(|symbol| text(&of[symbol]));
                if symbols.contains(&"") {
                    return Err(bad(format!("a symbol is missing of {symbols:?}")));
                }
                fields(&symbols).map_err(bad)?
            }
            "decimalFormats" | "percentFormats" => {
                let pattern = text(&of["standard"]);
                check_number_pattern(pattern, false).map_err(bad)?;
                pattern.to_string()
            }
            "currencyFormats" => currency_patterns(of).map_err(bad)?,
            _ => continue,
        };
        let kind = match kind {
            "currencyFormats" => "currency-pattern",
            kind => kind.trim_end_matches("Formats"),
        };
        records.insert(format!("{kind}\t{system}"), value);
    }
    for system in [default, "latn"] {
        if !records.contains_key(&format!("symbols\t{system}")) {
            return Err(format!("no symbols of {system}"));
        }
    }
    // An amount that has its currency's name, from the patterns of the default
    // system or else of the Latin one.
    let prefix = "unitPattern-count-";
    let of = |system: &str| &values[format!("currencyFormats-numberSystem-{system}")];
    let units = match forms(of(default), prefix) {
        Err(_) => forms(of("latn"), prefix)?,
        units => units?,
    };
    if !units.split('\t').all(|unit| unit.is_empty() || joins(unit)) {
        return Err(format!("bad unit pattern in {units:?}"));
    }
    records.insert("currency-unit".to_string(), units);
    Ok(())
}

/// The standard pattern and the accounting one, each with its variant for a
/// symbol that ends in a letter. What CLDR does not have is the standard one,
/// and a variant that it does not have the pattern itself.
fn currency_patterns(of: &Value) -> Result<String, String> {
    let or = |key: &str, otherwise| match text(&of[key]) {
        "" => otherwise,
        pattern => pattern,
    };
    let standard = or("standard", "");
    let apart = or("standard-alphaNextToNumber", standard);
    let (accounting, accounting_apart) = match or("accounting", "") {
        "" => (standard, apart),
        accounting => (accounting, or("accounting-alphaNextToNumber", accounting)),
    };
    let patterns = [standard, apart, accounting, accounting_apart];
    for pattern in patterns {
        check_number_pattern(pattern, true)?;
    }
    fields(&patterns)
}

fn lists_of(values: &Value, records: &mut Records) -> Result<(), String> {
    for list in LISTS {
        let of = &values[format!("listPattern-type-{list}")];
        let patterns = ["start", "middle", "end", "2"].map(|at| text(&of[at]));
        if !patterns.iter().all(|pattern| joins(pattern)) {
            return Err(format!("{list}: a bad pattern in {patterns:?}"));
        }
        if !text(&of["3"]).is_empty() {
            return Err(format!(
                "{list} has a pattern of three, which nothing reads"
            ));
        }
        records.insert(format!("list\t{list}"), fields(&patterns)?);
    }
    Ok(())
}

/// The symbols of currencies, and their names in each form. A currency that
/// has no name here has its code.
fn currencies(values: &Object, records: &mut Records) -> Result<(), String> {
    for (code, of) in values {
        for (key, kind) in [("symbol", "symbol"), ("symbol-alt-narrow", "narrow")] {
            let symbol = text(&of[key]);
            if !symbol.is_empty() {
                records.insert(format!("currency-{kind}\t{code}"), fields(&[symbol])?);
            }
        }
        let names = COUNTS.map(|count| text(&of[format!("displayName-count-{count}")]));
        if names.iter().any(|name| !name.is_empty()) {
            records.insert(format!("currency-names\t{code}"), fields(&names)?);
        }
    }
    Ok(())
}

/// The names and the patterns of the Gregorian calendar.
fn calendar(values: &Object, records: &mut Records) -> Result<(), String> {
    let values = &Value::Object(values.clone());
    let months: Vec<String> = (1..=12).map(|month| month.to_string()).collect();
    let months: Vec<&str> = months.iter().map(String::as_str).collect();
    let days = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];
    for (key, kind, names) in [
        ("months", "months", &months[..]),
        ("days", "days", &days),
        ("dayPeriods", "day-periods", &["am", "pm"]),
    ] {
        for context in ["format", "stand-alone"] {
            for width in ["abbreviated", "wide", "narrow", "short"] {
                let of = &values[key][context][width];
                if !of.is_object() {
                    continue;
                }
                let names: Vec<&str> = names.iter().map(|name| text(&of[*name])).collect();
                if names.contains(&"") {
                    return Err(format!("{key} {context} {width}: one is missing"));
                }
                records.insert(format!("{kind}\t{context}-{width}"), fields(&names)?);
            }
        }
    }
    for (width, key) in [
        ("abbreviated", "eraAbbr"),
        ("wide", "eraNames"),
        ("narrow", "eraNarrow"),
    ] {
        let names = ["0", "1"].map(|era| text(&values["eras"][key][era]));
        if names.contains(&"") {
            return Err(format!("eras {key}: one is missing"));
        }
        records.insert(format!("eras\t{width}"), fields(&names)?);
    }
    for (kind, key) in [
        ("date-format", "dateFormats"),
        ("time-format", "timeFormats"),
        ("datetime-format", "dateTimeFormats"),
    ] {
        for style in STYLES {
            let pattern = text(&values[key][style]);
            let reads = match kind {
                "datetime-format" => joins(pattern),
                _ => !pattern.is_empty() && pieces(pattern).is_ok(),
            };
            if !reads {
                return Err(format!("{key} {style}: bad pattern {pattern:?}"));
            }
            records.insert(format!("{kind}\t{style}"), fields(&[pattern])?);
        }
    }
    for (skeleton, of) in object(&values["dateTimeFormats"]["availableFormats"]) {
        // No skeleton that std takes names a variant.
        if skeleton.contains("-alt-") || skeleton.contains("-count-") {
            continue;
        }
        let pattern = text(of);
        if pieces(pattern).is_err() {
            return Err(format!("{skeleton}: bad pattern {pattern:?}"));
        }
        records.insert(format!("skeleton\t{skeleton}"), fields(&[pattern])?);
    }
    Ok(())
}

/// The words and the patterns of a time from now. A pattern may leave the
/// number out (`ntra un jornu`, in one day in Sicilian).
fn relative(values: &Object, records: &mut Records) -> Result<(), String> {
    for unit in RELATIVE_UNITS {
        let of = values.get(unit).unwrap_or(&Value::Null);
        let words = ["-2", "-1", "0", "1", "2"].map(|n| text(&of[format!("relative-type-{n}")]));
        records.insert(format!("relative\t{unit}"), fields(&words)?);
        for tense in ["future", "past"] {
            let of = &of[format!("relativeTime-type-{tense}")];
            let forms = forms(of, "relativeTimePattern-count-");
            let forms = forms.map_err(|why| format!("{unit} {tense}: {why}"))?;
            records.insert(format!("relative-{tense}\t{unit}"), forms);
        }
    }
    Ok(())
}

/// How a time's distance from UTC is written.
fn zone_names(values: &Object, records: &mut Records) -> Result<(), String> {
    let of = ["gmtFormat", "gmtZeroFormat", "hourFormat"];
    let of = of.map(|key| values.get(key).map_or("", text));
    let [format, zero, hour] = of;
    if !format.contains("{0}") || zero.is_empty() || !hour.contains(';') {
        return Err(format!("bad GMT formats {of:?}"));
    }
    records.insert("gmt".to_string(), fields(&of)?);
    Ok(())
}

fn units(values: &Object, records: &mut Records) -> Result<(), String> {
    for width in UNIT_WIDTHS {
        let of = values.get(width).unwrap_or(&Value::Null);
        for unit in DURATION_UNITS {
            let forms = forms(&of[unit], "unitPattern-count-");
            let forms = forms.map_err(|why| format!("{width} {unit}: {why}"))?;
            records.insert(format!("duration-unit\t{unit}-{width}"), forms);
        }
    }
    Ok(())
}
