//! The report of a run: a line for each test and the counts
//! (rt/testreport.go).

use nomi_text::diff::paint;

use crate::failure::Failure;
use crate::layout::{line, style, write_failure_body};

/// One test that ran.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Case {
    pub name: String,
    /// `None` for a test that passed.
    pub failure: Option<Failure>,
    /// What the test wrote while it ran.
    pub output: Vec<u8>,
    /// How many `subtests` rows it ran to their end, passed or failed.
    pub rows: usize,
    /// Why the engine could not run it, when it could not. Then it neither
    /// passed nor failed.
    pub blocked: Option<String>,
}

/// How many cases a test counts as, and how many of them failed: each
/// `subtests` row is a case, and a test without rows is one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CaseCount {
    subtests: bool,
    cases: usize,
    failed: usize,
    unchanged: bool,
}

impl CaseCount {
    /// The count of a test that ran `rows` rows and ended with `failure`. A
    /// table's failure fails the rows it names, and any other failure is one
    /// more case.
    pub fn new(rows: usize, failure: Option<&Failure>) -> CaseCount {
        let (cases, failed) = match failure {
            _ if rows == 0 => (1, usize::from(failure.is_some())),
            None => (rows, 0),
            Some(Failure::Assertion(f)) if !f.subtests.is_empty() => {
                // A failure a function answered can name more rows than the
                // test ran itself.
                (rows.max(f.subtests.len()), f.subtests.len())
            }
            Some(_) => (rows + 1, 1),
        };
        CaseCount {
            subtests: rows > 0,
            cases,
            failed,
            unchanged: false,
        }
    }

    /// The count of a test that did not run, since it passed before with
    /// `rows` rows and its code is the same.
    pub fn unchanged(rows: usize) -> CaseCount {
        CaseCount {
            unchanged: true,
            ..CaseCount::new(rows, None)
        }
    }
}

/// The text after `ok `: the name, then the count of cases of a test that ran
/// `subtests`, and whether it was skipped as unchanged.
pub fn ok_line(name: &str, count: CaseCount) -> String {
    let mut notes = Vec::new();
    if count.subtests {
        let noun = if count.cases == 1 { "case" } else { "cases" };
        notes.push(format!("{} {noun}", count.cases));
    }
    if count.unchanged {
        notes.push("unchanged".to_string());
    }
    if notes.is_empty() {
        return name.to_string();
    }
    format!("{name} ({})", notes.join(", "))
}

/// What a test is reported as: `file :: test`, and the bare name when there
/// is no file. `file` is the path as it is to be shown.
pub fn case_label(file: &str, test: &str) -> String {
    match (file, test) {
        ("", _) => test.to_string(),
        (_, "") => file.to_string(),
        _ => format!("{file} :: {test}"),
    }
}

