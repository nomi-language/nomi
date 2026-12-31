//! What a failed test holds, and the rules that decide an assertion
//! (rt/assertion.go, rt/assertable.go).

use std::fmt;

use nomi_text::codepoint;
use nomi_text::diff::StringDiff;
use nomi_text::literal::unquote_string_literal;

use crate::layout::{write_failure_body, Looks};

/// How a test that did not pass ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// A failed `assert`, `refute` or `subtests`.
    Assertion(Box<AssertionFailure>),
    /// A `try` that returned out of the test, or a boot that answered `Err`.
    EarlyReturn(EarlyReturnFailure),
    /// Anything else, as its text: a trap (`line 4: division by zero`), a
    /// time limit.
    Fault(String),
}

impl Failure {
    /// The line of the source that it points at. The text of a trap starts
    /// with it.
    pub fn line(&self) -> Option<i64> {
        let line = match self {
            Failure::Assertion(x) => x.line,
            Failure::EarlyReturn(x) => x.line,
            Failure::Fault(text) => {
                let digits = text.strip_prefix("line ")?.split_once(':')?.0;
                let all = digits.bytes().all(|b| b.is_ascii_digit());
                digits.parse().ok().filter(|_| all)?
            }
        };
        Some(line).filter(|x| *x > 0)
    }

    /// What the report prints under the `FAIL` line, without color and
    /// without its last line break.
    pub fn text(&self) -> String {
        let mut out = Vec::new();
        write_failure_body(&mut out, self, &Looks::PLAIN);
        let out = String::from_utf8_lossy(&out);
        out.trim_end_matches('\n').to_string()
    }
}

/// A failed `assert`, `refute`, `testing.check` or `subtests`. A field that
/// is empty is left out of the report.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AssertionFailure {
    pub line: i64,
    pub keyword: String,
    /// The asserted expression as the formatter writes it.
    pub expr: String,
    /// The subject, when it is not a Bool.
    pub actual: String,
    pub reason: String,
    pub binding: Option<Binding>,
    /// The operands, in the order they were recorded.
    pub values: Vec<Observed>,
    pub details: Vec<Detail>,
    /// Shown in place of the rows of the two Strings it compares.
    pub diff: Option<Diff>,
    /// A `subtests` statement's failed rows, in the order they ran.
    pub subtests: Vec<SubtestFailure>,
}

/// Where the name an assertion is about was defined.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Binding {
    pub name: String,
    pub expr: String,
    pub value: String,
    pub pipeline: Vec<Stage>,
}

/// One observed value of a pipeline: the source up to it, and the value.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stage {
    pub expr: String,
    pub value: String,
}

/// One operand of an assertion and its value. With a pipeline it is the
/// subject of a piped `testing.check`, and its stages are shown instead.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Observed {
    pub expr: String,
    pub value: String,
    pub pipeline: Vec<Stage>,
}

/// A label and value an `Assertable` answered.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Detail {
    pub label: String,
    pub value: String,
}

/// One failed row of a `subtests` statement: the row or its name, as a
/// `values:` row shows a value, and its failure.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SubtestFailure {
    pub row: String,
    pub failure: AssertionFailure,
}

/// A test that ended before its last line.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EarlyReturnFailure {
    /// 0 when it is not known.
    pub line: i64,
    /// The expression that ended the test.
    pub expr: String,
    pub value: String,
}

/// The two sides of a failed String equality: a [`StringDiff`] that owns its
/// text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Diff {
    pub actual_expr: String,
    pub actual: String,
    pub expected_expr: String,
    pub expected: String,
    /// See [`StringDiff::expected_line`].
    pub expected_line: usize,
    /// See [`StringDiff::header`]. `nomi_text::diff::replay_header` makes
    /// `io.replay`'s.
    pub header: String,
}

impl Diff {
    /// The diff of a failed `actual == expected`, or `None` when the two
    /// `values:` rows read better ([`StringDiff::new`]).
    pub fn new(
        actual_expr: &str,
        actual: &str,
        expected_expr: &str,
        expected: &str,
    ) -> Option<Diff> {
        StringDiff::new(
            actual_expr,
            actual.as_bytes(),
            expected_expr,
            expected.as_bytes(),
        )?;
        Some(Diff {
            actual_expr: actual_expr.to_string(),
            actual: actual.to_string(),
            expected_expr: expected_expr.to_string(),
            expected: expected.to_string(),
            ..Diff::default()
        })
    }

