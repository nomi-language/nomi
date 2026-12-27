//! Nomi's regular expressions: what std's `Regex` and `String.captures` ask
//! of the host (internal/stdregex, and internal/stdstrings/captures.go), with
//! the answers Go's `regexp` package gives them.
//!
//! Three steps make the two agree. `parse` is Go's own parser, so what
//! compiles, the text of each error, and what a pattern means are Go's,
//! Unicode classes and case folding by its tables included. `emit` writes
//! what it read for the `regex` crate, in the part of the crate's syntax that
//! means what Go's does. The crate finds each match, which it and Go choose
//! alike: the leftmost, and of those the one a backtracking search would find
//! first. How one match follows another, and the template of a replacement,
//! are Go's code again, in this file.
//!
//! `tables.rs` is generated, and `tests/differential.rs` holds the crate to
//! the answers Go gave (docs/contributing/harnesses.md, "Regex").
//!
//! The crate's program holds a state for every byte range of a class and for
//! every copy a counted repetition asks for, where Go's holds one instruction
//! a class. A pattern such as `\pL{1000}` takes some megabytes here and
//! kilobytes in Go, and one that uses much of the size Go allows can take
//! gigabytes. No limit is set on it, since Go compiles the pattern.

mod class;
mod emit;
mod parse;
#[rustfmt::skip]
mod tables;

use std::sync::OnceLock;

use nomi_text::{codepoint, quote};

/// A compiled pattern. Two are equal in Nomi when their [`Regex::pattern`]s
/// are.
#[derive(Debug)]
pub struct Regex {
    pattern: String,
    engine: Engine,
    names: Vec<String>,
    /// The pattern at the end of the text, compiled by the first
    /// [`Regex::suffix_of`], or why it does not compile.
    suffix: OnceLock<Result<Engine, String>>,
}

/// Where a match or a group is: its first octet, and the one after its last.
type Span = (usize, usize);

/// Where each group of a match is, from group 1, and `None` for one that took
/// no part in it.
type Groups = Vec<Option<Span>>;

impl Regex {
    /// `Regex.compile`. The error is the text of Go's.
    pub fn compile(pattern: &str) -> Result<Regex, String> {
        let (engine, names) = Engine::compile(pattern)?;
        Ok(Regex {
            pattern: pattern.to_string(),
            engine,
            names,
            suffix: OnceLock::new(),
        })
    }

    /// `Regex.pattern`.
    pub fn pattern(&self) -> &str {
        &self.pattern
    }

    /// The name of each group from group 1, empty for one without, by which
    /// `strings.capture_shape` places a struct's fields.
    pub fn group_names(&self) -> &[String] {
        &self.names
    }

    /// `Regex.contained_in?`.
    pub fn contained_in(&self, text: &str) -> bool {
        self.engine.program.is_match(text)
    }

    /// `Regex.prefix_of?`: whether the leftmost match begins the text.
    pub fn prefix_of(&self, text: &str) -> bool {
        self.engine.find_at(text, 0).is_some_and(|(lo, _)| lo == 0)
    }

    /// `Regex.suffix_of?`: whether some match ends the text. The leftmost need
    /// not be that one, so this asks a second program, the pattern with the
    /// end of the text after it. The error is a panic's text: Go cannot
    /// compile that program for a pattern that leaves a `\Q` open, or is
    /// already as large or as deep as one may be.
    pub fn suffix_of(&self, text: &str) -> Result<bool, String> {
        let suffix = self.suffix.get_or_init(|| {
            let pattern = format!(r"(?:{})\z", self.pattern);
            match Engine::compile(&pattern) {
                Ok((engine, _)) => Ok(engine),
                Err(why) => Err(format!("regexp: Compile({}): {why}", quoted(&pattern))),
            }
        });
        match suffix {
            Ok(engine) => Ok(engine.program.is_match(text)),
            Err(why) => Err(why.clone()),
        }
    }

