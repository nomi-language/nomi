//! Holds the host functions to what the Go ones answer.
//!
//! `TestHostExport` (internal/stdlibadapters/hostexport_test.go) writes one
//! JSON object a line: a function's name, its arguments, and what it answers
//! or the text of its fault. The first line is the locale data they read.
//! This test reads the file NOMI_HOST_CASES names and requires every case to
//! agree. Without the variable it checks nothing and says so. `textOf` in the
//! Go test says how a value is written.
//!
//! A Go String may hold what is not UTF-8 and one here may not, so where the
//! Go function answers such a String the one here has to answer that it does
//! not support it.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufRead, BufReader};

use nomi_host::{find, Context, FileSystem, Got, Locales, Reply, Standard};
use nomi_num::{Decimal, Int};
use nomi_rt::{
    hash_key, Bytes, Find, Halt, Layout, List, Map, Record, RecordKind, Shared, Step, Str,
    TypeDesc, Value, VariantDesc, RESULT,
};

/// The seed a Go test binary's hashes are of.
const SEED: &str = nomi_text::hash::TEST_SEED;

/// A String that is not UTF-8, as `textOf` writes it.
const NOT_TEXT: &str = "s?";

#[test]
fn every_exported_case_agrees() {
    let Some(path) = std::env::var_os("NOMI_HOST_CASES") else {
        println!("skipped: NOMI_HOST_CASES names no file of cases");
        return;
    };
    // Before anything is hashed, since a process has one key.
    std::env::set_var("NOMI_HASH_SEED", SEED);
    let file = BufReader::new(File::open(&path).expect("the cases file"));
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut functions: BTreeMap<String, usize> = BTreeMap::new();
    let (mut failures, mut refused) = (0, 0);
    let mut program = Program::default();
    for (number, line) in file.lines().enumerate() {
        let line = line.expect("a line of text");
        if let Some(bundle) = line.strip_prefix(r#"{"locales":""#) {
            let bundle = octets(bundle.trim_end_matches("\"}")).expect("octets");
            program.locales = Locales::decode(&bundle).expect("locale data");
            continue;
        }
        let case = Case::read(&line).unwrap_or_else(|| panic!("line {}: {line}", number + 1));
        let args: Option<Vec<Value>> = case.args.iter().map(|a| Reader::value(a)).collect();
        let args = args.unwrap_or_else(|| panic!("line {}: the arguments of {line}", number + 1));
        let host = find(&case.name).unwrap_or_else(|| panic!("no host function {}", case.name));
        let got = match host.call(&mut program, &args) {
            Err(Halt::Unsupported(_)) if case.want.iter().any(|w| w.contains(NOT_TEXT)) => {
                refused += 1;
                case.want.clone()
            }
            Ok(Reply::Value(value)) => Ok(text(&value)),
            Ok(Reply::Ask(_)) => Err("a function that waits".to_owned()),
            Err(Halt::Fault(fault)) => Err(fault.to_string()),
            Err(other) => Err(format!("{other:?}")),
        };
        if got != case.want {
            failures += 1;
            if failures <= 40 {
                let shown = |r: &Result<String, String>| -> String {
                    format!("{r:?}").chars().take(400).collect()
                };
                println!(
                    "line {}: {}({}): got {}, want {}",
                    number + 1,
                    case.name,
                    case.args.join(", ").chars().take(400).collect::<String>(),
                    shown(&got),
                    shown(&case.want)
                );
            }
        }
        *functions.entry(case.name).or_default() += 1;
    }
    for (name, count) in &functions {
        let prefix = name.split('.').next().unwrap_or_default();
        *counts.entry(prefix.to_owned()).or_default() += count;
    }
    let total: usize = counts.values().sum();
    println!(
        "{} of {total} cases agree, over {} functions",
        total - failures,
        functions.len()
    );
    println!("{refused} of them are of a String that is not UTF-8, which is refused");
    for (prefix, count) in &counts {
        println!("  {prefix}: {count}");
    }
    assert!(total > 0, "the file holds no cases");
    assert_eq!(failures, 0, "of {total} cases, this many differ");
}

/// What the functions reach of a program: its locale data, which is what the
/// Go functions read, and no input.
#[derive(Default)]
struct Program {
    locales: Locales,
}

impl Context for Program {
    fn locales(&self) -> Result<&Locales, Halt> {
        Ok(&self.locales)
    }

    fn now(&self) -> i64 {
        0
    }

    fn files(&self) -> Shared<FileSystem> {
        FileSystem::disk(None)
    }

    fn write(&mut self, _: Standard, _: &str) {}

    fn read_line(&mut self) -> Result<Got, Halt> {
        Ok(Got::End)
    }

