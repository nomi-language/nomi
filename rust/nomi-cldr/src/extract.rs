//! Writes the sources from a release of CLDR, keeping only what is read of it.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use nomi_locale::{locale_fallbacks, Data};
use serde_json::{json, Value};

use crate::locales::{DURATION_UNITS, RELATIVE_UNITS, STYLES, SYMBOLS, UNIT_WIDTHS};
use crate::source::{json as read, major, object, parents, text, Object};
use crate::{load, save, xml, COLLATION_TYPES, RELEASE};

/// What a file of the sources keeps of the values of a locale.
type Keep<'a> = &'a dyn Fn(&Object) -> Object;

/// Writes the sources in JSON to `to`, from the packages of cldr-json that are
/// unpacked in `from`.
pub fn extract(from: &Path, to: &Path) -> Result<(), String> {
    let package = |name: &str| from.join(name).join("package");
    let core = package("cldr-core").join("supplemental");
    for name in [
        "plurals.json",
        "ordinals.json",
        "parentLocales.json",
        "numberingSystems.json",
        "grammaticalFeatures.json",
    ] {
        save(&to.join(name), load(&core.join(name))?.as_bytes())?;
    }
    let current = currency_data(&core, to)?;
    let parents = parents(to)?;
    let currencies = |of: &Object| kept_currencies(of, &current);
    // Where each file's values are, in the packages and below a locale's.
    let files: [(&str, &str, &[&str], Keep); 7] = [
        ("cldr-numbers-full", "numbers", &["numbers"], &numbers),
        ("cldr-misc-full", "listPatterns", &["listPatterns"], &|of| {
            of.clone()
        }),
        (
            "cldr-numbers-full",
            "currencies",
            &["numbers", "currencies"],
            &currencies,
        ),
        (
            "cldr-dates-full",
            "ca-gregorian",
            &["dates", "calendars", "gregorian"],
            &calendar,
        ),
        (
            "cldr-dates-full",
            "dateFields",
            &["dates", "fields"],
            &relative,
        ),
        (
            "cldr-dates-full",
            "timeZoneNames",
            &["dates", "timeZoneNames"],
            &|of| only(of, &["gmtFormat", "gmtZeroFormat", "hourFormat"]),
        ),
        ("cldr-units-full", "units", &["units"], &units),
    ];
    for (name, file, path, keep) in files {
        let mut locales = gathered(&package(name).join("main"), file, path, keep)?;
        let mut note = "";
        if !matches!(file, "numbers" | "listPatterns") {
            locales = own(&locales, &parents);
            note = ", values a locale's parent gives it removed";
        }
        let source = format!(
            "{name} {RELEASE}.0, main/*/{file}.json, keys cldrgen does not read removed{note}"
        );
        let to = to.join(file).with_extension("json");
        save(&to, by_locale(&source, &locales)?.as_bytes())?;
    }
    Ok(())
}

/// A file that has the values of each locale on a line.
fn by_locale(source: &str, locales: &BTreeMap<String, Object>) -> Result<String, String> {
    let lines = locales.iter().map(|(tag, values)| {
        let values = serde_json::to_string(values).map_err(|why| why.to_string())?;
        Ok(format!(
            "{}: {}",
            Value::from(tag.as_str()),
            escaped(&values)
        ))
    });
    let lines: Vec<String> = lines.collect::<Result<_, String>>()?;
    Ok(format!(
        "{{\n\"_source\": \"{source}\",\n\"_cldrVersion\": \"{}\",\n\"main\": {{\n{}\n}}\n}}\n",
        major(),
        lines.join(",\n")
    ))
}

/// JSON with the two line breaks that JavaScript has in no string as escapes,
/// which the sources have them as.
fn escaped(json: &str) -> String {
    json.replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}

/// Writes what is read of the currencies. Answers the codes that some region
/// uses today, whose names are kept.
fn currency_data(core: &Path, to: &Path) -> Result<BTreeSet<String>, String> {
    let name = "currencyData.json";
    let data = &read(&core.join(name))?["supplemental"]["currencyData"];
    let digits = object(&data["fractions"]).iter();
    let digits: Object = digits
        .map(|(code, of)| (code.clone(), Value::from(text(&of["_digits"]))))
        .collect();
    let (mut codes, mut current) = (BTreeSet::new(), BTreeSet::new());
    let uses = object(&data["region"]).values().filter_map(Value::as_array);
    for (code, of) in uses.flatten().flat_map(object) {
        codes.insert(code.clone());
        if text(&of["_to"]).is_empty() && text(&of["_tender"]) != "false" {
            current.insert(code.clone());
        }
    }
    let kept = json!({
        "_source": format!("cldr-core {RELEASE}.0, supplemental/{name}: the fractions' digits, the \
                            codes regions have used, and those in use today; keys cldrgen does not \
                            read removed"),
        "_cldrVersion": major(),
        "digits": digits,
        "codes": codes,
        "current": current,
    });
    // The indents are of one space, and nothing else has two in a row.
    let kept = format!("{kept:#}\n").replace("  ", " ");
    save(&to.join(name), kept.as_bytes())?;
    Ok(current)
}

