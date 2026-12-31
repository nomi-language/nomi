//! The line diff that a failed `assert actual == expected` over two Strings
//! shows in place of their values, when either has a line break, and the
//! unified diff that `nomi fmt -d` prints.
//!
//! ```text
//! expected """ ... """ (-) and actual run.output (+) differ
//!
//!     12   │ What is the starting balance?
//!     13 - │ Your starting balance: 500
//!        + │ Your starting balance is 500
//!          │   ... 4 lines match ...
//! ```
//!
//! The left operand is the actual value and the right one the expected. A line
//! has its number in the source when the expected side is a literal, and a line
//! that only the actual side has has none. The marker has a column of its own,
//! so a text that starts with spaces reads as it is.
//!
//! What cannot be seen is written out: a changed line that ends in whitespace
//! ends in `$`, with a tab there as `\t`, a carriage return is `\r`, an empty
//! line is `(empty line)`, and a last line that alone lacks its newline says so
//! below it. All of it is text, so it reads the same without color.

use crate::codepoint;
use crate::color::{paint, DIM, GREEN, RED};

/// How many unchanged lines are shown on each side of a change.
const CONTEXT: usize = 3;

/// The most cells of the comparison's table: the expected lines left after
/// the common prefix and suffix by the actual lines left. Past it the diff
/// shows the first difference only.
const MAX_CELLS: usize = 1 << 20;

/// The two sides of a failed String equality, with the source each was
/// written as.
#[derive(Clone, Copy, Debug, Default)]
pub struct StringDiff<'a> {
    pub actual_expr: &'a str,
    pub actual: &'a [u8],
    pub expected_expr: &'a str,
    pub expected: &'a [u8],
    /// The source line of the expected side's first line, when that side is
    /// a literal whose lines are the expected lines one for one, else 0.
    pub expected_line: usize,
    /// Names the two sides in place of the header made of the two
    /// expressions, unless empty.
    pub header: &'a str,
}

/// The ANSI codes a diff is colored with, each empty for none.
#[derive(Clone, Copy, Debug)]
pub struct Style {
    /// Line numbers, the header, `(empty line)` and the notes.
    pub label: &'static str,
    /// A `-` line.
    pub removed: &'static str,
    /// A `+` line.
    pub added: &'static str,
}

impl Style {
    pub const PLAIN: Style = Style {
        label: "",
        removed: "",
        added: "",
    };
    pub const COLOR: Style = Style {
        label: DIM,
        removed: RED,
        added: GREEN,
    };
}

/// The header of a failed `io.replay` whose run function was written as
/// `run`: a name, or a lambda, which reads "the function".
pub fn replay_header(run: &str) -> String {
    let run = if run.is_empty() || run.contains([' ', '\t', '\n', '(', ')', '{', '}', '|']) {
        "the function"
    } else {
        run
    };
    format!("io.replay: the transcript (-) and what {run} printed (+) differ")
}

