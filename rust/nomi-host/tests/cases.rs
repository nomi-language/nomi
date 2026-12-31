//! Holds the host functions to what the Go ones answer.
//!
//! `TestHostExport` (internal/stdlibadapters/hostexport_test.go) writes one
//! JSON object a line: a function's name, its arguments, and what it answers
//! or the text of its fault. The first line is the locale data they read.
//! `textOf` in the Go test says how a value is written. `cases/calls.txt` holds
//! a sample of them, where a String's bytes are its text in quotes and the first
//! line names the locales. This test requires every case of it to agree, or of
//! the file NOMI_HOST_CASES names.
//!
//! A Go String may hold what is not UTF-8 and one here may not, so where the
//! Go function answers such a String (`s?`) the one here has to answer that it
//! does not support it.
//!
//! `TestFsExport` (internal/stdlibadapters/fsexport_test.go) writes scripts of
//! file operations in the same way, and says how they differ. The second test
//! runs those of `cases/files.txt`, or of the file NOMI_FS_CASES names, each on
//! a disk's directory or a sandbox of its own.

use std::collections::BTreeMap;
use std::task::Waker;

use nomi_host::{
    find, Context, Display, Embedded, FakeProcesses, FileSystem, Got, Locales, PhraseTables, Reply,
    Standard, Wants,
};
use nomi_num::{Decimal, Int};
use nomi_rt::{
    hash_key, Bytes, Find, Halt, Handle, Layout, List, Map, Record, RecordKind, Shared, Step, Str,
    TypeDesc, Value, VariantDesc, RESULT,
};

#[path = "../../nomi-text/tests/json/mod.rs"]
#[allow(dead_code)]
mod json;
#[path = "../../nomi-locale/tests/programs/mod.rs"]
mod programs;

/// The seed a Go test binary's hashes are of.
const SEED: &str = nomi_text::hash::TEST_SEED;

/// A String that is not UTF-8, as `textOf` writes it.
const NOT_TEXT: &str = "s?";

