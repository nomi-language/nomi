//! A TOML document's values, with the text of what is wrong with one.

use std::collections::BTreeMap;

use nomi_rt::Halt;
use nomi_text::quote::quote;

use super::lex::{Kind, Lexer, Token, Wrong};
use crate::layout;

/// A value. Those that hold others are numbers of the document's, so that one
/// nested however deep is read, copied and dropped without recursion.
pub(super) enum Item {
    /// Its kind, and its text.
    Scalar(&'static str, String),
    /// A moment whose offset std's `calendar` cannot hold, as text.
    FarOffset(String),
    Array(usize),
    /// The tables of `[[a]]` headers, of which there is at least one.
    Tables(usize),
    Table(usize),
}

/// What made a table, which says what may still add to it.
#[derive(Clone, Copy, PartialEq)]
enum Made {
    /// A header of a table in it. A header of its own may come, and a dotted
    /// key may go through it.
    Within,
    /// A dotted key. Another may go through it, and a header of a table in it
    /// may come.
    Dotted,
    /// Its own header. A header of a table in it may come.
    Header,
    /// `{...}`, which is all of it.
    Inline,
}

/// A table's entries, each with how many came before it.
pub(super) struct Table {
    made: Made,
    entries: BTreeMap<String, (usize, Item)>,
}

impl Table {
    fn get(&self, name: &str) -> Option<&Item> {
        self.entries.get(name).map(|(_, item)| item)
    }

    /// Adds an entry, whose name is not there yet.
    fn insert(&mut self, name: String, item: Item) {
        let at = self.entries.len();
        self.entries.insert(name, (at, item));
    }

    /// The entries in the order that the document first names them.
    pub(super) fn entries(&self) -> Vec<(&String, &Item)> {
        let mut entries: Vec<_> = self.entries.iter().collect();
        entries.sort_by_key(|(_, (at, _))| *at);
        let entries = entries.into_iter();
        entries.map(|(name, (_, item))| (name, item)).collect()
    }
}

/// A document's values. The document itself is table 0.
pub(super) struct Document {
    pub(super) tables: Vec<Table>,
    pub(super) arrays: Vec<Vec<Item>>,
}

impl Document {
    fn new_table(&mut self, made: Made) -> usize {
        let entries = BTreeMap::new();
        self.tables.push(Table { made, entries });
        self.tables.len() - 1
    }

    fn new_array(&mut self, items: Vec<Item>) -> usize {
        self.arrays.push(items);
        self.arrays.len() - 1
    }
}

type Key = Vec<String>;

/// The furthest an offset of std's `calendar` is from UTC, in seconds.
const FURTHEST: i64 = 18 * 60 * 60;

pub(super) fn parse(text: &str) -> Result<Document, Wrong> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut octets = text.bytes().take(6);
    if let Some(at) = octets.position(|b| b == 0) {
        let why =
            "files cannot contain NULL bytes; probably using UTF-16; TOML files must be UTF-8";
        return Err(Wrong::At(at, why.into()));
    }
    let mut document = Document {
        tables: Vec::new(),
        arrays: Vec::new(),
    };
    let mut parser = Parser {
        lexer: Lexer::new(text),
        table: document.new_table(Made::Header),
        document,
        path: Key::new(),
        key_start: 0,
        entries: Vec::new(),
    };
    while parser.item()? {}
    Ok(parser.document)
}

/// A key as TOML writes it.
fn written(key: &[String]) -> String {
    let parts: Vec<_> = key.iter().map(|part| written_part(part)).collect();
    parts.join(".")
}

pub(super) fn written_part(part: &str) -> String {
    let bare = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-');
    if !part.is_empty() && part.bytes().all(bare) {
        return part.into();
    }
    let mut out = String::from("\"");
    for c in part.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            _ if c.is_ascii_control() => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

struct Parser<'a> {
    lexer: Lexer<'a>,
    document: Document,
    /// The table of the last header.
    table: usize,
    /// The key that is being read, from the top of the document: that of the
    /// last header, and of each entry whose value it is in.
    path: Key,
    /// Where the last key began.
    key_start: usize,
    /// The entries whose values are being read, each in the value of the one
    /// before it.
    entries: Vec<Entry>,
}

/// An entry that waits for its value.
struct Entry {
    table: usize,
    name: String,
    /// How much of `Parser::path` is above its key.
    above: usize,
}

/// An array or an inline table that is being read.
enum Open {
    Array(Vec<Item>),
    Inline(usize),
}

/// What is next in what is being read.
enum Next<'a> {
    /// A value begins with this.
    Value(Token<'a>),
    Ended(Item),
}