/// What `keep` keeps of each locale's values in a file, which are at `path`.
fn gathered(
    dir: &Path,
    file: &str,
    path: &[&str],
    keep: Keep,
) -> Result<BTreeMap<String, Object>, String> {
    let bad = |why: std::io::Error| format!("{}: {why}", dir.display());
    let mut out = BTreeMap::new();
    for entry in fs::read_dir(dir).map_err(bad)? {
        let entry = entry.map_err(bad)?.path();
        if !entry.is_dir() {
            continue;
        }
        let tag = entry.file_name().unwrap_or_default().to_string_lossy();
        let read = read(&entry.join(file).with_extension("json"))?;
        let of = &read["main"][&*tag];
        if !of[path[0]].is_object() {
            return Err(format!("{tag}/{file}.json has no {}", path[0]));
        }
        let of = path.iter().fold(of, |of, key| &of[*key]);
        out.insert(tag.to_string(), keep(object(of)));
    }
    Ok(out)
}

/// The values of each locale without those that its nearest parent, or else
/// root, has too. cldr-json writes all that a locale has, so what the nearest
/// has is all that it gives.
fn own(locales: &BTreeMap<String, Object>, parents: &Data) -> BTreeMap<String, Object> {
    let of = |(tag, values): (&String, &Object)| {
        let chain = locale_fallbacks(parents, tag);
        let mut chain = chain.iter().map(String::as_str).skip(1).chain(["und"]);
        let parent = chain.find_map(|tag| locales.get(tag));
        let parent = parent.filter(|_| tag != "und");
        let own = without(values, parent.unwrap_or(&Object::new()));
        (tag.clone(), own)
    };
    locales.iter().map(of).collect()
}

/// `values` without what `parent` has the same.
fn without(values: &Object, parent: &Object) -> Object {
    let mut out = Object::new();
    for (key, value) in values {
        let of_parent = parent.get(key).unwrap_or(&Value::Null);
        if value.is_object() {
            let own = without(object(value), object(of_parent));
            if !own.is_empty() {
                out.insert(key.clone(), own.into());
            }
        } else if parent.get(key) != Some(value) {
            out.insert(key.clone(), value.clone());
        }
    }
    out
}

fn only(of: &Object, keys: &[&str]) -> Object {
    kept(of, |key| keys.contains(&key))
}

