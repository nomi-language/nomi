//! The block under a failed test.

use std::collections::HashMap;

use nomi_text::codepoint;
use nomi_text::color::{paint, painted, CYAN};
use nomi_text::diff::Style;

use crate::failure::{AssertionFailure, EarlyReturnFailure, Failure, Stage};

/// A line of `out` made of `parts`.
pub(crate) fn line(out: &mut Vec<u8>, parts: &[&dyn AsRef<[u8]>]) {
    for part in parts {
        out.extend_from_slice(part.as_ref());
    }
    out.push(b'\n');
}

/// Colors a piece of Nomi source.
pub type Highlight = fn(&str) -> String;

/// How a report is colored.
#[derive(Clone, Copy)]
pub struct Looks {
    pub style: Style,
    /// Absent where source stays as it is.
    source: Option<Highlight>,
}

impl Looks {
    pub const PLAIN: Looks = Looks {
        style: Style::PLAIN,
        source: None,
    };

    pub fn of(color: bool) -> Looks {
        match color {
            true => Looks {
                style: Style::COLOR,
                source: None,
            },
            false => Looks::PLAIN,
        }
    }

    pub fn is_colored(&self) -> bool {
        !self.style.label.is_empty()
    }

    /// It with source as `with` colors it, when it is colored at all.
    pub fn highlighting(self, with: Highlight) -> Looks {
        Looks {
            source: self.is_colored().then_some(with),
            ..self
        }
    }

    fn label(&self, text: &str) -> Vec<u8> {
        paint(self.style.label, text.as_bytes())
    }

    /// A piece of source, or a value as source spells it.
    fn source(&self, text: &str) -> String {
        self.source.map_or_else(|| text.to_string(), |x| x(text))
    }

    /// Source, each of its lines at `indent`. A blank line is written empty.
    fn write_source(&self, out: &mut Vec<u8>, indent: &str, source: &str) {
        for source in source.split('\n') {
            if source.chars().all(codepoint::is_white_space) {
                line(out, &[]);
            } else {
                line(out, &[&indent, &self.source(source)]);
            }
        }
    }
}

/// The text of a block, which is UTF-8 since every part of a failure is.
fn text(out: Vec<u8>) -> String {
    String::from_utf8_lossy(&out).into_owned()
}

/// The report of an assertion failure as `nomi test` and `nomi run` show it.
pub fn write_assertion_failure(out: &mut Vec<u8>, failure: &AssertionFailure, looks: &Looks) {
    let block = Block {
        indent: "  ",
        looks: *looks,
    };
    block.write_report(out, failure);
}

/// The same report as a value: without color, indent or a final newline. It
/// is what `AssertionFailure.format` answers.
pub fn format_assertion_failure(failure: &AssertionFailure) -> String {
    let mut out = Vec::new();
    let block = Block {
        indent: "",
        looks: Looks::PLAIN,
    };
    block.write_report(&mut out, failure);
    text(out).trim_end_matches('\n').to_string()
}

/// An early return as text, without color, indent or a final newline.
pub fn format_early_return_failure(failure: &EarlyReturnFailure) -> String {
    let mut out = Vec::new();
    line(&mut out, &[&failure.to_string()]);
    if !failure.expr.is_empty() {
        Looks::PLAIN.write_source(&mut out, "  ", &failure.expr);
    }
    line(&mut out, &[&"  returned:"]);
    out.extend_from_slice(b"    ");
    out.extend_from_slice(failure.value.as_bytes());
    text(out)
}

/// What `dbg` says of the expression `source`, on the line `at`, whose value is
/// `value`.
pub fn dbg_text(at: i32, source: &str, value: &str, looks: &Looks) -> String {
    let dbg = if looks.is_colored() { CYAN } else { "" };
    let place = format!("line {at}:");
    let mut out = [painted(dbg, "dbg").as_bytes(), b" ", &looks.label(&place)].concat();
    let source = source.trim();
    if source.contains('\n') {
        line(&mut out, &[]);
        looks.write_source(&mut out, "  ", source);
        out.push(b' ');
    } else if !source.is_empty() {
        out.extend([" ", &looks.source(source)].concat().bytes());
    }
    line(&mut out, &[&" = ", &looks.source(value)]);
    text(out)
}