    pub fn view(&self) -> StringDiff<'_> {
        StringDiff {
            actual_expr: &self.actual_expr,
            actual: self.actual.as_bytes(),
            expected_expr: &self.expected_expr,
            expected: self.expected.as_bytes(),
            expected_line: self.expected_line,
            header: &self.header,
        }
    }
}

/// The `line N: <reason>` a report opens with.
impl fmt::Display for AssertionFailure {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.reason)
    }
}

impl fmt::Display for EarlyReturnFailure {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        if self.line > 0 {
            write!(f, "line {}: ", self.line)?;
        }
        f.write_str("test returned early")
    }
}

impl AssertionFailure {
    /// Whether an operand's row is left out because the rest of the report
    /// says it: the diff shows its value, or the value is the function the
    /// expression names.
    pub(crate) fn hides(&self, row: &Observed) -> bool {
        row.pipeline.is_empty() && (self.diff_shows(row) || row.names_itself())
    }

    /// Whether a row is a String with the lines of one side of the diff,
    /// spaces, tabs and carriage returns at the end of a line and newlines at
    /// the end of the text aside. It goes by the value, since the sides an
    /// `Assertable` answered are Strings of its own making.
    fn diff_shows(&self, row: &Observed) -> bool {
        let Some(diff) = &self.diff else {
            return false;
        };
        let Some(shown) = unquote_string_literal(row.value.as_bytes()) else {
            return false;
        };
        let shown = compared_lines(&shown);
        shown == compared_lines(diff.actual.as_bytes())
            || shown == compared_lines(diff.expected.as_bytes())
    }
}

/// `s` as `diff_shows` compares it.
fn compared_lines(s: &[u8]) -> Vec<u8> {
    let lines: Vec<&[u8]> = s
        .split(|&b| b == b'\n')
        .map(|line| trim_end(line, b" \t\r"))
        .collect();
    trim_end(&lines.join(&b'\n'), b"\n").to_vec()
}

fn trim_end<'a>(s: &'a [u8], set: &[u8]) -> &'a [u8] {
    let tail = s.iter().rev().take_while(|b| set.contains(b)).count();
    &s[..s.len() - tail]
}

impl Observed {
    /// Whether the row is a function read through its own name, such as
    /// `util.double = <func: double>`. A binding that holds a function keeps
    /// its row, which says which function it is.
    fn names_itself(&self) -> bool {
        let name = match self.expr.rsplit_once('.') {
            Some((_, name)) => name,
            None => &self.expr,
        };
        !name.is_empty()
            && self.value == function_row_text(name)
            && self.expr.chars().all(|c| {
                matches!(c, '.' | '_') || codepoint::is_letter(c) || codepoint::is_decimal_digit(c)
            })
    }
}

/// How a declared function reads in a `values:` row.
pub fn function_row_text(name: &str) -> String {
    format!("<func: {name}>")
}

/// Adds an operand's row, unless it explains nothing: with
/// `suppress_redundant`, one whose value reads as its source does, or that is
/// a literal.
pub fn record_operand(
    rows: &mut Vec<Observed>,
    expr: &str,
    value: &str,
    suppress_redundant: bool,
    literal: bool,
) {
    if suppress_redundant && (expr == value || literal) {
        return;
    }
    rows.push(Observed {
        expr: expr.to_string(),
        value: value.to_string(),
        pipeline: Vec::new(),
    });
}

/// The failure of the `subtests` statement at `line` over `rows`, the source
/// of its rows, or `None` when no row failed. `total` is how many rows it
/// had.
pub fn subtests_failure(
    line: i64,
    rows: &str,
    total: usize,
    failed: Vec<SubtestFailure>,
) -> Option<AssertionFailure> {
    if failed.is_empty() {
        return None;
    }
    let noun = if total == 1 { "subtest" } else { "subtests" };
    Some(AssertionFailure {
        line,
        keyword: "subtests".to_string(),
        expr: rows.to_string(),
        reason: format!("{} of {total} {noun} failed", failed.len()),
        subtests: failed,
        ..AssertionFailure::default()
    })
}

