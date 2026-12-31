//! Reads the cases a crate is held to, for the tests of several crates.
//!
//! A file of cases is `tests/cases/<name>` of the crate, or the one a
//! variable names, which a Go test wrote ([`cases`]). A case is a line of as
//! much of JSON as the Go tests write: strings are ASCII with no escapes, and
//! numbers are integers. A string holds a text's bytes in base64 or in
//! hexadecimal, and a committed file can have the text itself, in single
//! quotes ([`Json::Text`]). Anything else panics. The cases of some crates have
//! more of JSON, and [`in_json`] gives their lines to a reader of all of it.
//!
//! A run with `NOMI_CASES_WRITE=1` writes the committed answers again, from
//! what the crate answers ([`write`]).

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Bool(bool),
    Int(i64),
    String(String),
    /// The bytes of `'a text'`, where `\n`, `\r`, `\t`, `\'`, `\\`, `\u{41}`
    /// and `\xff`, a byte that is no part of UTF-8, are escapes.
    Text(Vec<u8>),
    List(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    pub fn get(&self, name: &str) -> Option<&Json> {
        let Json::Object(fields) = self else {
            panic!("not an object: {self:?}")
        };
        Some(&fields.iter().find(|(key, _)| key == name)?.1)
    }

    pub fn string(&self) -> &str {
        match self {
            Json::String(s) => s,
            _ => panic!("not a string: {self:?}"),
        }
    }

    pub fn int(&self) -> i64 {
        match self {
            Json::Int(n) => *n,
            _ => panic!("not an integer: {self:?}"),
        }
    }

    pub fn list(&self) -> &[Json] {
        match self {
            Json::List(items) => items,
            _ => panic!("not a list: {self:?}"),
        }
    }

    /// A string of 16 hexadecimal digits.
    pub fn hex(&self) -> u64 {
        u64::from_str_radix(self.string(), 16).expect("hexadecimal digits")
    }

    /// A text's bytes: of a string of base64, with its padding, or of a text
    /// as it is.
    pub fn bytes(&self) -> Vec<u8> {
        if let Json::Text(text) = self {
            return text.clone();
        }
        let mut out = Vec::new();
        for group in self.string().as_bytes().chunks(4) {
            let digits = group.iter().take_while(|&&b| b != b'=').count();
            let bits = group[..digits]
                .iter()
                .fold(0, |bits, &b| bits << 6 | sextet(b))
                << (6 * (4 - digits));
            out.extend_from_slice(&u32::to_be_bytes(bits)[1..digits]);
        }
        out
    }

    /// Sixteen hexadecimal digits, which [`Json::hex`] reads.
    pub fn of_hex(n: u64) -> Json {
        Json::String(format!("{n:016x}"))
    }

    pub fn of_text(text: impl AsRef<[u8]>) -> Json {
        Json::Text(text.as_ref().to_vec())
    }

    pub fn of_list<T>(items: impl IntoIterator<Item = T>, item: impl FnMut(T) -> Json) -> Json {
        Json::List(items.into_iter().map(item).collect())
    }

    /// Whether this value of a case is the one that a crate gave, which has its
    /// texts as they are.
    fn is(&self, given: &Json) -> bool {
        match (self, given) {
            (Json::String(_), Json::Text(text)) => self.bytes() == *text,
            (Json::List(all), Json::List(given)) => {
                all.len() == given.len() && all.iter().zip(given).all(|(x, y)| x.is(y))
            }
            (Json::Object(all), Json::Object(given)) => {
                let mut pairs = all.iter().zip(given);
                all.len() == given.len() && pairs.all(|(x, y)| x.0 == y.0 && x.1.is(&y.1))
            }
            _ => self == given,
        }
    }
}

/// What is wrong with the answers of the case `line`, and the line with the
/// `given` ones, or None when it has those. An answer that is None is for a case
/// that has no such field. The rest of the line stays as it is.
pub fn corrected(line: &str, given: Vec<(&str, Option<Json>)>) -> Option<(String, String)> {
    let case = parse(line);
    let mut wrong = Vec::new();
    let mut out = line.to_string();
    for (name, given) in given {
        let want = case.get(name);
        let is_same = match (want, &given) {
            (Some(want), Some(given)) => want.is(given),
            (want, given) => want.is_none() && given.is_none(),
        };
        if is_same {
            continue;
        }
        let shown = |x: Option<&Json>| x.map_or("nothing".to_string(), |x| x.to_string());
        let (got, want) = (shown(given.as_ref()), shown(want));
        wrong.push(format!("{name}: {got:.600}, and the case has {want:.600}"));
        out = match given {
            Some(_) => with(&out, name, &got),
            None => with(&out, name, "\0").replace(&format!(",\"{name}\":\0"), ""),
        };
    }
    (!wrong.is_empty()).then(|| (wrong.join("\n  "), out))
}

