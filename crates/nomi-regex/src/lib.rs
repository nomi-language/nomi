//! Nomi's regular expressions: what std's `Regex` and `String.captures` ask of
//! the host. A pattern is in RE2's syntax.
//!
//! [`groups`] is what the checker asks, for the type of a `Regex` literal.
//!
//! `parse` decides what compiles, the text of each error, and what a pattern
//! means, with Unicode classes and case folding by this crate's tables. `emit`
//! writes what it read for the `regex` crate, in the part of the crate's syntax
//! that means the same. The crate finds each match: the leftmost, and of those
//! the one a backtracking search would find first. How one match follows
//! another, and the template of a replacement, are in this file.
//!
//! `tables.rs` is generated, and `tests/differential.rs` holds the crate to the
//! committed cases.
//!
//! A program holds states for the octets of a class, and again for every copy a
//! counted repetition asks for, so `\pL{1000}` takes 140 MB and a sixth of a
//! second to compile, and ten of them in a row take 1.3 GB. No limit of memory
//! is set. A pattern nested as deep as one may be takes up to 1 MiB of stack in
//! an optimized build, and 16 in another.

mod class;
mod emit;
mod parse;
#[rustfmt::skip]
mod tables;

use std::sync::OnceLock;

use nomi_text::codepoint;

use crate::parse::Kind;

/// A compiled pattern. Two are equal in Nomi when their [`Regex::pattern`]s
/// are.
#[derive(Debug)]
pub struct Regex {
    pattern: String,
    engine: Engine,
    names: Vec<String>,
    /// The pattern at the end of the text, compiled by the first
    /// [`Regex::suffix_of`], or why it does not compile.
    suffix: OnceLock<Result<regex::Regex, String>>,
}

/// Where a match or a group is: its first octet, and the one after its last.
type Span = (usize, usize);

/// Where each group of a match is, from group 1, and `None` for one that took
/// no part in it.
type Groups = Vec<Option<Span>>;

/// A group of a pattern.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    /// Empty for one without.
    pub name: String,
    /// Whether the pattern can match without it: under `?`, `*`, a repetition
    /// from 0 or one side of a `|`, or in a group that is.
    pub optional: bool,
}

/// The groups of a pattern, from group 1, or `None` when it does not compile.
pub fn groups(pattern: &str) -> Option<Vec<Group>> {
    let tree = parse::parse(pattern).ok()?;
    let named = tree.names.iter().map(|name| Group {
        name: name.clone(),
        optional: false,
    });
    let mut groups: Vec<Group> = named.collect();
    let mut left = vec![(tree.root, false)];
    while let Some((id, optional)) = left.pop() {
        let kind = &tree.nodes[id].kind;
        if let Kind::Capture(number, _) = kind {
            groups[number - 1].optional = optional;
        }
        let skips = matches!(
            kind,
            Kind::Star(_) | Kind::Quest(_) | Kind::Repeat(0, ..) | Kind::Alternate(_)
        );
        left.extend(kind.subs().iter().map(|&x| (x, optional || skips)));
    }
    Some(groups)
}

