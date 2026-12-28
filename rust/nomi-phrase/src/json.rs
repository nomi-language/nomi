//! The JSON that the compiler writes tables in and catalogs are encoded in.

use crate::message::is_number;

/// How many arrays and objects may stand inside each other. A table has
/// three.
const MAX_DEPTH: usize = 64;

/// A JSON value.
#[derive(Debug, PartialEq)]
pub(crate) enum Json {
    Null,
    Bool(bool),
    Int(i64),
    /// A number that is no whole one, or too large for one. No table has one.
    Real,
    Text(String),
    List(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    pub fn read(text: &str) -> Option<Json> {
        let mut reader = Reader { rest: text };
        let value = reader.value(MAX_DEPTH)?;
        reader.space();
        reader.rest.is_empty().then_some(value)
    }

    /// The field `name` of an object, `Null` when it has none. `None` is for
    /// a value that is no object.
    pub fn field(&self, name: &str) -> Option<&Json> {
        let fields = match self {
            Json::Null => &[][..],
            Json::Object(fields) => fields,
            _ => return None,
        };
        let found = fields.iter().rev().find(|(key, _)| key == name);
        Some(found.map_or(&Json::Null, |(_, value)| value))
    }

    // Each of these reads `Null`, and so a field that is left out, as the
    // empty value.

    pub fn text(&self) -> Option<String> {
        match self {
            Json::Null => Some(String::new()),
            Json::Text(text) => Some(text.clone()),
            _ => None,
        }
    }

    pub fn int(&self) -> Option<i64> {
        match self {
            Json::Null => Some(0),
            Json::Int(n) => Some(*n),
            _ => None,
        }
    }

    pub fn flag(&self) -> Option<bool> {
        match self {
            Json::Null => Some(false),
            Json::Bool(flag) => Some(*flag),
            _ => None,
        }
    }

    pub fn list<T>(&self, item: impl Fn(&Json) -> Option<T>) -> Option<Vec<T>> {
        match self {
            Json::Null => Some(Vec::new()),
            Json::List(items) => items.iter().map(item).collect(),
            _ => None,
        }
    }

    /// An object of any keys, whose values `value` reads.
    pub fn map<T, M: FromIterator<(String, T)>>(
        &self,
        value: impl Fn(&Json) -> Option<T>,
    ) -> Option<M> {
        match self {
            Json::Null => Some(M::from_iter([])),
            Json::Object(fields) => {
                let read = |(key, of): &(String, Json)| Some((key.clone(), value(of)?));
                fields.iter().map(read).collect()
            }
            _ => None,
        }
    }
}

struct Reader<'a> {
    rest: &'a str,
}

