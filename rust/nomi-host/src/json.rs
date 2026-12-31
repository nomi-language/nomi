//! `Json.decode` and `Json.encode` (rt/json.go, over Go's `encoding/json`).
//!
//! Both walks keep what is left to do in a `Vec`, so a text nested as deep as
//! the depth limit needs no Rust stack.
//!
//! A decoding error's text and place are observable, and they are those Go's
//! decoder gives. It says how many bytes it had read when it met the error,
//! and `rt` names the last of them, so the place is not always where a reader
//! would put it: a bad character of two bytes or more is named by its last
//! byte, and a bad `\u` escape by its last character. How many bytes Go takes
//! an error to cover depends on how much of the text it has buffered, which
//! [`Scanner::window`] follows.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use nomi_num::{float, Int};
use nomi_rt::{
    hash_key, Find, Halt, List, Map, Record, Shared, Step, Str, TypeDesc, Value, Values,
    VariantDesc,
};
use nomi_text::quote::{quote, quote_char};

use crate::value::{structure, Answer, Tried};

const JSON: &str = "json.Json";
const VARIANTS: [&str; 6] = ["String", "Int", "Float", "Bool", "Arr", "Obj"];

/// How many arrays and objects may stand inside each other.
const MAX_DEPTH: usize = 10_000;

/// What Go's decoder reads first, and doubles whenever it needs more.
const FIRST_WINDOW: usize = 64;

/// Makes the values of `Json`.
struct Maker(Shared<TypeDesc>);

impl Maker {
    fn new() -> Maker {
        static DESC: LazyLock<Shared<TypeDesc>> = LazyLock::new(|| {
            let carries = |name: &str| VariantDesc::positional(name.into(), false);
            let mut variants: Vec<VariantDesc> = VARIANTS.map(carries).into();
            variants.push(VariantDesc::bare("Null".into()));
            Shared::new(TypeDesc::enumeration(JSON.into(), Str::default(), variants))
        });
        Maker(DESC.clone())
    }

    /// The variant this payload has, `Null` for none.
    fn make(&self, payload: Option<Value>) -> Value {
        let tag = match &payload {
            Some(Value::String(_)) => 0,
            Some(Value::Int(_)) => 1,
            Some(Value::Float(_)) => 2,
            Some(Value::Bool(_)) => 3,
            Some(Value::List(_)) => 4,
            Some(_) => 5,
            None => 6,
        };
        let fields = payload.map_or(Values::None, |value| [value].into());
        Record::variant(self.0.clone(), tag, fields).map_or(Value::Unit, Value::from)
    }
}

/// A `Json.DecodeError`: what is wrong, and where, as a line and a column
/// from 1 and as an offset, all counted in bytes.
pub(crate) struct DecodeError {
    message: String,
    line: usize,
    column: usize,
    offset: usize,
}

impl Answer for DecodeError {
    fn answer(self) -> Value {
        let fields = [
            ("message", self.message.answer()),
            ("line", self.line.answer()),
            ("col", self.column.answer()),
            ("offset", self.offset.answer()),
        ];
        structure("json.Json.DecodeError", fields)
    }
}

impl DecodeError {
    fn at(message: String, source: &str, offset: usize) -> DecodeError {
        let before = &source.as_bytes()[..offset.min(source.len())];
        let lines = before.iter().filter(|&&b| b == b'\n').count();
        let line_start = before
            .iter()
            .rposition(|&b| b == b'\n')
            .map_or(0, |n| n + 1);
        DecodeError {
            message,
            line: lines + 1,
            column: before.len() - line_start + 1,
            offset,
        }
    }
}

/// Why the scan stopped.
enum Stop {
    /// The byte at this offset is the last Go read of what is wrong.
    At(usize),
    /// The text ends inside a value.
    End,
    Halt(Halt),
}

impl From<Halt> for Stop {
    fn from(halt: Halt) -> Stop {
        Stop::Halt(halt)
    }
}

/// The text of each element of a JSON array, or `None` when `source` is no
/// array.
pub fn elements(source: &str) -> Option<Vec<&str>> {
    let mut scanner = Scanner::of(source);
    let mut found = Vec::new();
    if scanner.next()? != b'[' {
        return None;
    }
    scanner.at += 1;
    let mut end = scanner.next()?;
    let maker = Maker::new();
    while end != b']' {
        scanner.next()?;
        let from = scanner.at;
        scanner.value(&maker).ok()?.ok();
        found.push(&source[from..scanner.at]);
        end = scanner.next()?;
        match end {
            b',' => scanner.at += 1,
            b']' => {}
            _ => return None,
        }
    }
    scanner.at += 1;
    scanner.next().is_none().then_some(found)
}