fn kept(of: &Object, keep: impl Fn(&str) -> bool) -> Object {
    let kept = of.iter().filter(|(key, _)| keep(key));
    kept.map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

fn numbers(of: &Object) -> Object {
    let mut out = only(of, &["defaultNumberingSystem", "minimumGroupingDigits"]);
    if let Some(native) = of
        .get("otherNumberingSystems")
        .and_then(|x| x.get("native"))
    {
        out.insert(
            "otherNumberingSystems".to_string(),
            json!({"native": native}),
        );
    }
    for (key, value) in of {
        let value = object(value);
        let own = match key.split_once("-numberSystem-") {
            Some(("symbols", _)) => only(value, &SYMBOLS),
            Some(("decimalFormats" | "percentFormats", _)) => only(value, &["standard"]),
            Some(("currencyFormats", _)) => kept(value, |key| match key {
                "standard" | "standard-alphaNextToNumber" => true,
                "accounting" | "accounting-alphaNextToNumber" => true,
                key => key.starts_with("unitPattern-count-"),
            }),
            _ => continue,
        };
        out.insert(key.clone(), own.into());
    }
    out
}

/// The symbols of currencies, and the names of those in use today. An amount
/// in another has its code for a name.
fn kept_currencies(of: &Object, current: &BTreeSet<String>) -> Object {
    let of = of.iter().map(|(code, of)| {
        let is_current = current.contains(code);
        let own = kept(object(of), |key| match key {
            "symbol" | "symbol-alt-narrow" => true,
            key => is_current && key.starts_with("displayName-count-"),
        });
        (code.clone(), own.into())
    });
    of.collect()
}

fn calendar(of: &Object) -> Object {
    let mut out = only(
        of,
        &["months", "days", "eras", "dateFormats", "timeFormats"],
    );
    if let Some(Value::Object(contexts)) = of.get("dayPeriods") {
        let widths = |of: &Value| -> Object {
            let own = |of| only(object(of), &["am", "pm"]).into();
            let of = object(of).iter();
            of.map(|(width, of)| (width.clone(), own(of))).collect()
        };
        let contexts = contexts.iter();
        let contexts: Object = contexts
            .map(|(context, of)| (context.clone(), widths(of).into()))
            .collect();
        out.insert("dayPeriods".to_string(), contexts.into());
    }
    if let Some(Value::Object(formats)) = of.get("dateTimeFormats") {
        let formats = kept(formats, |key| {
            STYLES.contains(&key) || key == "availableFormats"
        });
        out.insert("dateTimeFormats".to_string(), formats.into());
    }
    out
}

fn relative(of: &Object) -> Object {
    let of = RELATIVE_UNITS.map(|unit| {
        let own = kept(of.get(unit).map_or(&Object::new(), object), |key| {
            key.starts_with("relative-type-") || key.starts_with("relativeTime-type-")
        });
        (unit.to_string(), own.into())
    });
    of.into_iter().collect()
}

fn units(of: &Object) -> Object {
    let of = UNIT_WIDTHS.map(|width| {
        let of = of.get(width).unwrap_or(&Value::Null);
        let units = DURATION_UNITS.map(|unit| {
            let of = object(&of[format!("duration-{unit}")]);
            let own = kept(of, |key| key.starts_with("unitPattern-count-"));
            (unit.to_string(), own.into())
        });
        let units: Object = units.into_iter().collect();
        (width.to_string(), units.into())
    });
    of.into_iter().collect()
}

/// Writes the sources of collation to `to`, from CLDR's own release that is
/// unpacked in `from`.
pub fn extract_collation(from: &Path, to: &Path) -> Result<(), String> {
    let (from, to) = (from.join("common"), to.join("collation"));
    let bad = |path: &Path, why: std::io::Error| format!("{}: {why}", path.display());
    fs::create_dir_all(&to).map_err(|why| bad(&to, why))?;
    let name = "FractionalUCA_SHORT.txt";
    save(
        &to.join(name),
        load(&from.join("uca").join(name))?.as_bytes(),
    )?;

    let dir = from.join("collation");
    let files = fs::read_dir(&dir).map_err(|why| bad(&dir, why))?;
    let files = files.map(|file| file.map(|file| file.path()));
    let files: Result<BTreeSet<_>, _> = files.collect();
    let files = files.map_err(|why| bad(&dir, why))?;
    let mut out = format!(
        "# CLDR {RELEASE} common/collation/*.xml: the rules of every collation type cldrgen \
         compiles ({}),\n\
         # with each line's indentation removed. `@default <locale> <type>` is a locale's default\n\
         # type; `@rules <locale> <type>` starts a type's rules. Written by ./extract.\n",
        COLLATION_TYPES.join(", ")
    );
    let is_xml = |path: &&std::path::PathBuf| path.extension().is_some_and(|x| x == "xml");
    for path in files.iter().filter(is_xml) {
        let document = xml::read(&load(path)?);
        let document = document.map_err(|why| format!("{}: {why}", path.display()))?;
        let locale = path.file_stem().unwrap_or_default().to_string_lossy();
        rules_of(&locale, &document, &mut out)?;
    }
    save(&to.join("rules.txt"), out.as_bytes())
}

/// Adds the default type and the rules of a locale's document.
fn rules_of(locale: &str, document: &xml::Element, out: &mut String) -> Result<(), String> {
    let all: Vec<&xml::Element> = document.named("collations").collect();
    let default = all.iter().flat_map(|x| x.named("defaultCollation")).last();
    if let Some(kind) = default.filter(|x| !x.text.is_empty()) {
        *out += &format!("@default {locale} {}\n", kind.text);
    }
    for collation in all.iter().flat_map(|x| x.named("collation")) {
        let kind = collation.attribute("type");
        if !collation.attribute("alt").is_empty() || !COLLATION_TYPES.contains(&kind) {
            continue;
        }
        *out += &format!("@rules {locale} {kind}\n");
        let rules = collation.named("cr").last().map_or("", |cr| &cr.text);
        for line in rules.lines().map(str::trim).filter(|x| !x.is_empty()) {
            if line.starts_with('@') {
                return Err(format!("{locale} {kind}: a line of rules starts with @"));
            }
            *out += &format!("{line}\n");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
