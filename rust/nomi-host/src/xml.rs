//! std's `xml/host`: a document read as tokens, as Go's `encoding/xml` reads
//! them, with their namespaces found and their nesting checked
//! (internal/stdxml/xml.go).

use std::collections::{BTreeMap, BTreeSet};

use nomi_rt::Halt;
use nomi_text::quote;

use crate::class;
use crate::text::{column, utf8};
use crate::text_tables::{XML_NAME, XML_NAME_START};

const XML: &str = "http://www.w3.org/XML/1998/namespace";
const XMLNS: &str = "http://www.w3.org/2000/xmlns/";

/// A token's number, and its parts.
type Token = (i64, Vec<Vec<String>>);

const START: i64 = 1;
const END: i64 = 2;
const TEXT: i64 = 3;
const COMMENT: i64 = 4;
const INSTRUCTION: i64 = 5;
const DOCTYPE: i64 = 6;

/// A decoded document: each token's number and its parts, and why the reading
/// stopped as its kind, line and column, and in words.
type Decoded = (Vec<i64>, Vec<Vec<Vec<String>>>, Vec<i64>, String);

pub(crate) fn decode(data: &[u8], allow_doctype: bool) -> Result<Decoded, Halt> {
    let text = data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data);
    let mut tokens = Tokens {
        source: Source {
            text,
            at: 0,
            line: 1,
            line_start: 0,
            closing: None,
        },
        allow_doctype,
        open: Vec::new(),
        scopes: Vec::new(),
        seen_root: false,
    };
    let (mut kinds, mut parts) = (Vec::new(), Vec::new());
    let (stop, message) = loop {
        match tokens.next() {
            Ok(Some((kind, part))) => {
                kinds.push(kind);
                parts.push(part);
            }
            Ok(None) => break (vec![0; 3], String::new()),
            Err(Wrong::At(at, message)) => {
                let column = column(text, at.line, at.octet);
                break (vec![1, at.line as i64, column as i64], utf8(message)?);
            }
            Err(Wrong::Halt(halt)) => return Err(halt),
        }
    };
    Ok((kinds, parts, stop, message))
}

/// A line, and an octet of it, both from 1. Go puts what it reads again from
/// a line end at octet 0 of that line, and so does this.
#[derive(Clone, Copy)]
struct Place {
    line: usize,
    octet: usize,
}

/// Why there is no token.
enum Wrong {
    At(Place, Vec<u8>),
    Halt(Halt),
}

impl From<Halt> for Wrong {
    fn from(halt: Halt) -> Wrong {
        Wrong::Halt(halt)
    }
}

/// A name, whose prefix is empty when it has none.
#[derive(Clone, PartialEq)]
struct Name {
    prefix: String,
    local: String,
}

impl Name {
    fn written(&self) -> String {
        match &self.prefix[..] {
            "" => self.local.clone(),
            prefix => format!("{prefix}:{}", self.local),
        }
    }

    /// The prefix an attribute of this name declares, which is empty for the
    /// default namespace.
    fn declares(&self) -> Option<&str> {
        match (&self.prefix[..], &self.local[..]) {
            ("", "xmlns") => Some(""),
            ("xmlns", prefix) => Some(prefix),
            _ => None,
        }
    }
}

/// What the text says, before its nesting is checked.
enum Raw {
    Start(Name, Vec<(Name, String)>),
    End(Name),
    Text(String),
    Comment(Vec<u8>),
    Instruction(String, Vec<u8>),
    /// What is between `<!` and `>`.
    Directive(Vec<u8>),
}

struct Tokens<'a> {
    source: Source<'a>,
    allow_doctype: bool,
    open: Vec<Name>,
    /// The namespaces each open element declares, by prefix.
    scopes: Vec<BTreeMap<String, String>>,
    seen_root: bool,
}