impl<'a> StringDiff<'a> {
    /// The diff for a failed `actual == expected`, or `None` when the two
    /// values read better as they are: they are equal, or neither holds a
    /// line break.
    pub fn new(
        actual_expr: &'a str,
        actual: &'a [u8],
        expected_expr: &'a str,
        expected: &'a [u8],
    ) -> Option<StringDiff<'a>> {
        let breaks = |s: &[u8]| s.iter().any(|b| matches!(b, b'\n' | b'\r'));
        if actual == expected || !(breaks(actual) || breaks(expected)) {
            return None;
        }
        Some(StringDiff {
            actual_expr,
            actual,
            expected_expr,
            expected,
            ..StringDiff::default()
        })
    }

    /// The source line of the last expected line.
    fn last_line(&self) -> usize {
        self.expected_line + split_lines(self.expected).len().saturating_sub(1)
    }

    /// How a failure's echo of its assertion writes the `"""` literal the
    /// diff shows, in place of the literal's lines.
    pub fn elided_literal(&self) -> String {
        match (self.expected_line, self.last_line()) {
            (0, _) => r#"""" ... """"#.to_string(),
            (first, last) if first == last => format!(r#"""" line {last} """"#),
            (first, last) => format!(r#"""" lines {first}-{last} """"#),
        }
    }

    /// The line above the diff: what the two sides are.
    pub fn header(&self) -> String {
        if !self.header.is_empty() {
            return self.header.to_string();
        }
        format!(
            "{} (-) and {} (+) differ",
            side("expected", self.expected_expr),
            side("actual", self.actual_expr)
        )
    }

    /// Writes the diff at `indent`: its header, a blank line, then a row for
    /// each line four spaces further in.
    pub fn write(&self, out: &mut Vec<u8>, indent: &str, style: &Style) {
        out.extend_from_slice(indent.as_bytes());
        out.extend(paint(style.label, self.header().as_bytes()));
        out.extend_from_slice(b"\n\n");

        let expected = split_lines(self.expected);
        let actual = split_lines(self.actual);
        let (mut ops, truncated) = line_diff(&expected, &actual);
        if truncated {
            ops = first_difference(&ops);
        }
        let shown = change_context(&ops);
        let mut rows = Rows {
            out,
            indent,
            style,
            // The number column is as wide as the last expected line's
            // number, and absent when the lines have none.
            width: match self.expected_line {
                0 => 0,
                _ => self.last_line().to_string().len(),
            },
            next: self.expected_line,
        };
        // Two strings that both end without a newline need no note of it.
        let newline_differs = self.expected.ends_with(b"\n") != self.actual.ends_with(b"\n");
        let mut dollar = false;
        let mut i = 0;
        while i < ops.len() {
            let run = shown[i..].iter().take_while(|&&shown| !shown).count();
            // A run of one is shown: its note would take the same row.
            if run > 1 {
                for op in &ops[i..i + run] {
                    rows.number(op.kind);
                }
                rows.note(&format!("  ... {run} lines match ..."));
                i += run;
                continue;
            }
            let op = &ops[i];
            i += 1;
            let number = rows.number(op.kind);
            let (text, marked) = visible_text(op.line.text, op.kind != Kind::Same);
            dollar |= marked;
            let color = match op.kind {
                Kind::Same => {
                    rows.row(number, op.kind, &text);
                    continue;
                }
                Kind::Removed => style.removed,
                Kind::Added => style.added,
            };
            let text = if text.is_empty() {
                paint(style.label, b"(empty line)")
            } else {
                paint(color, &text)
            };
            rows.row(number, op.kind, &text);
            if !op.line.newline && newline_differs {
                rows.note("\\ no newline at end");
            }
        }
        if truncated {
            rows.note("... too many lines to compare; this is the first difference");
        }
        if dollar {
            rows.note("($ ends a line that ends in whitespace)");
        }
    }
}

/// The unified diff that turns `before` into `after`, the texts of the file
/// `name`, as `patch` reads one (rt/unifieddiff.go). Two that are equal have
/// none.
pub fn unified(name: &str, before: &[u8], after: &[u8]) -> Vec<u8> {
    if before == after {
        return Vec::new();
    }
    let (ops, _) = line_diff(&split_lines(before), &split_lines(after));
    let shown = change_context(&ops);
    let mut out = format!("--- {name}\n+++ {name}\n").into_bytes();
    // How many lines of each side come before the next hunk.
    let (mut old, mut new) = (0, 0);
    let mut rest = ops.iter().zip(&shown).peekable();
    while rest.peek().is_some() {
        while rest.next_if(|x| !x.1).is_some() {
            old += 1;
            new += 1;
        }
        let hunk: Vec<&Op> = std::iter::from_fn(|| rest.next_if(|x| *x.1).map(|x| x.0)).collect();
        if hunk.is_empty() {
            break;
        }
        let without = |kind| hunk.iter().filter(|x| x.kind != kind).count();
        let (olds, news) = (without(Kind::Added), without(Kind::Removed));
        let at = format!("@@ -{} +{} @@\n", lines_at(old, olds), lines_at(new, news));
        out.extend_from_slice(at.as_bytes());
        for op in hunk {
            out.push(match op.kind {
                Kind::Same => b' ',
                Kind::Removed => b'-',
                Kind::Added => b'+',
            });
            out.extend_from_slice(op.line.text);
            out.push(b'\n');
            if !op.line.newline {
                out.extend_from_slice(b"\\ No newline at end of file\n");
            }
        }
        old += olds;
        new += news;
    }
    out
}

/// One side of a hunk's header, which holds `count` lines after `before`.
fn lines_at(before: usize, count: usize) -> String {
    match count {
        0 => format!("{before},0"),
        1 => (before + 1).to_string(),
        _ => format!("{},{count}", before + 1),
    }
}

/// One side's name in the header: the word, then the operand's source when
/// it has one.
fn side(word: &str, expr: &str) -> String {
    if expr.is_empty() {
        word.to_string()
    } else {
        format!("{word} {}", expr_label(expr))
    }
}

/// An operand's source as the header shows it: as written when it is one
/// line, and as its first and last lines otherwise.
fn expr_label(expr: &str) -> String {
    match (expr.split_once('\n'), expr.rsplit_once('\n')) {
        (Some((first, _)), Some((_, last))) => {
            let trim = |s: &str| {
                s.trim_matches(codepoint::is_white_space as fn(char) -> bool)
                    .to_string()
            };
            format!("{} ... {}", trim(first), trim(last))
        }
        _ => expr.to_string(),
    }
}

/// Writes the rows of a diff and counts the expected side's source lines.
struct Rows<'a> {
    out: &'a mut Vec<u8>,
    indent: &'a str,
    style: &'a Style,
    width: usize,
    /// The source line of the next expected line, or 0.
    next: usize,
}

