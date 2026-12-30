//! Reading a catalog (internal/catalog): the part of TOML that one is written
//! in. It holds comments, a table for each phrase or noun, named by its file
//! and its declaration (`[cart.cart_items]`) or, in the catalog of one file, by
//! its declaration alone, and keys whose values are strings of any of TOML's
//! four kinds.

use crate::problem::{Problem, Span};

/// A catalog's entries in the order written, and what is wrong with it.
#[derive(Debug, Default)]
pub struct Catalog {
    pub(crate) entries: Vec<Entry>,
    pub(crate) problems: Vec<Problem>,
}

/// The table of one phrase or noun.
#[derive(Debug)]
pub struct Entry {
    pub name: String,
    /// Its table's header.
    pub span: Span,
    pub source: Option<Value>,
    pub text: Option<Value>,
    /// Its other keys.
    pub fields: Vec<(String, Value)>,
}

/// What a key is given.
#[derive(Clone, Debug, Default)]
pub struct Value {
    pub text: String,
    pub key: Span,
    /// The string, with its quotes.
    pub span: Span,
    /// Where the text starts in the catalog, when it is there as it is: an
    /// escape or a joined line makes it another.
    pub body: Option<usize>,
}

impl Value {
    /// Where the part `of` of its text is in the catalog.
    pub fn placed(&self, of: Span) -> Span {
        match self.body {
            Some(at) => Span::new(at + of.start, at + of.end),
            None => self.span,
        }
    }
}

impl Entry {
    /// The value of each of its keys, `source` and `text` first.
    pub fn values(&self) -> impl Iterator<Item = &Value> {
        let own = [&self.source, &self.text].into_iter().flatten();
        own.chain(self.fields.iter().map(|x| &x.1))
    }

    pub fn field(&self, name: &str) -> Option<&Value> {
        let mut fields = self.fields.iter();
        fields.find(|(key, _)| key == name).map(|(_, value)| value)
    }
}

impl Catalog {
    /// Reads the catalog of a file, whose tables are named by the file's
    /// declarations. What is wrong with one entry does not keep the others
    /// from being read.
    pub fn read(text: &str) -> Catalog {
        Catalog::read_as(text, false)
    }

    /// Reads a catalog of a whole program, each of whose tables names a file
    /// too.
    pub(crate) fn of_program(text: &str) -> Catalog {
        Catalog::read_as(text, true)
    }

    fn read_as(text: &str, qualified: bool) -> Catalog {
        let mut reader = Reader {
            qualified,
            text,
            at: 0,
            out: Catalog::default(),
            current: None,
        };
        while let Some(c) = reader.after_blanks() {
            match c {
                '\n' | '\r' => reader.at += 1,
                '#' => reader.skip_line(),
                '[' => reader.table(),
                _ => reader.key_value(),
            }
        }
        reader.out
    }

    pub(crate) fn entry(&self, name: &str) -> Option<&Entry> {
        self.entries.iter().find(|x| x.name == name)
    }

    /// What is wrong with how it is written.
    pub fn problems(&self) -> &[Problem] {
        &self.problems
    }

    /// Its entries, in the order written.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The text of the key `key` of the entry `name`.
    pub fn value(&self, name: &str, key: &str) -> Option<&str> {
        let entry = self.entry(name)?;
        let value = match key {
            "source" => entry.source.as_ref(),
            "text" => entry.text.as_ref(),
            _ => entry.field(key),
        };
        value.map(|x| &*x.text)
    }

    /// Whether it has an entry for the phrase or the noun `name`.
    pub fn has(&self, name: &str) -> bool {
        self.entry(name).is_some()
    }
}

struct Reader<'a> {
    /// Whether a table's name may start with a file's.
    qualified: bool,
    text: &'a str,
    /// Where the reader is, at the start of a character.
    at: usize,
    out: Catalog,
    /// The entry whose keys come next.
    current: Option<usize>,
}