    fn read_chunk(&mut self, _: usize) -> Result<Got, Halt> {
        Ok(Got::End)
    }
}

struct Case {
    name: String,
    args: Vec<String>,
    want: Result<String, String>,
}

impl Case {
    /// Reads a line, whose keys come in the order the Go test writes them.
    fn read(line: &str) -> Option<Case> {
        let mut rest = line.strip_prefix(r#"{"name":"#)?;
        let name = string(&mut rest)?;
        rest = rest.strip_prefix(r#","args":["#)?;
        let mut args = Vec::new();
        while !rest.starts_with(']') {
            rest = rest.strip_prefix(',').unwrap_or(rest);
            args.push(string(&mut rest)?);
        }
        let want = if let Some(value) = rest.strip_prefix(r#"],"want":"#) {
            rest = value;
            Ok(string(&mut rest)?)
        } else {
            rest = rest.strip_prefix(r#"],"fault":"#)?;
            Err(string(&mut rest)?)
        };
        (rest == "}").then_some(Case { name, args, want })
    }
}

/// Reads a JSON string from the front of `rest`.
fn string(rest: &mut &str) -> Option<String> {
    let mut out = String::new();
    let mut chars = rest.strip_prefix('"')?.chars();
    loop {
        match chars.next()? {
            '"' => break,
            '\\' => match chars.next()? {
                c @ ('"' | '\\') => out.push(c),
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                'u' => {
                    let digits = chars.as_str().get(..4)?;
                    out.push(char::from_u32(u32::from_str_radix(digits, 16).ok()?)?);
                    chars.nth(3);
                }
                _ => return None,
            },
            c => out.push(c),
        }
    }
    *rest = chars.as_str();
    Some(out)
}

/// Reads an argument.
struct Reader<'a>(&'a str);

impl<'a> Reader<'a> {
    fn value(text: &'a str) -> Option<Value> {
        let mut reader = Reader(text);
        let value = reader.next()?;
        reader.0.is_empty().then_some(value)
    }

    /// Takes what comes before the first of `ends`.
    fn until(&mut self, ends: &[char]) -> &'a str {
        let at = self.0.find(ends).unwrap_or(self.0.len());
        let (word, rest) = self.0.split_at(at);
        self.0 = rest;
        word
    }

    fn next(&mut self) -> Option<Value> {
        let kind = self.0.chars().next()?;
        self.0 = &self.0[1..];
        if kind == '[' {
            return Some(Value::List(List::onto(self.items(']')?, List::EMPTY)));
        }
        if kind == '{' {
            let entry = |reader: &mut Self| {
                let key = reader.next()?;
                reader.0 = reader.0.strip_prefix(':')?;
                Some((key, reader.next()?))
            };
            return map(self.until_end('}', entry)?);
        }
        if kind == 'r' {
            let name = self.until(&['(']);
            self.0 = self.0.strip_prefix('(')?;
            let named = |reader: &mut Self| {
                let end = reader
                    .0
                    .find(|c: char| c != '_' && !c.is_ascii_alphabetic());
                let (name, rest) = reader.0.split_at(end?);
                let field = rest.strip_prefix('=').map(|rest| (name, rest));
                if let Some((_, rest)) = field {
                    reader.0 = rest;
                }
                Some((field.map(|(name, _)| name.into()), reader.next()?))
            };
            let read: Vec<(Option<Str>, Value)> = self.until_end(')', named)?;
            let (names, values): (Vec<_>, _) = read.into_iter().unzip();
            let names: Option<Vec<Str>> = names.into_iter().collect();
            return record(name, names.map(|fields| Layout { fields }), values);
        }
        if kind == 'c' {
            let name = self.until(&['(']);
            self.0 = self.0.strip_prefix('(')?;
            let args = self.items(')')?;
            return made(name, &args);
        }
        let word = self.until(&[',', ':', ']', ')', '}']);
        Some(match kind {
            'i' => Value::Int(Int::parse(word)?),
            'f' => Value::Float(f64::from_bits(u64::from_str_radix(word, 16).ok()?)),
            't' => Value::Bool(word.parse().ok()?),
            'y' => Value::Byte(word.parse().ok()?),
            'd' => {
                let (mantissa, scale) = word.split_once('@')?;
                let decimal = Decimal::new(Int::parse(mantissa)?, scale.parse().ok()?);
                Value::Decimal(Shared::new(decimal))
            }
            's' => Value::string(String::from_utf8(octets(word)?).ok()?),
            'b' => Value::Bytes(Bytes::from(&octets(word)?[..])),
            _ => return None,
        })
    }

    fn items(&mut self, end: char) -> Option<Vec<Value>> {
        self.until_end(end, Self::next)
    }

    /// Reads each of what `end` closes.
    fn until_end<T>(&mut self, end: char, item: impl Fn(&mut Self) -> Option<T>) -> Option<Vec<T>> {
        let mut items = Vec::new();
        loop {
            if let Some(rest) = self.0.strip_prefix(end) {
                self.0 = rest;
                return Some(items);
            }
            self.0 = self.0.strip_prefix(',').unwrap_or(self.0);
            items.push(item(self)?);
        }
    }
}

/// What a function answers, out of its `Ok`, for an argument no text can hold.
fn made(name: &str, args: &[Value]) -> Option<Value> {
    let Reply::Value(answer) = find(name)?.call(&mut Program::default(), args).ok()? else {
        return None;
    };
    let ok = answer
        .as_variant()
        .filter(|r| r.variant_of(RESULT) == Some("Ok"));
    Some(ok.and_then(|r| r.payload()).unwrap_or(&answer).clone())
}

/// The function whose answer a case compares in the place of a handle
/// (`hostObservers` in the Go test).
fn observer(type_name: &str) -> &'static str {
    match type_name {
        "regex.Regex" => "Regex.pattern",
        "bytes.Builder" => "bytes.Builder.to_bytes",
        "hash.Hasher" => "hash.Hasher.finish",
        "dynamic.Dynamic" => "dynamic.Dynamic.inspect",
        _ => "",
    }
}