impl<'a> Parser<'a> {
    /// Reads a header, an entry or a comment, unless the document ends.
    fn item(&mut self) -> Result<bool, Wrong> {
        match self.lexer.next()?.kind {
            Kind::End => return Ok(false),
            Kind::Comment => {
                self.lexer.next()?;
            }
            Kind::Table => {
                let key = self.read_key(Kind::TableEnd)?;
                self.open_table(key, false)?;
            }
            Kind::Tables => {
                let key = self.read_key(Kind::TablesEnd)?;
                self.open_table(key, true)?;
            }
            Kind::Key => {
                let first = self.open_entry(self.table)?;
                let value = self.value(first)?;
                self.set(value)?;
            }
            _ => return Err(misplaced()),
        }
        Ok(true)
    }

    fn read_key(&mut self, end: Kind) -> Result<Key, Wrong> {
        let mut token = self.lexer.next()?;
        self.key_start = token.start;
        let mut key = Key::new();
        while token.kind != end {
            key.push(match token.kind {
                Kind::Text | Kind::String => token.text.into(),
                Kind::Escaped => unescape(&token, token.text)?,
                _ => return Err(misplaced()),
            });
            token = self.lexer.next()?;
        }
        Ok(key)
    }

    /// Reads the key of an entry of `table`, and answers what its value begins
    /// with.
    fn open_entry(&mut self, mut table: usize) -> Result<Token<'a>, Wrong> {
        let above = self.path.len();
        let mut key = self.read_key(Kind::KeyEnd)?;
        let name = key.pop().ok_or_else(misplaced)?;
        for part in key {
            table = self.step(table, part, Made::Dotted)?;
        }
        self.path.push(name.clone());
        if self.document.tables[table].get(&name).is_some() {
            return Err(self.defined());
        }
        self.entries.push(Entry { table, name, above });
        self.lexer.next()
    }

    /// Gives the innermost entry its value.
    fn set(&mut self, value: Item) -> Result<(), Wrong> {
        let entry = self.entries.pop().ok_or_else(misplaced)?;
        self.document.tables[entry.table].insert(entry.name, value);
        self.path.truncate(entry.above);
        Ok(())
    }

    /// The value that begins with `token`.
    fn value(&mut self, mut token: Token<'a>) -> Result<Item, Wrong> {
        let mut open = Vec::new();
        loop {
            let mut ended = match token.kind {
                Kind::Array => {
                    open.push(Open::Array(Vec::new()));
                    None
                }
                Kind::Inline => {
                    open.push(Open::Inline(self.document.new_table(Made::Inline)));
                    None
                }
                _ => Some(scalar(&token)?),
            };
            token = loop {
                match (ended.take(), open.last_mut()) {
                    (Some(value), None) => return Ok(value),
                    (Some(value), Some(Open::Array(items))) => items.push(value),
                    (Some(value), Some(Open::Inline(_))) => self.set(value)?,
                    (None, _) => {}
                }
                let next = match open.last_mut() {
                    Some(Open::Array(items)) => self.next_item(items)?,
                    Some(Open::Inline(table)) => self.next_entry(*table)?,
                    None => return Err(misplaced()),
                };
                match next {
                    Next::Value(token) => break token,
                    Next::Ended(value) => ended = Some(value),
                }
                open.pop();
            };
        }
    }

    fn next_item(&mut self, items: &mut Vec<Item>) -> Result<Next<'a>, Wrong> {
        loop {
            let token = self.lexer.next()?;
            match token.kind {
                Kind::Comment => {
                    self.lexer.next()?;
                }
                Kind::ArrayEnd => {
                    let array = self.document.new_array(std::mem::take(items));
                    return Ok(Next::Ended(Item::Array(array)));
                }
                _ => return Ok(Next::Value(token)),
            }
        }
    }

    fn next_entry(&mut self, table: usize) -> Result<Next<'a>, Wrong> {
        loop {
            match self.lexer.next()?.kind {
                Kind::Comment => {
                    self.lexer.next()?;
                }
                Kind::InlineEnd => return Ok(Next::Ended(Item::Table(table))),
                Kind::Key => return self.open_entry(table).map(Next::Value),
                _ => return Err(misplaced()),
            }
        }
    }

    /// The table `part` of `table`, for a key that goes on in it: a dotted one,
    /// or a header's ([`Made::Within`]). One that is missing is made.
    fn step(&mut self, table: usize, part: String, by: Made) -> Result<usize, Wrong> {
        self.path.push(part.clone());
        let arrays = &self.document.arrays;
        let found = match self.document.tables[table].get(&part) {
            None => {
                let inner = self.document.new_table(by);
                self.document.tables[table].insert(part, Item::Table(inner));
                return Ok(inner);
            }
            Some(Item::Tables(tables)) => arrays[*tables].last(),
            found => found,
        };
        let Some(&Item::Table(inner)) = found else {
            return Err(self.defined());
        };
        let made = &mut self.document.tables[inner].made;
        match (*made, by) {
            (Made::Inline, _) | (Made::Header, Made::Dotted) => return Err(self.defined()),
            (Made::Within, _) => *made = by,
            (Made::Dotted | Made::Header, _) => {}
        }
        Ok(inner)
    }

    /// Has the entries that follow go in the table of a header, which is the
    /// last of an array of them when there are `many`.
    fn open_table(&mut self, mut key: Key, many: bool) -> Result<(), Wrong> {
        let last = key.pop().ok_or_else(misplaced)?;
        self.path.clear();
        let mut table = 0;
        for part in key {
            table = self.step(table, part, Made::Within)?;
        }
        self.path.push(last.clone());
        let document = &mut self.document;
        self.table = match (document.tables[table].get(&last), many) {
            (None, _) => {
                let new = document.new_table(Made::Header);
                let item = match many {
                    true => Item::Tables(document.new_array(vec![Item::Table(new)])),
                    false => Item::Table(new),
                };
                document.tables[table].insert(last, item);
                new
            }
            (Some(&Item::Tables(tables)), true) => {
                let new = document.new_table(Made::Header);
                document.arrays[tables].push(Item::Table(new));
                new
            }
            (Some(&Item::Table(inner)), false) if document.tables[inner].made == Made::Within => {
                document.tables[inner].made = Made::Header;
                inner
            }
            _ => return Err(self.defined()),
        };
        Ok(())
    }

    /// The mistake of a key that goes on in `Parser::path`, or stands for it,
    /// where what is there already cannot be added to.
    fn defined(&self) -> Wrong {
        let key = written(&self.path);
        let why = format!("Key '{key}' has already been defined.");
        Wrong::At(self.key_start, why)
    }
}