impl<'a> Reader<'a> {
    fn rest(&self) -> &'a str {
        &self.text[self.at..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn eat(&mut self, prefix: &str) -> bool {
        let found = self.rest().starts_with(prefix);
        self.at += if found { prefix.len() } else { 0 };
        found
    }

    fn problem(&mut self, start: usize, end: usize, message: impl Into<String>) {
        let span = Span::within(self.text.len(), start, end);
        self.out.problems.push(Problem::new(span, message));
    }

    /// The character after spaces and tabs.
    fn after_blanks(&mut self) -> Option<char> {
        let rest = self.rest();
        self.at += rest.len() - rest.trim_start_matches([' ', '\t']).len();
        self.peek()
    }

    fn skip_line(&mut self) {
        let rest = self.rest();
        self.at += rest.find('\n').unwrap_or(rest.len());
    }

    /// Reads the rest of a line, which holds a comment at most.
    fn end_line(&mut self) {
        let next = self.after_blanks();
        let start = self.at;
        if matches!(next, None | Some('\n' | '\r')) {
            return;
        }
        self.skip_line();
        if next != Some('#') {
            self.problem(
                start,
                self.at,
                "unexpected text after the value; a catalog line holds one key and its string",
            );
        }
    }

    fn table(&mut self) {
        let start = self.at;
        self.current = None;
        if self.eat("[[") {
            self.skip_line();
            self.problem(
                start,
                self.at,
                "a catalog has no arrays of tables: each phrase is one `[name]` table",
            );
            return;
        }
        self.at += 1;
        self.after_blanks();
        let mut name = self.key();
        if self.qualified && name.is_some() && self.eat(".") {
            let declared = self.key();
            name = name.zip(declared).map(|(file, name)| file + "." + &name);
        }
        let after = self.at;
        self.after_blanks();
        let named = name.is_some();
        let Some(name) = name.filter(|_| self.eat("]")) else {
            self.skip_line();
            let dotted = named && self.text[after..self.at].contains('.');
            self.problem(
                start,
                self.at,
                match (self.qualified, dotted) {
                    (true, _) => "expected `[file.name]`, a phrase or noun by the name of its file",
                    (_, true) => "a catalog's tables are phrases: `[name]`, with no dotted name",
                    _ => "expected `[name]`, the name of a phrase",
                },
            );
            return;
        };
        let span = Span::new(start, self.at);
        if self.out.entries.iter().any(|entry| entry.name == name) {
            self.problem(
                start,
                self.at,
                format!("`{name}` has two tables in this catalog"),
            );
        } else {
            self.current = Some(self.out.entries.len());
            self.out.entries.push(Entry {
                name,
                span,
                source: None,
                text: None,
                fields: Vec::new(),
            });
        }
        self.end_line();
    }

    /// Reads a key, bare or quoted.
    fn key(&mut self) -> Option<String> {
        let rest = self.rest();
        if rest.starts_with(['"', '\'']) {
            let key = self.string()?.text;
            let long = rest.starts_with("\"\"\"") || rest.starts_with("'''");
            return Some(key).filter(|_| !long);
        }
        let bare = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
        let end = rest.find(|c| !bare(c)).unwrap_or(rest.len());
        self.at += end;
        Some(rest[..end].to_string()).filter(|key| !key.is_empty())
    }

    fn key_value(&mut self) {
        let start = self.at;
        let key = self.key();
        let named = Span::new(start, self.at);
        self.after_blanks();
        let Some(key) = key.filter(|_| self.eat("=")) else {
            self.skip_line();
            self.problem(start, self.at, "expected `key = '''text'''`");
            return;
        };
        if !matches!(self.after_blanks(), Some('"' | '\'')) {
            let value = self.at;
            self.skip_line();
            self.problem(
                value,
                self.at,
                format!("a catalog's values are strings: write `{key} = '''...'''`"),
            );
            return;
        }
        let Some(mut value) = self.string() else {
            return;
        };
        value.key = named;
        self.end_line();
        let Some(current) = self.current else {
            // The keys of a table that is left out are too.
            if self.out.entries.is_empty() {
                let table = if self.qualified { "file.name" } else { "name" };
                self.problem(
                    named.start,
                    named.end,
                    format!(
                        "`{key}` is outside any phrase: a catalog's keys are in `[{table}]` tables"
                    ),
                );
            }
            return;
        };
        let entry = &mut self.out.entries[current];
        let given = match key.as_str() {
            "source" => entry.source.is_some(),
            "text" => entry.text.is_some(),
            _ => entry.fields.iter().any(|(name, _)| *name == key),
        };
        if given {
            let message = format!("`{}` gives `{key}` twice", entry.name);
            self.problem(named.start, named.end, message);
            return;
        }
        match key.as_str() {
            "source" => entry.source = Some(value),
            "text" => entry.text = Some(value),
            _ => entry.fields.push((key, value)),
        }
    }

    /// Reads a string of any kind. `None` is for one that is wrong, which it
    /// has then said.
    fn string(&mut self) -> Option<Value> {
        let start = self.at;
        if self.eat("'''") {
            self.line_break();
            let body = self.at;
            let rest = self.rest();
            let Some(mut end) = rest.find("'''") else {
                self.at = self.text.len();
                self.problem(start, start + 3, "this `'''` string is not closed");
                return None;
            };
            // Up to two quotes may end the text, before the three that close
            // it.
            let quotes = rest[end + 3..].bytes().take_while(|b| *b == b'\'');
            end += quotes.take(2).count();
            self.at += end + 3;
            return Some(self.value(start, body, 3, rest[..end].to_string()));
        }
        if self.eat("\"\"\"") {
            self.line_break();
            return self.basic(start, true);
        }
        if self.eat("'") {
            let rest = self.rest();
            let end = rest.find(['\'', '\n']);
            let Some(end) = end.filter(|end| rest[*end..].starts_with('\'')) else {
                self.skip_line();
                self.problem(
                    start,
                    start + 1,
                    "this `'` string is not closed on its line",
                );
                return None;
            };
            self.at += end + 1;
            return Some(self.value(start, start + 1, 1, rest[..end].to_string()));
        }
        self.at += 1;
        self.basic(start, false)
    }

    /// The string from `start` to here, whose text starts at `body` and is
    /// closed by `quotes` bytes.
    fn value(&self, start: usize, body: usize, quotes: usize, text: String) -> Value {
        let body = Some(body).filter(|x| x + text.len() + quotes == self.at);
        Value {
            text,
            key: Span::default(),
            span: Span::new(start, self.at),
            body,
        }
    }

    /// Skips the line break that follows the quotes of a long string.
    fn line_break(&mut self) {
        let _ = self.eat("\r\n") || self.eat("\n");
    }

    /// Reads the rest of a string that has escapes.
    fn basic(&mut self, start: usize, long: bool) -> Option<Value> {
        let body = self.at;
        let quotes = if long { "\"\"\"" } else { "\"" };
        let mut out = String::new();
        loop {
            if self.eat(quotes) {
                return Some(self.value(start, body, quotes.len(), out));
            }
            match self.peek() {
                Some('\\') => out.extend(self.escape(long)?),
                Some(c) if long || c != '\n' => {
                    out.push(c);
                    self.at += c.len_utf8();
                }
                _ => {
                    self.problem(
                        start,
                        start + quotes.len(),
                        match long {
                            true => "this \"\"\" string is not closed",
                            false => "this \" string is not closed on its line",
                        },
                    );
                    return None;
                }
            }
        }
    }

    /// Reads an escape. It is of no character when it joins two lines.
    fn escape(&mut self, long: bool) -> Option<Option<char>> {
        let start = self.at;
        let after = &self.rest()[1..];
        let Some(&kind) = after.as_bytes().first() else {
            self.problem(start, start + 1, "a `\\` ends the catalog");
            return None;
        };
        let c = match kind {
            b'b' => '\u{8}',
            b't' => '\t',
            b'n' => '\n',
            b'f' => '\u{c}',
            b'r' => '\r',
            b'"' => '"',
            b'\\' => '\\',
            b'u' | b'U' => {
                let count = if kind == b'u' { 4 } else { 8 };
                let kind = char::from(kind);
                let Some(digits) = after.as_bytes().get(1..=count) else {
                    self.problem(
                        start,
                        start + 2,
                        format!("a `\\{kind}` escape takes {count} hexadecimal digits"),
                    );
                    return None;
                };
                let digits = String::from_utf8_lossy(digits);
                let all = digits.bytes().all(|b| b.is_ascii_hexdigit());
                let code = u32::from_str_radix(&digits, 16).ok().filter(|_| all);
                let Some(c) = code.and_then(char::from_u32) else {
                    self.problem(
                        start,
                        start + 2 + count,
                        format!("`\\{kind}{digits}` is not a Unicode scalar value"),
                    );
                    return None;
                };
                self.at += 2 + count;
                return Some(Some(c));
            }
            b'\n' | b' ' | b'\t' | b'\r' if long => {
                let joined = after.trim_start_matches([' ', '\t', '\r', '\n']);
                self.at = self.text.len() - joined.len();
                return Some(None);
            }
            _ => {
                // The byte after the `\`, taken as a character.
                let kind = char::from(kind);
                self.problem(
                    start,
                    start + 2,
                    format!("`\\{kind}` is not a TOML escape; a `'''` string needs none"),
                );
                return None;
            }
        };
        self.at += 2;
        Some(Some(c))
    }
}

/// `text` as a string of a catalog: a literal one when it can be. One of
/// several lines starts on the line after its quotes.
pub fn literal(text: &str) -> String {
    if !text.contains("'''") && !text.ends_with('\'') && !text.contains('\r') {
        let start = if text.contains('\n') { "\n" } else { "" };
        return format!("'''{start}{text}'''");
    }
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            '\n' => out.push_str("\\n"),
            '\0'..='\x1f' | '\x7f' => out.push_str(&format!("\\u{:04X}", u32::from(c))),
            _ => out.push(c),
        }
    }
    out + "\""
}