impl Tokens<'_> {
    /// The next token, or nothing after the last.
    fn next(&mut self) -> Result<Option<Token>, Wrong> {
        loop {
            let place = self.source.place();
            let first = self.source.at == 0;
            let Some(raw) = self.source.token()? else {
                let why = match self.open.last() {
                    Some(name) => {
                        let name = name.written();
                        format!("unexpected end of input: <{name}> is not closed")
                    }
                    None if !self.seen_root => "the document has no root element".into(),
                    None => return Ok(None),
                };
                return Err(self.source.wrong(why));
            };
            let wrong = |why: String| Wrong::At(place, why.into());
            let (kind, part) = match raw {
                Raw::Start(name, attributes) => {
                    let parts = self.start(name, attributes).map_err(wrong)?;
                    return Ok(Some((START, parts)));
                }
                Raw::End(name) => {
                    let parts = self.end(name).map_err(wrong)?;
                    return Ok(Some((END, vec![parts])));
                }
                Raw::Text(text) if !self.open.is_empty() => (TEXT, vec![text]),
                Raw::Text(text) if text.bytes().all(is_space) => continue,
                Raw::Text(_) => return Err(wrong("text outside the root element".into())),
                Raw::Comment(text) => (COMMENT, vec![utf8(text)?]),
                Raw::Instruction(target, _) if target == "xml" && first => continue,
                Raw::Instruction(target, _) if target.eq_ignore_ascii_case("xml") => {
                    let why = "an XML declaration must be the first thing in the document";
                    return Err(wrong(why.into()));
                }
                Raw::Instruction(target, text) => (INSTRUCTION, vec![target, utf8(text)?]),
                Raw::Directive(text) => {
                    self.check_doctype(&text)
                        .map_err(|why| Wrong::At(place, why))?;
                    (DOCTYPE, vec![utf8(text)?])
                }
            };
            return Ok(Some((kind, vec![part])));
        }
    }

    fn check_doctype(&self, text: &[u8]) -> Result<(), Vec<u8>> {
        if !text.starts_with(b"DOCTYPE") {
            let word = text.split(|&b| is_space(b)).next().unwrap_or_default();
            return Err([b"a <!", word, b"> declaration outside a DOCTYPE"].concat());
        }
        if !self.allow_doctype {
            let why = "a DOCTYPE is refused: std/xml reads no DTD; allow_doctype skips it";
            return Err(why.into());
        }
        if self.seen_root {
            return Err("a DOCTYPE after the root element".into());
        }
        Ok(())
    }

    /// The parts of a start tag: its name, its attributes and the namespaces
    /// it declares.
    fn start(
        &mut self,
        name: Name,
        attributes: Vec<(Name, String)>,
    ) -> Result<Vec<Vec<String>>, String> {
        if self.seen_root && self.open.is_empty() {
            return Err(format!("a second root element <{}>", name.written()));
        }
        self.seen_root = true;
        let mut scope = BTreeMap::new();
        let mut declared = Vec::new();
        for (name, namespace) in &attributes {
            let Some(prefix) = name.declares() else {
                continue;
            };
            if scope.contains_key(prefix) {
                let name = name.written();
                return Err(format!("the namespace declaration {name} appears twice"));
            }
            check_declaration(prefix, name.prefix.is_empty(), namespace)?;
            scope.insert(prefix.to_owned(), namespace.clone());
            declared.extend([prefix.to_owned(), namespace.clone()]);
        }
        self.scopes.push(scope);
        self.open.push(name.clone());
        let name = self.parts(name)?;
        let mut parts = Vec::new();
        let mut seen = BTreeSet::new();
        for (name, value) in attributes {
            if name.declares().is_some() {
                continue;
            }
            let written = name.written();
            // The default namespace is none of an attribute's.
            let named = if name.prefix.is_empty() {
                [name.prefix, name.local, String::new()]
            } else {
                self.parts(name)?
            };
            if !seen.insert((named[2].clone(), named[1].clone())) {
                return Err(format!("the attribute {written} appears twice"));
            }
            parts.extend(named);
            parts.push(value);
        }
        Ok(vec![name.to_vec(), parts, declared])
    }

    fn end(&mut self, name: Name) -> Result<Vec<String>, String> {
        let closing = name.written();
        let Some(open) = self.open.last() else {
            return Err(format!("</{closing}> closes no element"));
        };
        if *open != name {
            return Err(format!("<{}> is closed by </{closing}>", open.written()));
        }
        let parts = self.parts(name)?;
        self.open.pop();
        self.scopes.pop();
        Ok(parts.to_vec())
    }

    /// A name's prefix, what is after it, and its namespace.
    fn parts(&self, name: Name) -> Result<[String; 3], String> {
        let mut scopes = self.scopes.iter().rev();
        let namespace = match &name.prefix[..] {
            "xml" => Some(XML),
            prefix => scopes.find_map(|scope| scope.get(prefix)).map(|s| &s[..]),
        };
        let namespace = match namespace {
            Some(namespace) => namespace.into(),
            None if name.prefix.is_empty() => String::new(),
            None => return Err(format!("the prefix {} is not declared", name.prefix)),
        };
        Ok([name.prefix, name.local, namespace])
    }
}