/// As a committed file has it.
impl fmt::Display for Json {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let commas = |f: &mut fmt::Formatter, n: usize| f.write_str(if n > 0 { "," } else { "" });
        match self {
            Json::Bool(x) => write!(f, "{x}"),
            Json::Int(x) => write!(f, "{x}"),
            Json::String(x) => write!(f, "\"{x}\""),
            Json::Text(x) => f.write_str(&quote(x)),
            Json::List(items) => {
                f.write_str("[")?;
                for (n, item) in items.iter().enumerate() {
                    commas(f, n)?;
                    item.fmt(f)?;
                }
                f.write_str("]")
            }
            Json::Object(fields) => {
                f.write_str("{")?;
                for (n, (name, value)) in fields.iter().enumerate() {
                    commas(f, n)?;
                    write!(f, "\"{name}\":{value}")?;
                }
                f.write_str("}")
            }
        }
    }
}

fn sextet(b: u8) -> u32 {
    u32::from(match b {
        b'A'..=b'Z' => b - b'A',
        b'a'..=b'z' => b - b'a' + 26,
        b'0'..=b'9' => b - b'0' + 52,
        b'+' => 62,
        b'/' => 63,
        _ => panic!("not base64: {b:#x}"),
    })
}

/// The variable that has a run write the committed answers again.
const WRITE: &str = "NOMI_CASES_WRITE";

/// The crate's own file of cases `name`.
pub fn committed(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/cases")
        .join(name)
}

