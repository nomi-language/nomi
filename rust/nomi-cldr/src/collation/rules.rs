//! The syntax of CLDR's rules (UTS #35 Part 5, "Collation Rule Syntax"), which
//! is ICU's:
//!
//! ```text
//! &a < b << c <<< d = e       a place, then differences at each level from it
//! &[before 1]b < å            the place before a character
//! &[last regular] <* 吖阿     a place by its name, and one relation a character
//! &c < ch / h                 `ch` is as what follows c, and then h
//! &ぁ <<< ぁ|ー                ー is that after ぁ
//! [reorder Grek] [caseFirst upper] [import de-u-co-phonebk]
//! ```
//!
//! Punctuation is in quotes or after a backslash, and `#` starts a comment.

use super::{IDENTICAL, PRIMARY, QUATERNARY, SECONDARY, TERTIARY};

/// One step of the rules.
#[derive(Debug, PartialEq)]
pub(super) enum Rule {
    /// `&`: goes to a place, or before it at a level, [`IDENTICAL`] for none.
    Go { before: u32, to: Place },
    /// Puts a text, which holds only after another when that is not empty,
    /// after the last place, and makes it that.
    Relation {
        strength: u32,
        after: String,
        text: String,
        extension: String,
    },
    Setting {
        name: String,
        args: Vec<String>,
        /// The characters of an argument that is a set.
        set: Vec<char>,
    },
    /// The rules of another collation, by the tag of its locale.
    Import(String),
}

#[derive(Debug, PartialEq)]
pub(super) enum Place {
    Text(String),
    /// The words of `[last regular]`.
    Named(String),
}

/// The rules of a text, each with the number of its line.
pub(super) fn read(text: &str) -> Result<Vec<(usize, Rule)>, String> {
    let mut reader = Reader { text, rest: text };
    let mut out = Vec::new();
    loop {
        reader.space();
        let line = reader.line();
        let read = match reader.rest.chars().next() {
            None => return Ok(out),
            Some('&') => reader.go(&mut out),
            Some('[') => reader.setting().map(|rule| out.push((line, rule))),
            Some(c) => Err(format!("{c:?} starts no rule")),
        };
        read.map_err(|why| at(reader.line(), &why))?;
    }
}

pub(super) fn at(line: usize, why: &str) -> String {
    format!("rules line {line}: {why}")
}

struct Reader<'a> {
    text: &'a str,
    rest: &'a str,
}

/// A character of a string, or `None` for the `-` of a range.
type Item = Option<char>;

impl<'a> Reader<'a> {
    fn line(&self) -> usize {
        let read = &self.text[..self.text.len() - self.rest.len()];
        1 + read.matches('\n').count()
    }

    fn eat(&mut self, prefix: &str) -> bool {
        let after = self.rest.strip_prefix(prefix);
        self.rest = after.unwrap_or(self.rest);
        after.is_some()
    }

    fn next(&mut self) -> Option<char> {
        let mut chars = self.rest.chars();
        let next = chars.next();
        self.rest = chars.as_str();
        next
    }

    fn space(&mut self) {
        loop {
            self.rest = self.rest.trim_start_matches(is_space);
            if !self.rest.starts_with('#') {
                return;
            }
            let end = self.rest.find(['\n', '\r']);
            self.rest = &self.rest[end.unwrap_or(self.rest.len())..];
        }
    }