/// The failure of a `subtests` row whose name, `expr` at `line`, trapped with
/// the text `trap`. The trap's own `line N: ` is dropped when it is `line`,
/// which the header names.
pub fn subtest_name_trap_failure(line: i64, expr: &str, trap: &str) -> AssertionFailure {
    let trap = trap.strip_prefix(&format!("line {line}: ")).unwrap_or(trap);
    AssertionFailure {
        line,
        expr: expr.to_string(),
        reason: format!("its name trapped: {trap}"),
        ..AssertionFailure::default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keyword {
    Assert,
    Refute,
    Check,
}

/// What an assertion's source says of it.
#[derive(Clone, Copy, Debug)]
pub struct Site<'a> {
    pub line: i64,
    pub keyword: Keyword,
    pub expr: &'a str,
}

/// The `AssertionDetails` an `Assertable` answered.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AssertableDetails {
    pub reason: String,
    /// Empty for `None`.
    pub actual: String,
    pub expected: Option<String>,
    pub details: Vec<Detail>,
}

impl Site<'_> {
    /// Whether the assertion passes over a subject that did or did not hold.
    /// A caller asks it before it renders what only a failure shows.
    pub fn holds(&self, subject_held: bool) -> bool {
        subject_held != (self.keyword == Keyword::Refute)
    }

    fn failed_reason(&self) -> &'static str {
        match self.keyword {
            Keyword::Assert => "assertion failed",
            Keyword::Refute => "refute failed",
            Keyword::Check => "check failed",
        }
    }

    /// The failure with this reason: a pattern that did not match gives
    /// `pattern did not match`.
    pub fn failure(
        &self,
        reason: &str,
        actual: &str,
        binding: Option<Binding>,
        values: Vec<Observed>,
    ) -> AssertionFailure {
        let keyword = match self.keyword {
            Keyword::Assert => "assert",
            Keyword::Refute => "refute",
            Keyword::Check => "check",
        };
        AssertionFailure {
            line: self.line,
            keyword: keyword.to_string(),
            expr: self.expr.to_string(),
            actual: actual.to_string(),
            reason: reason.to_string(),
            binding,
            values,
            ..AssertionFailure::default()
        }
    }

    /// Judges a Bool. `None` means the assertion passed.
    pub fn judge_bool(
        &self,
        subject: bool,
        binding: Option<Binding>,
        values: Vec<Observed>,
    ) -> Option<AssertionFailure> {
        (!self.holds(subject)).then(|| self.shape_failure("", binding, values))
    }

    /// The failure over an `Option` or `Result` that did not hold, which
    /// reads `actual`. The caller has asked [`Site::holds`], with whether the
    /// subject is a `Some` or an `Ok`.
    pub fn shape_failure(
        &self,
        actual: &str,
        binding: Option<Binding>,
        values: Vec<Observed>,
    ) -> AssertionFailure {
        self.failure(self.failed_reason(), actual, binding, values)
    }

    /// Judges an `Assertable` by what its `failure` answered, `None` being a
    /// subject that holds. `None` here means the assertion passed.
    pub fn judge_assertable(
        &self,
        answer: Option<AssertableDetails>,
        binding: Option<Binding>,
        values: Vec<Observed>,
    ) -> Option<AssertionFailure> {
        if self.holds(answer.is_none()) {
            return None;
        }
        // A refuted subject answered nothing, so it has no details.
        let answer = answer.unwrap_or_default();
        let reason = match answer.reason.as_str() {
            "" => self.failed_reason(),
            reason => reason,
        };
        let mut failure = self.failure(reason, &answer.actual, binding, values);
        failure.details = answer.details;
        // Two sides of one line are shown too: an Assertable has no operand
        // rows to show them in.
        failure.diff = answer
            .expected
            .filter(|expected| *expected != answer.actual)
            .map(|expected| Diff {
                actual: answer.actual,
                expected,
                ..Diff::default()
            });
        Some(failure)
    }
}
