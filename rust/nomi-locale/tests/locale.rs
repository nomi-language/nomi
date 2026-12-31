//! Examples of the locale functions, those of internal/stdlocale's own tests
//! among them. tests/cases.rs holds the crate to every answer of Go's.

use nomi_locale::*;

#[test]
fn parsing_gives_the_canonical_tag() {
    for (text, tag) in [
        ("EN-us", "en-US"),
        ("zh-hant-hk", "zh-Hant-HK"),
        ("iw", "he"),
        ("sh", "sr-Latn"),
        ("zh-yue-HK", "yue-HK"),
        ("de-1996-1901-u-nu-latn", "de-1901-1996-u-nu-latn"),
        ("en-u-nu-latn-ca-buddhist", "en-u-ca-buddhist-nu-latn"),
        ("i-klingon", "tlh"),
        ("X-Foo", "x-foo"),
    ] {
        let read = locale_parse_raw(text);
        assert_eq!((read.kind, read.value.as_str()), (0, tag), "{text}");
    }
}

#[test]
fn text_that_is_no_tag_says_why() {
    for (text, kind, detail) in [
        ("", 1, ""),
        ("EN_us", 2, "en-US"),
        ("en--US", 3, "en--US"),
        ("en-u-nu-latn-nu-arab", 3, "en-u-nu-latn-nu-arab"),
        ("日本", 3, "日本"),
        ("xx", 4, "xx"),
        ("en-Xxxx", 4, "Xxxx"),
    ] {
        let read = locale_parse_raw(text);
        assert_eq!((read.kind, read.detail.as_str()), (kind, detail), "{text}");
    }
    let read = locale_from_posix_raw("not a locale@euro");
    assert_eq!((read.kind, read.detail.as_str()), (3, "not a locale@euro"));
}

#[test]
fn posix_values_lose_the_codeset() {
    assert_eq!(locale_from_posix_raw("pl_PL.UTF-8").value, "pl-PL");
    assert_eq!(locale_from_posix_raw("sr_RS@latin").value, "sr-Latn-RS");
    assert_eq!(locale_from_posix_raw("C.UTF-8").value, "und");
}

#[test]
fn a_tag_has_the_parts_it_spells() {
    assert_eq!(locale_language("zh-Hant-HK"), "zh");
    assert_eq!(locale_script("zh-Hant-HK").as_deref(), Some("Hant"));
    assert_eq!(locale_script("pt-BR"), None);
    assert_eq!(locale_region("es-419").as_deref(), Some("419"));
}

#[test]
fn negotiation_takes_the_nearest() {
    let available = ["en", "pl", "pt-PT", "es"];
    let ask = |requested: &[&str]| locale_negotiate(requested, &available, "fallback");
    assert_eq!(ask(&["pl-PL"]), "pl");
    assert_eq!(ask(&["de", "es-MX"]), "es");
    assert_eq!(ask(&["ja"]), "fallback");
    assert_eq!(ask(&[]), "fallback");
}

#[test]
fn the_bundle_gives_what_the_program_carries() {
    // The collation table holds a line that would be a record.
    let bundle = "nomi-cldr\t7\ncldr\t48.2\navailable\ten,pl\nremote\tpl\n\
        parent\tes-MX\tes-419\nnonlikely-script-parent\tund\n\
        currencies\tEUR,JPY\ncurrency-digits\t0\tJPY\n\
        collation-root\t15\navailable\tnone\n\nlocale\tund\ngmt\ta\tb\tc\n";
    let data = Data::decode(bundle.as_bytes()).unwrap();
    assert_eq!(locale_available(&data), ["en", "pl"]);
    assert_eq!(locale_loaded_raw(&data), ["en"]);
    assert_eq!(not_loaded(&data, "en-US"), None);
    assert_eq!(not_loaded(&data, "pl-PL").as_deref(), Some("pl"));
    assert_eq!(locale_fallbacks(&data, "es-MX"), ["es-MX", "es-419", "es"]);
    assert_eq!(locale_fallbacks(&data, "zh-TW"), ["zh-TW", "zh-Hant"]);
    assert_eq!(currency_digits_of(&data, "JPY"), 0);
    assert_eq!(currency_digits_of(&data, "BTC:8"), 8);
    assert_eq!(currency_check(&data, "EUR", -1), 0);
    assert_eq!(currency_check(&data, "BTC", -1), 4);
}

