//! The `Subtests` instruction (internal/vm/subtests.go).
//!
//! A [`Table`] is what the run of the rows ends in ([`crate::terminal`]). It
//! runs each row as a test's body, so a failed assertion ends the row and
//! comes back as its verdict. After the last row the failed ones are one
//! failure, which the statement hands on as an assertion's.

use nomi_image::{FuncId, Subtests, Temp};
use nomi_report::{subtest_name_trap_failure, subtests_failure, AssertionFailure, SubtestFailure};
use nomi_rt::{Halt, Step, Value};

use crate::assertion::Verdict;
use crate::frame::Temps;
use crate::function;
use crate::iter;
use crate::native::{Answer, Cx};
use crate::render::Rows;
use crate::scope::Runs;
use crate::terminal::{Terminal, Took};

/// A `subtests` statement in progress.
pub(crate) struct Table {
    statement: Subtests,
    caller: FuncId,
    row: Value,
    /// The function that names a row.
    name: Option<Value>,
    doing: Doing,
    /// The row that runs, and then what its failure is shown under.
    label: Value,
    failed: Vec<SubtestFailure>,
    total: usize,
    ran: usize,
    /// Whether its rows count toward the test's, once it has started.
    counts: Option<bool>,
    /// The verdict that ends the statement: a row's `try` that returned
    /// something else than a failed assertion.
    early: Option<Verdict>,
}

enum Doing {
    /// The name function runs.
    Naming(Value),
    /// The row runs.
    Row,
    /// A failed row's label renders.
    Showing(Rows, Box<AssertionFailure>),
}

pub(crate) fn run(
    cx: &mut Cx<'_>,
    n: &Subtests,
    temps: Temps<'_>,
    caller: FuncId,
) -> Result<Answer, Halt> {
    let table = Table {
        statement: n.clone(),
        caller,
        row: temps.get(n.row)?.clone(),
        name: match n.name {
            Temp::NONE => None,
            name => Some(temps.get(name)?.clone()),
        },
        doing: Doing::Row,
        label: Value::Unit,
        failed: Vec::new(),
        total: 0,
        ran: 0,
        counts: None,
        early: None,
    };
    let rows = temps.get(n.rows)?;
    iter::drive(cx, rows, Terminal::Table(Box::new(table)))
}

impl Table {
    pub(crate) fn item(&mut self, cx: &mut Cx<'_>, item: Value) -> Result<Took, Halt> {
        self.counts
            .get_or_insert_with(|| cx.own.captures.open_table());
        self.total += 1;
        self.label = item.clone();
        match &self.name {
            Some(name) => {
                let (callee, args) = function::call(name, vec![item.clone()])?;
                self.doing = Doing::Naming(item);
                Ok(Took::Call(callee, args))
            }
            None => self.start(item),
        }
    }

    /// Runs the row function on `item`.
    fn start(&mut self, item: Value) -> Result<Took, Halt> {
        self.doing = Doing::Row;
        let (mut callee, args) = function::call(&self.row, vec![item])?;
        callee.runs = match callee.runs {
            Runs::Func(func) => Runs::Test(func),
            _ => return Err(Halt::malformed("a row that runs no function")),
        };
        Ok(Took::Call(callee, args))
    }

    pub(crate) fn answer(&mut self, cx: &mut Cx<'_>, answer: Value) -> Result<Took, Halt> {
        match std::mem::replace(&mut self.doing, Doing::Row) {
            Doing::Naming(item) => {
                if answer.as_str().is_none() {
                    return Err(Halt::malformed(format!("a row named {answer:?}")));
                }
                self.label = answer;
                self.start(item)
            }
            Doing::Row => match cx.own.verdict.take() {
                None => {
                    self.ran += 1;
                    Ok(Took::More)
                }
                Some(Verdict::Assertion(failure)) => self.failed(cx, failure),
                early => {
                    self.early = early;
                    Ok(Took::Enough)
                }
            },
            Doing::Showing(rows, failure) => self.show(cx, rows, failure, Some(answer)),
        }
    }

    /// Goes on after a fault. One in a row's name fails the row, which does
    /// not run. Any other ends the statement.
    pub(crate) fn fail(&mut self, cx: &mut Cx<'_>, halt: Halt) -> Result<Took, Halt> {
        if let (Doing::Naming(_), Halt::Fault(fault)) = (&self.doing, &halt) {
            let expr = cx.program.str(self.statement.name_text);
            let line = self.statement.name_line.into();
            let failure = subtest_name_trap_failure(line, expr, &fault.to_string());
            return self.failed(cx, Box::new(failure));
        }
        self.close(cx);
        Err(halt)
    }

    fn failed(&mut self, cx: &mut Cx<'_>, failure: Box<AssertionFailure>) -> Result<Took, Halt> {
        let rows = Rows::new(self.caller, vec![std::mem::take(&mut self.label)]);
        self.show(cx, rows, failure, None)
    }

    fn show(
        &mut self,
        cx: &mut Cx<'_>,
        mut rows: Rows,
        failure: Box<AssertionFailure>,
        answer: Option<Value>,
    ) -> Result<Took, Halt> {
        match rows.step(cx, answer)? {
            Step::Done(texts) => {
                self.doing = Doing::Row;
                let (row, failure) = (texts.concat(), *failure);
                self.failed.push(SubtestFailure { row, failure });
                self.ran += 1;
                Ok(Took::More)
            }
            Step::Call(callee, args) => {
                self.doing = Doing::Showing(rows, failure);
                Ok(Took::Call(callee, args))
            }
        }
    }

    fn close(&mut self, cx: &mut Cx<'_>) {
        if let Some(counts) = self.counts.take() {
            let ran = if counts { self.ran } else { 0 };
            cx.own.captures.close_table(ran);
        }
    }

    /// Ends the statement, with a verdict unless every row passed.
    pub(crate) fn over(mut self, cx: &mut Cx<'_>) {
        self.close(cx);
        let expr = cx.program.str(self.statement.text);
        let line = self.statement.pos.line.into();
        cx.own.verdict = self.early.take().or_else(|| {
            let failure = subtests_failure(line, expr, self.total, self.failed);
            failure.map(|f| Verdict::Assertion(Box::new(f)))
        });
    }
}
