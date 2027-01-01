//! `assert`, `refute` and `testing.check`.
//!
//! The instruction judges its subject. A failure's report shows the operands
//! that `Record` instructions observed before it, each value as a row
//! ([`crate::render::row`]). Which operand a text belongs to, and whether two
//! Strings were compared, is read off the function's graph.

use nomi_image::{
    Assert, AssertKeyword, CalleeForm, CompareOp, Const, ConstKind, Func, FuncId, Instr, Record,
    RecordKind, StrId, Temp, Try, ValShape,
};
use nomi_report::{
    record_operand, replay_header, unquote_string_literal, AssertableDetails, AssertionFailure,
    Binding, Diff, Keyword, Observed, Site, Stage,
};
use nomi_rt::{Halt, Prelude, Step, Value, OPTION, RESULT};

use crate::failure::{self, Fields};
use crate::frame::Temps;
use crate::native::{Cx, Native, Next};
use crate::program::Program;
use crate::render::Rows;

/// Why a test's body does not get to its end.
#[derive(Debug)]
pub(crate) enum Verdict {
    Assertion(Box<AssertionFailure>),
    /// A `try` returned this value out of it.
    Early {
        line: i32,
        expr: String,
        value: Value,
    },
}

impl Verdict {
    /// The verdict of a `try` of `value`, which failed. One that carries a
    /// failed assertion is that assertion's.
    pub(crate) fn of_try(program: &Program, t: &Try, value: &Value) -> Result<Verdict, Halt> {
        let record = value.as_variant();
        let error = record.filter(|r| r.variant_of(RESULT).is_some());
        let error = error.and_then(|r| r.payload());
        if let Some(error) = error.filter(|e| failure::is_failure(e)) {
            return Ok(Verdict::Assertion(Box::new(failure::read(error)?)));
        }
        Ok(Verdict::Early {
            line: t.pos.line,
            expr: program.str(t.text).to_string(),
            value: value.clone(),
        })
    }

    /// What a function that is no test's body returns for it.
    pub(crate) fn returned(self, prelude: &Prelude) -> Value {
        match self {
            Verdict::Assertion(failed) => prelude.err(failure::value(prelude, &failed)),
            Verdict::Early { value, .. } => value,
        }
    }
}

/// What a call observed for its next assertion.
#[derive(Default)]
pub(crate) struct Trace {
    operands: Vec<Observed>,
    stages: Vec<Stage>,
}

/// Adds a value to the trace, by its row's text.
pub(crate) fn observe(
    program: &Program,
    func: &Func,
    record: &Record,
    text: &Value,
    trace: &mut Trace,
) -> Result<(), Halt> {
    let wrong = || Halt::malformed(format!("a row that reads {text:?}"));
    let value = text.as_str().ok_or_else(wrong)?;
    let expr = &**program.str(record.text);
    match record.kind {
        RecordKind::Stage => trace.stages.push(Stage {
            expr: expr.to_owned(),
            value: value.to_string(),
        }),
        RecordKind::Operand => {
            let suppress = record.suppress;
            let literal = suppress && literal_operand(func, record.val, expr).is_some();
            record_operand(&mut trace.operands, expr, value, suppress, literal);
        }
    }
    Ok(())
}

/// What an assertion's subject says.
enum Subject {
    /// The pattern of `assert pattern = value` did not match it.
    Mismatch,
    /// An Option or a Result, and whether it is the `Some` or the `Ok`.
    Shape(bool),
    Bool(bool),
    /// What its `Assertable` answered, `None` when it holds.
    Answered(Option<AssertableDetails>),
}

/// An assertion being judged. The values its report shows render first.
pub(crate) struct Judging {
    assert: Assert,
    home: FuncId,
    value: Value,
    subject: Subject,
    trace: Trace,
    rows: Rows,
}