#[test]
fn a_bad_bundle_is_an_error() {
    for (bundle, why) in [
        ("nomi-cldr\t6\n", "not a version 7 CLDR blob"),
        ("nomi-cldr\t7\n", "the data names no CLDR release"),
        (
            "nomi-cldr\t7\nparent\ten\n",
            "CLDR blob, line 2: parent takes two fields",
        ),
        (
            "nomi-cldr\t7\ncollation-root\t9\nabc\n",
            "CLDR blob, line 2: bad length of collation-root",
        ),
        (
            "nomi-cldr\t7\ncurrency-digits\t-1\tJPY\n",
            "CLDR blob, line 2: bad digits \"-1\"",
        ),
    ] {
        assert_eq!(Data::decode(bundle.as_bytes()).unwrap_err(), why);
    }
    assert!(locale_available(&Data::decode(b"").unwrap()).is_empty());
}

#[test]
fn a_locale_whose_records_are_in_a_file_has_them_once_that_is_read() {
    let image = "nomi-cldr\t7\ncldr\t48.2\nsource\ten\navailable\ten,pt,pt-PT,pl\n\
        remote\tpt,pt-PT,pl\nparent\tpt-AO\tpt-PT\nlocale\ten\nmin-grouping\t1\n\
        locale\tpt-PT\ngenders\tfeminine\nlocale\tund\nmin-grouping\t3\nbuild\tb1\n";
    let data = Data::decode(image.as_bytes()).unwrap();
    let least = |data: &Data, tag| Records::of(data, tag).get("min-grouping").to_string();
    // Until then it is written as the program's own locale is.
    assert_eq!(least(&data, "pt-AO"), "1");
    assert_eq!(grammar(&data, "pt-PT").genders, ["feminine"]);
    assert_eq!(not_loaded(&data, "pt-AO").as_deref(), Some("pt-PT"));

    let file = "nomi-cldr\t7\ncldr\t48.2\nlocale\tpt-PT\nmin-grouping\t2\n\
        locale\tpt\nphrase\tshop.sold\t\"vendido\"\nbuild\tb1\n";
    assert!(is_file(file.as_bytes()));
    let loaded = data.with_file("pt-PT", file.as_bytes()).unwrap();
    assert_eq!(least(&loaded, "pt-AO"), "2");
    assert_eq!(grammar(&loaded, "pt-PT").genders, ["feminine"]);
    // The file has the locale above it too.
    assert_eq!(not_loaded(&loaded, "pt-AO"), None);
    assert_eq!(locale_loaded_raw(&loaded), ["en", "pt", "pt-PT"]);
    let phrase = Records::own(&loaded, "pt").find("phrase\tshop.sold");
    assert_eq!(phrase, Some("\"vendido\""));

    let refused = |tag, file: &str| data.with_file(tag, file.as_bytes()).unwrap_err();
    for (tag, file, why) in [
        ("pl", file.to_string(), "it is not the file of pl"),
        (
            "pt",
            file.replace("b1", "b2"),
            "it was written by another build of the program",
        ),
        (
            "pt",
            "<!doctype html>".to_string(),
            "it is not a locale file `nomi build --web` wrote",
        ),
        (
            "pt",
            file.replace("min-", "max-"),
            "it does not decode: CLDR blob, line 4: unknown record \"max-grouping\"",
        ),
    ] {
        assert_eq!(refused(tag, &file), why);
    }
}
