//! Reads the cases a crate is held to, for the tests of several crates.
//!
//! A file of cases is `tests/cases/<name>` of the crate, or the one a
//! variable names, which a Go test wrote ([`cases`]). A case is a line of as
//! much of JSON as the Go tests write: strings are ASCII with no escapes, and
//! numbers are integers. A string holds a text's bytes in base64 or in
//! hexadecimal, and a committed file can have the text itself, in single
//! quotes ([`Json::Text`]). Anything else panics.

use std::path::{Path, PathBuf};

#[derive(Debug, PartialEq)]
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

/// The file of cases that `variable` names, or else the crate's own `name`.
pub fn cases(variable: &str, name: &str) -> String {
    let committed = || {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/cases")
            .join(name)
    };
    let path = std::env::var_os(variable).map_or_else(committed, PathBuf::from);
    println!("the cases of {}", path.display());
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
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
