//! Extracting a release that is made from the sources, with what they leave out
//! put back, gives the sources.

use std::path::PathBuf;

use super::*;
use crate::locales::resolved;
use crate::source::own_values;

fn sources() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("data")
}

/// A directory for a test, which is empty.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("nomi-cldr-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("a directory");
    dir
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("a directory")).expect("a directory");
    fs::write(path, text).expect("a file");
}

fn insert(into: &mut Object, path: &[&str], value: Value) {
    let (last, path) = path.split_last().expect("a key");
    let into = path.iter().fold(into, |into, key| {
        let of = into.entry(*key).or_insert_with(|| json!({}));
        of.as_object_mut().expect("an object")
    });
    into.insert(last.to_string(), value);
}

/// Holds each file that a command wrote to the source of its name.
fn assert_are_the_sources(dir: &Path, names: &[&str]) {
    for name in names {
        let [got, want] = [dir, &sources()].map(|dir| fs::read(dir.join(name)).expect(name));
        let differs = got.iter().zip(&want).position(|(a, b)| a != b);
        assert!(got == want, "{name} differs at {differs:?}");
    }
}

fn package(dir: &Path, name: &str) -> PathBuf {
    dir.join(name).join("package")
}

/// Writes the packages of cldr-json that the sources are from.
fn packages(to: &Path) {
    let from = sources();
    let core = package(to, "cldr-core").join("supplemental");
    for name in [
        "plurals",
        "ordinals",
        "parentLocales",
        "numberingSystems",
        "grammaticalFeatures",
    ] {
        let name = format!("{name}.json");
        write(
            &core.join(&name),
            &load(&from.join(&name)).expect("a source"),
        );
    }

    let data = read(&from.join("currencyData.json")).expect("the currencies");
    let codes = |key: &str| -> Vec<String> {
        let codes = data[key].as_array().expect("codes").iter();
        codes.map(|code| text(code).to_string()).collect()
    };
    let current = codes("current");
    let used = codes("codes").into_iter().enumerate().map(|(i, code)| {
        let dates = match current.contains(&code) {
            true => json!({"_from": "2000-01-01"}),
            false if i % 2 == 0 => json!({"_from": "1900-01-01", "_to": "1999-12-31"}),
            false => json!({"_from": "1900-01-01", "_tender": "false"}),
        };
        json!({ code: dates })
    });
    let region = json!({"001": used.collect::<Vec<_>>()});
    let digits = object(&data["digits"]).iter();
    let fractions = digits.map(|(code, n)| (code.clone(), json!({"_digits": n, "_rounding": "0"})));
    let fractions: Object = fractions.collect();
    let data =
        json!({"supplemental": {"currencyData": {"fractions": fractions, "region": region}}});
    write(&core.join("currencyData.json"), &data.to_string());

    let parents = parents(&from).expect("the parents");
    let files: [(&str, &str, &[&str]); 7] = [
        ("cldr-numbers-full", "numbers", &["numbers"]),
        ("cldr-misc-full", "listPatterns", &["listPatterns"]),
        (
            "cldr-numbers-full",
            "currencies",
            &["numbers", "currencies"],
        ),
        (
            "cldr-dates-full",
            "ca-gregorian",
            &["dates", "calendars", "gregorian"],
        ),
        ("cldr-dates-full", "dateFields", &["dates", "fields"]),
        (
            "cldr-dates-full",
            "timeZoneNames",
            &["dates", "timeZoneNames"],
        ),
        ("cldr-units-full", "units", &["units"]),
    ];
    for (name, file, path) in files {
        let json = format!("{file}.json");
        let values = own_values(&from, &json).expect("a source");
        for tag in values.keys() {
            let mut of = match file {
                "numbers" | "listPatterns" => object(&values[tag]).clone(),
                _ => resolved(&values, tag, &parents),
            };
            unread(file, &mut of);
            let of = path
                .iter()
                .rev()
                .fold(Value::Object(of), |of, key| json!({ *key: of }));
            let of = json!({"main": { tag: of }});
            let to = package(to, name).join("main").join(tag).join(&json);
            write(&to, &of.to_string());
        }
    }
}