/// `text` as the string of an entry's key. The line breaks around it are left
/// out, but for one at the end of several lines, which puts the closing quotes
/// on a line of their own.
pub fn block(text: &str) -> String {
    let text = text.trim_matches('\n');
    let end = if text.contains('\n') { "\n" } else { "" };
    literal(&format!("{text}{end}"))
}

/// The catalog `text` with `source` as the text that the translation of `name`
/// was made from.
pub fn set_source(text: &str, name: &str, source: &str) -> Result<String, String> {
    let catalog = Catalog::read(text);
    if let Some(problem) = catalog.problems.first() {
        let why = &problem.message;
        return Err(format!("the catalog does not read: {why}"));
    }
    let entry = catalog.entry(name);
    let entry = entry.ok_or_else(|| format!("the catalog has no entry for `{name}`"))?;
    let line = format!("source = {}", block(source));
    if let Some(had) = &entry.source {
        let (before, after) = (&text[..had.key.start], &text[had.span.end..]);
        return Ok(format!("{before}{line}{after}"));
    }
    Ok(match text[entry.span.end..].find('\n') {
        Some(at) => {
            let (before, after) = text.split_at(entry.span.end + at + 1);
            format!("{before}{line}\n{after}")
        }
        None => format!("{text}\n{line}\n"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_source_is_written_where_the_entry_has_or_lacks_one() {
        let set = |text: &str| set_source(text, "a", "\nx\ny\n");
        let written = "source = '''\nx\ny\n'''";
        let had = set("[a] # one\ntext = 'z'\nsource = 'w' # old\n[b]\n");
        let want = format!("[a] # one\ntext = 'z'\n{written} # old\n[b]\n");
        assert_eq!(had, Ok(want));
        let lacked = set("[a] # one\ntext = 'z'\n");
        assert_eq!(lacked, Ok(format!("[a] # one\n{written}\ntext = 'z'\n")));
        assert_eq!(set("[a]"), Ok(format!("[a]\n{written}\n")));
        let none = "the catalog has no entry for `a`";
        assert_eq!(set("[b]\n"), Err(none.to_string()));
        assert!(set("[a]\ntext = 5\n").is_err_and(|x| x.starts_with("the catalog does not")));
    }

    #[test]
    fn a_catalog_reads_past_what_is_wrong_in_it() {
        let text = concat!(
            "[a.b]\nsource = 'x'\ntext = \"\"\"\ny\\\n  z\"\"\"\n",
            "[a.c]\nsource = 5\n",
            "[a.d]\nnominative = '''it's''''\n",
        );
        let catalog = Catalog::of_program(text);
        let [b, c, d] = &catalog.entries[..] else {
            panic!("{:?}", catalog.entries);
        };
        let shown = |x: &Option<Value>| x.as_ref().map(|x| (x.text.clone(), x.body));
        assert_eq!(shown(&b.source), Some(("x".into(), Some(16))));
        assert_eq!(shown(&b.text), Some(("yz".into(), None)));
        assert_eq!((c.name.as_str(), shown(&c.source)), ("a.c", None));
        let form = d.field("nominative").expect("a form");
        assert_eq!(form.text, "it's'");
        let placed = form.placed(Span::new(0, 2));
        assert_eq!(&text[placed.start..placed.end], "it");
        let [problem] = &catalog.problems[..] else {
            panic!("{:?}", catalog.problems);
        };
        let why = "a catalog's values are strings: write `source = '''...'''`";
        assert_eq!(problem.message, why);
        assert_eq!(&text[problem.span.start..problem.span.end], "5");
    }

    #[test]
    fn a_catalog_of_a_file_names_no_file() {
        let read = |text| {
            let mut problems = Catalog::read(text).problems.into_iter();
            problems.next().map(|x| x.message)
        };
        assert_eq!(read("[a]\ntext = 'x'\n"), None);
        let dotted = "a catalog's tables are phrases: `[name]`, with no dotted name";
        assert_eq!(read("[a.b]\n").as_deref(), Some(dotted));
        let outside = "`text` is outside any phrase: a catalog's keys are in `[name]` tables";
        assert_eq!(read("text = 'x'\n").as_deref(), Some(outside));
    }
}
