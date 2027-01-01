//! A reader of JSON, for the cases. Strings are borrowed from the text.

use std::borrow::Cow;

#[derive(Debug)]
pub enum Json<'a> {
    Null,
    Bool(bool),
    Num(&'a str),
    Str(Cow<'a, str>),
    List(Vec<Json<'a>>),
    Map(Vec<(&'a str, Json<'a>)>),
}

static NULL: Json<'static> = Json::Null;

impl<'a> Json<'a> {
    /// A field, or null when there is none.
    pub fn get<'b>(&'b self, name: &str) -> &'b Json<'a> {
        match self {
            Json::Map(fields) => {
                let found = fields.iter().find(|(n, _)| *n == name);
                found.map_or(&NULL, |(_, v)| v)
            }
            _ => &NULL,
        }
    }

    pub fn has(&self, name: &str) -> bool {
        !self.get(name).is_null()
    }

    pub fn str(&self) -> &str {
        match self {
            Json::Str(s) => s,
            _ => "",
        }
    }

    pub fn text(&self, name: &str) -> &str {
        self.get(name).str()
    }

    pub fn int(&self, name: &str) -> i64 {
        match self.get(name) {
            Json::Num(n) => n.parse().unwrap_or(0),
            _ => 0,
        }
    }

    pub fn flag(&self, name: &str) -> bool {
        matches!(self.get(name), Json::Bool(true))
    }

    pub fn list(&self, name: &str) -> &[Json<'a>] {
        self.get(name).items()
    }

    pub fn items(&self) -> &[Json<'a>] {
        match self {
            Json::List(items) => items,
            _ => &[],
        }
    }

    pub fn fields(&self) -> &[(&'a str, Json<'a>)] {
        match self {
            Json::Map(fields) => fields,
            _ => &[],
        }
    }

    pub fn is_null(&self) -> bool {
        matches!(self, Json::Null)
    }

    /// The type of a syntax node, or "".
    pub fn node(&self) -> &str {
        self.text("node")
    }
}

/// Reads one value. The export is this repository's own, so what is wrong
/// with it is a message and no more.
pub fn parse(text: &str) -> Result<Json<'_>, String> {
    let mut p = Parser { text, at: 0 };
    let value = p.value()?;
    p.space();
    match p.at == text.len() {
        true => Ok(value),
        false => Err(format!("text after the value at byte {}", p.at)),
    }
}

struct Parser<'a> {
    text: &'a str,
    at: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> u8 {
        self.text.as_bytes().get(self.at).copied().unwrap_or(0)
    }

    fn space(&mut self) {
        while matches!(self.peek(), b' ' | b'\n' | b'\t' | b'\r') {
            self.at += 1;
        }
    }

    fn word(&mut self, word: &str, value: Json<'a>) -> Result<Json<'a>, String> {
        match self.text[self.at..].starts_with(word) {
            true => {
                self.at += word.len();
                Ok(value)
            }
            false => Err(format!("no value at byte {}", self.at)),
        }
    }

    fn value(&mut self) -> Result<Json<'a>, String> {
        self.space();
        match self.peek() {
            b'n' => self.word("null", Json::Null),
            b't' => self.word("true", Json::Bool(true)),
            b'f' => self.word("false", Json::Bool(false)),
            b'"' => Ok(Json::Str(self.string()?)),
            b'[' => {
                let mut items = Vec::new();
                self.sequence(b']', |p| {
                    items.push(p.value()?);
                    Ok(())
                })?;
                Ok(Json::List(items))
            }
            b'{' => {
                let mut fields = Vec::new();
                self.sequence(b'}', |p| {
                    p.space();
                    let Cow::Borrowed(name) = p.string()? else {
                        return Err(format!("an escape in a field's name before byte {}", p.at));
                    };
                    p.space();
                    if p.peek() != b':' {
                        return Err(format!("no `:` at byte {}", p.at));
                    }
                    p.at += 1;
                    fields.push((name, p.value()?));
                    Ok(())
                })?;
                Ok(Json::Map(fields))
            }
            _ => {
                let from = self.at;
                while matches!(self.peek(), b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E') {
                    self.at += 1;
                }
                match from == self.at {
                    true => Err(format!("no value at byte {from}")),
                    false => Ok(Json::Num(&self.text[from..self.at])),
                }
            }
        }
    }

    fn sequence(
        &mut self,
        close: u8,
        mut item: impl FnMut(&mut Self) -> Result<(), String>,
    ) -> Result<(), String> {
        self.at += 1;
        self.space();
        if self.peek() == close {
            self.at += 1;
            return Ok(());
        }
        loop {
            item(self)?;
            self.space();
            let c = self.peek();
            self.at += 1;
            if c == close {
                return Ok(());
            }
            if c != b',' {
                return Err(format!("no `,` at byte {}", self.at - 1));
            }
        }
    }

    fn string(&mut self) -> Result<Cow<'a, str>, String> {
        if self.peek() != b'"' {
            return Err(format!("no string at byte {}", self.at));
        }
        self.at += 1;
        let from = self.at;
        let mut out = String::new();
        let mut plain = from;
        loop {
            match self.text.as_bytes().get(self.at) {
                None => return Err(format!("a string from byte {from} with no end")),
                Some(b'"') => {
                    let rest = &self.text[plain..self.at];
                    self.at += 1;
                    return Ok(match out.is_empty() && plain == from {
                        true => Cow::Borrowed(rest),
                        false => Cow::Owned(out + rest),
                    });
                }
                Some(b'\\') => {
                    out.push_str(&self.text[plain..self.at]);
                    self.at += 1;
                    out.push(self.escape()?);
                    plain = self.at;
                }
                Some(_) => self.at += 1,
            }
        }
    }

    fn escape(&mut self) -> Result<char, String> {
        let c = self.peek();
        self.at += 1;
        Ok(match c {
            b'n' => '\n',
            b't' => '\t',
            b'r' => '\r',
            b'b' => '\u{8}',
            b'f' => '\u{c}',
            b'u' => {
                let high = self.hex()?;
                let code = match high {
                    0xD800..=0xDBFF if self.text[self.at..].starts_with("\\u") => {
                        self.at += 2;
                        let low = self.hex()?;
                        0x10000 + ((high - 0xD800) << 10) + (low.wrapping_sub(0xDC00) & 0x3FF)
                    }
                    _ => high,
                };
                char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER)
            }
            c => c as char,
        })
    }

    fn hex(&mut self) -> Result<u32, String> {
        let digits = self.text.get(self.at..self.at + 4);
        self.at += 4;
        digits
            .and_then(|d| u32::from_str_radix(d, 16).ok())
            .ok_or_else(|| format!("no four digits before byte {}", self.at))
    }
}