/// The file of cases that `variable` names, or else the crate's own `name`.
pub fn cases(variable: &str, name: &str) -> String {
    let path = std::env::var_os(variable).map_or_else(|| committed(name), PathBuf::from);
    println!("the cases of {}", path.display());
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// Whether the run is to write the answers again. It cannot where `variable`
/// names other cases.
pub fn is_writing(variable: &str) -> bool {
    let is_writing = std::env::var_os(WRITE).is_some_and(|x| x == "1");
    let is_own = std::env::var_os(variable).is_none();
    assert!(!is_writing || is_own, "{WRITE} writes the committed cases");
    is_writing
}

/// Writes the crate's own cases `name` again, which `file` is the text of,
/// with each of `lines` in the place of the one of its number, from 0. Answers
/// whether it did, which is when [`is_writing`] says so.
pub fn write(variable: &str, name: &str, file: &str, lines: &BTreeMap<usize, String>) -> bool {
    if !is_writing(variable) {
        return false;
    }
    let all = file.lines().enumerate();
    let all = all.map(|(n, line)| lines.get(&n).map_or(line, |x| x));
    let text: String = all.flat_map(|line| [line, "\n"]).collect();
    std::fs::write(committed(name), text).unwrap_or_else(|e| panic!("{name}: {e}"));
    println!("{} answers of {name} are other ones", lines.len());
    true
}

/// `line`, an object, with `value` as its field `name`, at its end where it has
/// no such field. A name with a `/` in it is of a field in a field. An object's
/// strings can have any escape.
pub fn with(line: &str, name: &str, value: &str) -> String {
    let (name, inner) = match name.split_once('/') {
        Some((name, inner)) => (name, Some(inner)),
        None => (name, None),
    };
    let (mut depth, mut from, mut at) = (0, None, 0);
    let bytes = line.as_bytes();
    let named = format!("\"{name}\":");
    while at < bytes.len() {
        match bytes[at] {
            _ if from.is_none() && depth == 1 && bytes[at..].starts_with(named.as_bytes()) => {
                at += named.len();
                from = Some(at);
                continue;
            }
            b'"' | b'\'' => at = close_of(bytes, at),
            b'[' | b'{' => depth += 1,
            b']' | b'}' => depth -= 1,
            _ => {}
        }
        let is_end = depth == 0 || depth == 1 && bytes[at] == b',';
        if let Some(from) = from.filter(|_| is_end) {
            let inner = inner.map(|x| with(&line[from..at], x, value));
            let value = inner.as_deref().unwrap_or(value);
            return format!("{}{value}{}", &line[..from], &line[at..]);
        }
        if depth == 0 {
            let value = inner.map_or(value.to_string(), |x| format!("{{\"{x}\":{value}}}"));
            return format!("{},{named}{value}{}", &line[..at], &line[at..]);
        }
        at += 1;
    }
    panic!("not an object: {line:.200}")
}

/// Where the string or the text that starts at `at` has its last quote. A value
/// that is a string can hold texts, `"s'a'"`, and those a `"`.
fn close_of(bytes: &[u8], at: usize) -> usize {
    let quote = bytes[at];
    let mut to = at + 1;
    while bytes[to] != quote {
        let is_value = |x: u8| matches!(x, b's' | b'b') && !bytes[to - 2].is_ascii_alphanumeric();
        let before = bytes[to - 1];
        to = match bytes[to] {
            b'\\' => to + 2,
            b'\'' if to == at + 1 || is_value(before) => close_of(bytes, to) + 1,
            _ => to + 1,
        };
    }
    to
}

/// A text as a committed file has it ([`Json::Text`]).
pub fn quote(text: &[u8]) -> String {
    let mut out = "'".to_string();
    for part in text.utf8_chunks() {
        for c in part.valid().chars() {
            match c {
                '\\' | '\'' => out.extend(['\\', c]),
                '\n' => out += "\\n",
                '\r' => out += "\\r",
                '\t' => out += "\\t",
                // What `{:?}` escapes: controls, marks, and spaces but one.
                c if !c.is_ascii() && c.escape_debug().len() > 1 || c.is_control() => {
                    out += &format!("\\u{{{:x}}}", u32::from(c));
                }
                c => out.push(c),
            }
        }
        out.extend(part.invalid().iter().map(|b| format!("\\x{b:02x}")));
    }
    out + "'"
}

/// A line of JSON as a committed file has it: each string with an escape in it
/// as `'a text'`. [`in_json`] undoes it.
pub fn in_texts(json: &str) -> String {
    let mut out = String::new();
    let mut rest = json;
    while let Some(at) = rest.find('"') {
        out.push_str(&rest[..at]);
        let string;
        (string, rest) = rest[at..].split_at(string_end(&rest[at..]));
        // A field's name stays.
        if !string.contains('\\') || rest.starts_with(':') {
            out.push_str(string);
            continue;
        }
        let mut text = String::new();
        let mut chars = string[1..string.len() - 1].chars();
        while let Some(c) = chars.next() {
            text.push(match c {
                '\\' => match chars.next().expect("an escape ends") {
                    'n' => '\n',
                    'r' => '\r',
                    't' => '\t',
                    'b' => '\u{8}',
                    'f' => '\u{c}',
                    'u' => {
                        let digits: String = chars.by_ref().take(4).collect();
                        let code = u32::from_str_radix(&digits, 16).expect("four digits");
                        char::from_u32(code).expect("no half of a character")
                    }
                    c => c,
                },
                c => c,
            });
        }
        out += &quote(text.as_bytes());
    }
    out + rest
}

/// Where the string of JSON that `text` starts with ends.
fn string_end(text: &str) -> usize {
    let mut is_escaped = false;
    let end = text[1..].find(|c| {
        let ends = c == '"' && !is_escaped;
        is_escaped = c == '\\' && !is_escaped;
        ends
    });
    end.expect("a string ends") + 2
}

/// `value` as a committed file has it: with the text in the place of the
/// hexadecimal digits after each `s` and `b`, but where that is mostly escapes.
/// [`in_hexadecimal`] undoes it.
pub fn in_quotes(value: &str) -> String {
    let mut out = String::new();
    let mut rest = value;
    while let Some(at) = rest.find(['s', 'b']) {
        let is_start = !rest[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_');
        let (before, after) = rest.split_at(at + 1);
        out.push_str(before);
        let end = after.find(|c: char| !matches!(c, '0'..='9' | 'a'..='f'));
        let (digits, after) = after.split_at(end.unwrap_or(after.len()));
        let is_end = after.is_empty() || after.starts_with([',', ':', ')', ']', '}']);
        let octet = |at| u8::from_str_radix(&digits[at..at + 2], 16);
        let is_text = is_start && is_end && digits.len() % 2 == 0;
        let text = is_text.then(|| (0..digits.len()).step_by(2).flat_map(octet).collect());
        let text = text.map(|text: Vec<u8>| quote(&text));
        let text = text.filter(|text| text.len() * 10 <= digits.len() * 11 + 120);
        out.push_str(text.as_deref().unwrap_or(digits));
        rest = after;
    }
    out + rest
}

/// `line` with each `'a text'` of it as a string of JSON. No text may hold a
/// byte that is no part of UTF-8.
pub fn in_json(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(at) = rest.find(['\'', '"']) {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        if rest.starts_with('"') {
            let string;
            (string, rest) = rest.split_at(string_end(rest));
            out.push_str(string);
            continue;
        }
        let text = String::from_utf8(quoted(&mut rest)).expect("a text of UTF-8");
        out.push('"');
        for c in text.chars() {
            match c {
                '"' | '\\' => out.extend(['\\', c]),
                c if c.is_control() => out += &format!("\\u{:04x}", u32::from(c)),
                c => out.push(c),
            }
        }
        out.push('"');
    }
    out + rest
}

/// `line` with each `'a text'` of it in hexadecimal, as Go writes the cases
/// that have their texts so.
pub fn in_hexadecimal(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(at) = rest.find('\'') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let digits = quoted(&mut rest);
        out.extend(digits.iter().map(|byte| format!("{byte:02x}")));
    }
    out + rest
}

pub fn parse(text: &str) -> Json {
    let mut rest = text;
    let value = value(&mut rest);
    assert!(rest.is_empty(), "text after the value: {rest:.100}");
    value
}

fn eat(rest: &mut &str, prefix: &str) -> bool {
    let after = rest.strip_prefix(prefix);
    *rest = after.unwrap_or(rest);
    after.is_some()
}

fn value(rest: &mut &str) -> Json {
    if eat(rest, "true") {
        Json::Bool(true)
    } else if eat(rest, "false") {
        Json::Bool(false)
    } else if rest.starts_with('"') {
        Json::String(string(rest))
    } else if rest.starts_with('\'') {
        Json::Text(quoted(rest))
    } else if eat(rest, "[") {
        Json::List(items(rest, "]", value))
    } else if eat(rest, "{") {
        Json::Object(items(rest, "}", |rest| {
            let name = string(rest);
            assert!(eat(rest, ":"), "no colon at {rest:.100}");
            (name, value(rest))
        }))
    } else {
        let end = rest
            .find(|c: char| c != '-' && !c.is_ascii_digit())
            .unwrap_or(rest.len());
        let (digits, after) = rest.split_at(end);
        let n = digits
            .parse()
            .unwrap_or_else(|e| panic!("{e} at {rest:.100}"));
        *rest = after;
        Json::Int(n)
    }
}

fn string(rest: &mut &str) -> String {
    assert!(eat(rest, "\""), "no string at {rest:.100}");
    let (s, after) = rest.split_once('"').expect("a string ends");
    assert!(s.is_ascii() && !s.contains('\\'), "an escape in {s:.100}");
    *rest = after;
    s.to_string()
}

/// The bytes of the `'text'` that `rest` starts with.
fn quoted(rest: &mut &str) -> Vec<u8> {
    let mut out = Vec::new();
    let mut chars = rest[1..].chars();
    let number = |digits: &str| {
        u32::from_str_radix(digits, 16).unwrap_or_else(|e| panic!("{digits:?}: {e}"))
    };
    loop {
        let c = chars.next().expect("a text ends");
        let c = match c {
            '\'' => break,
            '\\' => match chars.next().expect("a text ends") {
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                'x' => {
                    let digits: String = chars.by_ref().take(2).collect();
                    out.push(number(&digits) as u8);
                    continue;
                }
                'u' => {
                    let digits: String = chars.by_ref().skip(1).take_while(|&c| c != '}').collect();
                    char::from_u32(number(&digits)).expect("a code point")
                }
                c @ ('\'' | '\\') => c,
                c => panic!("no escape \\{c}"),
            },
            c => c,
        };
        out.extend(c.encode_utf8(&mut [0; 4]).as_bytes());
    }
    *rest = chars.as_str();
    out
}

fn items<T>(rest: &mut &str, end: &str, item: impl Fn(&mut &str) -> T) -> Vec<T> {
    let mut out = Vec::new();
    while !eat(rest, end) {
        assert!(out.is_empty() || eat(rest, ","), "no comma at {rest:.100}");
        out.push(item(rest));
    }
    out
}