impl Judging {
    /// `written` is the image's instruction and `assert` the linked one,
    /// whose temporaries are operands. `home` is the function that has its
    /// block, and `caller` the one that asserts.
    pub(crate) fn new(
        written: &Assert,
        assert: &Assert,
        temps: &Temps<'_>,
        (home, caller): (FuncId, FuncId),
        trace: Trace,
    ) -> Result<Judging, Halt> {
        let value = temps.get(assert.subj)?;
        let answer = match assert.answer {
            Temp::NONE => None,
            answer => Some(temps.get(answer)?),
        };
        let subject = subject(assert, value, answer)?;
        let mut shown = Vec::new();
        if let Some(binding) = &assert.binding {
            shown.push(temps.get(binding.val)?.clone());
            for stage in binding.stages.iter() {
                shown.push(temps.get(stage.val)?.clone());
            }
        }
        let mut judging = Judging {
            assert: written.clone(),
            home,
            value: value.clone(),
            subject,
            trace,
            rows: Rows::new(caller, Vec::new()),
        };
        if judging.shows_subject() {
            shown.push(judging.value.clone());
        }
        judging.rows = Rows::new(caller, shown);
        Ok(judging)
    }

    fn site<'p>(&self, program: &'p Program) -> Site<'p> {
        let keyword = match (&self.subject, self.assert.kw) {
            (Subject::Mismatch, _) | (_, AssertKeyword::Assert) => Keyword::Assert,
            (_, AssertKeyword::Refute) => Keyword::Refute,
            (_, AssertKeyword::Check) => Keyword::Check,
        };
        Site {
            line: self.assert.pos.line.into(),
            keyword,
            expr: program.str(self.assert.text),
        }
    }

    /// Whether the report shows the subject: when nothing else says what an
    /// Option or a Result is, and at the end of a `check`'s pipe.
    fn shows_subject(&self) -> bool {
        let refute = self.assert.kw == AssertKeyword::Refute;
        let (failed, shape) = match &self.subject {
            Subject::Mismatch => return true,
            Subject::Shape(held) => (*held == refute, true),
            Subject::Bool(held) => (*held == refute, false),
            Subject::Answered(details) => (details.is_none() == refute, false),
        };
        failed && (shape || !self.trace.stages.is_empty())
    }

    /// The failure, when it failed. `texts` are the rows' texts.
    fn judge(&mut self, program: &Program, texts: Vec<String>) -> Option<AssertionFailure> {
        let str = |id: StrId| program.str(id).to_string();
        let mut texts = texts.into_iter();
        let mut next = || texts.next().unwrap_or_default();
        let binding = self.assert.binding.as_ref().map(|b| Binding {
            name: str(b.name),
            expr: str(b.expr),
            value: next(),
            pipeline: b
                .stages
                .iter()
                .map(|stage| Stage {
                    expr: str(stage.text),
                    value: next(),
                })
                .collect(),
        });
        let shown = next();
        let site = self.site(program);
        let Trace { operands, stages } = std::mem::take(&mut self.trace);
        let values = operands.clone();
        let mut failure = match std::mem::replace(&mut self.subject, Subject::Mismatch) {
            Subject::Mismatch => {
                return Some(site.failure("pattern did not match", &shown, binding, Vec::new()));
            }
            Subject::Shape(held) if site.holds(held) => return None,
            Subject::Shape(_) => site.shape_failure(&shown, binding, values),
            Subject::Bool(held) => site.judge_bool(held, binding, values)?,
            Subject::Answered(details) => site.judge_assertable(details, binding, values)?,
        };
        let graph = Graph {
            program,
            func: &program.image[self.home],
        };
        let literal = match failure.diff.take() {
            // A failed `refute` means that the two were equal.
            None if site.keyword == Keyword::Refute => None,
            None => graph
                .string_diff(&self.assert, &operands)
                .map(|(diff, expected)| {
                    failure.diff = Some(diff);
                    expected
                }),
            Some(diff) => {
                let (diff, script) = graph.replay_diff(&self.assert, &self.value, diff);
                failure.diff = Some(diff);
                script
            }
        };
        if let (Some(diff), Some(literal)) = (&failure.diff, literal) {
            // The diff numbers the literal's lines, so the assertion shows it
            // collapsed.
            let [before, after] = [literal.before, literal.after].map(|id| &**program.str(id));
            if !before.is_empty() || !after.is_empty() {
                failure.expr = format!("{before}{}{after}", diff.view().elided_literal());
            }
        }
        if !stages.is_empty() {
            failure.values.push(Observed {
                expr: site.expr.to_owned(),
                value: shown,
                pipeline: stages,
            });
        }
        Some(failure)
    }
}