/// Whether `prefix` may stand for `namespace`. `default` is whether the
/// declaration names no prefix.
fn check_declaration(prefix: &str, default: bool, namespace: &str) -> Result<(), String> {
    let kept = namespace == XML || namespace == XMLNS;
    let why = match prefix {
        _ if default && kept => format!("the namespace {namespace} cannot be the default"),
        _ if default => return Ok(()),
        "xmlns" => "the prefix xmlns cannot be declared".into(),
        "xml" if namespace != XML => {
            format!("the prefix xml is bound to {XML} and no other namespace")
        }
        "xml" => return Ok(()),
        _ if namespace.is_empty() => {
            format!("the prefix {prefix} cannot be bound to no namespace")
        }
        _ if kept => format!("the namespace {namespace} cannot be bound to the prefix {prefix}"),
        _ => return Ok(()),
    };
    Err(why)
}

/// The text left to read.
struct Source<'a> {
    text: &'a [u8],
    at: usize,
    line: usize,
    /// Where the line began. It stays past a line end that is given back.
    line_start: usize,
    /// The element `<a/>` opened, which is still to close.
    closing: Option<Name>,
}

impl Source<'_> {
    fn place(&self) -> Place {
        Place {
            line: self.line,
            octet: self.at + 1 - self.line_start,
        }
    }

    fn wrong(&self, why: impl Into<Vec<u8>>) -> Wrong {
        Wrong::At(self.place(), why.into())
    }

    fn take(&mut self) -> Option<u8> {
        let &b = self.text.get(self.at)?;
        self.at += 1;
        if b == b'\n' {
            self.line += 1;
            self.line_start = self.at;
        }
        Some(b)
    }

    /// The next octet, where the document cannot end.
    fn need(&mut self) -> Result<u8, Wrong> {
        self.take().ok_or_else(|| self.wrong("unexpected EOF"))
    }

    /// Gives back `b`, the last octet taken.
    fn give_back(&mut self, b: u8) {
        self.at -= 1;
        if b == b'\n' {
            self.line -= 1;
        }
    }

    fn space(&mut self) {
        while let Some(b) = self.take() {
            if !is_space(b) {
                return self.give_back(b);
            }
        }
    }

    /// The next token, or nothing at the end.
    fn token(&mut self) -> Result<Option<Raw>, Wrong> {
        if let Some(name) = self.closing.take() {
            return Ok(Some(Raw::End(name)));
        }
        let Some(b) = self.take() else {
            return Ok(None);
        };
        if b != b'<' {
            self.give_back(b);
            return self.read_text(None).map(Raw::Text).map(Some);
        }
        let raw = match self.need()? {
            b'/' => {
                let name = self.name("expected element name after </")?;
                self.space();
                if self.need()? != b'>' {
                    let name = name.local;
                    let why = format!("invalid characters between </{name} and >");
                    return Err(self.wrong(why));
                }
                Raw::End(name)
            }
            b'?' => self.instruction()?,
            b'!' => match self.need()? {
                b'-' => self.comment()?,
                b'[' => self.cdata()?,
                b => self.directive(b)?,
            },
            b => {
                self.give_back(b);
                self.start()?
            }
        };
        Ok(Some(raw))
    }

    fn start(&mut self) -> Result<Raw, Wrong> {
        let name = self.name("expected element name after <")?;
        let mut attributes = Vec::new();
        loop {
            self.space();
            match self.need()? {
                b'>' => break,
                b'/' => {
                    if self.need()? != b'>' {
                        return Err(self.wrong("expected /> in element"));
                    }
                    self.closing = Some(name.clone());
                    break;
                }
                b => self.give_back(b),
            }
            let attribute = self.name("expected attribute name in element")?;
            self.space();
            if self.need()? != b'=' {
                return Err(self.wrong("attribute name without = in element"));
            }
            self.space();
            let value = match self.need()? {
                quote @ (b'"' | b'\'') => self.read_text(Some(quote))?,
                _ => {
                    let why = "unquoted or missing attribute value in element";
                    return Err(self.wrong(why));
                }
            };
            attributes.push((attribute, value));
        }
        Ok(Raw::Start(name, attributes))
    }

    fn instruction(&mut self) -> Result<Raw, Wrong> {
        let target = self.whole_name("expected target name after <?")?;
        self.space();
        let text = self.until(b"?>", |_| Ok(()))?;
        if target == "xml" {
            let quoted = |name: &str| pseudo_attribute(name, &text).map(quote::quote);
            let is = |name: &str, value: &str| {
                let text = pseudo_attribute(name, &text);
                text.is_none_or(|text| text.eq_ignore_ascii_case(value.as_bytes()))
            };
            if let Some(version) = quoted("version").filter(|_| !is("version", "1.0")) {
                let why = format!("unsupported version {version}; only version 1.0 is supported");
                return Err(self.wrong(why));
            }
            if let Some(encoding) = quoted("encoding").filter(|_| !is("encoding", "utf-8")) {
                let why = format!("encoding {encoding} declared but Decoder.CharsetReader is nil");
                return Err(self.wrong(why));
            }
        }
        Ok(Raw::Instruction(target, text))
    }

    /// What is before `end`. Each octet is `checked` with what is before it.
    fn until(
        &mut self,
        end: &[u8],
        checked: impl Fn(&[u8]) -> Result<(), &'static str>,
    ) -> Result<Vec<u8>, Wrong> {
        let mut text = Vec::new();
        while !text.ends_with(end) {
            text.push(self.need()?);
            checked(&text).map_err(|why| self.wrong(why))?;
        }
        text.truncate(text.len() - end.len());
        Ok(text)
    }

    fn comment(&mut self) -> Result<Raw, Wrong> {
        if self.need()? != b'-' {
            return Err(self.wrong("invalid sequence <!- not part of <!--"));
        }
        let checked = |text: &[u8]| match text {
            [.., b'-', b'-', b'>'] => Ok(()),
            [.., b'-', b'-', _] => Err("invalid sequence \"--\" not allowed in comments"),
            _ => Ok(()),
        };
        self.until(b"-->", checked).map(Raw::Comment)
    }

    fn cdata(&mut self) -> Result<Raw, Wrong> {
        for &b in b"CDATA[" {
            if self.need()? != b {
                return Err(self.wrong("invalid <![ sequence"));
            }
        }
        let mut text = Vec::new();
        let mut after_return = false;
        while !text.ends_with(b"]]>") {
            let Some(b) = self.take() else {
                return Err(self.wrong("unexpected EOF in CDATA section"));
            };
            push_line_end(&mut text, &mut after_return, b);
        }
        text.truncate(text.len() - 3);
        self.checked(text).map(Raw::Text)
    }

    /// Reads to the `>` that closes `<!`, past those in quotes and those that
    /// close another `<`. A comment in it is a space.
    fn directive(&mut self, first: u8) -> Result<Raw, Wrong> {
        let mut text = vec![first];
        let (mut quote, mut depth) = (None, 0);
        // What was taken in looking for a comment and is no part of one.
        let mut held = None;
        loop {
            let b = match held.take() {
                Some(b) => b,
                None => {
                    let b = self.need()?;
                    if quote.is_none() && b == b'>' && depth == 0 {
                        return Ok(Raw::Directive(text));
                    }
                    b
                }
            };
            text.push(b);
            match (quote, b) {
                (Some(open), _) if open == b => quote = None,
                (Some(_), _) => {}
                (None, b'\'' | b'"') => quote = Some(b),
                (None, b'>') => depth -= 1,
                (None, b'<') => {
                    let mut matched = 0;
                    while let Some(&expected) = b"!--".get(matched) {
                        let b = self.need()?;
                        if b != expected {
                            held = Some(b);
                            break;
                        }
                        matched += 1;
                    }
                    if held.is_some() {
                        text.extend(&b"!--"[..matched]);
                        depth += 1;
                    } else {
                        self.until(b"-->", |_| Ok(()))?;
                        text.pop();
                        text.push(b' ');
                    }
                }
                _ => {}
            }
        }
    }

    /// Text to the next tag, or an attribute's to the `quote` that ends it.
    fn read_text(&mut self, quote: Option<u8>) -> Result<String, Wrong> {
        let mut text = Vec::new();
        // What a reference stands for is no part of `]]>`, so the search for
        // it begins after the last one.
        let mut plain = 0;
        let mut after_return = false;
        while let Some(b) = self.take() {
            if quote.is_none() && b == b'>' && text[plain..].ends_with(b"]]") {
                return Err(self.wrong("unescaped ]]> not in CDATA section"));
            }
            match b {
                b'<' if quote.is_some() => {
                    return Err(self.wrong("unescaped < inside quoted string"));
                }
                b'<' => {
                    self.give_back(b);
                    break;
                }
                b if Some(b) == quote => break,
                b'&' => {
                    let c = self.reference()?;
                    text.extend(c.encode_utf8(&mut [0; 4]).bytes());
                    plain = text.len();
                    after_return = false;
                }
                b => push_line_end(&mut text, &mut after_return, b),
            }
        }
        self.checked(text)
    }

    /// What `&` and the text after it stand for.
    fn reference(&mut self) -> Result<char, Wrong> {
        let mut text = vec![b'&'];
        let mut b = self.need()?;
        let c = if b == b'#' {
            text.push(b);
            b = self.need()?;
            let mut base = 10;
            if b == b'x' {
                base = 16;
                text.push(b);
                b = self.need()?;
            }
            let start = text.len();
            while char::from(b).is_digit(base) {
                text.push(b);
                b = self.need()?;
            }
            let digits = std::str::from_utf8(&text[start..]).unwrap_or_default();
            let number = u32::from_str_radix(digits, base).ok();
            let number = number.filter(|&n| n <= u32::from(char::MAX));
            number.map(|n| char::from_u32(n).unwrap_or(char::REPLACEMENT_CHARACTER))
        } else {
            self.give_back(b);
            self.read_name(&mut text)?;
            b = self.need()?;
            match &text[1..] {
                b"lt" => Some('<'),
                b"gt" => Some('>'),
                b"amp" => Some('&'),
                b"apos" => Some('\''),
                b"quot" => Some('"'),
                _ => None,
            }
        };
        let ended = b == b';';
        if !ended {
            self.give_back(b);
        }
        if let Some(c) = c.filter(|_| ended) {
            return Ok(c);
        }
        let end: &[u8] = if ended { b";" } else { b" (no semicolon)" };
        Err(self.wrong([b"invalid character entity ", &text[..], end].concat()))
    }

    /// `text`, which holds no character XML has none of.
    fn checked(&self, text: Vec<u8>) -> Result<String, Wrong> {
        let valid = text.utf8_chunks().next().map_or("", |chunk| chunk.valid());
        if let Some(c) = valid.chars().find(|&c| !is_char(c)) {
            let why = format!("illegal character code U+{:04X}", u32::from(c));
            return Err(self.wrong(why));
        }
        String::from_utf8(text).map_err(|_| self.wrong("invalid UTF-8"))
    }

    /// A name with at most one colon, or the mistake `why`.
    fn name(&mut self, why: &str) -> Result<Name, Wrong> {
        let name = self.whole_name(why)?;
        if name.matches(':').count() > 1 {
            return Err(self.wrong(why));
        }
        let (prefix, local) = match name.split_once(':') {
            Some((prefix, local)) if !prefix.is_empty() && !local.is_empty() => (prefix, local),
            _ => ("", &name[..]),
        };
        Ok(Name {
            prefix: prefix.into(),
            local: local.into(),
        })
    }

    fn whole_name(&mut self, why: &str) -> Result<String, Wrong> {
        let mut text = Vec::new();
        self.read_name(&mut text)?;
        if text.is_empty() {
            return Err(self.wrong(why));
        }
        String::from_utf8(text)
            .map_err(|bad| bad.into_bytes())
            .and_then(|name| match begins_name(&name) {
                true => Ok(name),
                false => Err(name.into_bytes()),
            })
            .map_err(|name| self.wrong([b"invalid XML name: ", &name[..]].concat()))
    }

    /// Adds the octets that could be a name's, up to one that could not.
    fn read_name(&mut self, out: &mut Vec<u8>) -> Result<(), Wrong> {
        loop {
            let b = self.need()?;
            if b.is_ascii() && !b.is_ascii_alphanumeric() && !b"_:.-".contains(&b) {
                self.give_back(b);
                return Ok(());
            }
            out.push(b);
        }
    }
}

