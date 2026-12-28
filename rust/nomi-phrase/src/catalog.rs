//! Reading a catalog (internal/catalog): the part of TOML that one is written
//! in. It holds comments, a table for each phrase or noun, named by its file
//! and its declaration (`[cart.cart_items]`), and keys whose values are
//! strings of any of TOML's four kinds.

/// A catalog's entries in the order written, and what is wrong with it.
#[derive(Debug, Default)]
pub struct Catalog {
    pub(crate) entries: Vec<Entry>,
    pub(crate) problems: Vec<Problem>,
}

/// The table of one phrase or noun.
#[derive(Debug)]
pub(crate) struct Entry {
    pub name: String,
    /// Where its table starts in the catalog.
    pub start: usize,
    pub source: Option<String>,
    pub text: Option<String>,
    /// Its other keys.
    pub fields: Vec<(String, String)>,
}

#[derive(Debug)]
pub(crate) struct Problem {
    /// Where it is in the catalog.
    pub at: usize,
    pub message: String,
}

impl Catalog {
    /// Reads a catalog. What is wrong with one entry does not keep the others
    /// from being read.
    pub fn read(text: &str) -> Catalog {
        let mut reader = Reader {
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

    /// Whether it has an entry for the phrase or the noun `name`.
    pub fn has(&self, name: &str) -> bool {
        self.entry(name).is_some()
    }
}

struct Reader<'a> {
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

    fn problem(&mut self, at: usize, message: impl Into<String>) {
        self.out.problems.push(Problem {
            at: at.min(self.text.len().saturating_sub(1)),
            message: message.into(),
        });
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
                "a catalog has no arrays of tables: each phrase is one `[name]` table",
            );
            return;
        }
        self.at += 1;
        self.after_blanks();
        let mut name = self.key();
        if name.is_some() && self.eat(".") {
            let declared = self.key();
            name = name.zip(declared).map(|(file, name)| file + "." + &name);
        }
        self.after_blanks();
        let Some(name) = name.filter(|_| self.eat("]")) else {
            self.skip_line();
            self.problem(
                start,
                "expected `[file.name]`, a phrase or noun by the name of its file",
            );
            return;
        };
        if self.out.entries.iter().any(|entry| entry.name == name) {
            self.problem(start, format!("`{name}` has two tables in this catalog"));
        } else {
            self.current = Some(self.out.entries.len());
            self.out.entries.push(Entry {
                name,
                start,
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
            let key = self.string()?;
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
        self.after_blanks();
        let Some(key) = key.filter(|_| self.eat("=")) else {
            self.skip_line();
            self.problem(start, "expected `key = '''text'''`");
            return;
        };
        if !matches!(self.after_blanks(), Some('"' | '\'')) {
            let value = self.at;
            self.skip_line();
            self.problem(
                value,
                format!("a catalog's values are strings: write `{key} = '''...'''`"),
            );
            return;
        }
        let Some(value) = self.string() else {
            return;
        };
        self.end_line();
        let Some(current) = self.current else {
            // The keys of a table that is left out are too.
            if self.out.entries.is_empty() {
                self.problem(
                    start,
                    format!("`{key}` is outside any phrase: a catalog's keys are in `[file.name]` tables"),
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
            self.problem(start, message);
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
    fn string(&mut self) -> Option<String> {
        let start = self.at;
        if self.eat("'''") {
            self.line_break();
            let rest = self.rest();
            let Some(mut end) = rest.find("'''") else {
                self.at = self.text.len();
                self.problem(start, "this `'''` string is not closed");
                return None;
            };
            // Up to two quotes may end the text, before the three that close
            // it.
            let quotes = rest[end + 3..].bytes().take_while(|b| *b == b'\'');
            end += quotes.take(2).count();
            self.at += end + 3;
            return Some(rest[..end].to_string());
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
                self.problem(start, "this `'` string is not closed on its line");
                return None;
            };
            self.at += end + 1;
            return Some(rest[..end].to_string());
        }
        self.at += 1;
        self.basic(start, false)
    }

    /// Skips the line break that follows the quotes of a long string.
    fn line_break(&mut self) {
        let _ = self.eat("\r\n") || self.eat("\n");
    }

    /// Reads the rest of a string that has escapes.
    fn basic(&mut self, start: usize, long: bool) -> Option<String> {
        let mut out = String::new();
        loop {
            if self.eat(if long { "\"\"\"" } else { "\"" }) {
                return Some(out);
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
            self.problem(start, "a `\\` ends the catalog");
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
                    format!("`\\{kind}` is not a TOML escape; a `'''` string needs none"),
                );
                return None;
            }
        };
        self.at += 2;
        Some(Some(c))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_catalog_reads_past_what_is_wrong_in_it() {
        let text = concat!(
            "[a.b]\nsource = 'x'\ntext = \"\"\"\ny\\\n  z\"\"\"\n",
            "[a.c]\nsource = 5\n",
            "[a.d]\nnominative = '''it's''''\n",
        );
        let catalog = Catalog::read(text);
        let [b, c, d] = &catalog.entries[..] else {
            panic!("{:?}", catalog.entries);
        };
        assert_eq!(b.source.as_deref(), Some("x"));
        assert_eq!(b.text.as_deref(), Some("yz"));
        assert_eq!((c.name.as_str(), &c.source), ("a.c", &None));
        assert_eq!(d.fields, [("nominative".to_string(), "it's'".to_string())]);
        let [problem] = &catalog.problems[..] else {
            panic!("{:?}", catalog.problems);
        };
        let why = "a catalog's values are strings: write `source = '''...'''`";
        assert_eq!(problem.message, why);
        assert!(c.start < problem.at && problem.at < d.start);
    }
}