impl Rows<'_> {
    /// The source line of a line of the diff, or 0 when it has none.
    fn number(&mut self, kind: Kind) -> usize {
        if kind == Kind::Added || self.next == 0 {
            return 0;
        }
        self.next += 1;
        self.next - 1
    }

    fn row(&mut self, number: usize, kind: Kind, text: &[u8]) {
        self.out.extend_from_slice(self.indent.as_bytes());
        self.out.extend_from_slice(b"    ");
        if self.width > 0 {
            let number = match number {
                0 => String::new(),
                n => n.to_string(),
            };
            self.out
                .extend(std::iter::repeat_n(b' ', self.width - number.len()));
            self.out.extend(paint(self.style.label, number.as_bytes()));
            self.out.push(b' ');
        }
        self.out.extend(match kind {
            Kind::Same => b" ".to_vec(),
            Kind::Removed => paint(self.style.removed, b"-"),
            Kind::Added => paint(self.style.added, b"+"),
        });
        self.out.extend_from_slice(" │".as_bytes());
        if !text.is_empty() {
            self.out.push(b' ');
            self.out.extend_from_slice(text);
        }
        self.out.push(b'\n');
    }

    fn note(&mut self, text: &str) {
        let text = paint(self.style.label, text.as_bytes());
        self.row(0, Kind::Same, &text);
    }
}

/// A line so that a difference in it can be seen: a carriage return as `\r`,
/// and on a changed line trailing tabs as `\t` and a `$` after trailing
/// whitespace. The second answer is whether it wrote the `$`.
fn visible_text(text: &[u8], changed: bool) -> (Vec<u8>, bool) {
    let trailing = |b: &&u8| matches!(b, b' ' | b'\t' | b'\r');
    let tail = match changed {
        true => text.iter().rev().take_while(trailing).count(),
        false => 0,
    };
    let body = text.len() - tail;
    let mut out = Vec::with_capacity(text.len() + 1);
    for (i, &b) in text.iter().enumerate() {
        match b {
            b'\r' => out.extend_from_slice(b"\\r"),
            b'\t' if i >= body => out.extend_from_slice(b"\\t"),
            _ => out.push(b),
        }
    }
    if tail > 0 {
        out.push(b'$');
    }
    (out, tail > 0)
}

/// A line's text without its "\n", and whether it had one. Only the last
/// line of a string can lack it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Line<'a> {
    text: &'a [u8],
    newline: bool,
}

fn split_lines(s: &[u8]) -> Vec<Line<'_>> {
    s.split_inclusive(|&b| b == b'\n')
        .map(|line| match line.strip_suffix(b"\n") {
            Some(text) => Line {
                text,
                newline: true,
            },
            None => Line {
                text: line,
                newline: false,
            },
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Same,
    /// Only the expected side has it.
    Removed,
    /// Only the actual side has it.
    Added,
}

#[derive(Clone, Copy, Debug)]
struct Op<'a> {
    kind: Kind,
    line: Line<'a>,
}

fn ops<'a, 'b>(kind: Kind, lines: &'b [Line<'a>]) -> impl Iterator<Item = Op<'a>> + 'b {
    lines.iter().map(move |&line| Op { kind, line })
}