    /// What is before the next `]`, which it reads too.
    fn bracket(&mut self) -> Result<&'a str, String> {
        let (of, rest) = self.rest.split_once(']').ok_or("a `[` has no end")?;
        self.rest = rest;
        Ok(of)
    }

    /// Reads a place and the relations to it.
    fn go(&mut self, out: &mut Vec<(usize, Rule)>) -> Result<(), String> {
        let line = self.line();
        self.eat("&");
        self.space();
        let mut before = IDENTICAL;
        if self.eat("[before") {
            before = match self.bracket()?.trim() {
                "1" => PRIMARY,
                "2" => SECONDARY,
                "3" => TERTIARY,
                level => return Err(format!("bad [before {level}]")),
            };
            self.space();
        }
        let to = if self.eat("[") {
            let words: Vec<&str> = self.bracket()?.split_whitespace().collect();
            Place::Named(words.join(" "))
        } else {
            Place::Text(self.string()?)
        };
        if to == Place::Text(String::new()) {
            return Err("`&` has no place".to_string());
        }
        out.push((line, Rule::Go { before, to }));
        loop {
            self.space();
            let line = self.line();
            let signs = [
                ("<<<<", QUATERNARY),
                ("<<<", TERTIARY),
                ("<<", SECONDARY),
                ("<", PRIMARY),
                ("=", IDENTICAL),
            ];
            let Some((_, strength)) = signs.into_iter().find(|(sign, _)| self.eat(sign)) else {
                return Ok(());
            };
            if self.eat("*") {
                self.space();
                for c in expanded(&self.items(true)?)? {
                    let relation = Rule::Relation {
                        strength,
                        after: String::new(),
                        text: c.to_string(),
                        extension: String::new(),
                    };
                    out.push((line, relation));
                }
                continue;
            }
            self.space();
            let (mut text, mut after, mut extension) =
                (self.string()?, String::new(), String::new());
            self.space();
            if self.eat("|") {
                self.space();
                after = std::mem::replace(&mut text, self.string()?);
                self.space();
            }
            if self.eat("/") {
                self.space();
                extension = self.string()?;
            }
            if text.is_empty() {
                return Err("a relation has no text".to_string());
            }
            let relation = Rule::Relation {
                strength,
                after,
                text,
                extension,
            };
            out.push((line, relation));
        }
    }

    fn string(&mut self) -> Result<String, String> {
        Ok(self.items(false)?.into_iter().flatten().collect())
    }

    /// Reads the characters up to a space or a punctuation mark. A `-` is a
    /// range's when `has_ranges`.
    fn items(&mut self, has_ranges: bool) -> Result<Vec<Item>, String> {
        let mut out = Vec::new();
        while let Some(c) = self.rest.chars().next() {
            match c {
                '\\' => out.push(Some(self.escape()?)),
                '\'' => {
                    self.next();
                    if self.eat("'") {
                        out.push(Some('\''));
                        continue;
                    }
                    self.quoted(&mut out)?;
                }
                '-' if has_ranges => {
                    self.next();
                    out.push(None);
                }
                _ if c.is_ascii_punctuation() || is_space(c) => break,
                _ => out.push(self.next()),
            }
        }
        Ok(out)
    }

    /// Reads what is in quotes, after the first.
    fn quoted(&mut self, out: &mut Vec<Item>) -> Result<(), String> {
        loop {
            match self.rest.chars().next() {
                None => return Err("a quote has no end".to_string()),
                Some('\\') => out.push(Some(self.escape()?)),
                Some('\'') => {
                    self.next();
                    if !self.eat("'") {
                        return Ok(());
                    }
                    out.push(Some('\''));
                }
                Some(_) => out.push(self.next()),
            }
        }
    }

    /// Reads the character that a backslash and what follows it stand for.
    fn escape(&mut self) -> Result<char, String> {
        self.next();
        let digits = match self.next().ok_or("a backslash at the end")? {
            't' => return Ok('\t'),
            'n' => return Ok('\n'),
            'r' => return Ok('\r'),
            'x' if self.eat("{") => {
                let (digits, rest) = self.rest.split_once('}').ok_or("`\\x{` has no end")?;
                self.rest = rest;
                digits
            }
            c @ ('u' | 'U' | 'x') => {
                let size = match c {
                    'u' => 4,
                    'U' => 8,
                    _ => 2,
                };
                let of = self.rest.split_at_checked(size);
                let (digits, rest) = of.ok_or("an escape is too short")?;
                self.rest = rest;
                digits
            }
            c => return Ok(c),
        };
        let point = u32::from_str_radix(digits, 16)
            .ok()
            .and_then(char::from_u32);
        point.ok_or_else(|| format!("bad escape {digits:?}"))
    }

    fn setting(&mut self) -> Result<Rule, String> {
        let start = self.rest;
        let mut depth = 0;
        loop {
            match self.next().ok_or("a `[` has no end")? {
                '[' => depth += 1,
                ']' => depth -= 1,
                '\\' => {
                    self.next();
                }
                _ => {}
            }
            if depth == 0 {
                break;
            }
        }
        let body = start[1..start.len() - self.rest.len() - 1].trim();
        let (name, args) = body.split_once(' ').unwrap_or((body, ""));
        let args = args.trim();
        if name == "import" {
            return Ok(Rule::Import(args.to_string()));
        }
        let set = match args.strip_prefix('[') {
            Some(set) => characters(set.strip_suffix(']').ok_or("a bad set")?)?,
            None => Vec::new(),
        };
        Ok(Rule::Setting {
            name: name.to_string(),
            args: args.split_whitespace().map(str::to_string).collect(),
            set,
        })
    }
}