/// The lexer answers tokens only in the order the parser takes them.
fn misplaced() -> Wrong {
    Wrong::Halt(Halt::malformed("a TOML token out of its place"))
}

fn scalar(token: &Token) -> Result<Item, Wrong> {
    let (kind, text) = match token.kind {
        Kind::String => ("string", token.text.into()),
        Kind::Escaped => ("string", unescape(token, token.text)?),
        Kind::Lines => {
            let text = join_lines(without_first_newline(token.text));
            ("string", unescape(token, &text)?)
        }
        Kind::RawLines => ("string", without_first_newline(token.text).into()),
        Kind::Bool => ("bool", token.text.into()),
        Kind::Integer => ("int", integer(token)?),
        Kind::Float => ("float", float_text(token)?),
        Kind::Datetime => return datetime(token),
        _ => return Err(misplaced()),
    };
    Ok(Item::Scalar(kind, text))
}

fn wrong(token: &Token, why: String) -> Wrong {
    Wrong::At(token.start, why)
}

fn integer(token: &Token) -> Result<String, Wrong> {
    let refused = |why| {
        let text = quote(token.text.as_bytes());
        wrong(token, format!("Invalid integer {text}: {why}"))
    };
    if !underscores_fit(token.text) {
        return Err(refused("underscores must be surrounded by digits"));
    }
    if has_leading_zero(token.text) {
        return Err(refused("cannot have leading zeroes"));
    }
    let text = token.text.replace('_', "");
    let read = match text.as_bytes() {
        [b'0', b'b', ..] => i64::from_str_radix(&text[2..], 2),
        [b'0', b'o', ..] => i64::from_str_radix(&text[2..], 8),
        [b'0', b'x', ..] => i64::from_str_radix(&text[2..], 16),
        _ => text.parse(),
    };
    let n = read.map_err(|_| out_of_range(token, "int64"))?;
    Ok(n.to_string())
}

fn float_text(token: &Token) -> Result<String, Wrong> {
    let text = quote(token.text.as_bytes());
    let refused = |why| wrong(token, format!("Invalid float {text}: {why}"));
    let parts = token.text.split(['.', 'e', 'E']);
    let mut parts = parts.filter(|part| !part.is_empty()).peekable();
    let first = parts.peek().copied().unwrap_or_default();
    if !parts.all(underscores_fit) {
        return Err(refused("underscores must be surrounded by digits"));
    }
    if has_leading_zero(first) {
        return Err(refused("cannot have leading zeroes"));
    }
    let mut after_points = token.text.split('.').skip(1);
    if !after_points.all(|after| after.starts_with(|c: char| c.is_ascii_digit())) {
        return Err(refused("'.' must be followed by one or more digits"));
    }
    let digits = token.text.replace('_', "");
    let read: Result<f64, _> = digits.parse();
    let x = read.map_err(|_| wrong(token, format!("Invalid float value: {text}")))?;
    if x.is_infinite() && !digits.ends_with("inf") {
        return Err(out_of_range(token, "float64"));
    }
    Ok(super::float(x))
}