impl Reader<'_> {
    fn space(&mut self) {
        self.rest = self.rest.trim_start_matches([' ', '\t', '\n', '\r']);
    }

    fn eat(&mut self, prefix: &str) -> bool {
        let after = self.rest.strip_prefix(prefix);
        self.rest = after.unwrap_or(self.rest);
        after.is_some()
    }

    fn value(&mut self, depth: usize) -> Option<Json> {
        self.space();
        if self.rest.starts_with('"') {
            return self.string().map(Json::Text);
        }
        if self.eat("[") {
            return self
                .items("]", depth, |r, depth| r.value(depth))
                .map(Json::List);
        }
        if self.eat("{") {
            let field = |r: &mut Self, depth| {
                r.space();
                let key = r.string()?;
                r.space();
                r.eat(":").then_some(())?;
                Some((key, r.value(depth)?))
            };
            return self.items("}", depth, field).map(Json::Object);
        }
        for (word, value) in [
            ("null", Json::Null),
            ("true", Json::Bool(true)),
            ("false", Json::Bool(false)),
        ] {
            if self.eat(word) {
                return Some(value);
            }
        }
        let other = |c: char| !matches!(c, '-' | '+' | '.' | 'e' | 'E' | '0'..='9');
        let end = self.rest.find(other).unwrap_or(self.rest.len());
        let (number, rest) = self.rest.split_at(end);
        self.rest = rest;
        // JSON's numbers are written as MessageFormat 2's are.
        is_number(number).then(|| number.parse().map_or(Json::Real, Json::Int))
    }

    fn items<T>(
        &mut self,
        end: &str,
        depth: usize,
        item: impl Fn(&mut Self, usize) -> Option<T>,
    ) -> Option<Vec<T>> {
        let depth = depth.checked_sub(1)?;
        let mut out = Vec::new();
        self.space();
        if self.eat(end) {
            return Some(out);
        }
        loop {
            out.push(item(self, depth)?);
            self.space();
            if self.eat(end) {
                return Some(out);
            }
            self.eat(",").then_some(())?;
        }
    }

    fn string(&mut self) -> Option<String> {
        self.eat("\"").then_some(())?;
        let mut out = String::new();
        loop {
            let end = self
                .rest
                .find(|c: char| matches!(c, '"' | '\\' | '\0'..='\x1f'))?;
            out.push_str(&self.rest[..end]);
            self.rest = &self.rest[end..];
            if self.eat("\"") {
                return Some(out);
            }
            self.eat("\\").then_some(())?;
            let mut chars = self.rest.chars();
            let escape = chars.next()?;
            self.rest = chars.as_str();
            out.push(match escape {
                '"' | '\\' | '/' => escape,
                'b' => '\u{8}',
                'f' => '\u{c}',
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                'u' => self.code_unit()?,
                _ => return None,
            });
        }
    }

    /// The character of a `\u` escape and, for the first half of a pair, of
    /// the escape after it. A half alone is U+FFFD.
    fn code_unit(&mut self) -> Option<char> {
        let first = self.hex()?;
        if let Some(c) = char::from_u32(first) {
            return Some(c);
        }
        let after = self.rest;
        if first < 0xdc00 && self.eat("\\u") {
            let second = self.hex()?;
            if (0xdc00..0xe000).contains(&second) {
                return char::from_u32(0x10000 + ((first - 0xd800) << 10) + (second - 0xdc00));
            }
            self.rest = after;
        }
        Some(char::REPLACEMENT_CHARACTER)
    }

    fn hex(&mut self) -> Option<u32> {
        let digits = self.rest.get(..4)?;
        let all = digits.bytes().all(|b| b.is_ascii_hexdigit());
        self.rest = &self.rest[4..];
        u32::from_str_radix(digits, 16).ok().filter(|_| all)
    }
}

/// Writes a string as Go's `encoding/json` does, which escapes what HTML
/// reads as markup.
pub(crate) fn write_text(out: &mut String, text: &str) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\0'..='\x1f' | '<' | '>' | '&' | '\u{2028}' | '\u{2029}' => {
                out.push_str(&format!("\\u{:04x}", u32::from(c)));
            }
            _ => out.push(c),
        }
    }
    out.push('"');
}

/// Writes an object whose keys are in order.
pub(crate) fn write_map<'a, T: 'a>(
    out: &mut String,
    fields: impl IntoIterator<Item = (&'a String, &'a T)>,
    value: impl Fn(&mut String, &T),
) {
    out.push('{');
    for (i, (key, of)) in fields.into_iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        write_text(out, key);
        out.push(':');
        value(out, of);
    }
    out.push('}');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_reads_as_what_it_holds() {
        let json = Json::read(r#" {"a": [1, -2.5, null], "b": "\u00e9\ud83d\ude00\ud83d"} "#);
        let json = json.expect("JSON");
        let list = Json::List(vec![Json::Int(1), Json::Real, Json::Null]);
        assert_eq!(json.field("a"), Some(&list));
        let text = json.field("b").and_then(Json::text);
        assert_eq!(text.as_deref(), Some("é😀\u{fffd}"));
        for wrong in ["", "{", "[1,]", "{\"a\"}", "01", "\"\n\"", "1 2", "nul"] {
            assert_eq!(Json::read(wrong), None, "{wrong}");
        }
        assert_eq!(Json::read(&"[".repeat(100_000)), None);
    }
}