/// Adds to a locale's values some of what the sources leave out.
fn unread(file: &str, of: &mut Object) {
    let more: &[&[&str]] = match file {
        "numbers" => &[
            &["symbols-numberSystem-latn", "exponential"],
            &["scientificFormats-numberSystem-latn", "standard"],
            &["decimalFormats-numberSystem-latn", "long"],
            &["currencyFormats-numberSystem-latn", "standard-noCurrency"],
            &["otherNumberingSystems", "traditional"],
        ],
        "currencies" => &[
            &["EUR", "displayName"],
            // One that nothing uses today.
            &["DEM", "displayName-count-other"],
        ],
        "ca-gregorian" => &[
            &["quarters"],
            &["dayPeriods", "format", "wide", "noon"],
            &["dateTimeFormats", "intervalFormats"],
        ],
        "dateFields" => &[&["sun"], &["day", "displayName"]],
        "timeZoneNames" => &[&["zone"]],
        "units" => &[&["long", "duration-day"], &["per"]],
        _ => &[],
    };
    for path in more {
        insert(of, path, json!("unread"));
    }
    if file == "units" {
        for width in UNIT_WIDTHS {
            let of = of[width].as_object_mut().expect("a width");
            for unit in DURATION_UNITS {
                let own = of.remove(unit).expect("a unit");
                of.insert(format!("duration-{unit}"), own);
            }
        }
    }
}

#[test]
fn the_packages_give_the_sources() {
    let (from, to) = (scratch("packages"), scratch("sources"));
    packages(&from);
    assert_eq!(extract(&from, &to), Ok(()));
    assert_are_the_sources(
        &to,
        &[
            "ca-gregorian.json",
            "currencies.json",
            "currencyData.json",
            "dateFields.json",
            "grammaticalFeatures.json",
            "listPatterns.json",
            "numberingSystems.json",
            "numbers.json",
            "ordinals.json",
            "parentLocales.json",
            "plurals.json",
            "timeZoneNames.json",
            "units.json",
        ],
    );
    for dir in [from, to] {
        let _ = fs::remove_dir_all(dir);
    }
}

/// A locale's default type, and its types with their rules.
type Document<'a> = (&'a str, Vec<(&'a str, String)>);

/// Writes the files of CLDR's own release that the sources are from.
fn release(to: &Path) {
    let (from, to) = (sources().join("collation"), to.join("common"));
    let name = "FractionalUCA_SHORT.txt";
    write(
        &to.join("uca").join(name),
        &load(&from.join(name)).expect("a source"),
    );
    let rules = load(&from.join("rules.txt")).expect("the rules");
    let mut documents: BTreeMap<&str, Document> = BTreeMap::new();
    let mut last = "";
    for line in rules.lines().skip_while(|line| line.starts_with('#')) {
        let fields: Vec<&str> = line.split_whitespace().collect();
        match fields[..] {
            ["@default", locale, kind] => documents.entry(locale).or_default().0 = kind,
            ["@rules", locale, kind] => {
                let (_, collations) = documents.entry(locale).or_default();
                collations.push((kind, String::new()));
                last = locale;
            }
            _ => {
                let (_, collations) = documents.get_mut(last).expect("a locale");
                let (_, rules) = collations.last_mut().expect("a type");
                *rules += &format!("\t\t{line}  \n\n");
            }
        }
    }
    for (locale, (default, collations)) in documents {
        let mut document = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" ?>\n<!DOCTYPE ldml SYSTEM \"ldml.dtd\">\n\
             <!-- {locale} -->\n<ldml>\n<identity><language type=\"{locale}\"/></identity>\n\
             <collations>\n"
        );
        if !default.is_empty() {
            document += &format!("<defaultCollation>{default}</defaultCollation>\n");
        }
        for (kind, rules) in collations {
            document += &format!(
                "<collation type=\"search\"><cr>&amp;a &lt; b</cr></collation>\n\
                 <collation type=\"{kind}\" alt=\"short\"><cr>&amp;a</cr></collation>\n\
                 <collation type='{kind}'>\n<cr><![CDATA[\n{rules}]]></cr>\n</collation>\n"
            );
        }
        document += "</collations>\n</ldml>\n";
        write(
            &to.join("collation").join(format!("{locale}.xml")),
            &document,
        );
    }
    write(&to.join("collation").join("readme.txt"), "not XML");
}

#[test]
fn the_release_gives_the_sources_of_collation() {
    let (from, to) = (scratch("release"), scratch("collation"));
    release(&from);
    assert_eq!(extract_collation(&from, &to), Ok(()));
    assert_are_the_sources(
        &to,
        &["collation/FractionalUCA_SHORT.txt", "collation/rules.txt"],
    );
    for dir in [from, to] {
        let _ = fs::remove_dir_all(dir);
    }
}