impl Native for Judging {
    fn resume(&mut self, cx: &mut Cx<'_>, answer: Option<Value>) -> Result<Next, Halt> {
        let texts = match self.rows.step(cx, answer)? {
            Step::Done(texts) => texts,
            Step::Call(callee, args) => return Ok(Step::Call(callee, args)),
        };
        let checks = self.site(cx.program).keyword == Keyword::Check;
        let failed = self.judge(cx.program, texts);
        let prelude = &cx.program.prelude;
        Ok(Step::Done(match failed {
            None if checks => prelude.ok(std::mem::take(&mut self.value)),
            Some(failed) if checks => prelude.err(failure::value(prelude, &failed)),
            None => Value::Unit,
            Some(failed) => {
                cx.own.verdict = Some(Verdict::Assertion(Box::new(failed)));
                Value::Unit
            }
        }))
    }
}

fn subject(assert: &Assert, value: &Value, answer: Option<&Value>) -> Result<Subject, Halt> {
    if assert.mismatch {
        return Ok(Subject::Mismatch);
    }
    if let Some(record) = value.as_variant() {
        let variant = record.variant_of(OPTION);
        if let Some(variant) = variant.or_else(|| record.variant_of(RESULT)) {
            return Ok(Subject::Shape(matches!(variant, "Some" | "Ok")));
        }
    }
    if let Some(answer) = answer {
        return details(answer).map(Subject::Answered);
    }
    let wrong = || Halt::malformed(format!("an assertion of {value:?}"));
    value.as_bool().map(Subject::Bool).ok_or_else(wrong)
}

/// What `Assertable.failure` answered.
fn details(answer: &Value) -> Result<Option<AssertableDetails>, Halt> {
    let option = answer.as_variant();
    let option = option.filter(|r| r.variant_of(OPTION).is_some());
    let wrong = || Halt::malformed(format!("Assertable.failure answered {answer:?}"));
    let Some(details) = option.ok_or_else(wrong)?.payload() else {
        return Ok(None);
    };
    let details = Fields::of(details, "assertions.AssertionDetails")?;
    Ok(Some(AssertableDetails {
        reason: details.text("reason")?,
        actual: details.optional_text("actual")?.unwrap_or_default(),
        expected: details.optional_text("expected")?,
        details: details.details()?,
    }))
}

/// The instruction that defines a temporary.
fn definition(func: &Func, temp: Temp) -> Option<&Instr> {
    let defined = func.defs.get(temp.0 as usize).copied().flatten();
    defined.and_then(|id| func.instr(id))
}

/// The constant that an observed operand was written as, or `None` when it is
/// no literal: a name can be bound to a constant too, and its text says so.
fn literal_operand<'f>(func: &'f Func, temp: Temp, text: &str) -> Option<&'f Const> {
    let Some(Instr::Const(constant)) = definition(func, temp) else {
        return None;
    };
    if !matches!(
        constant.kind,
        ConstKind::Bool
            | ConstKind::Int
            | ConstKind::Float
            | ConstKind::Decimal
            | ConstKind::String
    ) {
        return None;
    }
    let text = text.strip_prefix('-').unwrap_or(text);
    let written = match text.bytes().next()? {
        b'"' => true,
        // One numeric token: `1_000`, `-3`, and not `1 + 2`.
        b'0'..=b'9' => !text.contains([' ', '\t', '\n', '(', ')']),
        _ => false,
    };
    written.then_some(constant)
}

/// The function an assertion stands in, asked how its subject was made.
struct Graph<'p> {
    program: &'p Program,
    func: &'p Func,
}