/// `Json.decode`.
pub(crate) fn decode(source: &str) -> Result<Tried<Value, DecodeError>, Halt> {
    let mut scanner = Scanner::of(source);
    let wrong = |message: String, offset| Ok(Tried(Err(DecodeError::at(message, source, offset))));
    let end = source.len();
    if scanner.next().is_none() {
        return wrong("unexpected end of input: expected a JSON value".into(), end);
    }
    let value = match scanner.value(&Maker::new()) {
        Ok(value) => value,
        Err(Stop::Halt(halt)) => return Err(halt),
        Err(Stop::End) => {
            return wrong("unexpected end of input: incomplete JSON value".into(), end)
        }
        Err(Stop::At(offset)) => {
            let char = source.get(offset..).and_then(|rest| rest.chars().next());
            let message = match (char, source.as_bytes().get(offset)) {
                (Some(c), _) => format!("unexpected character {}", quote_char(c)),
                (None, Some(b)) => format!("unexpected byte 0x{b:02x}"),
                (None, None) => "malformed JSON".into(),
            };
            return wrong(message, offset);
        }
    };
    // Go's decoder takes a closing bracket here for the end of what holds
    // the value, though nothing does, and lets it pass.
    if !matches!(scanner.next(), None | Some(b']' | b'}')) {
        return wrong("trailing content after JSON value".into(), scanner.at);
    }
    Ok(Tried(value.map_err(|number| DecodeError {
        message: format!("number out of range: {number}"),
        line: 1,
        column: 1,
        offset: 0,
    })))
}

/// A value read, or the first number in it that is past every Float. Such a
/// number is an error only once the whole text has been read.
type Read = Result<Value, String>;

/// An array or an object with more to come.
enum Open {
    Array(Vec<Read>),
    /// The entries in the order of their keys, and the key of the one being
    /// read. A key given twice has the last value.
    Object(BTreeMap<String, Read>, String),
}

impl Open {
    fn closer(&self) -> u8 {
        match self {
            Open::Array(_) => b']',
            Open::Object(..) => b'}',
        }
    }

    fn add(&mut self, value: Read) {
        match self {
            Open::Array(items) => items.push(value),
            Open::Object(entries, key) => {
                entries.insert(std::mem::take(key), value);
            }
        }
    }

    fn close(self, maker: &Maker) -> Result<Read, Halt> {
        let payload = match self {
            Open::Array(items) => match items.into_iter().collect::<Result<Vec<_>, _>>() {
                Ok(items) => Value::List(List::onto(items, List::EMPTY)),
                Err(number) => return Ok(Err(number)),
            },
            Open::Object(entries, _) => {
                let mut map = Map::default();
                for (key, value) in entries {
                    match value {
                        Ok(value) => map = put(map, Value::string(key), value)?,
                        Err(number) => return Ok(Err(number)),
                    }
                }
                Value::Map(map)
            }
        };
        Ok(Ok(maker.make(Some(payload))))
    }
}

/// `map` with an entry. No impl takes part in a String key.
pub(crate) fn put(map: Map, key: Value, value: Value) -> Result<Map, Halt> {
    let mut find = Find::new(*hash_key(), map, key);
    match find.step(&(), None)? {
        Step::Done(found) => Ok(find.put(found, value)),
        Step::Call(never, _) => match never {},
    }
}

struct Scanner<'a> {
    source: &'a str,
    at: usize,
    /// How much of the text Go's decoder has read by here. It reads more only
    /// when it needs a byte past it, so what it says of an error near the end
    /// of it covers fewer bytes.
    window: usize,
}