/// A variant, a struct when its fields have names, or a distinct.
fn record(name: &str, names: Option<Layout>, fields: Vec<Value>) -> Option<Value> {
    let none = Str::default();
    if let Some((name, variant)) = name.split_once('#') {
        let variant = match fields[..] {
            [] => VariantDesc::bare(variant.into()),
            _ => VariantDesc::positional(variant.into(), false),
        };
        let desc = TypeDesc::enumeration(name.into(), none, vec![variant]);
        return Record::variant(Shared::new(desc), 0, fields).map(Value::from);
    }
    let desc = match names {
        Some(layout) => TypeDesc::structure(name.into(), none, layout),
        None => TypeDesc::distinct(name.into(), none, false),
    };
    Record::new(Shared::new(desc), fields).map(Value::from)
}

/// A Map whose keys are Strings, which no impl takes part in.
fn map(entries: Vec<(Value, Value)>) -> Option<Value> {
    let mut map = Map::default();
    for (key, value) in entries {
        let mut find = Find::new(*hash_key(), map, key);
        match find.step(&(), None).ok()? {
            Step::Done(found) => map = find.put(found, value),
            Step::Call(never, _) => match never {},
        }
    }
    Some(Value::Map(map))
}

fn octets(word: &str) -> Option<Vec<u8>> {
    let digits = |at| u8::from_str_radix(word.get(at..at + 2)?, 16).ok();
    (0..word.len()).step_by(2).map(digits).collect()
}

/// A value as the Go test writes it.
fn text(value: &Value) -> String {
    let hex = |octets: &[u8]| -> String { octets.iter().map(|b| format!("{b:02x}")).collect() };
    match value {
        Value::Bool(b) => format!("t{b}"),
        Value::Int(n) => format!("i{n}"),
        Value::Float(x) => format!("f{:016x}", x.to_bits()),
        Value::Byte(b) => format!("y{b}"),
        Value::Decimal(d) => format!("d{}@{}", d.mantissa(), d.scale()),
        Value::String(s) => format!("s{}", hex(s.as_bytes())),
        Value::Bytes(b) => format!("b{}", hex(b)),
        Value::List(items) => {
            let items: Vec<String> = items.iter().map(text).collect();
            format!("[{}]", items.join(","))
        }
        Value::Map(map) => {
            let entry = |(k, v): (&Value, &Value)| format!("{}:{}", text(k), text(v));
            let entries: Vec<String> = map.iter().map(entry).collect();
            format!("{{{}}}", entries.join(","))
        }
        Value::Record(record) => {
            let mut name = record.desc().name.to_string();
            if record.desc().kind == RecordKind::Enum {
                name.push('#');
                name.push_str(record.variant_desc().map_or("", |v| &v.name));
            }
            let mut fields: Vec<String> = record.fields().iter().map(text).collect();
            if record.desc().kind == RecordKind::Struct {
                for (field, name) in fields.iter_mut().zip(&record.desc().layout.fields) {
                    *field = format!("{}={field}", &**name);
                }
            }
            format!("r{name}({})", fields.join(","))
        }
        Value::Handle(handle) => {
            let name = handle.type_name();
            let seen = made(observer(name), std::slice::from_ref(value));
            format!("h{name}({})", seen.as_ref().map_or_else(String::new, text))
        }
        other => format!("{other:?}"),
    }
}
