//! std's `toml/host`: a `Toml` literal's check and its text, and a document
//! read as values. `lex` and `parse` read the document, which is one of
//! TOML 1.1.

mod lex;
mod parse;

use nomi_num::float::format_general;
use nomi_rt::Halt;
use nomi_text::codepoint;

use lex::Wrong;
use parse::{Document, Item};

const IN_STRING: &str = "a slot cannot go inside a TOML string; write it where the whole value goes, as in `key = ${value}`";
const IN_COMMENT: &str = "a slot cannot go inside a TOML comment";
const NOT_WHOLE: &str = "a slot must stand for a whole TOML key or value";

/// What a slot stands for.
#[derive(Clone, Copy, PartialEq)]
enum Place {
    Key,
    Value,
}

/// Where a literal's text has come to.
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    /// A line of the document: a key, a header, a comment or nothing.
    Line,
    Key,
    BareKey,
    /// After a key's part: `.`, `=`, or a header's `]`.
    KeyEnd,
    Value,
    /// In a number, a boolean or a date.
    Scalar,
    /// After a value: `,`, `]`, `}`, a comment or the line's end.
    ValueEnd,
    HeaderEnd,
    /// In a string that ends with one of a quote, or with three.
    String {
        quote: char,
        long: bool,
        key: bool,
    },
    Comment,
}

/// Reads a literal's text only far enough to say what a slot in it stands for.
struct Scanner {
    mode: Mode,
    /// Whether a backslash came just before, in a string that has escapes.
    escaped: bool,
    /// The open arrays `[` and inline tables `{`.
    open: Vec<char>,
    /// How many `[` the header being read began with.
    header: usize,
    /// What a comment's line end goes back to.
    after_comment: Mode,
}

impl Scanner {
    fn feed(&mut self, text: &[char]) {
        let mut at = 0;
        while at < text.len() {
            at += self.step(&text[at..]);
        }
    }

    /// Reads from the start of `text`, which holds something, and answers how
    /// many characters it read.
    fn step(&mut self, text: &[char]) -> usize {
        let c = text[0];
        let run = || text.iter().take_while(|&&other| other == c).count();
        let top = self.open.last().copied();
        let (next, read) = match self.mode {
            Mode::Comment if c == '\n' => (self.after_comment, 1),
            Mode::Comment => (Mode::Comment, 1),
            Mode::String { quote, long, key } => {
                let ended = if key { Mode::KeyEnd } else { Mode::ValueEnd };
                if self.escaped {
                    self.escaped = false;
                    (self.mode, 1)
                } else if c == '\\' && quote == '"' {
                    self.escaped = true;
                    (self.mode, 1)
                } else if c != quote {
                    (self.mode, 1)
                } else if !long {
                    (ended, 1)
                } else if run() >= 3 {
                    (ended, run().min(5))
                } else {
                    (self.mode, run())
                }
            }
            Mode::Line => match c {
                ' ' | '\t' | '\r' | '\n' => (Mode::Line, 1),
                '#' => self.comment(Mode::Line),
                '[' => {
                    self.header = run().min(2);
                    (Mode::Key, self.header)
                }
                _ => (Mode::Key, 0),
            },
            Mode::Key => match c {
                ' ' | '\t' | '\r' | '\n' => (Mode::Key, 1),
                '#' => self.comment(Mode::Key),
                '"' | '\'' => {
                    let (quote, long, key) = (c, false, true);
                    (Mode::String { quote, long, key }, 1)
                }
                '}' if top == Some('{') => {
                    self.open.pop();
                    (Mode::ValueEnd, 1)
                }
                _ => (Mode::BareKey, 1),
            },
            Mode::BareKey if c.is_ascii_alphanumeric() || matches!(c, '_' | '-') => {
                (Mode::BareKey, 1)
            }
            Mode::BareKey => (Mode::KeyEnd, 0),
            Mode::KeyEnd => match c {
                ' ' | '\t' | '\r' => (Mode::KeyEnd, 1),
                '.' => (Mode::Key, 1),
                '=' => (Mode::Value, 1),
                ']' if self.header > 0 => {
                    let most = std::mem::take(&mut self.header);
                    (Mode::HeaderEnd, run().min(most))
                }
                _ => (Mode::Scalar, 1),
            },
            Mode::Value => match c {
                ' ' | '\t' | '\r' | '\n' => (Mode::Value, 1),
                '#' => self.comment(Mode::Value),
                '"' | '\'' => {
                    let (quote, long, key) = (c, run() >= 3, false);
                    (Mode::String { quote, long, key }, if long { 3 } else { 1 })
                }
                '[' | '{' => {
                    self.open.push(c);
                    (if c == '[' { Mode::Value } else { Mode::Key }, 1)
                }
                ']' if top == Some('[') => {
                    self.open.pop();
                    (Mode::ValueEnd, 1)
                }
                _ => (Mode::Scalar, 1),
            },
            Mode::Scalar if " \t\r\n,]}#".contains(c) => (Mode::ValueEnd, 0),
            Mode::Scalar => (Mode::Scalar, 1),
            Mode::ValueEnd => match (c, top) {
                (' ' | '\t' | '\r', _) => (Mode::ValueEnd, 1),
                ('\n', None) => (Mode::Line, 1),
                ('\n', Some(_)) => (Mode::ValueEnd, 1),
                ('#', None) => self.comment(Mode::Line),
                ('#', Some(_)) => self.comment(Mode::ValueEnd),
                (',', Some('[')) => (Mode::Value, 1),
                (',', Some(_)) => (Mode::Key, 1),
                (']', Some('[')) | ('}', Some('{')) => {
                    self.open.pop();
                    (Mode::ValueEnd, 1)
                }
                _ => (Mode::Scalar, 1),
            },
            Mode::HeaderEnd => match c {
                ' ' | '\t' | '\r' => (Mode::HeaderEnd, 1),
                '\n' => (Mode::Line, 1),
                '#' => self.comment(Mode::Line),
                _ => (Mode::Scalar, 1),
            },
        };
        self.mode = next;
        read
    }