    /// `Regex.find_in`: the leftmost match.
    pub fn find_in<'t>(&self, text: &'t str) -> Option<&'t str> {
        let (lo, hi) = self.engine.find_at(text, 0)?;
        Some(&text[lo..hi])
    }

    /// `Regex.find_all_in`: every match, from left to right.
    pub fn find_all_in<'t>(&self, text: &'t str) -> Vec<&'t str> {
        let found = all_matches(text, |at| Some((self.engine.find_at(text, at)?, ())));
        found.iter().map(|&((lo, hi), ())| &text[lo..hi]).collect()
    }

    /// `Regex.split_in`: what is between the matches. An empty text is one
    /// empty piece.
    pub fn split_in<'t>(&self, text: &'t str) -> Vec<&'t str> {
        if text.is_empty() {
            return vec![""];
        }
        let mut pieces = Vec::new();
        let (mut start, mut end) = (0, 0);
        for ((lo, hi), ()) in all_matches(text, |at| Some((self.engine.find_at(text, at)?, ()))) {
            end = lo;
            // An empty match at the start of the text splits nothing off.
            if hi != 0 {
                pieces.push(&text[start..end]);
            }
            start = hi;
        }
        // Nothing follows an empty match at the end.
        if end != text.len() {
            pieces.push(&text[start..]);
        }
        pieces
    }

    /// `Regex.replace_in`: the text with each match replaced by `template`,
    /// in which `$1`, `${1}` and `${name}` are groups and `$$` is a `$`.
    pub fn replace_in(&self, text: &str, template: &str) -> String {
        let groups = template.contains('$');
        let mut out = String::with_capacity(text.len());
        let mut done = 0;
        let mut at = 0;
        while at <= text.len() {
            let found = if groups {
                self.engine.groups_at(text, at)
            } else {
                self.engine.find_at(text, at).map(|span| (span, Vec::new()))
            };
            let Some(((lo, hi), groups)) = found else {
                break;
            };
            out.push_str(&text[done..lo]);
            // An empty match just after another is not replaced.
            if hi > done || lo == 0 {
                self.expand(&mut out, template, text, (lo, hi), &groups);
            }
            done = hi;
            at = hi.max(after(text, at));
        }
        out.push_str(&text[done..]);
        out
    }

    /// `strings.capture_groups`: each group of the leftmost match from group
    /// 1, and `None` for one that took no part in it.
    pub fn capture_groups<'t>(&self, text: &'t str) -> Option<Vec<Option<&'t str>>> {
        let (_, groups) = self.engine.groups_at(text, 0)?;
        Some(texts(text, &groups))
    }

    /// `strings.capture_groups_all`: the groups of every match
    /// [`Regex::find_all_in`] finds.
    pub fn capture_groups_all<'t>(&self, text: &'t str) -> Vec<Vec<Option<&'t str>>> {
        let found = all_matches(text, |at| self.engine.groups_at(text, at));
        found
            .iter()
            .map(|(_, groups)| texts(text, groups))
            .collect()
    }

    /// Writes `template` for one match, as Go's `Regexp.Expand` does. A group
    /// the pattern does not have, or that took no part, writes nothing.
    fn expand(
        &self,
        out: &mut String,
        template: &str,
        text: &str,
        whole: Span,
        groups: &[Option<Span>],
    ) {
        let mut rest = template;
        while let Some((before, reference)) = rest.split_once('$') {
            out.push_str(before);
            if let Some(after) = reference.strip_prefix('$') {
                out.push('$');
                rest = after;
                continue;
            }
            let Some((name, after)) = reference_name(reference) else {
                out.push('$');
                rest = reference;
                continue;
            };
            rest = after;
            let span = match group_number(name) {
                Some(0) => Some(whole),
                Some(number) => groups.get(number - 1).copied().flatten(),
                // Of the groups with one name, the first that took part.
                None => {
                    let named = self.names.iter().zip(groups);
                    named
                        .filter(|(have, _)| *have == name)
                        .find_map(|(_, &span)| span)
                }
            };
            if let Some((lo, hi)) = span {
                out.push_str(&text[lo..hi]);
            }
        }
        out.push_str(rest);
    }
}