fn is_space(c: char) -> bool {
    matches!(
        c,
        '\t'..='\r' | ' ' | '\u{85}' | '\u{200e}' | '\u{200f}' | '\u{2028}' | '\u{2029}'
    )
}

/// The characters of a set: they, ranges and escapes.
fn characters(set: &str) -> Result<Vec<char>, String> {
    let mut reader = Reader {
        text: set,
        rest: set,
    };
    let mut items = Vec::new();
    while let Some(c) = reader.rest.chars().next() {
        match c {
            '\\' => items.push(Some(reader.escape()?)),
            '-' if !items.is_empty() => {
                reader.next();
                items.push(None);
            }
            _ if c.is_whitespace() => {
                reader.next();
            }
            _ => items.push(reader.next()),
        }
    }
    expanded(&items)
}

/// The characters, with those of each range in its place.
fn expanded(items: &[Item]) -> Result<Vec<char>, String> {
    let mut out = Vec::new();
    let mut items = items.iter();
    while let Some(item) = items.next() {
        match (item, out.last()) {
            (Some(c), _) => out.push(*c),
            (None, Some(&first)) => {
                let last = items.next().copied().flatten();
                out.extend((first..=last.ok_or("a range has no end")?).skip(1));
            }
            (None, None) => return Err("a range has no start".to_string()),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn relation(strength: u32, after: &str, text: &str, extension: &str) -> Rule {
        Rule::Relation {
            strength,
            after: after.to_string(),
            text: text.to_string(),
            extension: extension.to_string(),
        }
    }

    #[test]
    fn rules_read_as_the_syntax_says() {
        let text = "# Danish\n[caseFirst upper]\n&[before 1]b < å << 'a''b' <<< \\u0061\\-\n\
                    &[last  regular] <* 一-丂x = ch/h <<<< ぁ|ー\n[suppressContractions [a-c\\u0064]]\n\
                    [import de-u-co-phonebk]";
        let setting = |name: &str, args: &[&str], set: &str| Rule::Setting {
            name: name.to_string(),
            args: args.iter().map(|x| x.to_string()).collect(),
            set: set.chars().collect(),
        };
        let text_place = Place::Text("b".to_string());
        let named_place = Place::Named("last regular".to_string());
        let go = |before, to| Rule::Go { before, to };
        let want = vec![
            (2, setting("caseFirst", &["upper"], "")),
            (3, go(PRIMARY, text_place)),
            (3, relation(PRIMARY, "", "å", "")),
            (3, relation(SECONDARY, "", "a'b", "")),
            (3, relation(TERTIARY, "", "a-", "")),
            (4, go(IDENTICAL, named_place)),
            (4, relation(PRIMARY, "", "一", "")),
            (4, relation(PRIMARY, "", "丁", "")),
            (4, relation(PRIMARY, "", "丂", "")),
            (4, relation(PRIMARY, "", "x", "")),
            (4, relation(IDENTICAL, "", "ch", "h")),
            (4, relation(QUATERNARY, "ぁ", "ー", "")),
            (
                5,
                setting("suppressContractions", &["[a-c\\u0064]"], "abcd"),
            ),
            (6, Rule::Import("de-u-co-phonebk".to_string())),
        ];
        assert_eq!(read(text), Ok(want));
    }

    #[test]
    fn text_that_is_no_rule_says_why() {
        for (text, why) in [
            ("a < b", "'a' starts no rule"),
            ("&a\n[reorder Grek]< b", "'<' starts no rule"),
            ("&", "`&` has no place"),
            ("&[before 4]a", "bad [before 4]"),
            ("&a < 'b", "a quote has no end"),
            ("&a <* -b", "a range has no start"),
            ("&a <* b-", "a range has no end"),
            ("&a < \\u12", "an escape is too short"),
            ("&a < \\uD800", "bad escape \"D800\""),
            ("&a <", "a relation has no text"),
            ("[reorder Grek", "a `[` has no end"),
        ] {
            let line = 1 + text.matches('\n').count();
            assert_eq!(read(text), Err(at(line, why)), "{text:?}");
        }
    }
}