impl<'p> Graph<'p> {
    fn str(&self, id: StrId) -> &'p str {
        self.program.str(id)
    }

    /// The instruction that made an assertion's subject. The compiler copies
    /// a subject that has effects.
    fn subject(&self, assert: &Assert) -> Option<&'p Instr> {
        match definition(self.func, assert.subj) {
            Some(Instr::Copy(copy)) => definition(self.func, copy.src),
            made => made,
        }
    }

    /// What observed the operand `temp`.
    fn operand(&self, temp: Temp) -> Option<&'p Record> {
        let instrs = self.func.blocks.iter().flat_map(|b| b.instrs.iter());
        let mut last_first = instrs.rev();
        last_first.find_map(|instr| match instr {
            Instr::Record(r) if r.kind == RecordKind::Operand && r.val == temp => Some(r),
            _ => None,
        })
    }

    /// The line diff of a failed `assert a == b` of two Strings, and what
    /// observed the expected one.
    fn string_diff(&self, assert: &Assert, operands: &[Observed]) -> Option<(Diff, &'p Record)> {
        let Some(Instr::Compare(compare)) = self.subject(assert) else {
            return None;
        };
        if compare.rank || compare.op != CompareOp::Eq || compare.shape != ValShape::String {
            return None;
        }
        let (lhs, rhs) = (self.operand(compare.lhs)?, self.operand(compare.rhs)?);
        let (left, right) = (self.str(lhs.text), self.str(rhs.text));
        let whole = format!("{left} == {right}");
        // The comparison can be a part of the subject: `a == b and c`.
        if left.is_empty()
            || right.is_empty()
            || !same_ignoring_line_indent(self.str(assert.text), &whole)
        {
            return None;
        }
        let actual = self.operand_string(compare.lhs, left, operands)?;
        let expected = self.operand_string(compare.rhs, right, operands)?;
        let mut diff = Diff::new(left, &actual, right, &expected)?;
        diff.expected_line = self.literal_first_line(rhs, &expected);
        Some((diff, rhs))
    }

    /// The String that a compared operand held: a literal's own, whose row is
    /// not kept, or what its row says.
    fn operand_string(&self, temp: Temp, text: &str, operands: &[Observed]) -> Option<String> {
        if let Some(constant) = literal_operand(self.func, temp, text) {
            let string = constant.kind == ConstKind::String;
            return string.then(|| self.str(constant.text).to_owned());
        }
        let mut rows = operands.iter().rev();
        let row = rows.find(|row| row.expr == text && row.pipeline.is_empty())?;
        String::from_utf8(unquote_string_literal(row.value.as_bytes())?).ok()
    }

    /// The diff of a failed `io.replay`, which names the function it ran and
    /// the script's source lines when the subject is the call itself. Any
    /// other `Assertable`'s diff stays as it is.
    fn replay_diff(
        &self,
        assert: &Assert,
        subject: &Value,
        mut diff: Diff,
    ) -> (Diff, Option<&'p Record>) {
        if subject.as_struct("io.Replayed").is_none() {
            return (diff, None);
        }
        diff.header = replay_header("");
        let Some(Instr::Call(call)) = self.subject(assert) else {
            return (diff, None);
        };
        let (CalleeForm::Direct, [script, run]) = (call.form, &call.args[..]) else {
            return (diff, None);
        };
        if let Some(run) = self.operand(*run) {
            diff.header = replay_header(self.str(run.text));
        }
        let script = self.operand(*script);
        if let Some(script) = script {
            diff.expected_line = self.literal_first_line(script, &diff.expected);
        }
        (diff, script)
    }

    /// The source line that the first line of `value` is written on, when
    /// `record` observed a `"""` literal with the same lines, and 0 otherwise.
    /// The literal's last line is the one above its closing quotes, where the
    /// record ends.
    fn literal_first_line(&self, record: &Record, value: &str) -> usize {
        let (text, pos) = (self.str(record.text), record.pos);
        let first = || {
            let quoted = pos.end_line > pos.line && text.ends_with("\"\"\"");
            let inside = text.strip_prefix("\"\"\"").filter(|_| quoted)?;
            let (_, inside) = inside.split_once('\n')?;
            let (body, _) = inside.rsplit_once('\n')?;
            let lines = i32::try_from(body.matches('\n').count() + 1).ok()?;
            let first = pos.end_line - lines;
            let same = first >= pos.line && line_count(body) == line_count(value);
            usize::try_from(first).ok().filter(|_| same)
        };
        first().unwrap_or(0)
    }
}

/// Whether two texts are the same but for how far each line is indented. An
/// operand's text stands on its own, and the assertion's indents a literal of
/// several lines by where it starts.
fn same_ignoring_line_indent(a: &str, b: &str) -> bool {
    let lines =
        |text| str::split(text, '\n').map(|line: &str| line.trim_start_matches([' ', '\t']));
    lines(a).eq(lines(b))
}

/// How many lines a text holds. A newline at its end ends the last one.
fn line_count(text: &str) -> usize {
    text.split_inclusive('\n').count()
}
