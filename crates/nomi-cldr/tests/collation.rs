//! Holds the collation tables to what each language does, and the root's to
//! CLDR's conformance tests, through the collator that programs have.

use std::cmp::Ordering;
use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use nomi_crypto::compress::{decode, Format};
use nomi_locale::{collator_compare_raw, collator_new_raw, collator_sort_key_raw, Data};

static DATA: LazyLock<Data> = LazyLock::new(|| {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../nomi-locale/data");
    let mut data = Data::default();
    for name in ["collation-cjk.cldr", "locales.cldr", "root.cldr"] {
        data.read(&fs::read(dir.join(name)).expect(name))
            .expect(name);
    }
    data
});

const PRIMARY: i64 = 1;
const SECONDARY: i64 = 2;
const QUATERNARY: i64 = 4;
const IDENTICAL: i64 = 5;
const UPPER: i64 = 2;

/// The collator of a locale with its own settings.
fn collator(locale: &str) -> String {
    collator_new_raw(locale, 0, false, 0, false)
}

fn compare(spec: &str, a: &str, b: &str) -> Ordering {
    collator_compare_raw(&DATA, spec, a, b).cmp(&0)
}

/// Holds a collator to an order, from the words in the opposite one.
fn assert_sorts(spec: &str, want: &str) {
    let mut words: Vec<&str> = want.split_whitespace().rev().collect();
    words.sort_by(|a, b| compare(spec, a, b));
    assert_eq!(words.join(" "), want, "{spec}");
}

#[test]
fn tailorings_order_as_the_language_does() {
    for (locale, want) in [
        // The root keeps accented letters with their base letter.
        ("und", "a ä o ö z"),
        ("und", "Mueller Muller Müller"),
        // German phonebook sorts ü as ue.
        ("de-u-co-phonebk", "Mueller Müller Muller"),
        // Swedish puts å, ä and ö after z; ü sorts with y.
        ("sv", "a o y ü z å ä ö"),
        ("sv", "Zorn Åberg Ärlig Öberg"),
        // Danish: æ, ø and å after z, aa as å, upper case first.
        ("da", "Zealand Æble Øl Århus Aarhus"),
        ("da", "A a B b"),
        ("no", "z æ ø å"),
        // Spanish: ñ is a letter after n.
        ("es", "nube ñu o"),
        ("es-u-co-trad", "cuna chico dama"),
        // Polish: each accented letter after its base letter.
        ("pl", "a ą b c ć d e ę f l ł m n ń o ó p s ś t z ź ż"),
        ("pl", "Lis Łukasz Ślęk Śliwa Zając Źrebiec Żak"),
        // Czech: ch after h, and č, ř, š, ž after their letters.
        ("cs", "c č h ch i r ř s š z ž"),
        // Lithuanian: y sorts with i.
        ("lt", "ira yra jis"),
        // Turkish: dotless ı before i.
        ("tr", "h ı I i İ j"),
        // Chinese: pinyin, Han before Latin.
        ("zh", "阿 李 王 张 赵 a"),
        // One, two and three strokes.
        ("zh-u-co-stroke", "一 二 三"),
        // Accents compare from the end in Canada's French.
        ("fr-CA", "cote côte coté côté"),
        ("und", "cote coté côte côté"),
        // The length mark sorts as the vowel before it.
        ("ja", "カー カア カイ"),
        // Russian puts its own script first.
        ("ru", "я a"),
        ("und", "a я"),
    ] {
        assert_sorts(&collator(locale), want);
    }
}

#[test]
fn settings_change_the_order() {
    let root = collator("und");
    assert_sorts(&root, "file10 file9");
    assert_sorts(
        &collator_new_raw("und", 0, true, 0, false),
        "file9 file10 file100",
    );

    let shifted = collator_new_raw("und", 0, false, 0, true);
    for text in ["de luge", "de-luge"] {
        assert_eq!(compare(&shifted, text, "deluge"), Ordering::Equal);
        assert_eq!(compare(&root, text, "deluge"), Ordering::Less);
    }
    assert_sorts(&root, "a A");
    assert_sorts(&collator_new_raw("und", 0, false, UPPER, false), "A a");

    let primary = collator_new_raw("und", PRIMARY, false, 0, false);
    assert_eq!(compare(&primary, "a", "Á"), Ordering::Equal);
    assert_eq!(compare(&primary, "a", "b"), Ordering::Less);
    let secondary = collator_new_raw("und", SECONDARY, false, 0, false);
    assert_eq!(compare(&secondary, "a", "A"), Ordering::Equal);
    assert_eq!(compare(&secondary, "a", "á"), Ordering::Less);
}

#[test]
fn sort_keys_compare_as_the_collator_does() {
    let words = "a A á Á ä b ch c d de-luge deluge De Luge file9 file10 ﬀ ff Æble Øl Århus ñu 阿 \
                 一 カー カア";
    let words: Vec<&str> = words.split_whitespace().collect();
    for locale in ["und", "da", "es", "fr-CA", "zh", "ja"] {
        for spec in [
            collator(locale),
            collator_new_raw(locale, QUATERNARY, false, 0, true),
            collator_new_raw(locale, IDENTICAL, true, 0, false),
            collator_new_raw(locale, 0, false, UPPER, false),
        ] {
            for a in &words {
                let key = collator_sort_key_raw(&DATA, &spec, a);
                for b in &words {
                    let keys = key.cmp(&collator_sort_key_raw(&DATA, &spec, b));
                    assert_eq!(keys, compare(&spec, a, b), "{spec}: {a} {b}");
                }
            }
        }
    }
}

/// Holds the root to a file whose lines are each at or after the last, and its
/// sort keys too. No text has the surrogates that some lines have alone.
fn conforms(name: &str, is_shifted: bool) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/conformance");
    let file = fs::read(path.join(name)).expect(name);
    let text = decode(Format::Gzip, &file, 64 << 20, None).expect(name);
    let text = String::from_utf8(text).expect(name);
    let spec = collator_new_raw("und", IDENTICAL, false, 0, is_shifted);
    let mut last: Option<(String, Vec<u8>)> = None;
    let mut checked = 0;
    for (i, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        let points = line.split_whitespace();
        let points = points.map(|point| u32::from_str_radix(point, 16).expect(line));
        let Some(text) = points.map(char::from_u32).collect::<Option<String>>() else {
            continue;
        };
        if text.is_empty() {
            continue;
        }
        let key = collator_sort_key_raw(&DATA, &spec, &text);
        if let Some((last, last_key)) = &last {
            let order = compare(&spec, last, &text);
            assert!(
                order.is_le(),
                "{name} line {}: {line} sorts before the last",
                i + 1
            );
            assert!(*last_key <= key, "{name} line {}: so does its key", i + 1);
        }
        last = Some((text, key));
        checked += 1;
    }
    assert!(checked > 200_000, "{name}: only {checked} lines were read");
}

#[test]
fn the_root_conforms() {
    conforms("CollationTest_CLDR_NON_IGNORABLE_SHORT.txt.gz", false);
}

#[test]
fn the_root_conforms_when_punctuation_is_shifted() {
    conforms("CollationTest_CLDR_SHIFTED_SHORT.txt.gz", true);
}
