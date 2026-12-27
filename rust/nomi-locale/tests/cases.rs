//! Every function answers what the Go host function of its name does.
//!
//! `NOMI_LOCALE_CASES` names a file `TestLocaleExport`
//! (internal/stdlocale/localeexport_test.go) wrote: one JSON object to a line,
//! a call's arguments and the Go function's answer. Without the variable the
//! test checks nothing and says so.

use std::collections::BTreeMap;
use std::fmt::Debug;

use nomi_locale::*;

// The reader's hexadecimal numbers are the text cases'.
#[allow(dead_code)]
#[path = "../../nomi-text/tests/json/mod.rs"]
mod json;
use json::Json;

#[test]
fn every_exported_case_agrees() {
    let Some(path) = std::env::var_os("NOMI_LOCALE_CASES") else {
        println!("skipped: NOMI_LOCALE_CASES names no file of cases");
        return;
    };
    let file = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{}: {e}", path.to_string_lossy()));
    let mut programs: BTreeMap<String, Data> = BTreeMap::new();
    let mut counts: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    let mut failures = Vec::new();
    for (n, line) in file.lines().enumerate() {
        let line = json::parse(line);
        let data = line.get("data").map(Json::string);
        if let Some(bundle) = line.get("bundle") {
            let read = Data::decode(&bundle.bytes()).expect("a bundle Go wrote");
            programs.insert(data.expect("a name").to_string(), read);
            continue;
        }
        let name = line.get("name").expect("a name").string();
        let (name, check) = CHECKS
            .iter()
            .find(|(known, _)| *known == name)
            .unwrap_or_else(|| panic!("line {}: no check of {name}", n + 1));
        let case = Case {
            data: data.map(|name| &programs[name]),
            args: line.get("args").expect("arguments").list(),
            want: line.get("want").expect("an answer"),
        };
        let count = counts.entry(name).or_default();
        count.0 += 1;
        if let Err(why) = check(&case) {
            count.1 += 1;
            failures.push(format!("line {}, {name}: {why}", n + 1));
        }
    }
    let mut total = 0;
    for (name, (cases, differ)) in &counts {
        println!("{name}: {cases} cases, {differ} differ");
        total += cases;
    }
    println!("{total} cases checked, {} differ", failures.len());
    for (name, _) in CHECKS {
        assert!(counts.contains_key(name), "the file has no case of {name}");
    }
    assert!(
        failures.is_empty(),
        "{} of {total} cases differ:\n{}",
        failures.len(),
        failures[..failures.len().min(40)].join("\n")
    );
}

struct Case<'a> {
    data: Option<&'a Data>,
    args: &'a [Json],
    want: &'a Json,
}

type Outcome = Result<(), String>;
type Check = fn(&Case) -> Outcome;

const CHECKS: &[(&str, Check)] = &[
    ("currency.currency_check", |c| {
        c.same(
            currency_check(c.data(), &c.text(0), c.args[1].int()),
            Json::int,
        )
    }),
    ("currency.currency_digits_of", |c| {
        c.same(currency_digits_of(c.data(), &c.text(0)), Json::int)
    }),
    ("locale.locale_available", |c| {
        c.same(locale_available(c.data()), texts)
    }),
    ("locale.locale_fallbacks", |c| {
        c.same(locale_fallbacks(c.data(), &c.text(0)), texts)
    }),
    ("locale.locale_from_posix_raw", |c| {
        c.same(locale_from_posix_raw(&c.text(0)), attempt)
    }),
    ("locale.locale_language", |c| {
        c.same(locale_language(&c.text(0)), text)
    }),
    ("locale.locale_load_raw", |c| {
        c.same(locale_load_raw(c.data(), &c.text(0)), text)
    }),
    ("locale.locale_loaded_raw", |c| {
        c.same(locale_loaded_raw(c.data()), texts)
    }),
    ("locale.locale_negotiate", |c| {
        let (requested, available) = (texts(&c.args[0]), texts(&c.args[1]));
        c.same(locale_negotiate(&requested, &available, &c.text(2)), text)
    }),
    ("locale.locale_parse_raw", |c| {
        c.same(locale_parse_raw(&c.text(0)), attempt)
    }),
    ("locale.locale_region", |c| {
        c.same(locale_region(&c.text(0)).into_iter().collect(), texts)
    }),
    ("locale.locale_script", |c| {
        c.same(locale_script(&c.text(0)).into_iter().collect(), texts)
    }),
];

impl Case<'_> {
    fn data(&self) -> &Data {
        self.data.expect("the case names its data")
    }

    fn text(&self, i: usize) -> String {
        text(&self.args[i])
    }

    fn same<T: PartialEq + Debug>(&self, got: T, want: impl Fn(&Json) -> T) -> Outcome {
        let want = want(self.want);
        if got == want {
            return Ok(());
        }
        let args: Vec<String> = self.args.iter().map(shown).collect();
        Err(format!("{}: {got:?}, and Go {want:?}", args.join(", ")))
    }
}

fn shown(arg: &Json) -> String {
    match arg {
        Json::String(_) => format!("{:?}", text(arg)),
        Json::List(_) => format!("{:?}", texts(arg)),
        _ => format!("{arg:?}"),
    }
}

fn text(v: &Json) -> String {
    String::from_utf8(v.bytes()).expect("UTF-8")
}

fn texts(v: &Json) -> Vec<String> {
    v.list().iter().map(text).collect()
}

fn attempt(v: &Json) -> LocaleAttempt {
    let [value, kind, detail] = v.list() else {
        panic!("not an attempt: {v:?}")
    };
    LocaleAttempt {
        value: text(value),
        kind: kind.int(),
        detail: text(detail),
    }
}