#[test]
fn every_exported_case_agrees() {
    let file = json::cases("NOMI_HOST_CASES", "calls.txt");
    // Before anything is hashed, since a process has one key.
    std::env::set_var("NOMI_HASH_SEED", SEED);
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut functions: BTreeMap<String, usize> = BTreeMap::new();
    let (mut failures, mut refused) = (BTreeMap::new(), 0);
    let mut program = Program::default();
    for (number, line) in file.lines().enumerate() {
        if line.starts_with(r#"{"locales":["#) {
            program.locales = programs::program(&json::parse(line));
            continue;
        }
        if let Some(bundle) = line.strip_prefix(r#"{"locales":""#) {
            let bundle = octets(bundle.trim_end_matches("\"}")).expect("octets");
            program.locales = Locales::decode(&bundle).expect("locale data");
            continue;
        }
        let read = Case::read(&in_digits(line));
        let case = read.unwrap_or_else(|| panic!("line {}: {line}", number + 1));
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
            failures.insert(number, answered(line, &got));
            if failures.len() <= 40 {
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
        total - failures.len(),
        functions.len()
    );
    println!("{refused} of them are of a String that is not UTF-8, which is refused");
    for (prefix, count) in &counts {
        println!("  {prefix}: {count}");
    }
    assert!(total > 0, "the file holds no cases");
    if !json::write("NOMI_HOST_CASES", "calls.txt", &file, &failures) {
        let failures = failures.len();
        assert_eq!(failures, 0, "of {total} cases, this many differ");
    }
}

/// A line of a case as Go writes it, with a String's bytes in hexadecimal. A
/// fault's text is a string of JSON.
fn in_digits(line: &str) -> String {
    match line.split_once(FAULT) {
        Some((call, fault)) => json::in_hexadecimal(call) + FAULT + fault,
        None => json::in_hexadecimal(line),
    }
}

/// What comes before an answer in a line, and before a fault.
const WANT: &str = r#"],"want":"#;
const FAULT: &str = r#"],"fault":"#;

/// The committed line of a call with another answer.
fn answered(line: &str, got: &Result<String, String>) -> String {
    let call = line.rsplit_once(WANT).or_else(|| line.split_once(FAULT));
    let (call, _) = call.expect("a line has an answer");
    match got {
        Ok(value) => format!("{call}{WANT}\"{}\"}}", json::in_quotes(value)),
        Err(fault) => format!(
            "{call}{FAULT}{}}}",
            json::in_json(&json::quote(fault.as_bytes()))
        ),
    }
}

#[test]
fn every_script_of_file_operations_agrees() {
    let file = json::cases("NOMI_FS_CASES", "files.txt");
    let is_writing = json::is_writing("NOMI_FS_CASES");
    std::env::set_var("NOMI_HASH_SEED", SEED);
    let base = std::env::temp_dir().join(format!("nomi-files-{}", std::process::id()));
    std::fs::create_dir_all(&base).expect("a directory for the scripts");
    let base = base.canonicalize().expect("that directory");
    let temp = base.join("tmp");
    std::fs::create_dir_all(&temp).expect("a temporary directory");
    std::env::set_var("TMPDIR", &temp);

    let hex = |text: &str| -> String { text.bytes().map(|b| format!("{b:02x}")).collect() };
    let (mut total, mut failures, mut scripts) = (0, BTreeMap::new(), 0);
    let mut refused: BTreeMap<String, usize> = BTreeMap::new();
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    let mut program = Program::default();
    let mut kept: Vec<Value> = Vec::new();
    // The names a script has for its directories, and what they are here.
    let mut names: Vec<(String, String)> = Vec::new();
    let mut script = String::new();
    let mut skipping = false;
    for (number, line) in file.lines().enumerate() {
        if let Some(kind) = line.strip_prefix(r#"{"script":""#) {
            scripts += 1;
            script = format!("{} {scripts}", kind.trim_end_matches("\"}"));
            (kept, skipping) = (Vec::new(), false);
            let temp = temp.to_str().expect("a path that is text");
            names = vec![(hex("/TMP"), hex(temp))];
            if script.starts_with("disk") {
                let root = base.join(scripts.to_string()).join("in/root");
                std::fs::create_dir_all(&root).expect("the script's directory");
                let root = root.to_str().expect("a path that is text").to_owned();
                names.push((hex("/ROOT"), hex(&root)));
                program.files = Some(FileSystem::disk(Some(root)));
            }
            continue;
        }
        if skipping {
            continue;
        }
        let written = line;
        let line = in_digits(line);
        let ours = names.iter().fold(line.clone(), |line, (theirs, ours)| {
            line.replace(theirs, ours)
        });
        let case = Case::read(&ours).unwrap_or_else(|| panic!("line {}: {line}", number + 1));
        let want = Case::read(&line).expect("the same line").want;
        let args: Vec<Value> = case
            .args
            .iter()
            .map(|text| match text.strip_prefix('@') {
                Some(slot) => kept[slot.parse::<usize>().expect("a number")].clone(),
                None => Reader::value(text).unwrap_or_else(|| panic!("line {}", number + 1)),
            })
            .collect();
        let host = find(&case.name).unwrap_or_else(|| panic!("no host function {}", case.name));
        total += 1;
        let mut reply = host.call(&mut program, &args);
        while let Ok(Reply::Ask(ask)) = reply {
            let nanos = match ask.wants() {
                Wants::Time(nanos) => *nanos,
                // It looks again.
                Wants::Outside(_) => 100_000,
                _ => panic!("line {}: it waits for a program", number + 1),
            };
            std::thread::sleep(std::time::Duration::from_nanos(nanos));
            reply = ask.answer(&mut program, &Value::Unit);
        }
        let got = match reply {
            Ok(Reply::Value(value)) => Ok(kept_or_text(&case.name, &value, &mut kept)),
            Ok(Reply::Ask(_)) => unreachable!("the loop ends at an answer"),
            Err(Halt::Fault(fault)) => Err(fault.to_string()),
            Err(Halt::Unsupported(what)) => {
                *refused.entry(what.to_string()).or_default() += 1;
                // What was to change has not.
                skipping = want.is_ok_and(|want| want == "rresults.Result#Ok(u)");
                continue;
            }
            Err(other) => Err(format!("{other:?}")),
        };
        let steady = |text: String| {
            let text = names
                .iter()
                .fold(text, |text, (theirs, ours)| text.replace(ours, theirs));
            match case.name.ends_with("metadata") {
                true => steady_metadata(&text),
                false => text,
            }
        };
        let got = got.map(steady);
        if let Some(error) = want
            .as_ref()
            .ok()
            .and_then(|w| w.split("rio.Error#").nth(1))
        {
            let kind = error.split(['(', ')']).next().unwrap_or_default();
            *kinds.entry(kind.to_owned()).or_default() += 1;
        }
        if got != want {
            failures.insert(number, answered(written, &got));
            println!(
                "line {} ({script}): {}({}): got {}, want {}",
                number + 1,
                case.name,
                readable(&case.args.join(", ")),
                readable(&format!("{got:?}")),
                readable(&format!("{want:?}")),
            );
            // What it does from here on follows from this.
            skipping = !is_writing;
        }
    }
    let differ = failures.len();
    println!("{total} operations of {scripts} scripts, {differ} of which differ");
    println!("  errors: {kinds:?}");
    println!("  not supported: {refused:?}");
    remove(&base);
    assert!(total > 0, "the file holds no scripts");
    if !json::write("NOMI_FS_CASES", "files.txt", &file, &failures) {
        assert_eq!(differ, 0, "scripts that differ");
    }
}

/// An answer's text, or its number when it is kept: a handle, or a name made
/// up at random.
fn kept_or_text(name: &str, value: &Value, kept: &mut Vec<Value>) -> String {
    let variant = |r: &&Shared<Record>| r.variant_of(RESULT).is_some();
    let held = match value.as_variant().filter(variant) {
        Some(record) if record.variant_of(RESULT) == Some("Err") => None,
        Some(record) => record.payload(),
        None => Some(value),
    };
    let random = name.starts_with("fs/host.make_temp");
    match held.filter(|held| random || matches!(held, Value::Handle(_))) {
        Some(held) => {
            kept.push(held.clone());
            format!("@{}", kept.len() - 1)
        }
        None => text(value),
    }
}

/// `steadyMetadata` of the Go test.
fn steady_metadata(text: &str) -> String {
    let (ok, some) = ("rresults.Result#Ok([", "roption.Option#Some(i");
    let Some(inner) = text.strip_prefix(ok) else {
        return text.to_owned();
    };
    let link = inner.starts_with("roption.Option#Some(i2)");
    let steady = |(n, field): (usize, &str)| {
        let Some((value, end)) = field.strip_prefix(some).and_then(|f| f.split_once(')')) else {
            return field.to_owned();
        };
        let value: u64 = value.parse().unwrap_or(0);
        let now = matches!(n, 2 | 4..=6) && value > 1_750_000_000_000_000_000;
        match now || n == 1 && link && value > 20 || n >= 8 {
            true => format!("roption.Option#Some(~){end}"),
            false => field.to_owned(),
        }
    };
    let fields: Vec<String> = inner.split(',').enumerate().map(steady).collect();
    format!("{ok}{}", fields.join(","))
}

/// A line's text with its Strings as they are, to be read by a person.
fn readable(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(at) = rest.find(['s', 'b']) {
        let (before, after) = rest.split_at(at);
        let end = after[1..].find(|c: char| !matches!(c, '0'..='9' | 'a'..='f'));
        let end = end.map_or(after.len(), |end| end + 1);
        out.push_str(before);
        let starts = !before.ends_with(|c: char| c.is_alphanumeric());
        match octets(&after[1..end]).filter(|o| starts && !o.is_empty() && end % 2 == 1) {
            Some(octets) => out.push_str(&format!("{:?}", String::from_utf8_lossy(&octets))),
            None => out.push_str(&after[..end]),
        }
        rest = &after[end..];
    }
    out.push_str(rest);
    out.chars().take(4000).collect()
}

/// Removes a directory whose own modes may forbid it.
fn remove(dir: &std::path::Path) {
    let mut chmod = std::process::Command::new("chmod");
    let done = chmod.args(["-R", "u+rwx"]).arg(dir).status();
    assert!(done.is_ok_and(|status| status.success()), "chmod");
    std::fs::remove_dir_all(dir).expect("the scripts' directories are removed");
}

/// What the functions reach of a program: its locale data, which is what the
/// Go functions read, the file system of a script, and no input.
#[derive(Default)]
struct Program {
    locales: Locales,
    files: Option<Shared<FileSystem>>,
    phrases: PhraseTables,
}

impl Context for Program {
    fn locales(&self) -> Result<&Locales, Halt> {
        Ok(&self.locales)
    }

    fn now(&self) -> i64 {
        let since = std::time::UNIX_EPOCH.elapsed().unwrap_or_default();
        since.as_nanos() as i64
    }

    fn files(&self) -> Shared<FileSystem> {
        let files = self.files.clone();
        files.unwrap_or_else(|| FileSystem::disk(None))
    }

    fn processes(&self) -> Option<Shared<FakeProcesses>> {
        None
    }

    fn stop(&mut self, _: &Handle) {}

    fn display(&self) -> Option<Shared<Display>> {
        None
    }

    fn embedded(&self, _: usize) -> Option<Embedded> {
        None
    }

    fn root(&self) -> String {
        String::new()
    }

    fn phrases(&self) -> &PhraseTables {
        &self.phrases
    }

    fn is_canceled(&self) -> bool {
        false
    }

    fn waker(&self) -> Waker {
        Waker::noop().clone()
    }

    fn away(&mut self, work: &mut dyn FnMut()) {
        work()
    }

    fn tasks(&self) -> (u64, u64) {
        (0, 0)
    }

    fn terminal(&self, _: i64) -> Option<bool> {
        None
    }

    fn write(&mut self, _: Standard, _: &[u8]) {}

    fn read_line(&mut self) -> Result<Got, Halt> {
        Ok(Got::End)
    }

    fn input_is_ready(&mut self, _: std::time::Duration) -> bool {
        true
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
        "http/host.Handle" => "http/host.wire_body",
        _ => "",
    }
}

/// A variant, a struct when its fields have names, or a distinct.
fn record(name: &str, names: Option<Layout>, fields: Vec<Value>) -> Option<Value> {
    let none = Str::default();
    if let Some((name, variant)) = name.split_once('#') {
        let variant = match fields[..] {
            [] => VariantDesc::bare(variant.into()),
            [_] => VariantDesc::positional(variant.into(), false),
            // Their names are of no account.
            _ => {
                let fields = (0..fields.len()).map(|n| n.to_string().into()).collect();
                VariantDesc::fields(variant.into(), Layout { fields })
            }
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
        Value::Unit => "u".to_owned(),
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