/// A pattern the `regex` crate runs.
#[derive(Debug)]
struct Engine {
    program: regex::Regex,
    /// The number Go gives each group the program has, in order.
    numbers: Vec<usize>,
    /// How many groups the pattern has.
    count: usize,
}

impl Engine {
    /// The program of a pattern, and its groups' names.
    fn compile(pattern: &str) -> Result<(Engine, Vec<String>), String> {
        let tree = parse::parse(pattern).map_err(|why| why.to_string())?;
        let (text, numbers) = emit::emit(&tree);
        // Go's limits are the parser's, and the crate's own do not count.
        let program = regex::RegexBuilder::new(&text)
            .size_limit(usize::MAX)
            .nest_limit(u32::MAX)
            .build()
            .map_err(|why| why.to_string())?;
        let engine = Engine {
            program,
            numbers,
            count: tree.names.len(),
        };
        Ok((engine, tree.names))
    }

    /// The leftmost match that starts at `at` or after it. What is before
    /// `at` counts for an anchor and a word boundary.
    fn find_at(&self, text: &str, at: usize) -> Option<Span> {
        let found = self.program.find_at(text, at)?;
        Some((found.start(), found.end()))
    }

    /// [`Engine::find_at`], with the groups.
    fn groups_at(&self, text: &str, at: usize) -> Option<(Span, Groups)> {
        let mut places = self.program.capture_locations();
        let found = self.program.captures_read_at(&mut places, text, at)?;
        let mut groups = vec![None; self.count];
        for (i, &number) in self.numbers.iter().enumerate() {
            groups[number - 1] = places.get(i + 1);
        }
        Some(((found.start(), found.end()), groups))
    }
}

/// Every match, as Go's `FindAll` steps from one to the next. `find` answers
/// the leftmost match at a place or after it.
fn all_matches<M>(text: &str, find: impl Fn(usize) -> Option<(Span, M)>) -> Vec<(Span, M)> {
    let mut found = Vec::new();
    let mut at = 0;
    let mut last_end = None;
    while at <= text.len() {
        let Some(next) = find(at) else {
            break;
        };
        let (lo, hi) = next.0;
        // An empty match just after another is not one.
        let counts = hi != at || last_end != Some(lo);
        at = if hi == at { after(text, at) } else { hi };
        last_end = Some(hi);
        if counts {
            found.push(next);
        }
    }
    found
}

/// The place after the character at `at`, and one past the end at the end.
fn after(text: &str, at: usize) -> usize {
    at + text[at..].chars().next().map_or(1, char::len_utf8)
}

fn texts<'t>(text: &'t str, groups: &[Option<Span>]) -> Vec<Option<&'t str>> {
    let text_of = |span: &Option<Span>| span.map(|(lo, hi)| &text[lo..hi]);
    groups.iter().map(text_of).collect()
}

/// The `name` or `{name}` at the start of what follows a `$`, and the rest.
/// `None` when there is none, and the `$` is itself.
fn reference_name(text: &str) -> Option<(&str, &str)> {
    let braced = text.strip_prefix('{');
    let text = braced.unwrap_or(text);
    let in_name = |c: char| c == '_' || codepoint::is_letter(c) || codepoint::is_decimal_digit(c);
    let end = text.find(|c| !in_name(c)).unwrap_or(text.len());
    let (name, rest) = text.split_at(end);
    if name.is_empty() {
        return None;
    }
    match braced {
        Some(_) => Some((name, rest.strip_prefix('}')?)),
        None => Some((name, rest)),
    }
}

/// The number a reference is. One with a leading zero, or too large, is a
/// name.
fn group_number(name: &str) -> Option<usize> {
    let number = name.len() == 1 || !name.starts_with('0');
    if !number || name.len() > 9 || !name.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    name.parse().ok()
}

/// `text` as `regexp.MustCompile` shows a pattern: in backticks when Go can
/// write it so.
fn quoted(text: &str) -> String {
    let plain = |c: char| !matches!(c, '\0'..='\x08' | '\n'..='\x1f' | '`' | '\x7f' | '\u{feff}');
    if text.chars().all(plain) {
        format!("`{text}`")
    } else {
        quote::quote(text.as_bytes())
    }
}