/// Adds an octet of text, where `\r\n` and `\r` are `\n`.
fn push_line_end(text: &mut Vec<u8>, after_return: &mut bool, b: u8) {
    match b {
        b'\r' => text.push(b'\n'),
        b'\n' if *after_return => {}
        _ => text.push(b),
    }
    *after_return = b == b'\r';
}

/// What an XML declaration gives `name`, and nothing for an empty one.
fn pseudo_attribute<'a>(name: &str, text: &'a [u8]) -> Option<&'a [u8]> {
    let name = format!("{name}=");
    let mut rest = text;
    loop {
        let found = rest
            .windows(name.len())
            .position(|window| window == name.as_bytes())?;
        let (&quote, after) = rest[found + name.len()..].split_first()?;
        rest = after;
        if matches!(quote, b'\'' | b'"') {
            let end = rest.iter().position(|&b| b == quote)?;
            return Some(&rest[..end]).filter(|value| !value.is_empty());
        }
    }
}

/// Whether `s` is a name as Go's `encoding/xml` has them, which are those of
/// XML 1.0 before its fifth edition.
fn begins_name(s: &str) -> bool {
    let mut chars = s.chars();
    let starts = chars
        .next()
        .is_some_and(|c| class(XML_NAME_START, c).is_some());
    starts && chars.all(|c| class(XML_NAME, c).is_some())
}

