//! A TOML document's values, with the text of what is wrong with one.

use std::collections::{BTreeMap, BTreeSet};

use nomi_rt::Halt;
use nomi_text::quote::quote;

use super::lex::{Kind, Lexer, Token, Wrong};
use crate::layout;

/// A value. Those that hold others are numbers of the document's, so that one
/// nested however deep is read, copied and dropped without recursion.
#[derive(Clone)]
pub(super) enum Item {
    /// Its kind, and its text.
    Scalar(&'static str, String),
    /// A moment whose offset std's `calendar` cannot hold, as text.
    FarOffset(String),
    Array(usize),
    /// The tables of `[[a]]` headers.
    Tables(usize),
    Table(usize),
}

/// A table's entries, each with how many came before it.
#[derive(Default)]
pub(super) struct Table(BTreeMap<String, (usize, Item)>);

impl Table {
    fn get(&self, name: &str) -> Option<&Item> {
        self.0.get(name).map(|(_, item)| item)
    }

    /// Sets an entry, which stays where it was when there is one.
    fn insert(&mut self, name: String, item: Item) {
        let end = self.0.len();
        let at = self.0.get(&name).map_or(end, |&(at, _)| at);
        self.0.insert(name, (at, item));
    }

    /// The entries in the order that the document first names them.
    pub(super) fn entries(&self) -> Vec<(&String, &Item)> {
        let mut entries: Vec<_> = self.0.iter().collect();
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
    let mut parser = Parser {
        lexer: Lexer::new(text),
        document: Document {
            tables: vec![Table::default()],
            arrays: Vec::new(),
        },
        context: Key::new(),
        key: String::new(),
        key_start: 0,
        array_keys: BTreeSet::new(),
        implicit: BTreeSet::new(),
    };
    while parser.item()? {}
    Ok(parser.document)
}

/// A key as TOML writes it.
pub(super) fn written<'k>(key: impl IntoIterator<Item = &'k String>) -> String {
    let parts: Vec<_> = key.into_iter().map(|part| written_part(part)).collect();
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
    /// The table entries are put in, and the key of the one being read.
    context: Key,
    key: String,
    /// Where the last key began.
    key_start: usize,
    /// The keys whose value is an array.
    array_keys: BTreeSet<String>,
    /// The tables no header or value has defined, which one still may.
    implicit: BTreeSet<String>,
}

/// An array or an inline table that is being read.
enum Open {
    Array(Vec<Item>),
    Inline(Inline),
}

struct Inline {
    /// Its table.
    table: usize,
    /// Its own key.
    context: Key,
    /// The key's parts before the last, for the entry being read.
    parents: Key,
    /// What `Parser::context` and `Parser::key` were around it.
    outer: (Key, String),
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
        let token = self.lexer.next()?;
        match token.kind {
            Kind::End => return Ok(false),
            Kind::Comment => {
                self.lexer.next()?;
            }
            Kind::Table | Kind::Tables => {
                let many = token.kind == Kind::Tables;
                let end = if many {
                    Kind::TablesEnd
                } else {
                    Kind::TableEnd
                };
                let key = self.read_key(end)?;
                self.open_table(key, many)?;
                self.set_kind(false);
            }
            Kind::Key => {
                let outer = self.context.clone();
                self.read_entry_key()?;
                let value = self.lexer.next()?;
                let value = self.value(value)?;
                let array = matches!(value, Item::Array(_));
                self.set(value)?;
                self.set_kind(array);
                self.context = outer;
                self.key.clear();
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

    /// Reads an entry's key, makes the tables its parts name, and answers the
    /// parts before the last.
    fn read_entry_key(&mut self) -> Result<Key, Wrong> {
        let mut key = self.read_key(Kind::KeyEnd)?;
        self.key = key.pop().ok_or_else(misplaced)?;
        for parent in &key {
            let mut table = self.context.clone();
            table.push(parent.clone());
            self.implicit.insert(written(&table));
            self.open_table(table, false)?;
        }
        Ok(key)
    }

    /// The value that begins with `token`.
    fn value(&mut self, mut token: Token<'a>) -> Result<Item, Wrong> {
        let mut open = Vec::new();
        loop {
            let mut ended = match token.kind {
                Kind::Array => {
                    self.set_kind(true);
                    open.push(Open::Array(Vec::new()));
                    None
                }
                Kind::Inline => {
                    let in_array = matches!(open.last(), Some(Open::Array(_)));
                    open.push(Open::Inline(self.open_inline(in_array)?));
                    None
                }
                _ => Some(scalar(&token)?),
            };
            token = loop {
                match (ended.take(), open.last_mut()) {
                    (Some(value), None) => return Ok(value),
                    (Some(value), Some(Open::Array(items))) => items.push(value),
                    (Some(value), Some(Open::Inline(inline))) => self.set_inline(inline, value)?,
                    (None, _) => {}
                }
                let next = match open.last_mut() {
                    Some(Open::Array(items)) => self.next_item(items)?,
                    Some(Open::Inline(inline)) => self.next_entry(inline)?,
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
                    self.document.arrays.push(std::mem::take(items));
                    return Ok(Next::Ended(Item::Array(self.document.arrays.len() - 1)));
                }
                _ => return Ok(Next::Value(token)),
            }
        }
    }

    fn open_inline(&mut self, in_array: bool) -> Result<Inline, Wrong> {
        let outer = (self.context.clone(), std::mem::take(&mut self.key));
        let mut context = self.context.clone();
        context.push(outer.1.clone());
        self.implicit.insert(written(&context));
        self.open_table(context.clone(), in_array)?;
        Ok(Inline {
            table: self.new_table(),
            context,
            parents: Key::new(),
            outer,
        })
    }

    fn next_entry(&mut self, inline: &mut Inline) -> Result<Next<'a>, Wrong> {
        loop {
            match self.lexer.next()?.kind {
                Kind::Comment => {
                    self.lexer.next()?;
                }
                Kind::InlineEnd => {
                    (self.context, self.key) = std::mem::take(&mut inline.outer);
                    return Ok(Next::Ended(Item::Table(inline.table)));
                }
                Kind::Key => {
                    inline.parents = self.read_entry_key()?;
                    return self.lexer.next().map(Next::Value);
                }
                _ => return Err(misplaced()),
            }
        }
    }

    /// Puts an entry's value in the document, where another entry with its key
    /// is found, and in the inline table.
    fn set_inline(&mut self, inline: &Inline, value: Item) -> Result<(), Wrong> {
        let array = matches!(value, Item::Array(_));
        self.set(value.clone())?;
        self.set_kind(array);
        let mut table = inline.table;
        for part in &inline.parents {
            table = match self.document.tables[table].get(part) {
                Some(&Item::Table(inner)) => inner,
                Some(_) => {
                    let key = quote(written(&self.context).as_bytes());
                    return Err(self.wrong_key(format!("{key} is not a table")));
                }
                None => {
                    let inner = self.new_table();
                    let entries = &mut self.document.tables[table];
                    entries.insert(part.clone(), Item::Table(inner));
                    inner
                }
            };
        }
        self.document.tables[table].insert(self.key.clone(), value);
        self.context.clone_from(&inline.context);
        Ok(())
    }

    fn new_table(&mut self) -> usize {
        self.document.tables.push(Table::default());
        self.document.tables.len() - 1
    }

    /// The table an item is, or the last of an array of them.
    fn table_of(&self, item: &Item) -> Option<usize> {
        match item {
            Item::Table(table) => Some(*table),
            Item::Tables(tables) => match self.document.arrays[*tables].last() {
                Some(Item::Table(table)) => Some(*table),
                _ => None,
            },
            _ => None,
        }
    }

    /// Puts entries in the table `key` names, which is new, and the last of
    /// an array of them when there are `many`.
    fn open_table(&mut self, mut key: Key, many: bool) -> Result<(), Wrong> {
        let last = key.pop().ok_or_else(misplaced)?;
        let mut table = 0;
        for (at, part) in key.iter().enumerate() {
            let inner = match self.document.tables[table].get(part) {
                Some(item) => self.table_of(item),
                None => {
                    self.implicit.insert(written(&key[..=at]));
                    let inner = self.new_table();
                    let entries = &mut self.document.tables[table];
                    entries.insert(part.clone(), Item::Table(inner));
                    Some(inner)
                }
            };
            table = inner.ok_or_else(|| {
                let key = written(&key[..=at]);
                self.wrong_key(format!("Key '{key}' was already created as a hash."))
            })?;
        }
        self.context = key;
        let new = Item::Table(self.new_table());
        if many {
            let tables = match self.document.tables[table].get(&last) {
                Some(&Item::Tables(tables)) => tables,
                Some(_) => {
                    let key = written(self.context.iter().chain([&last]));
                    let why = "was already created and cannot be used as an array.";
                    return Err(self.wrong_key(format!("Key '{key}' {why}")));
                }
                None => {
                    self.document.arrays.push(Vec::new());
                    let tables = self.document.arrays.len() - 1;
                    let entries = &mut self.document.tables[table];
                    entries.insert(last.clone(), Item::Tables(tables));
                    tables
                }
            };
            self.document.arrays[tables].push(new);
            self.context.push(last);
        } else {
            let key = std::mem::replace(&mut self.key, last);
            self.set(new)?;
            let last = std::mem::replace(&mut self.key, key);
            self.context.push(last);
        }
        Ok(())
    }

    /// Sets the entry `self.key` of the table `self.context`.
    fn set(&mut self, value: Item) -> Result<(), Wrong> {
        let defined = |key: String| format!("Key '{key}' has already been defined.");
        let mut table = 0;
        for (at, part) in self.context.iter().enumerate() {
            let item = self.document.tables[table].get(part);
            table = self.table_of(item.ok_or_else(misplaced)?).ok_or_else(|| {
                let key = written(&self.context[..=at]);
                self.wrong_key(defined(key))
            })?;
        }
        if self.document.tables[table].get(&self.key).is_some() {
            let key = written(self.context.iter().chain([&self.key]));
            if !self.implicit.remove(&key) {
                return Err(self.wrong_key(defined(key)));
            }
            if !self.array_keys.contains(&key) {
                return Ok(());
            }
        }
        self.document.tables[table].insert(self.key.clone(), value);
        Ok(())
    }

    /// Notes whether the entry being read is an array.
    fn set_kind(&mut self, array: bool) {
        let named = !self.key.is_empty() || self.context.is_empty();
        let key = named.then_some(&self.key);
        let key = written(self.context.iter().chain(key));
        if array {
            self.array_keys.insert(key);
        } else {
            self.array_keys.remove(&key);
        }
    }

    /// A mistake at the last key.
    fn wrong_key(&self, why: String) -> Wrong {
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