/// Why a file's tests did not run at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadFailure<'a> {
    /// Diagnostics with their source lines, rendered already.
    Rendered(&'a [u8]),
    /// Lines that each stand on their own.
    Lines(&'a str),
    Text(&'a str),
}

/// Writes outcomes and counts them.
pub struct Reporter<'a> {
    out: &'a mut Vec<u8>,
    color: bool,
    passed: usize,
    failed: usize,
    blocked: usize,
    /// How many of the passed cases did not run.
    unchanged: usize,
}

impl<'a> Reporter<'a> {
    pub fn new(out: &'a mut Vec<u8>, color: bool) -> Reporter<'a> {
        Reporter {
            out,
            color,
            passed: 0,
            failed: 0,
            blocked: 0,
            unchanged: 0,
        }
    }

    fn green(&self, text: &str) -> Vec<u8> {
        paint(style(self.color).added, text.as_bytes())
    }

    fn red(&self, text: &str) -> Vec<u8> {
        let bold_red = if self.color { "\x1b[1m\x1b[31m" } else { "" };
        paint(bold_red, text.as_bytes())
    }

    /// The tests of `file`, or of no file when that is "".
    pub fn cases(&mut self, file: &str, cases: &[Case]) {
        for case in cases {
            let name = case_label(file, &case.name);
            let failure = case.failure.as_ref();
            match &case.blocked {
                Some(why) => self.blocked(&name, std::slice::from_ref(why), &case.output),
                None => {
                    let count = CaseCount::new(case.rows, failure);
                    self.result(&name, failure, &case.output, count);
                }
            }
        }
    }

    /// One test that ran, under the name the report shows.
    pub fn result(
        &mut self,
        name: &str,
        failure: Option<&Failure>,
        output: &[u8],
        count: CaseCount,
    ) {
        self.passed += count.cases - count.failed;
        self.failed += count.failed;
        if count.unchanged {
            self.unchanged += count.cases;
        }
        match failure {
            None => {
                let ok = self.green("ok");
                line(self.out, &[&ok, &" ", &ok_line(name, count)]);
                self.output(output);
            }
            Some(failure) => {
                let fail = self.red("FAIL");
                line(self.out, &[&fail, &" ", &name]);
                self.output(output);
                write_failure_body(self.out, failure, self.color);
            }
        }
    }

    /// A file whose tests did not run.
    pub fn fail(&mut self, name: &str, failure: LoadFailure) {
        self.failed += 1;
        match failure {
            LoadFailure::Rendered(text) => {
                line(self.out, &[&"FAIL ", &name]);
                self.out.extend_from_slice(text);
            }
            LoadFailure::Lines(text) => line(self.out, &[&"FAIL ", &name, &"\n", &text]),
            LoadFailure::Text(text) => line(self.out, &[&"FAIL ", &name, &": ", &text]),
        }
    }

    /// A file whose tests did not run, with what another report says of it.
    pub fn failed_file(&mut self, report: &[u8]) {
        self.failed += 1;
        self.out.extend_from_slice(report);
    }

    /// A test the engine could not run, a line for each reason, and what it
    /// wrote before it stopped.
    pub fn blocked(&mut self, name: &str, reasons: &[String], output: &[u8]) {
        self.blocked += 1;
        let none = ["(no reason recorded)".to_string()];
        for reason in if reasons.is_empty() { &none } else { reasons } {
            let (first, more) = reason.split_once('\n').unwrap_or((reason, ""));
            line(self.out, &[&"BLOCKED ", &name, &" ", &first]);
            if !more.is_empty() {
                line(self.out, &[&"  ", &more.replace('\n', "\n  ")]);
            }
        }
        self.output(output);
    }

    /// What a test wrote, indented under its line. A blank line stays blank.
    fn output(&mut self, output: &[u8]) {
        if output.is_empty() {
            return;
        }
        let output = output.strip_suffix(b"\n").unwrap_or(output);
        for text in output.split(|&b| b == b'\n') {
            let indent = if text.is_empty() { "" } else { "  " };
            line(self.out, &[&indent, &text]);
        }
    }

    /// The `test result:` line. It answers whether anything failed or was
    /// blocked, which is exit status 1.
    pub fn summary(&mut self) -> bool {
        let passed = self.green(&self.passed.to_string());
        let failed = self.failed.to_string();
        let (verdict, failed) = if self.failed > 0 {
            (self.red("FAILED"), self.red(&failed))
        } else if self.blocked > 0 {
            (self.red("BLOCKED"), failed.into_bytes())
        } else {
            (self.green("ok"), failed.into_bytes())
        };
        let mut tail = Vec::new();
        if self.blocked > 0 {
            tail = [b", ", &*self.red(&self.blocked.to_string()), b" blocked"].concat();
        }
        if self.unchanged > 0 {
            let ran = self.passed + self.failed - self.unchanged;
            tail.extend(format!("; {ran} ran, {} unchanged", self.unchanged).into_bytes());
        }
        line(
            self.out,
            &[
                &"test result: ",
                &verdict,
                &". ",
                &passed,
                &" passed, ",
                &failed,
                &" failed",
                &tail,
            ],
        );
        self.failed > 0 || self.blocked > 0
    }
}