    fn comment(&mut self, after: Mode) -> (Mode, usize) {
        self.after_comment = after;
        (Mode::Comment, 1)
    }

    /// What a slot here stands for, or why there can be none.
    fn slot(&mut self) -> Result<Place, &'static str> {
        let (place, after) = match self.mode {
            Mode::Line | Mode::Key => (Place::Key, Mode::KeyEnd),
            Mode::Value => (Place::Value, Mode::ValueEnd),
            Mode::String { .. } => return Err(IN_STRING),
            Mode::Comment => return Err(IN_COMMENT),
            _ => return Err(NOT_WHOLE),
        };
        self.mode = after;
        Ok(place)
    }
}

/// Whether `text` may come after a slot.
fn follows(place: Place, text: &str) -> bool {
    let ends = match place {
        Place::Key => " \t.=]",
        Place::Value => " \t\r\n,]}#",
    };
    text.chars().next().is_none_or(|c| ends.contains(c))
}

/// What is wrong with a literal: which of its statics, how far into it in code
/// points, and why.
struct Refusal {
    at: usize,
    offset: usize,
    message: String,
}

/// What each slot stands for, up to the first that can stand for nothing.
fn places(statics: &[&str]) -> (Vec<Place>, Option<(usize, &'static str)>) {
    let mut scanner = Scanner {
        mode: Mode::Line,
        escaped: false,
        open: Vec::new(),
        header: 0,
        after_comment: Mode::Line,
    };
    let mut out = Vec::new();
    for (at, text) in statics.iter().enumerate() {
        if let Some(before) = at.checked_sub(1) {
            match scanner.slot() {
                Ok(place) if follows(place, text) => out.push(place),
                Ok(_) => return (out, Some((before, NOT_WHOLE))),
                Err(why) => return (out, Some((before, why))),
            }
        }
        let text: Vec<char> = text.chars().collect();
        scanner.feed(&text);
    }
    (out, None)
}

/// What the document has where slot `at` is, when it is checked.
fn stand_in(place: Place, at: usize) -> String {
    match place {
        Place::Key => format!("\"\\u0000{at}\""),
        Place::Value => "0".into(),
    }
}

fn length(text: &str) -> usize {
    text.chars().count()
}

pub(crate) fn check(statics: Vec<&str>) -> Result<(i64, i64, String), Halt> {
    let refused = match places(&statics) {
        (places, None) => validate(&statics, &places)?,
        (mut places, Some((at, why))) => {
            let before = statics[at];
            let refused = Refusal {
                at,
                offset: length(before),
                message: why.into(),
            };
            let earlier = if why == NOT_WHOLE {
                // A mistake before the slot may be why it stands for nothing.
                places.resize(statics.len() - 1, Place::Value);
                let cut = length(before.trim_end_matches([' ', '\t']));
                validate(&statics, &places)?.filter(|other| {
                    let earlier = other.at < at && other.offset < length(statics[other.at]);
                    earlier || (other.at == at && other.offset < cut)
                })
            } else {
                None
            };
            Some(earlier.unwrap_or(refused))
        }
    };
    Ok(match refused {
        None => (-1, 0, String::new()),
        Some(r) => (r.at as i64, r.offset as i64, r.message),
    })
}

/// What is wrong with the document when each slot stands for its place.
fn validate(statics: &[&str], places: &[Place]) -> Result<Option<Refusal>, Halt> {
    let mut document = String::new();
    for (at, text) in statics.iter().enumerate() {
        document += text;
        if let Some(&place) = places.get(at) {
            document += &stand_in(place, at);
        }
    }
    let (mut offset, message) = match read(&document)? {
        Ok(_) => return Ok(None),
        Err(wrong) => wrong,
    };
    for (at, text) in statics.iter().enumerate() {
        let length = length(text);
        let stand_in = places.get(at).map(|&place| stand_in(place, at));
        let slot = stand_in.map_or(0, |text| text.len());
        // A mistake in what stands for a slot is put just before it.
        if offset < length + slot || offset == length || slot == 0 {
            let offset = offset.min(length);
            return Ok(Some(Refusal {
                at,
                offset,
                message,
            }));
        }
        offset -= length + slot;
    }
    Ok(None)
}

/// The document, or what is wrong and how far into the text in code points.
/// The count starts after a byte order mark.
fn read(text: &str) -> Result<Result<Document, (usize, String)>, Halt> {
    match parse::parse(text) {
        Ok(document) => Ok(Ok(document)),
        Err(Wrong::At(at, message)) => {
            let before = &text.as_bytes()[..at.min(text.len())];
            Ok(Err((codepoint::codepoints(before).count(), message)))
        }
        Err(Wrong::Halt(halt)) => Err(halt),
    }
}

pub(crate) fn build(statics: Vec<&str>, slots: Vec<&str>) -> String {
    let (places, _) = places(&statics);
    let mut out = String::new();
    for (at, text) in statics.iter().enumerate() {
        out += text;
        let Some(slot) = slots.get(at).filter(|_| at + 1 < statics.len()) else {
            continue;
        };
        match places.get(at) {
            Some(Place::Key) if !is_basic_string(slot) => out += &quote(slot),
            _ => out += slot,
        }
    }
    out
}

/// Whether `text` is one TOML basic string.
fn is_basic_string(text: &str) -> bool {
    let Some(rest) = text.strip_prefix('"') else {
        return false;
    };
    let mut octets = rest.bytes();
    while let Some(b) = octets.next() {
        match b {
            b'\\' => {
                octets.next();
            }
            b'\n' | b'\r' => return false,
            b'"' => return octets.len() == 0,
            _ => {}
        }
    }
    false
}

pub(crate) fn quote(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            _ if c.is_ascii_control() => out.push_str(&format!("\\u{:04X}", u32::from(c))),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

pub(crate) fn float(x: f64) -> String {
    if x.is_nan() {
        return "nan".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "inf" } else { "-inf" }.into();
    }
    let text = format_general(x);
    match text.contains(['.', 'e']) {
        true => text,
        false => text + ".0",
    }
}

pub(crate) fn decode(text: &str) -> Result<(Vec<String>, i64, i64, i64, String), Halt> {
    let (offset, message) = match read(text)? {
        Ok(document) => match list(&document) {
            Ok(nodes) => return Ok((nodes, -1, 0, 0, String::new())),
            Err(why) => (0, why),
        },
        Err(wrong) => wrong,
    };
    let (mut line, mut column) = (1, 1);
    for c in text.chars().take(offset) {
        (line, column) = match c {
            '\n' => (line + 1, 1),
            _ => (line, column + 1),
        };
    }
    Ok((Vec::new(), offset as i64, line, column, message))
}

/// The document's values in the order it has them, or why std cannot hold
/// one of them.
fn list(document: &Document) -> Result<Vec<String>, String> {
    enum Work<'a> {
        Name(&'a str),
        /// A value, and the key it is under.
        Value(String, &'a Item),
    }
    let mut nodes = Vec::new();
    let top = Item::Table(0);
    let mut left = vec![Work::Value(String::new(), &top)];
    while let Some(work) = left.pop() {
        let (key, item) = match work {
            Work::Name(name) => {
                nodes.push(name.into());
                continue;
            }
            Work::Value(key, item) => (key, item),
        };
        let start = left.len();
        let (kind, text) = match item {
            Item::Scalar(kind, text) => (*kind, text.clone()),
            Item::FarOffset(text) => {
                return Err(format!("{key}: the offset of {text} is past ±18:00"));
            }
            Item::Array(at) | Item::Tables(at) => {
                let items = &document.arrays[*at];
                left.extend(items.iter().map(|item| Work::Value(key.clone(), item)));
                ("array", items.len().to_string())
            }
            Item::Table(at) => {
                let entries = document.tables[*at].entries();
                let count = entries.len();
                for (name, item) in entries {
                    let part = parse::written_part(name);
                    let key = match key.is_empty() {
                        true => part,
                        false => format!("{key}.{part}"),
                    };
                    left.extend([Work::Name(name), Work::Value(key, item)]);
                }
                ("table", count.to_string())
            }
        };
        nodes.extend([kind.into(), text]);
        left[start..].reverse();
    }
    Ok(nodes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decoded(text: &str) -> (Vec<String>, i64, i64, i64, String) {
        decode(text).unwrap_or_else(|_| panic!("the reader is wrong about {text:?}"))
    }

    #[test]
    fn a_document_is_its_values_in_order() {
        let (nodes, offset, ..) = decoded("b = 1\n[[p]]\nq = {z = 'é', a = [2026-05-04]}\n");
        let want = "table 2 b int 1 p array 1 table 1 q table 2 z string é \
                    a array 1 date 2026-05-04";
        assert_eq!((nodes.join(" "), offset), (want.into(), -1));
    }

    #[test]
    fn a_table_is_where_a_key_first_names_it() {
        let order = |text: &str| {
            let words = decoded(text).0;
            let is_name = |word: &&String| matches!(&***word, "a" | "b" | "c" | "d" | "z");
            words.iter().filter(is_name).cloned().collect::<String>()
        };
        for (text, want) in [
            ("z.a = 1\nb = 2", "zab"),
            ("c = {z.b = 1, a = 2}\na = 1", "czbaa"),
            ("z.d.b = 1\nz.c = 1\nz.d.a = 1\nb = 2", "zdbacb"),
            ("[z.b]\n[a]\n[z]\nc = 1", "zbca"),
            // Each table has its own order.
            ("[[z]]\na = 1\nb = 1\n[[z]]\nb = 1\na = 1", "zabba"),
            ("z = [{a = 1, b = 1}, {b = 1, a = 1}]", "zabba"),
        ] {
            assert_eq!(order(text), want, "{text}");
        }
    }

    #[test]
    fn a_mistake_has_its_line_and_column() {
        let why = "expected value but found '=' instead".to_owned();
        assert_eq!(decoded("a = 'é'\nb = = 1\n"), (vec![], 12, 2, 5, why));
        // The offset is counted without the byte order mark.
        let (_, offset, ..) = decoded("\u{feff}a = = 1");
        assert!(offset < 5, "{offset}");
    }

    /// Each text is refused at the last of `at` in it, which is the key that
    /// names `key` again.
    fn refuses(cases: &[(&str, &str, &str)]) {
        for (text, at, key) in cases {
            let (nodes, offset, _, _, why) = decoded(text);
            let want = format!("Key '{key}' has already been defined.");
            assert_eq!((nodes, why), (vec![], want), "{text}");
            let at = text.rfind(at).expect("the key is in the text");
            assert_eq!(offset, at as i64, "{text}");
        }
    }

    #[test]
    fn a_key_is_defined_once() {
        refuses(&[
            ("a = 1\na = 2", "a", "a"),
            ("a = 1\n'a' = [{b = 1}]", "a", "a"),
            ("a = [1]\na = {b = 1}", "a", "a"),
            ("a.b = 1\na.b = 2", "a", "a.b"),
            ("a.b = 1\na = 2", "a", "a"),
            ("[t]\na = 1\na = 2", "a", "t.a"),
            ("t = {a = 1, a = 2}", "a", "t.a"),
            ("t = [{a.b = 1, a = 2}]", "a", "t.a"),
        ]);
    }

    #[test]
    fn a_dotted_key_goes_through_no_value() {
        refuses(&[
            ("a = [1]\na.b = 1", "a", "a"),
            ("a = []\na.b.c = 1", "a", "a"),
            ("a = [{b = 1}]\na.c = 1", "a", "a"),
            ("a = 1\na.b = 1", "a", "a"),
            ("a = 1\na.b.c = 1", "a", "a"),
            ("a.b = 'x'\na.b.c = 1", "a", "a.b"),
            ("t = {a = [1], a.b = 1}", "a", "t.a"),
        ]);
    }

    #[test]
    fn an_inline_table_is_all_of_it() {
        refuses(&[
            ("a = {}\na.b = 1", "a", "a"),
            ("a = {b = 1}\n[a]", "a", "a"),
            ("a = {b = {}}\n[a.b]", "a", "a"),
            ("a = {}\n[a.b]", "a", "a"),
            ("a = {b.c = 1}\na.b.d = 1", "a", "a"),
            ("a = {}\n[[a]]", "a", "a"),
            ("t = {a = {}, a.b = 1}", "a", "t.a"),
        ]);
    }

    #[test]
    fn a_header_defines_a_new_table() {
        refuses(&[
            ("a = 1\n[a]", "a", "a"),
            ("a = [{}]\n[a]", "a", "a"),
            ("a = 1\n[a.b]", "a", "a"),
            ("[a]\nb = 1\n[a.b]", "a", "a.b"),
            ("[a]\n[b]\n[a]", "a", "a"),
            ("[a.b]\n[a]\n[a]", "a", "a"),
            // One that a dotted key made is defined where that key is.
            ("a.b = 1\n[a]", "a", "a"),
            ("a.b.c = 1\n[a.b]", "a", "a.b"),
        ]);
    }

    #[test]
    fn a_dotted_key_adds_to_no_table_of_a_header() {
        refuses(&[
            ("[a.b]\n[a]\nb.c = 1", "b", "a.b"),
            ("[a.b.c]\n[a]\nb.c.d = 1", "b", "a.b.c"),
            ("[[a.b]]\n[a]\nb.c = 1", "b", "a.b"),
        ]);
    }

    #[test]
    fn an_array_of_tables_is_made_by_its_headers() {
        refuses(&[
            ("a = []\n[[a]]", "a", "a"),
            ("a = [{b = 1}]\n[[a]]", "a", "a"),
            ("a = 1\n[[a]]", "a", "a"),
            ("[a]\n[[a]]", "a", "a"),
            ("[a.b]\n[[a]]", "a", "a"),
            ("a.b = 1\n[[a]]", "a", "a"),
            ("[[a]]\n[a]", "a", "a"),
            ("[[a]]\nb = [1]\n[[a.b]]", "a", "a.b"),
        ]);
    }

    #[test]
    fn a_table_is_added_to_where_toml_has_it() {
        for (text, want) in [
            // By dotted keys beside the one that made it.
            (
                "a.b.c = 1\na.d = 2\na.b.e = 3",
                "table 1 a table 2 b table 2 c int 1 e int 3 d int 2",
            ),
            (
                "t = {a.b = 1, a.c = 2}",
                "table 1 t table 1 a table 2 b int 1 c int 2",
            ),
            // By its header after that of a table in it, and by another such.
            (
                "[a.b]\n[a]\nc = 1\n[a.d]",
                "table 1 a table 3 b table 0 c int 1 d table 0",
            ),
            (
                "[a]\nb.c = 1\n[a.b.d]\ne = 2",
                "table 1 a table 1 b table 2 c int 1 d table 1 e int 2",
            ),
            (
                "[a.b.c]\n[a]\nb.d = 1",
                "table 1 a table 1 b table 2 c table 0 d int 1",
            ),
            // In the last of an array of tables, and each has its own keys.
            (
                "[[a]]\n[a.b]\n[[a]]\n[a.b]\nc = 1",
                "table 1 a array 2 table 1 b table 0 table 1 b table 1 c int 1",
            ),
            (
                "a = [{b = 1}, {b = [2]}]",
                "table 1 a array 2 table 1 b int 1 table 1 b array 1 int 2",
            ),
        ] {
            let (nodes, offset, ..) = decoded(text);
            assert_eq!((&*nodes.join(" "), offset), (want, -1), "{text}");
        }
    }

    #[test]
    fn nesting_is_read_without_recursion() {
        let deep = 200_000;
        let text = format!("a = {}{}", "[".repeat(deep), "]".repeat(deep));
        assert_eq!(decoded(&text).0.len(), 3 + 2 * deep);
    }

    #[test]
    fn a_slot_is_a_whole_key_or_value() {
        let checked = |statics: &[&str]| check(statics.to_vec()).ok();
        let fine = Some((-1, 0, String::new()));
        assert_eq!(checked(&["", " = ", "\n"]), fine);
        assert_eq!(checked(&["a = \"", "\""]), Some((0, 5, IN_STRING.into())));
        assert_eq!(checked(&["a = 1", ""]), Some((0, 5, NOT_WHOLE.into())));
    }
}
