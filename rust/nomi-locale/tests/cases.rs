//! Every function answers what the Go host function of its name does.
//!
//! `TestLocaleExport` (internal/stdlocale) writes one JSON object to a line, a
//! call's arguments and the Go function's answer. `cases/locales.txt` holds a
//! sample of them, and NOMI_LOCALE_CASES names another file to read instead.

use std::collections::BTreeMap;
use std::fmt::Debug;

use nomi_locale::*;
use nomi_num::Int;

// The reader's hexadecimal numbers are the text cases'.
#[allow(dead_code)]
#[path = "../../nomi-text/tests/json/mod.rs"]
mod json;
mod programs;
use json::Json;

#[test]
fn every_exported_case_agrees() {
    let file = json::cases("NOMI_LOCALE_CASES", "locales.txt");
    let mut programs: BTreeMap<String, Data> = BTreeMap::new();
    let mut counts: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    let mut failures = Vec::new();
    let mut answers = BTreeMap::new();
    for (n, committed) in file.lines().enumerate() {
        let line = json::parse(committed);
        let data = line.get("data").map(Json::string);
        let Some(name) = line.get("name").map(Json::string) else {
            let name = data.expect("a program's name").to_string();
            programs.insert(name, programs::program(&line));
            continue;
        };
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
        if let Err((why, answer)) = check(&case) {
            count.1 += 1;
            answers.insert(n, json::with(committed, "want", &answer));
            failures.push(format!("line {}, {name}: {why}", n + 1));
        }
    }
    let mut total = 0;
    for (name, (cases, differ)) in &counts {
        println!("{name}: {cases} cases, {differ} differ");
        total += cases;
    }
    println!("{total} cases checked, {} differ", failures.len());
    if json::write("NOMI_LOCALE_CASES", "locales.txt", &file, &answers) {
        return;
    }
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

/// A built program carries what the functions that it reaches read
/// (`Parts::read_by`), and those answer as they do with all of the data.
#[test]
fn a_function_answers_from_the_parts_that_it_reads() {
    answers_with(programs::built);
}

/// So does a program in a browser that has loaded the files of its locales.
#[test]
fn a_function_answers_from_the_files_of_its_locales() {
    answers_with(programs::loaded);
}

/// Checks each case with the data that `built` makes of its program for what the
/// function reads.
fn answers_with(built: fn(&Json, &Selection) -> Option<Data>) {
    let file = json::cases("NOMI_LOCALE_CASES", "locales.txt");
    let mut programs: BTreeMap<String, Json> = BTreeMap::new();
    let mut held: BTreeMap<(String, String), Option<Data>> = BTreeMap::new();
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut failures = Vec::new();
    for (n, line) in file.lines().enumerate() {
        let line = json::parse(line);
        let Some(program) = line.get("data").map(|x| x.string().to_string()) else {
            continue;
        };
        let Some(name) = line.get("name").map(Json::string) else {
            programs.insert(program, line);
            continue;
        };
        let (name, check) = CHECKS.iter().find(|x| x.0 == name).expect("a check");
        let args = line.get("args").expect("arguments").list();
        let is_listed = programs[&program].get("locales").is_some();
        let mut of = Selection {
            parts: Parts::read_by(name),
            ..Selection::WHOLE
        };
        // A program that knows its skeletons and currencies carries less yet.
        match *name {
            "calendar.civil_format_fields" if is_listed => {
                of.parts = of.parts.without(Parts::SKELETONS);
                of.skeletons = Some(vec![text(&args[3])]);
            }
            "money/format.money_format_raw" | "money/format.money_parse_raw" if is_listed => {
                of.currencies = Some(vec![text(&args[2])]);
            }
            _ => {}
        }
        let key = (program.clone(), format!("{of:?}"));
        let data = held.entry(key);
        let data = data.or_insert_with(|| built(&programs[&program], &of));
        let Some(data) = data else { continue };
        let case = Case {
            data: Some(data),
            args,
            want: line.get("want").expect("an answer"),
        };
        *counts.entry(name).or_default() += 1;
        if let Err((why, _)) = check(&case) {
            failures.push(format!("line {}, {name}: {why}", n + 1));
        }
    }
    println!(
        "{} cases of {} functions",
        counts.values().sum::<usize>(),
        counts.len()
    );
    let read = CHECKS.iter().filter(|x| !Parts::read_by(x.0).is_empty());
    for (name, _) in read {
        println!("{name}: {} cases", counts.get(name).unwrap_or(&0));
    }
    assert!(
        failures.is_empty(),
        "{} cases differ:\n{}",
        failures.len(),
        failures[..failures.len().min(40)].join("\n")
    );
}

struct Case<'a> {
    data: Option<&'a Data>,
    args: &'a [Json],
    want: &'a Json,
}