impl Regex {
    /// `Regex.compile`. The error is a text that says what is wrong where.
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
        self.engine.find_at(text, 0).is_some()
    }

    /// `Regex.prefix_of?`: whether the leftmost match begins the text.
    pub fn prefix_of(&self, text: &str) -> bool {
        self.engine.find_at(text, 0).is_some_and(|(lo, _)| lo == 0)
    }

    /// `Regex.suffix_of?`: whether some match ends the text. The leftmost need
    /// not be that one, so this asks a second program, the first with the end
    /// of the text after it. It is made of the program and not of the pattern,
    /// after which a `\z` may mean something else, as in a `\Q` left open. The
    /// error is the crate's, for a program that it does not compile.
    pub fn suffix_of(&self, text: &str) -> Result<bool, String> {
        let suffix = self
            .suffix
            .get_or_init(|| program(&format!(r"(?:{})\z", self.engine.program.as_str())));
        match suffix {
            Ok(program) => Ok(program.find_at(text, 0).is_some()),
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

    /// Writes `template` for one match. A group the pattern does not have, or
    /// that took no part, writes nothing.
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
    /// The pattern's number of each group the program has, in order.
    numbers: Vec<usize>,
    /// How many groups the pattern has.
    count: usize,
}

impl Engine {
    /// The program of a pattern, and its groups' names.
    fn compile(pattern: &str) -> Result<(Engine, Vec<String>), String> {
        let tree = parse::parse(pattern).map_err(|why| why.to_string())?;
        let (text, numbers) = emit::emit(&tree);
        let engine = Engine {
            program: program(&text)?,
            numbers,
            count: tree.names.len(),
        };
        Ok((engine, tree.names))
    }

    /// The leftmost match that starts at `at` or after it. What is before
    /// `at` counts for an anchor and a word boundary.
    ///
    /// Whether there is a match is asked here too. The crate's `is_match`
    /// misses one when a `\B` holds between the octets of a character inside
    /// it: ``(?-u:b\x{212a}b|\B)`` on `b\u{212a}b`.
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

/// The program of a text that `emit` wrote.
fn program(text: &str) -> Result<regex::Regex, String> {
    // The limits are the parser's, and the crate's own do not count.
    let builder = regex::RegexBuilder::new(text)
        .size_limit(usize::MAX)
        .nest_limit(u32::MAX)
        .build();
    builder.map_err(|why| why.to_string())
}

/// Every match, one after another. `find` answers the leftmost match at a
/// place or after it.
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

#[cfg(test)]
mod tests {
    use super::*;

    fn regex(pattern: &str) -> Regex {
        Regex::compile(pattern).unwrap_or_else(|why| panic!("{why}"))
    }

    fn error(pattern: &str) -> String {
        match Regex::compile(pattern) {
            Ok(_) => panic!("{pattern:.100} compiles"),
            Err(why) => why,
        }
    }

    #[test]
    fn a_regex_is_shared_between_threads() {
        fn shared<T: Send + Sync>() {}
        shared::<Regex>();
    }

    #[test]
    fn errors_say_what_is_wrong_and_where() {
        for (pattern, want) in [
            ("a(b", "missing closing ): `a(b`"),
            ("[a", "missing closing ]: `[a`"),
            ("a**", "invalid nested repetition operator: `**`"),
            ("a{1001}", "invalid repeat count: `{1001}`"),
            (r"\p{Foo}x", r"invalid character class range: `\p{Foo}`"),
            (r"(a)\1", r"invalid escape sequence: `\1`"),
            ("a(?=b)", "invalid or unsupported Perl syntax: `(?=`"),
        ] {
            assert_eq!(error(pattern), format!("error parsing regexp: {want}"));
        }
        let deep = format!("{}{}", "(".repeat(1000), ")".repeat(1000));
        assert!(error(&deep).starts_with("error parsing regexp: expression nests too deeply: `(("));
        let large = "x{1000}".repeat(3400);
        assert!(error(&large).starts_with("error parsing regexp: expression too large: `x{1000}"));
    }

    #[test]
    fn classes_and_case_are_by_the_tables() {
        assert_eq!(regex(r"(?i)k+").find_in("kK\u{212a}"), Some("kK\u{212a}"));
        assert_eq!(regex(r"(?i)\w+").find_in("s\u{17f}"), Some("s\u{17f}"));
        assert_eq!(regex(r"\w+").find_in("é1\u{663}"), Some("1"));
        assert!(regex(r"\p{ g-REEK_}").contained_in("ω"));
        assert!(!regex(r"\x{D800}").contained_in("\u{fffd}"));
    }

    #[test]
    fn a_match_steps_past_an_empty_one() {
        assert_eq!(regex("a*").find_all_in("baab"), ["", "aa", ""]);
        assert_eq!(regex("a*").split_in("baab"), ["b", "b"]);
        assert_eq!(regex("a*").replace_in("baab", "-"), "-b-b-");
        assert_eq!(regex("").split_in(""), [""]);
        assert_eq!(regex("").split_in("日本"), ["日", "本"]);
    }

    #[test]
    fn a_boundary_inside_a_character_hides_no_match() {
        let re = regex(r"b\x{212a}b|\B");
        assert!(re.contained_in("b\u{212a}b"));
        assert_eq!(re.find_in("b\u{212a}b"), Some("b\u{212a}b"));
    }

    #[test]
    fn groups_keep_the_patterns_numbers() {
        let re = regex("(a){0}(?P<x>b)|(?P<x>c)");
        assert_eq!(re.group_names(), ["", "x", "x"]);
        assert_eq!(re.capture_groups("b"), Some(vec![None, Some("b"), None]));
        assert_eq!(re.capture_groups("d"), None);
        assert_eq!(re.replace_in("bcd", "<$1$2$$${x}y$x1$>"), "<b$by$><$cy$>d");
    }

    #[test]
    fn an_end_is_asked_of_every_match() {
        assert_eq!(regex("a|ab").suffix_of("ab"), Ok(true));
        assert_eq!(regex("a").suffix_of("ab"), Ok(false));
    }

    /// Also of one that leaves a quotation open, and of one as deep as one may
    /// be.
    #[test]
    fn an_end_is_asked_of_every_pattern() {
        assert_eq!(regex(r"\Qab").suffix_of("cab"), Ok(true));
        assert_eq!(regex(r"\Qab").suffix_of(r"cab)\z"), Ok(false));
        assert_eq!(regex(r"a|\Qb|").suffix_of("cb|"), Ok(true));
        // A build that is not optimized takes up to 16 MiB of stack for it.
        let thread = std::thread::Builder::new().stack_size(64 << 20);
        let deepest = thread.spawn(|| {
            let of = |n| format!("{}x{}", "(".repeat(n), ")".repeat(n));
            assert!(Regex::compile(&of(1000)).is_err());
            assert_eq!(regex(&of(999)).suffix_of("yx"), Ok(true));
        });
        deepest.unwrap().join().unwrap();
    }
}
