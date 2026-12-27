//! Holds the host functions to what the Go ones answer.
//!
//! `TestHostExport` (internal/stdlibadapters/hostexport_test.go) writes one
//! JSON object a line: a function's name, its arguments, and what it answers
//! or the text of its fault. This test reads the file NOMI_HOST_CASES names
//! and requires every case to agree. Without the variable it checks nothing
//! and says so. `hostText` in the Go test says how a value is written.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufRead, BufReader};

use nomi_host::find;
use nomi_num::{Decimal, Int};
use nomi_rt::{Bytes, Halt, List, Record, RecordKind, Shared, Str, TypeDesc, Value, VariantDesc};

/// The seed a Go test binary's hashes are of.
const SEED: &str = nomi_text::hash::TEST_SEED;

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
    let mut failures = 0;
    for (number, line) in file.lines().enumerate() {
        let line = line.expect("a line of text");
        let case = Case::read(&line).unwrap_or_else(|| panic!("line {}: {line}", number + 1));
        let args: Option<Vec<Value>> = case.args.iter().map(|a| Reader::value(a)).collect();
        let args = args.unwrap_or_else(|| panic!("line {}: the arguments of {line}", number + 1));
        let host = find(&case.name).unwrap_or_else(|| panic!("no host function {}", case.name));
        let got = match host(&args) {
            Ok(value) => Ok(text(&value)),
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
    for (prefix, count) in &counts {
        println!("  {prefix}: {count}");
    }
    assert!(total > 0, "the file holds no cases");
    assert_eq!(failures, 0, "of {total} cases, this many differ");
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
        if kind == 'r' {
            let name = self.until(&['(']);
            self.0 = self.0.strip_prefix('(')?;
            return record(name, self.items(')')?);
        }
        let word = self.until(&[',', ']', ')']);
        Some(match kind {
            'i' => Value::Int(Int::parse(word)?),
            'f' => Value::Float(f64::from_bits(u64::from_str_radix(word, 16).ok()?)),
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
        let mut items = Vec::new();
        loop {
            if let Some(rest) = self.0.strip_prefix(end) {
                self.0 = rest;
                return Some(items);
            }
            self.0 = self.0.strip_prefix(',').unwrap_or(self.0);
            items.push(self.next()?);
        }
    }
}

/// A Codepoint, or a variant that holds nothing.
fn record(name: &str, fields: Vec<Value>) -> Option<Value> {
    let none = Str::default;
    if fields.is_empty() {
        let (name, variant) = name.rsplit_once('.')?;
        let variants = vec![VariantDesc::bare(variant.into())];
        let desc = TypeDesc::enumeration(name.into(), none(), variants);
        return Record::variant(Shared::new(desc), 0, fields).map(Value::from);
    }
    let desc = TypeDesc::distinct(name.into(), none(), false);
    Record::new(Shared::new(desc), fields).map(Value::from)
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
        Value::Record(record) => {
            let mut name = record.desc().name.to_string();
            if record.desc().kind == RecordKind::Enum {
                name.push('.');
                name.push_str(record.variant_desc().map_or("", |v| &v.name));
            }
            let fields: Vec<String> = record.fields().iter().map(text).collect();
            format!("r{name}({})", fields.join(","))
        }
        other => format!("{other:?}"),
    }
}