/// Every line of both sides in order, as the ops that turn `expected` into
/// `actual`. The second answer is that the lines left after the common
/// prefix and suffix were too many to compare, and the ops then remove all
/// of the one's and add all of the other's.
fn line_diff<'a>(expected: &[Line<'a>], actual: &[Line<'a>]) -> (Vec<Op<'a>>, bool) {
    let alike = |(e, a): &(&Line, &Line)| e == a;
    let prefix = expected.iter().zip(actual).take_while(alike).count();
    let (common, expected) = expected.split_at(prefix);
    let actual = &actual[prefix..];
    let suffix = expected
        .iter()
        .rev()
        .zip(actual.iter().rev())
        .take_while(alike)
        .count();
    let (a, common_end) = expected.split_at(expected.len() - suffix);
    let b = &actual[..actual.len() - suffix];

    let truncated = a.len().saturating_mul(b.len()) > MAX_CELLS;
    let mut out: Vec<Op> = ops(Kind::Same, common).collect();
    if truncated {
        out.extend(ops(Kind::Removed, a));
        out.extend(ops(Kind::Added, b));
    } else {
        lcs_diff(&mut out, a, b);
    }
    out.extend(ops(Kind::Same, common_end));
    (out, truncated)
}

/// The longest-common-subsequence diff of `a` and `b`. At a choice it takes
/// `a`'s line first, so a changed run is its `-` lines and then its `+`
/// lines.
fn lcs_diff<'a>(out: &mut Vec<Op<'a>>, a: &[Line<'a>], b: &[Line<'a>]) {
    let width = b.len() + 1;
    // common[i * width + j] is the length of the longest common subsequence
    // of a[i..] and b[j..].
    let mut common = vec![0u32; (a.len() + 1) * width];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            let (at, below) = (i * width + j, (i + 1) * width + j);
            common[at] = if a[i] == b[j] {
                common[below + 1] + 1
            } else {
                common[below].max(common[at + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            out.extend(ops(Kind::Same, &a[i..=i]));
            i += 1;
            j += 1;
        } else if common[(i + 1) * width + j] >= common[i * width + j + 1] {
            out.extend(ops(Kind::Removed, &a[i..=i]));
            i += 1;
        } else {
            out.extend(ops(Kind::Added, &b[j..=j]));
            j += 1;
        }
    }
    out.extend(ops(Kind::Removed, &a[i..]));
    out.extend(ops(Kind::Added, &b[j..]));
}

/// The ops up to the first change, that change, and the first added line
/// after it: what a truncated diff shows.
fn first_difference<'a>(ops: &[Op<'a>]) -> Vec<Op<'a>> {
    let change = ops.iter().position(|op| op.kind != Kind::Same);
    let (head, tail) = ops.split_at(change.map_or(ops.len(), |at| at + 1));
    let added = tail.iter().find(|op| op.kind == Kind::Added);
    head.iter().chain(added).copied().collect()
}