fn out_of_range(token: &Token, size: &str) -> Wrong {
    let text = token.text;
    wrong(token, format!("{text} is out of range for {size}"))
}

fn has_leading_zero(text: &str) -> bool {
    match text.as_bytes() {
        [b'0', b'b' | b'o' | b'x', ..] => false,
        [b'0', _, ..] | [b'-' | b'+', b'0', _, ..] => true,
        _ => false,
    }
}

/// Whether each `_` is between two digits, of any base.
fn underscores_fit(text: &str) -> bool {
    if matches!(text.trim_start_matches(['+', '-']), "nan" | "inf") {
        return true;
    }
    let mut digit = false;
    for b in text.bytes() {
        if b == b'_' && !digit {
            return false;
        }
        digit = b.is_ascii_hexdigit();
    }
    digit
}

/// The forms of a moment, and what each is a value of.
const MOMENTS: [(&str, &str); 7] = [
    ("2006-01-02T15:04:05.999999999Z07:00", "offset"),
    ("2006-01-02T15:04:05.999999999", "naive"),
    ("2006-01-02", "date"),
    ("15:04:05.999999999", "time"),
    ("2006-01-02T15:04Z07:00", "offset"),
    ("2006-01-02T15:04", "naive"),
    ("15:04", "time"),
];

fn datetime(token: &Token) -> Result<Item, Wrong> {
    let text = token.text.replace('z', "Z").replace([' ', 't'], "T");
    let mut read = MOMENTS.iter().filter_map(|&(form, kind)| {
        let read = layout::read(form, &text).ok()?;
        Some((form, kind, read))
    });
    let read = read.next().filter(|(form, ..)| !lacks_a_zero(&text, form));
    let Some((_, kind, read)) = read else {
        let why = format!("invalid datetime: {}", quote(text.as_bytes()));
        return Err(wrong(token, why));
    };
    let naive = read.naive;
    let text = match (kind, read.offset) {
        ("date", _) => naive.date.to_string(),
        ("time", _) => naive.time.to_string(),
        (_, None) => naive.to_string(),
        (_, Some(0)) => format!("{naive}Z"),
        (_, Some(offset)) => {
            let moment = naive.at(offset).to_string();
            if offset.abs() > FURTHEST {
                return Ok(Item::FarOffset(moment));
            }
            moment
        }
    };
    Ok(Item::Scalar(kind, text))
}

/// Whether a number has fewer digits than `form` does. A layout takes an hour
/// of one digit, and TOML has none.
fn lacks_a_zero(text: &str, form: &str) -> bool {
    let form = form.bytes().take_while(|b| !matches!(b, b'.' | b'Z'));
    let mut pairs = form.zip(text.bytes());
    pairs.any(|(form, b)| !form.is_ascii_digit() && form != b)
}

fn without_first_newline(text: &str) -> &str {
    let rest = text.strip_prefix('\n');
    rest.or_else(|| text.strip_prefix("\r\n")).unwrap_or(text)
}

/// `text` without each backslash that ends a line, the line end and the
/// whitespace after it.
fn join_lines(mut text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(found) = text[at..].find('\\') {
        at += found;
        let after = &text[at + 1..];
        if after.starts_with('\\') {
            at += 2;
            continue;
        }
        let rest = after.trim_start_matches([' ', '\t', '\r', '\n']);
        if after[..after.len() - rest.len()].contains('\n') {
            out.push_str(&text[..at]);
            text = rest;
            at = 0;
        } else {
            at += 1;
        }
    }
    out + text
}

/// `text`, which is of `token`, with what its escapes stand for.
fn unescape(token: &Token, text: &str) -> Result<String, Wrong> {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('\\') {
        out.push_str(before);
        let mut after = after.chars();
        let escape = after.next().ok_or_else(misplaced)?;
        rest = after.as_str();
        let digits = match escape {
            'x' => 2,
            'u' => 4,
            'U' => 8,
            _ => 0,
        };
        if digits > 0 {
            let (code, after) = rest.split_at_checked(digits).ok_or_else(misplaced)?;
            rest = after;
            let c = u32::from_str_radix(code, 16).ok().and_then(char::from_u32);
            out.push(c.ok_or_else(|| {
                wrong(
                    token,
                    format!("Escaped character '\\u{code}' is not valid UTF-8."),
                )
            })?);
            continue;
        }
        out.push(match escape {
            'b' => '\u{8}',
            't' => '\t',
            'n' => '\n',
            'f' => '\u{c}',
            'r' => '\r',
            'e' => '\u{1b}',
            '"' | '\\' => escape,
            ' ' | '\t' => return Err(wrong(token, format!("invalid escape: '\\{escape}'"))),
            _ => return Err(misplaced()),
        });
    }
    Ok(out + rest)
}