/// The block under a FAIL line.
pub(crate) fn write_failure_body(out: &mut Vec<u8>, failure: &Failure, looks: &Looks) {
    match failure {
        Failure::Assertion(failure) => {
            write_assertion_failure(out, failure, looks);
        }
        Failure::EarlyReturn(failure) => write_early_return(out, failure, looks),
        Failure::Fault(text) => line(out, &[&"  ", &text.replace('\n', "\n  ")]),
    }
}

fn write_early_return(out: &mut Vec<u8>, failure: &EarlyReturnFailure, looks: &Looks) {
    line(out, &[&"  ", &looks.label(&failure.to_string())]);
    if !failure.expr.is_empty() {
        looks.write_source(out, "    ", &failure.expr);
    }
    line(out, &[&"    ", &looks.label("returned:")]);
    line(out, &[&"      ", &looks.source(&failure.value)]);
}

/// How an assertion's report is laid out.
struct Block<'a> {
    indent: &'a str,
    looks: Looks,
}

impl Block<'_> {
    fn label(&self, text: &str) -> Vec<u8> {
        self.looks.label(text)
    }

    /// A line `depth` levels into the block.
    fn heading(&self, out: &mut Vec<u8>, depth: usize, text: &str) {
        line(out, &[&self.at(depth), &self.label(text)]);
    }

    fn at(&self, depth: usize) -> String {
        format!("{}{}", self.indent, "  ".repeat(depth))
    }

    fn write_report(&self, out: &mut Vec<u8>, failure: &AssertionFailure) {
        if failure.subtests.is_empty() {
            return self.write_block(out, failure, &self.label(&failure.to_string()));
        }
        self.write_rows(out, failure);
        self.heading(out, 0, &failure.reason);
    }

    /// Each failed row's own report, its header naming the row.
    fn write_rows(&self, out: &mut Vec<u8>, failure: &AssertionFailure) {
        for sub in &failure.subtests {
            let header = [
                self.label("subtest "),
                self.looks.source(&sub.row).into_bytes(),
                self.label(&format!(": {}", sub.failure)),
            ];
            self.write_block(out, &sub.failure, &header.concat());
        }
    }

    /// One assertion's failure under `header`, which is colored already.
    fn write_block(&self, out: &mut Vec<u8>, failure: &AssertionFailure, header: &[u8]) {
        line(out, &[&self.indent, &header]);
        if names_keyword(&failure.expr, &failure.keyword) {
            self.looks.write_source(out, &self.at(1), &failure.expr);
        } else {
            let echo = format!("{} {}", failure.keyword, failure.expr);
            self.looks.write_source(out, &self.at(1), &echo);
        }
        if let Some(binding) = &failure.binding {
            self.heading(out, 1, "defined as:");
            self.looks.write_source(out, &self.at(2), &binding.expr);
            if !binding.pipeline.is_empty() {
                // These stages are shown whole, and an operand's are not: the
                // expression above them is whole too.
                self.heading(out, 1, "pipeline values:");
                for stage in &binding.pipeline {
                    self.write_value(out, &stage.expr, &stage.value);
                }
            }
        }
        self.write_values(out, failure);
        if let Some(diff) = &failure.diff {
            diff.view().write(out, &self.at(1), &self.looks.style);
        }
        if !failure.details.is_empty() {
            self.heading(out, 1, "details:");
            for detail in &failure.details {
                line(out, &[&self.at(2), &detail.label]);
                line(out, &[&self.at(3), &self.label("="), &" ", &detail.value]);
            }
        }
        if !failure.actual.is_empty() && failure.diff.is_none() {
            let actual = self.looks.source(&failure.actual);
            line(out, &[&self.at(1), &self.label("actual:"), &" ", &actual]);
        }
        // The rows of a table that the row's own test ran.
        let inner = Block {
            indent: &self.at(1),
            looks: self.looks,
        };
        inner.write_rows(out, failure);
    }

    /// The operands' rows, then every pipeline's, whatever order the two were
    /// recorded in.
    fn write_values(&self, out: &mut Vec<u8>, failure: &AssertionFailure) {
        let (piped, direct): (Vec<_>, Vec<_>) = failure
            .values
            .iter()
            .filter(|row| !failure.hides(row))
            .partition(|row| !row.pipeline.is_empty());
        if !direct.is_empty() {
            self.heading(out, 1, "values:");
        }
        for row in direct {
            self.write_value(out, &row.expr, &row.value);
        }
        if !piped.is_empty() {
            self.heading(out, 1, "pipeline values:");
        }
        for row in piped {
            let shown = compact_stages(&row.pipeline);
            for stage in &row.pipeline {
                let expr = shown.get(&*stage.expr).copied().unwrap_or(&stage.expr);
                self.write_value(out, expr, &stage.value);
            }
        }
    }

    /// Source, and `= <value>` under it.
    fn write_value(&self, out: &mut Vec<u8>, expr: &str, value: &str) {
        self.looks.write_source(out, &self.at(2), expr);
        let value = self.looks.source(value);
        line(out, &[&self.at(3), &self.label("="), &" ", &value]);
    }
}