/// Which ops are a change or within `CONTEXT` of one.
fn change_context(ops: &[Op]) -> Vec<bool> {
    let mut shown = vec![false; ops.len()];
    for (i, op) in ops.iter().enumerate() {
        if op.kind != Kind::Same {
            let last = (i + CONTEXT).min(ops.len() - 1);
            shown[i.saturating_sub(CONTEXT)..=last].fill(true);
        }
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rows of `d` without the header, the blank line and the final
    /// newline.
    fn rows(d: &StringDiff) -> String {
        let mut out = Vec::new();
        d.write(&mut out, "  ", &Style::PLAIN);
        let out = String::from_utf8(out).expect("the diff is UTF-8");
        let head = format!("  {}\n\n", d.header());
        let rows = out.strip_prefix(&head).expect("the header comes first");
        rows.trim_end_matches('\n').to_string()
    }

    fn plain(expected: &str, actual: &str) -> String {
        rows(
            &StringDiff::new("actual", actual.as_bytes(), "expected", expected.as_bytes())
                .expect("the two differ over lines"),
        )
    }

    fn numbered(range: std::ops::RangeInclusive<usize>) -> Vec<String> {
        range.map(|i| i.to_string()).collect()
    }

    /// The cases of `TestUnifiedDiff` in rt.
    #[test]
    fn a_unified_diff_is_what_patch_reads() {
        let thirty = |changed: &[usize]| -> String {
            let word = |i: usize| match changed.contains(&i) {
                true => format!("new {i}\n"),
                false => format!("{i}\n"),
            };
            (1..=30).map(word).collect()
        };
        let far = "@@ -2,7 +2,7 @@\n 2\n 3\n 4\n-5\n+new 5\n 6\n 7\n 8\n\
            @@ -22,7 +22,7 @@\n 22\n 23\n 24\n-25\n+new 25\n 26\n 27\n 28\n";
        let (whole, two) = (thirty(&[]), thirty(&[5, 25]));
        let cases = [
            (
                "one\ntwo\nthree\n",
                "one\n2\nthree\n",
                "@@ -1,3 +1,3 @@\n one\n-two\n+2\n three\n",
            ),
            (&whole, &two, far),
            (
                "a\nb",
                "a\nb\n",
                "@@ -1,2 +1,2 @@\n a\n-b\n\\ No newline at end of file\n+b\n",
            ),
            ("a\r\n", "a\n", "@@ -1 +1 @@\n-a\r\n+a\n"),
            ("", "x\n", "@@ -0,0 +1 @@\n+x\n"),
            ("x\ny\n", "", "@@ -1,2 +0,0 @@\n-x\n-y\n"),
        ];
        for (before, after, hunks) in cases {
            let out = unified("f", before.as_bytes(), after.as_bytes());
            let out = String::from_utf8(out).expect("the diff is UTF-8");
            assert_eq!(out, format!("--- f\n+++ f\n{hunks}"));
        }
        assert!(unified("f", b"a", b"a").is_empty());
    }

    #[test]
    fn only_for_line_breaks() {
        for (actual, expected, want) in [
            ("a", "b", false),
            ("a ", "a", false),
            ("a\nb", "a\nb", false),
            ("a\nb", "a\nc", true),
            ("a", "a\n", true),
            ("a\r", "a", true),
        ] {
            let d = StringDiff::new("x", actual.as_bytes(), "y", expected.as_bytes());
            assert_eq!(d.is_some(), want, "{actual:?} {expected:?}");
        }
    }

    /// Each case is the expected text, the actual text and the rows.
    #[test]
    fn rows_of_small_texts() {
        for (expected, actual, want) in [
            (
                "one\ntwo\nthree\n",
                "one\n2\nthree\n",
                "        │ one\n      - │ two\n      + │ 2\n        │ three",
            ),
            (
                "total: 5\nend\n",
                "total: 5 \t\nend\n",
                "      - │ total: 5\n      + │ total: 5 \\t$\n        │ end\n        │ ($ ends a line that ends in whitespace)",
            ),
            (
                "a\nb\n",
                "a\nb",
                "        │ a\n      - │ b\n      + │ b\n        │ \\ no newline at end",
            ),
            (
                "a\nb",
                "a\nb\n",
                "        │ a\n      - │ b\n        │ \\ no newline at end\n      + │ b",
            ),
            (
                "done",
                "done\n",
                "      - │ done\n        │ \\ no newline at end\n      + │ done",
            ),
            (
                "a\nb\n",
                "a\r\nb\r\n",
                "      - │ a\n      - │ b\n      + │ a\\r$\n      + │ b\\r$\n        │ ($ ends a line that ends in whitespace)",
            ),
            (
                "a\n\nb\nc\n",
                "\na\n\nb\n",
                "      + │ (empty line)\n        │ a\n        │\n        │ b\n      - │ c",
            ),
            (
                "a\n\nb\n",
                "a\nb\n",
                "        │ a\n      - │ (empty line)\n        │ b",
            ),
            ("a\nc", "a\nb", "        │ a\n      - │ c\n      + │ b"),
            (
                "> 500\nok\n",
                "> 500\nno\n",
                "        │ > 500\n      - │ ok\n      + │ no",
            ),
            ("a\n", "b\n", "      - │ a\n      + │ b"),
        ] {
            assert_eq!(plain(expected, actual), want, "{expected:?} {actual:?}");
        }
    }

    #[test]
    fn unchanged_runs_collapse() {
        let mut expected = numbered(1..=30);
        let mut actual = expected.clone();
        actual[9] = "ten".to_string();
        actual[17] = "eighteen".to_string();
        let want = "        │   ... 6 lines match ...\n\
            \x20       │ 7\n        │ 8\n        │ 9\n\
            \x20     - │ 10\n      + │ ten\n\
            \x20       │ 11\n        │ 12\n        │ 13\n        │ 14\n        │ 15\n        │ 16\n        │ 17\n\
            \x20     - │ 18\n      + │ eighteen\n\
            \x20       │ 19\n        │ 20\n        │ 21\n\
            \x20       │   ... 9 lines match ...";
        assert_eq!(plain(&expected.join("\n"), &actual.join("\n")), want);

        expected[14] = "a".to_string();
        actual[14] = "b".to_string();
        let got = plain(&expected[..22].join("\n"), &actual[..22].join("\n"));
        assert!(!got.contains("... 1 lines match"), "{got}");
    }

    #[test]
    fn too_many_lines_show_the_first_difference() {
        let text = |changed: &str| -> String {
            (0..5000)
                .map(|i| format!("{} {i}\n", if i < 100 { "line" } else { changed }))
                .collect()
        };
        let want = "        │   ... 97 lines match ...\n\
            \x20       │ line 97\n        │ line 98\n        │ line 99\n\
            \x20     - │ line 100\n\
            \x20     + │ other 100\n\
            \x20       │ ... too many lines to compare; this is the first difference";
        assert_eq!(plain(&text("line"), &text("other")), want);
    }

    #[test]
    fn expected_lines_are_numbered() {
        let mut actual = numbered(1..=12);
        let mut expected = actual.clone();
        actual[9] = "ten".to_string();
        expected.push(String::new());
        let (expected, actual) = (expected.join("\n") + "\n", actual.join("\n") + "\n");
        let d = StringDiff {
            expected: expected.as_bytes(),
            actual: actual.as_bytes(),
            expected_line: 95,
            ..StringDiff::default()
        };
        let want = "            │   ... 6 lines match ...\n\
            \x20     101   │ 7\n\
            \x20     102   │ 8\n\
            \x20     103   │ 9\n\
            \x20     104 - │ 10\n\
            \x20         + │ ten\n\
            \x20     105   │ 11\n\
            \x20     106   │ 12\n\
            \x20     107 - │ (empty line)";
        assert_eq!(rows(&d), want);
    }

    #[test]
    fn elided_literals() {
        for (expected, expected_line, want) in [
            ("a\nb\nc\n", 11, r#"""" lines 11-13 """"#),
            ("a\nb\nc", 11, r#"""" lines 11-13 """"#),
            ("a\n", 7, r#"""" line 7 """"#),
            ("a\nb\n", 0, r#"""" ... """"#),
        ] {
            let d = StringDiff {
                expected: expected.as_bytes(),
                expected_line,
                ..StringDiff::default()
            };
            assert_eq!(d.elided_literal(), want);
        }
    }

    #[test]
    fn headers() {
        assert_eq!(expr_label("run.output"), "run.output");
        assert_eq!(expr_label("\"\"\"\n    a\n    \"\"\""), r#"""" ... """"#);
        assert_eq!(
            StringDiff::default().header(),
            "expected (-) and actual (+) differ"
        );
        assert_eq!(
            replay_header("main"),
            "io.replay: the transcript (-) and what main printed (+) differ"
        );
        assert_eq!(
            replay_header("fn ->\n    f()\nend"),
            "io.replay: the transcript (-) and what the function printed (+) differ"
        );
        let header = replay_header("bank.main");
        let d = StringDiff {
            expected: b"a\n",
            actual: b"b\n",
            header: &header,
            ..StringDiff::default()
        };
        assert_eq!(d.header(), header);
        assert_eq!(rows(&d), "      - │ a\n      + │ b");
    }

    #[test]
    fn color_adds_only_escape_codes() {
        let d = StringDiff {
            expected_line: 7,
            ..StringDiff::new("actual", b"a\n\nb", "expected", b"a\nc\n").expect("they differ")
        };
        let render = |style| {
            let mut out = Vec::new();
            d.write(&mut out, "    ", style);
            String::from_utf8(out).expect("the diff is UTF-8")
        };
        let color = render(&Style::COLOR);
        for want in [
            "\x1b[2m8\x1b[0m \x1b[31m-\x1b[0m │ \x1b[31mc\x1b[0m",
            "\x1b[32m+\x1b[0m │ \x1b[2m(empty line)\x1b[0m",
            "\x1b[32m+\x1b[0m │ \x1b[32mb\x1b[0m",
            "\x1b[2m\\ no newline at end\x1b[0m",
        ] {
            assert!(color.contains(want), "{color:?} lacks {want:?}");
        }
        let stripped = ["\x1b[0m", "\x1b[2m", "\x1b[31m", "\x1b[32m"]
            .iter()
            .fold(color, |s, code| s.replace(code, ""));
        assert_eq!(stripped, render(&Style::PLAIN));
    }
}