impl Scanner<'_> {
    fn of(source: &str) -> Scanner<'_> {
        Scanner {
            source,
            at: 0,
            window: FIRST_WINDOW,
        }
    }

    /// Reads more into the window, unless it has the whole text.
    fn widen(&mut self) -> bool {
        let more = self.window < self.source.len();
        if more {
            self.window *= 2;
        }
        more
    }

    fn byte(&mut self, at: usize) -> Option<u8> {
        while at >= self.window && self.widen() {}
        self.source.as_bytes().get(at).copied()
    }

    /// The next byte that is no whitespace, where the scan then stands.
    fn next(&mut self) -> Option<u8> {
        while let Some(b) = self.byte(self.at) {
            if !matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
                return Some(b);
            }
            self.at += 1;
        }
        None
    }

    /// The character at `at` is not one that may stand there.
    fn unexpected(&self, at: usize) -> Stop {
        let rest = self.source.get(at..).unwrap_or_default();
        let width = rest.chars().next().map_or(1, char::len_utf8);
        let read = at + width <= self.window;
        Stop::At(at + if read { width - 1 } else { 0 })
    }

    fn value(&mut self, maker: &Maker) -> Result<Read, Stop> {
        let mut open: Vec<Open> = Vec::new();
        loop {
            let first = self.next().ok_or(Stop::End)?;
            let mut value = match first {
                b'[' | b'{' if open.len() == MAX_DEPTH => return Err(Stop::At(self.at)),
                b'[' | b'{' => {
                    self.at += 1;
                    let mut opened = match first {
                        b'[' => Open::Array(Vec::new()),
                        _ => Open::Object(BTreeMap::new(), String::new()),
                    };
                    if self.next().ok_or(Stop::End)? != opened.closer() {
                        self.key(&mut opened)?;
                        open.push(opened);
                        continue;
                    }
                    self.at += 1;
                    opened.close(maker)?
                }
                b'"' => Ok(maker.make(Some(Value::string(self.string()?)))),
                b'-' | b'0'..=b'9' => self.number()?.map(|n| maker.make(Some(n))),
                b'n' => Ok(maker.make(self.literal("null", None)?)),
                b't' => Ok(maker.make(self.literal("true", Some(Value::Bool(true)))?)),
                b'f' => Ok(maker.make(self.literal("false", Some(Value::Bool(false)))?)),
                _ => return Err(self.unexpected(self.at)),
            };
            // The value may be the last of what holds it, and that of what
            // holds it in turn.
            loop {
                let Some(mut inner) = open.pop() else {
                    return Ok(value);
                };
                inner.add(value);
                match self.next().ok_or(Stop::End)? {
                    b',' => {
                        self.at += 1;
                        self.key(&mut inner)?;
                        open.push(inner);
                        break;
                    }
                    b if b == inner.closer() => {
                        self.at += 1;
                        value = inner.close(maker)?;
                    }
                    _ => return Err(self.unexpected(self.at)),
                }
            }
        }
    }

    /// Reads an object's next key and the colon after it.
    fn key(&mut self, open: &mut Open) -> Result<(), Stop> {
        let Open::Object(_, key) = open else {
            return Ok(());
        };
        if self.next().ok_or(Stop::End)? != b'"' {
            return Err(self.unexpected(self.at));
        }
        *key = self.string()?;
        if self.next().ok_or(Stop::End)? != b':' {
            return Err(self.unexpected(self.at));
        }
        self.at += 1;
        Ok(())
    }

    fn literal(&mut self, word: &str, value: Option<Value>) -> Result<Option<Value>, Stop> {
        for want in word.bytes() {
            if self.byte(self.at).ok_or(Stop::End)? != want {
                return Err(self.unexpected(self.at));
            }
            self.at += 1;
        }
        Ok(value)
    }

    /// Reads a number: an Int when it has neither a fraction nor an exponent,
    /// and the nearest Float otherwise.
    fn number(&mut self) -> Result<Read, Stop> {
        let start = self.at;
        if self.byte(self.at) == Some(b'-') {
            self.at += 1;
        }
        // Nothing follows a leading zero.
        if self.byte(self.at) == Some(b'0') {
            self.at += 1;
        } else {
            self.digits()?;
        }
        let whole = self.at;
        if self.byte(self.at) == Some(b'.') {
            self.at += 1;
            self.digits()?;
        }
        if matches!(self.byte(self.at), Some(b'e' | b'E')) {
            self.at += 1;
            if matches!(self.byte(self.at), Some(b'+' | b'-')) {
                self.at += 1;
            }
            self.digits()?;
        }
        let text = &self.source[start..self.at];
        let number = if self.at == whole {
            Int::parse(text).map(Value::Int)
        } else {
            let x = text.parse().ok().filter(|x: &f64| x.is_finite());
            x.map(Value::Float)
        };
        Ok(number.ok_or_else(|| text.into()))
    }

    /// Reads one digit or more.
    fn digits(&mut self) -> Result<(), Stop> {
        if !self.byte(self.at).ok_or(Stop::End)?.is_ascii_digit() {
            return Err(self.unexpected(self.at));
        }
        while self.byte(self.at).is_some_and(|b| b.is_ascii_digit()) {
            self.at += 1;
        }
        Ok(())
    }

    /// Reads a string, from its first quote.
    fn string(&mut self) -> Result<String, Stop> {
        self.at += 1;
        let mut out = String::new();
        let mut plain = self.at;
        loop {
            match self.byte(self.at).ok_or(Stop::End)? {
                end @ (b'"' | b'\\') => {
                    out.push_str(&self.source[plain..self.at]);
                    if end == b'"' {
                        self.at += 1;
                        return Ok(out);
                    }
                    out.push(self.escape()?);
                    plain = self.at;
                }
                b if b < b' ' => return Err(self.unexpected(self.at)),
                _ => self.at += 1,
            }
        }
    }

    /// Reads an escape, from its backslash.
    fn escape(&mut self) -> Result<char, Stop> {
        let c = match self.byte(self.at + 1).ok_or(Stop::End)? {
            b @ (b'"' | b'\\' | b'/') => char::from(b),
            b'b' => '\u{8}',
            b'f' => '\u{c}',
            b'n' => '\n',
            b'r' => '\r',
            b't' => '\t',
            b'u' => return self.code_unit(),
            _ => return Err(Stop::At(self.at + 1)),
        };
        self.at += 2;
        Ok(c)
    }

    /// Reads `\uXXXX`, and the one after it when the two are a pair. Half a
    /// pair is U+FFFD.
    fn code_unit(&mut self) -> Result<char, Stop> {
        let first = loop {
            let seen = self.source.len().min(self.window).min(self.at + 6);
            let digits = &self.source.as_bytes()[self.at + 2..seen];
            if !digits.iter().all(u8::is_ascii_hexdigit) {
                return Err(Stop::At(seen - 1));
            }
            match code_unit_at(self.source, self.at) {
                Some(unit) if digits.len() == 4 => break unit,
                _ if self.widen() => {}
                _ => return Err(Stop::End),
            }
        };
        self.at += 6;
        let second = code_unit_at(self.source, self.at);
        let units = [first, second.unwrap_or_default()];
        match char::decode_utf16(units).next() {
            Some(Ok(c)) => {
                self.at += if c.len_utf16() == 2 { 6 } else { 0 };
                Ok(c)
            }
            _ => Ok(char::REPLACEMENT_CHARACTER),
        }
    }
}