/// How each stage of a pipeline is shown, by its source: only its own
/// `|> ` line when it continues the stage before it.
fn compact_stages(stages: &[Stage]) -> HashMap<&str, &str> {
    let mut shown = HashMap::with_capacity(stages.len());
    let mut previous = "";
    for stage in stages {
        let own = stage
            .expr
            .strip_prefix(previous)
            .and_then(|rest| rest.strip_prefix('\n'))
            .filter(|rest| !previous.is_empty() && rest.starts_with("|> "));
        shown.insert(stage.expr.as_str(), own.unwrap_or(&stage.expr));
        previous = &stage.expr;
    }
    shown
}

/// Whether the source names the keyword itself: it opens with it, or pipes
/// into it on a line of its own.
fn names_keyword(expr: &str, keyword: &str) -> bool {
    let trim = |s| str::trim_matches(s, codepoint::is_white_space as fn(char) -> bool);
    let expr = trim(expr);
    let opens = expr
        .strip_prefix(keyword)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '));
    let piped = |line| trim(line).strip_prefix("|> ") == Some(keyword);
    keyword.is_empty() || opens || expr.split('\n').any(piped)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dbg_has_three_layouts() {
        let said = |source, value| dbg_text(3, source, value, &Looks::PLAIN);
        assert_eq!(said(" ", "1"), "dbg line 3: = 1\n");
        assert_eq!(said("a + b ", "1"), "dbg line 3: a + b = 1\n");
        assert_eq!(
            said("f(\n  1,\n\n)", "2"),
            "dbg line 3:\n  f(\n    1,\n\n  )\n  = 2\n"
        );
    }

    #[test]
    fn dbg_is_colored_with_its_source() {
        let looks = Looks::of(true).highlighting(|x| format!("<{x}>"));
        assert_eq!(
            dbg_text(3, "a", "1", &looks),
            "\x1b[36mdbg\x1b[0m \x1b[2mline 3:\x1b[0m <a> = <1>\n"
        );
        // An executable that was built has nothing that reads source.
        assert_eq!(
            dbg_text(3, "a", "1", &Looks::of(true)),
            "\x1b[36mdbg\x1b[0m \x1b[2mline 3:\x1b[0m a = 1\n"
        );
    }
}