fn is_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\r' | b'\n')
}

/// Whether XML has the character.
fn is_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | ' '..='\u{fffd}' | '\u{10000}'..)
}

/// Text as an element holds it.
pub(crate) fn escape_text(text: &str) -> String {
    escape(text, |c| match c {
        '>' => Some("&gt;"),
        _ => None,
    })
}

/// Text as an attribute in double quotes holds it.
pub(crate) fn escape_attribute(text: &str) -> String {
    escape(text, |c| match c {
        '"' => Some("&quot;"),
        '\n' => Some("&#10;"),
        '\t' => Some("&#9;"),
        _ => None,
    })
}

fn escape(text: &str, own: fn(char) -> Option<&'static str>) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '\r' => out.push_str("&#13;"),
            _ if !is_char(c) => out.push(char::REPLACEMENT_CHARACTER),
            _ => match own(c) {
                Some(escaped) => out.push_str(escaped),
                None => out.push(c),
            },
        }
    }
    out
}

/// Whether `s` is a name with no colon, of the fifth edition of XML 1.0. One
/// with U+FFFD in it is refused.
pub(crate) fn is_name(s: &str) -> bool {
    let start = |c: char| {
        matches!(c, 'A'..='Z' | '_' | 'a'..='z' | '\u{c0}'..='\u{d6}' | '\u{d8}'..='\u{f6}'
            | '\u{f8}'..='\u{2ff}' | '\u{370}'..='\u{37d}' | '\u{37f}'..='\u{1fff}'
            | '\u{200c}'..='\u{200d}' | '\u{2070}'..='\u{218f}' | '\u{2c00}'..='\u{2fef}'
            | '\u{3001}'..='\u{d7ff}' | '\u{f900}'..='\u{fdcf}' | '\u{fdf0}'..='\u{fffc}'
            | '\u{10000}'..='\u{effff}')
    };
    let more = |c: char| {
        matches!(c, '-' | '.' | '0'..='9' | '\u{b7}' | '\u{300}'..='\u{36f}'
            | '\u{203f}'..='\u{2040}')
    };
    let mut chars = s.chars();
    chars.next().is_some_and(start) && chars.all(|c| start(c) || more(c))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Why the document cannot be read, and its line and column.
    fn refused(text: &str) -> (String, Vec<i64>) {
        let decoded = decode(text.as_bytes(), false);
        let (_, _, stop, message) = decoded.unwrap_or_else(|_| panic!("{text:?} is no UTF-8"));
        (message, stop[1..].to_vec())
    }

    #[test]
    fn a_name_has_its_namespace() {
        let decoded = decode(b"<p:a xmlns:p='u' p:b='1' c='2'/>", false);
        let Ok((kinds, parts, stop, _)) = decoded else {
            panic!("the document is UTF-8");
        };
        assert_eq!((kinds, stop), (vec![START, END], vec![0; 3]));
        assert_eq!(parts[0][0], ["p", "a", "u"]);
        assert_eq!(parts[0][1], ["p", "b", "u", "1", "", "c", "", "2"]);
        assert_eq!(parts[0][2], ["p", "u"]);
    }

    #[test]
    fn a_mistake_is_put_where_go_puts_it() {
        let cases = [
            ("<a>\né</b>", "<a> is closed by </b>", [2, 2]),
            ("<a>&bad;</a>", "invalid character entity &bad;", [1, 9]),
            ("<a/><b/>", "a second root element <b>", [1, 5]),
        ];
        for (text, why, place) in cases {
            assert_eq!(refused(text), (why.into(), place.to_vec()), "{text}");
        }
    }
}