/// The number `\uXXXX` at `at` has, when that is what stands there.
fn code_unit_at(source: &str, at: usize) -> Option<u16> {
    let digits = source.get(at..at + 6)?.strip_prefix("\\u")?;
    let hex = digits.bytes().all(|b| b.is_ascii_hexdigit());
    u16::from_str_radix(digits, 16).ok().filter(|_| hex)
}

/// How a `Json` is written.
pub(crate) struct Style {
    comma: &'static str,
    colon: &'static str,
    string: fn(&mut String, &str),
    int: fn(&Int) -> String,
    /// Whether an object's entries are in the order of their keys, and not
    /// the Map's.
    sorted: bool,
}

/// `Json.encode`: no whitespace.
const ENCODE: Style = Style {
    comma: ",",
    colon: ":",
    string: write_string,
    int: Int::to_string,
    sorted: false,
};

/// `Dynamic.inspect`.
pub(crate) const INSPECT: Style = Style {
    comma: ", ",
    colon: ": ",
    string: |out, s| out.push_str(&quote(s.as_bytes())),
    int: |n| match n.as_i64() {
        Some(n) => n.to_string(),
        None => BIG_INT.to_owned(),
    },
    sorted: true,
};

/// What Go calls an Int past 64 bits in a Dynamic: the type that holds it.
pub(crate) const BIG_INT: &str = "<*big.Int>";

