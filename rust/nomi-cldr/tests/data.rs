//! Holds the data to its sources, through what reads it.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use nomi_cldr::{generate, Sources, Supplement, RELEASE};
use nomi_locale::{check_number_pattern, locale_fallbacks, Data, PluralRules, Records};

fn sources() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("data")
}

fn file(name: &str) -> Vec<u8> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../nomi-locale/data");
    fs::read(dir.join(name)).expect(name)
}

/// Every locale's data, as it is committed.
static DATA: LazyLock<Data> = LazyLock::new(|| {
    let mut data = Data::default();
    for name in ["collation-cjk.cldr", "locales.cldr", "root.cldr"] {
        data.read(&file(name)).expect(name);
    }
    data
});

#[test]
fn the_data_is_what_the_sources_give() {
    let files = generate(&sources()).expect("the sources read");
    assert_eq!(files.len(), 3);
    for (name, want) in files {
        let got = file(name);
        assert!(
            got == want,
            "rust/nomi-locale/data/{name} has {} bytes and its sources give {}: run `cargo run \
             --release --manifest-path rust/Cargo.toml -p nomi-cldr -- generate \
             rust/nomi-cldr/data rust/nomi-locale/data` from the root of the repository",
            got.len(),
            want.len()
        );
    }
}

/// The numbers that an example of CLDR's stands for: itself, or every one of
/// a range `a~b` with as many decimals as `a`. Those with an exponent
/// (`1c6`), which no number of Nomi's has, stand for none.
fn numbers(sample: &str) -> Vec<String> {
    if sample == "…" || sample.contains(['c', 'e']) {
        return Vec::new();
    }
    let Some((first, last)) = sample.split_once('~') else {
        return vec![sample.to_string()];
    };
    let scale = |text: &str| {
        text.split_once('.')
            .map_or(0, |(_, decimals)| decimals.len())
    };
    assert_eq!(scale(first), scale(last), "{sample}");
    let scale = scale(first);
    let digits = |text: &str| text.replace('.', "").parse::<u64>().expect(sample);
    let number = |n: u64| match scale {
        0 => n.to_string(),
        _ => {
            let digits = format!("{n:0>width$}", width = scale + 1);
            let (whole, decimals) = digits.split_at(digits.len() - scale);
            format!("{whole}.{decimals}")
        }
    };
    (digits(first)..=digits(last)).map(number).collect()
}

#[test]
fn every_sample_selects_its_category() {
    assert_eq!(DATA.release(), RELEASE);
    let sources = Supplement::read(&sources()).expect("the sources read");
    let mut checked = 0;
    for (is_ordinal, locales) in [(false, &sources.cardinal), (true, &sources.ordinal)] {
        for (tag, rules) in locales {
            let of = PluralRules::of(&DATA, tag, is_ordinal);
            for rule in rules {
                for number in rule.samples.iter().flat_map(|sample| numbers(sample)) {
                    let category = of.category(&number);
                    assert_eq!(
                        category, rule.category,
                        "{tag} {number} (ordinal: {is_ordinal})"
                    );
                    checked += 1;
                }
            }
        }
    }
    assert!(checked >= 10_000, "only {checked} numbers were read");
}

#[test]
fn every_locale_resolves_to_its_sources() {
    let sources = Sources::read(&sources()).expect("the sources read");
    let mut checked = 0;
    for (tag, records) in &sources.0 {
        let of = Records::of(&DATA, tag);
        for (key, want) in records {
            assert_eq!(of.find(key), Some(want.as_str()), "{tag} {key:?}");
            checked += 1;
        }
    }
    let count = sources.0.len();
    assert!(count >= 700, "only {count} locales were read");
    assert!(checked >= count * 15, "only {checked} records were read");
}

#[test]
fn a_locale_has_the_parents_that_the_sources_give_it() {
    for (tag, want) in [
        ("en-AU", "en-AU en-001 en"),
        ("es-MX", "es-MX es-419 es"),
        ("zh-Hant-HK", "zh-Hant-HK zh-Hant"),
        ("nb", "nb no"),
        ("de-CH", "de-CH de"),
    ] {
        assert_eq!(locale_fallbacks(&DATA, tag).join(" "), want);
    }
}

/// A program's bundle has every record that the locales it lists reach, with
/// no parent's section beside them.
#[test]
fn a_bundle_answers_as_the_data_does() {
    let listed = ["de-CH", "pl", "ar-EG", "hi", "en-GB"].map(str::to_string);
    let bundle = DATA.select(&listed, "pl");
    let bundle = Data::decode(&bundle).expect("a bundle");
    for tag in &listed {
        assert_eq!(locale_fallbacks(&bundle, tag), locale_fallbacks(&DATA, tag));
        let (got, want) = (Records::of(&bundle, tag), Records::of(&DATA, tag));
        let mut count = 0;
        for (key, want) in want.each() {
            assert_eq!(got.find(key), Some(want), "{tag} {key:?}");
            count += 1;
        }
        assert!(count > 100, "{tag} has {count} records");
        assert!(bundle.has(tag));
    }
    for tag in ["de", "ar", "en", "en-001"] {
        assert!(DATA.has(tag) && !bundle.has(tag), "{tag}");
    }
}

#[test]
fn a_pattern_that_nothing_reads_is_an_error() {
    for (pattern, is_currency) in [("#,##0.###", false), ("#,##0.00\u{a0}¤", true)] {
        assert_eq!(
            check_number_pattern(pattern, is_currency),
            Ok(()),
            "{pattern}"
        );
    }
    for pattern in ["", "abc", "0.#.0"] {
        assert!(check_number_pattern(pattern, false).is_err(), "{pattern:?}");
    }
}