/// How an answer differs, with what the committed case is to have for it.
type Outcome = Result<(), (String, String)>;
type Check = fn(&Case) -> Outcome;

const CHECKS: &[(&str, Check)] = &[
    ("calendar.civil_format_fields", |c| {
        let got = civil_format_fields(c.data(), &c.text(0), &c.civil(), &c.text(3));
        c.same(got, text)
    }),
    ("calendar.civil_format_style", |c| {
        let got = civil_format_style(c.data(), &c.text(0), &c.civil(), &c.text(3));
        c.same(got, text)
    }),
    ("calendar.date_parse_style", |c| {
        let [from, locale, spec] = [0, 1, 2].map(|i| c.text(i));
        let got = date_parse_style(c.data(), &from, &locale, &spec, c.flag(3));
        let got = got.map(|date| format!("{}-{}-{}", date.year, date.month, date.day));
        c.same(got.map_err(|why| (why.kind, why.reason)), moment)
    }),
    ("calendar.relative_format_raw", |c| {
        let (unit, numeric) = (c.args[2].int(), c.flag(3));
        c.same(
            relative_format_raw(c.data(), &c.text(0), &c.number(1), unit, numeric),
            text,
        )
    }),
    ("calendar.time_parse_style", |c| {
        let [from, locale, spec] = [0, 1, 2].map(|i| c.text(i));
        let got = time_parse_style(c.data(), &from, &locale, &spec, c.flag(3));
        let got = got.map(|time| {
            let (hour, minute, second) = (time.hour, time.minute, time.second);
            format!("{hour}:{minute}:{second}.{}", time.nanosecond)
        });
        c.same(got.map_err(|why| (why.kind, why.reason)), moment)
    }),
    ("currency.currency_check", |c| {
        c.same(
            currency_check(c.data(), &c.text(0), c.args[1].int()),
            Json::int,
        )
    }),
    ("currency.currency_digits_of", |c| {
        c.same(currency_digits_of(c.data(), &c.text(0)), Json::int)
    }),
    ("decimal.decimal_format", |c| {
        let (min, max) = (c.number(2), c.number(3));
        c.same(
            decimal_format(c.data(), &c.text(0), &c.text(1), &min, &max, c.flag(4)).map_err(Fault),
            written,
        )
    }),
    ("decimal.decimal_format_percent", |c| {
        let (min, max) = (c.number(2), c.number(3));
        c.same(
            decimal_format_percent(c.data(), &c.text(0), &c.text(1), &min, &max).map_err(Fault),
            written,
        )
    }),
    ("decimal.decimal_parse_in", |c| {
        let got = decimal_parse_in(c.data(), &c.text(0), &c.text(1), c.flag(2));
        c.same(got, |v| read(v, text))
    }),
    ("decimal.decimal_parse_percent_in", |c| {
        let got = decimal_parse_percent_in(c.data(), &c.text(0), &c.text(1), c.flag(2));
        c.same(got, |v| read(v, text))
    }),
    ("duration.duration_format_raw", |c| {
        c.same(
            duration_format_raw(c.data(), &c.text(0), &c.number(1), c.args[2].int()),
            text,
        )
    }),
    ("float.float_format", |c| {
        let (value, min, max) = (f64::from_bits(c.args[1].hex()), c.number(2), c.number(3));
        c.same(
            float_format(c.data(), &c.text(0), value, &min, &max, c.flag(4)).map_err(Fault),
            written,
        )
    }),
    ("float.float_format_percent", |c| {
        let value = f64::from_bits(c.args[1].hex());
        c.same(
            float_format_percent(c.data(), &c.text(0), value, &c.number(2)).map_err(Fault),
            written,
        )
    }),
    ("float.float_parse_in", |c| {
        let got = float_parse_in(c.data(), &c.text(0), &c.text(1), c.flag(2));
        c.same(got.map(f64::to_bits), |v| read(v, Json::hex))
    }),
    ("float.float_parse_percent_in", |c| {
        let got = float_parse_percent_in(c.data(), &c.text(0), &c.text(1), c.flag(2));
        c.same(got.map(f64::to_bits), |v| read(v, Json::hex))
    }),
    ("int.int_format", |c| {
        let (value, digits) = (c.number(1), c.number(3));
        c.same(
            int_format(c.data(), &c.text(0), &value, c.flag(2), &digits).map_err(Fault),
            written,
        )
    }),
    ("int.int_parse_in", |c| {
        let got = int_parse_in(c.data(), &c.text(0), &c.text(1), c.flag(2));
        c.same(got, |v| read(v, number))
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
        // The Go runner of these loads no locale files.
        let why = not_loaded(c.data(), &c.text(0))
            .map(|tag| format!("unreachable\t{tag}\tthis runner loads no locale files"));
        c.same(why.unwrap_or_default(), text)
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
    ("collation.collator_compare_raw", |c| {
        let [spec, a, b] = [0, 1, 2].map(|i| c.text(i));
        c.same(collator_compare_raw(c.data(), &spec, &a, &b), Json::int)
    }),
    ("collation.collator_inspect_raw", |c| {
        c.same(collator_inspect_raw(&c.text(0)), text)
    }),
    ("collation.collator_new_raw", |c| {
        let (strength, case_first) = (c.args[1].int(), c.args[3].int());
        let got = collator_new_raw(&c.text(0), strength, c.flag(2), case_first, c.flag(4));
        c.same(got, text)
    }),
    ("collation.collator_sort_key_raw", |c| {
        let got = collator_sort_key_raw(c.data(), &c.text(0), &c.text(1));
        c.same(got, Json::bytes)
    }),
    ("money/format.money_format_raw", |c| {
        let (digits, iso, display) = (c.number(3), c.flag(4), c.args[5].int());
        let [locale, amount, code] = [0, 1, 2].map(|i| c.text(i));
        let got = money_format_raw(
            c.data(),
            &locale,
            &amount,
            &code,
            &digits,
            iso,
            display,
            c.flag(6),
        );
        c.same(got, text)
    }),
    ("money/format.money_parse_raw", |c| {
        let (digits, iso, lenient) = (c.number(3), c.flag(4), c.flag(5));
        let [from, locale, code] = [0, 1, 2].map(|i| c.text(i));
        let got = money_parse_raw(c.data(), &from, &locale, &code, &digits, iso, lenient);
        c.same(got, |v| read(v, text))
    }),
    ("plural.plural_cardinal_tag", |c| {
        c.same(
            plural_cardinal_tag(c.data(), &c.text(0), &c.text(1)),
            Json::int,
        )
    }),
    ("plural.plural_cardinal_tags", |c| {
        c.same(plural_cardinal_tags(c.data(), &c.text(0)), ints)
    }),
    ("plural.plural_ordinal_tag", |c| {
        c.same(
            plural_ordinal_tag(c.data(), &c.text(0), &c.number(1)),
            Json::int,
        )
    }),
    ("plural.plural_ordinal_tags", |c| {
        c.same(plural_ordinal_tags(c.data(), &c.text(0)), ints)
    }),
    ("strings.join_list_raw", |c| {
        let (items, style, width) = (texts(&c.args[1]), c.args[2].int(), c.args[3].int());
        c.same(
            join_list_raw(c.data(), &c.text(0), &items, style, width),
            text,
        )
    }),
];

impl Case<'_> {
    fn data(&self) -> &Data {
        self.data.expect("the case names its data")
    }

    fn text(&self, i: usize) -> String {
        text(&self.args[i])
    }

    /// The value a function that writes one takes after its locale.
    fn civil(&self) -> Civil {
        Civil::of(&self.number(1), &ints(&self.args[2])).expect("a value std has")
    }

    fn number(&self, i: usize) -> Int {
        number(&self.args[i])
    }

    fn flag(&self, i: usize) -> bool {
        match &self.args[i] {
            Json::Bool(flag) => *flag,
            other => panic!("not a Bool: {other:?}"),
        }
    }

    fn same<T: PartialEq + Debug + Written>(&self, got: T, want: impl Fn(&Json) -> T) -> Outcome {
        let want = want(self.want);
        if got == want {
            return Ok(());
        }
        let args: Vec<String> = self.args.iter().map(shown).collect();
        let why = format!("{}: {got:?}, and Go {want:?}", args.join(", "));
        Err((why, got.written()))
    }
}

/// An answer as a committed case has it.
trait Written {
    fn written(&self) -> String;
}

impl Written for i64 {
    fn written(&self) -> String {
        self.to_string()
    }
}

/// The bits of a Float.
impl Written for u64 {
    fn written(&self) -> String {
        format!("\"{self:016x}\"")
    }
}

impl Written for Int {
    fn written(&self) -> String {
        self.to_string().written()
    }
}

impl Written for String {
    fn written(&self) -> String {
        json::quote(self.as_bytes())
    }
}

impl Written for Vec<u8> {
    fn written(&self) -> String {
        json::quote(self)
    }
}

impl<T: Written> Written for Vec<T> {
    fn written(&self) -> String {
        let all = self.iter().map(T::written).collect::<Vec<_>>();
        format!("[{}]", all.join(","))
    }
}

/// An error is all of the list, and a value the one element.
impl<T: Written, E: Written> Written for Result<T, E> {
    fn written(&self) -> String {
        match self {
            Ok(value) => format!("[{}]", value.written()),
            Err(why) => format!("[{}]", why.written()),
        }
    }
}

/// The text of a fault, which has an empty value before it.
#[derive(Debug, PartialEq)]
struct Fault(String);

impl Written for Fault {
    fn written(&self) -> String {
        format!("'',{}", self.0.written())
    }
}

impl Written for (i64, String) {
    fn written(&self) -> String {
        format!("{},{}", self.0, self.1.written())
    }
}

impl Written for NumberParseError {
    fn written(&self) -> String {
        let (mut place, mut texts, mut most) = (0, [""; 3], 0);
        let tag = match self {
            NumberParseError::Empty => 1,
            NumberParseError::Unexpected { at, text } => {
                (place, texts[0]) = (*at, text);
                2
            }
            NumberParseError::Grouping { at } => {
                place = *at;
                3
            }
            NumberParseError::OutOfRange => 4,
            NumberParseError::TooManyFractionDigits { max } => {
                most = *max;
                5
            }
            NumberParseError::WrongCurrency { expected, found } => {
                (texts[1], texts[2]) = (expected, found);
                6
            }
        };
        let [unexpected, expected, found] = texts.map(|x| x.to_string().written());
        format!("{tag},{place},{unexpected},{most},{expected},{found}")
    }
}

impl Written for LocaleAttempt {
    fn written(&self) -> String {
        let [value, detail] = [&self.value, &self.detail].map(Written::written);
        format!("[{value},{},{detail}]", self.kind)
    }
}

fn shown(arg: &Json) -> String {
    match arg {
        // A Float's bits. Base64 that is as long has padding.
        Json::String(bits) if bits.len() == 16 && bits.bytes().all(|b| b.is_ascii_hexdigit()) => {
            bits.clone()
        }
        Json::String(_) | Json::Text(_) => format!("{:?}", text(arg)),
        Json::List(all) => format!("[{}]", all.iter().map(shown).collect::<Vec<_>>().join(", ")),
        _ => format!("{arg:?}"),
    }
}

fn text(v: &Json) -> String {
    String::from_utf8(v.bytes()).expect("UTF-8")
}

fn texts(v: &Json) -> Vec<String> {
    v.list().iter().map(text).collect()
}

fn ints(v: &Json) -> Vec<i64> {
    v.list().iter().map(Json::int).collect()
}

fn number(v: &Json) -> Int {
    Int::parse(&text(v)).expect("an Int")
}

/// What a function that may end in a fault writes.
fn written(v: &Json) -> Result<String, Fault> {
    match v.list() {
        [value] => Ok(text(value)),
        [_, fault] => Err(Fault(text(fault))),
        _ => panic!("not an answer: {v:?}"),
    }
}

/// What a function that reads a number answers.
fn read<T>(v: &Json, value: impl Fn(&Json) -> T) -> Result<T, NumberParseError> {
    let [tag, at, unexpected, max, expected, found] = v.list() else {
        return Ok(value(&v.list()[0]));
    };
    let at = usize::try_from(at.int()).expect("a place");
    Err(match tag.int() {
        1 => NumberParseError::Empty,
        2 => NumberParseError::Unexpected {
            at,
            text: text(unexpected),
        },
        3 => NumberParseError::Grouping { at },
        4 => NumberParseError::OutOfRange,
        5 => NumberParseError::TooManyFractionDigits { max: max.int() },
        6 => NumberParseError::WrongCurrency {
            expected: text(expected),
            found: text(found),
        },
        tag => panic!("no error has the tag {tag}"),
    })
}

/// What a function that reads a date or a time answers.
fn moment(v: &Json) -> Result<String, (i64, String)> {
    match v.list() {
        [value] => Ok(text(value)),
        [kind, reason] => Err((kind.int(), text(reason))),
        _ => panic!("not an answer: {v:?}"),
    }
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