/// What is still to be written, the next of it last.
enum Rest<'a> {
    Value(&'a Value),
    Text(&'static str),
    /// The items of an array, and whether one has been written.
    Items(&'a List, bool),
    /// An object's entries, and whether one has been written.
    Entries(std::vec::IntoIter<(&'a Value, &'a Value)>, bool),
}

pub(crate) fn encode(value: &Value) -> Result<String, Halt> {
    write(value, &ENCODE)
}

pub(crate) fn write(value: &Value, style: &Style) -> Result<String, Halt> {
    let mut out = String::new();
    let mut rest = vec![Rest::Value(value)];
    while let Some(next) = rest.pop() {
        match next {
            Rest::Text(text) => out.push_str(text),
            Rest::Items(items, more) => {
                if let (Some(first), Some(tail)) = (items.first(), items.rest()) {
                    out.push_str(if more { style.comma } else { "" });
                    rest.push(Rest::Items(tail, true));
                    rest.push(Rest::Value(first));
                }
            }
            Rest::Entries(mut entries, more) => {
                if let Some((key, value)) = entries.next() {
                    let key = key.as_str().ok_or_else(|| no_json(key))?;
                    out.push_str(if more { style.comma } else { "" });
                    (style.string)(&mut out, key);
                    out.push_str(style.colon);
                    rest.push(Rest::Entries(entries, true));
                    rest.push(Rest::Value(value));
                }
            }
            Rest::Value(value) => {
                let variant = value.as_variant().filter(|r| *r.desc().name == *JSON);
                match variant.ok_or_else(|| no_json(value))?.payload() {
                    None => out.push_str("null"),
                    Some(Value::String(s)) => (style.string)(&mut out, s),
                    Some(Value::Int(n)) => out.push_str(&(style.int)(n)),
                    Some(Value::Float(x)) => out.push_str(&float::format_general(*x)),
                    Some(Value::Bool(b)) => out.push_str(if *b { "true" } else { "false" }),
                    Some(Value::List(items)) => {
                        out.push('[');
                        rest.push(Rest::Text("]"));
                        rest.push(Rest::Items(items, false));
                    }
                    Some(Value::Map(entries)) => {
                        out.push('{');
                        rest.push(Rest::Text("}"));
                        let entries = match style.sorted {
                            true => sorted(entries),
                            false => entries.iter().collect(),
                        };
                        rest.push(Rest::Entries(entries.into_iter(), false));
                    }
                    Some(other) => return Err(no_json(other)),
                }
            }
        }
    }
    Ok(out)
}

/// An object's entries in the order of their keys.
pub(crate) fn sorted(entries: &Map) -> Vec<(&Value, &Value)> {
    let mut entries: Vec<_> = entries.iter().collect();
    entries.sort_by_key(|(key, _)| key.as_str().map(|key| &**key));
    entries
}

fn no_json(value: &Value) -> Halt {
    Halt::malformed(format!("a Json that holds a {}", value.kind()))
}

/// Writes a string with Go's escapes: those JSON needs, and those that keep
/// the text whole inside HTML and JavaScript.
fn write_string(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\0'..='\u{1f}' | '<' | '>' | '&' | '\u{2028}' | '\u{2029}' => {
                out.push_str(&format!("\\u{:04x}", u32::from(c)));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    fn error(source: &str) -> Option<(String, usize)> {
        let decoded = decode(source).unwrap().0;
        decoded.err().map(|e| (e.message, e.offset))
    }

    #[test]
    fn a_value_nests_to_gos_limit_without_the_stack() {
        for (open, close) in [("[", "]"), (r#"{"a":"#, "}")] {
            let nested = |n| format!("{}1{}", open.repeat(n), close.repeat(n));
            let text = nested(MAX_DEPTH);
            let value = decode(&text).unwrap().0;
            let value = value.unwrap_or_else(|e| panic!("{}", e.message));
            assert_eq!(encode(&value), Ok(text));
            let at = MAX_DEPTH * open.len();
            let char = quote_char(open.chars().next().unwrap());
            let want = (format!("unexpected character {char}"), at);
            assert_eq!(error(&nested(MAX_DEPTH + 1)), Some(want));
        }
    }

    #[test]
    fn an_error_is_where_go_puts_it() {
        let cases = [
            ("", "unexpected end of input: expected a JSON value", 0),
            ("[1,", "unexpected end of input: incomplete JSON value", 3),
            ("{1}", "unexpected character '1'", 1),
            ("[é]", "unexpected byte 0xa9", 2),
            (r#""\q""#, "unexpected character 'q'", 2),
            (r#""\u12x4""#, "unexpected character '4'", 6),
            ("1 2", "trailing content after JSON value", 2),
            ("[1e999]", "number out of range: 1e999", 0),
        ];
        for (source, message, offset) in cases {
            assert_eq!(error(source), Some((message.into(), offset)), "{source}");
        }
        assert_eq!(error("1 ]"), None);
    }
}
