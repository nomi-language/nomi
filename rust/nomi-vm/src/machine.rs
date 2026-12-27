//! The machine: one loop over the innermost frame.

use nomi_image::{Call, FuncId, Instr, Pos, Temp, Term, Todo};
use nomi_rt::{Fault, Halt, Step, Value, OPTION, RESULT};

use crate::assertion::{self, Verdict};
use crate::frame::{Activation, Deferred, End, Frame, Paused, Ready, Stack, Temps};
use crate::link::{Link, Target};
use crate::native::{Answer, Cx, Next};
use crate::once::{Binding, Read};
use crate::output::Output;
use crate::program::Program;
use crate::scope::{Callee, Runs, Scope, Within};
use crate::subtests::{self, RowCount};
use crate::{arith, compare, control, function, iter, parts, render};

/// How many Nomi calls may be in progress (`MaxCallDepth` in rt/trap.go).
pub(crate) const MAX_DEPTH: u32 = 100_000;

/// Why a call did not answer.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Stop {
    Halt(Halt),
    /// It took more steps than it was allowed.
    OverBudget,
}

/// One run of a program.
pub(crate) struct Machine<'p> {
    pub(crate) cx: Cx<'p>,
    pub(crate) stack: Stack,
    steps_left: u64,
}

/// What an instruction or a terminator comes to.
enum Flow {
    /// The instruction is over and wrote nothing.
    Next,
    Answer(Answer),
    Goto(nomi_image::BlockId),
    Call(Callee, Vec<Value>),
    /// Runs what a `defer` registered.
    Cleanup(Deferred),
    /// The call is over.
    End(End),
}

/// What the frame on top of the stack is given.
enum Given {
    /// The answer of what it waits for.
    Answer(Value),
    /// An element of the walk it waits for.
    Element(Paused, Value),
}

/// Who took it.
enum Taken {
    /// An operation, which came to this.
    Native(Next),
    Nomi,
    /// No frame waits. The outermost call has its answer.
    Outside(Value),
}

/// What a step comes to: the outermost call's answer once it has one, or why
/// the innermost call cannot go on.
type Progress = Result<Option<Value>, Halt>;

impl<'p> Machine<'p> {
    pub(crate) fn new(program: &'p Program, steps: u64) -> Machine<'p> {
        Machine {
            cx: Cx {
                program,
                bindings: vec![Binding::Unread; program.bindings()],
                output: Output::default(),
                captures: Vec::new(),
                opened: 0,
                verdict: None,
                rows: RowCount::default(),
                app: None,
                boot_cleanup: Vec::new(),
                embedded: Vec::new(),
                walks: 0,
            },
            stack: Stack::default(),
            steps_left: steps,
        }
    }

    /// Runs a function to its answer.
    pub(crate) fn call(&mut self, func: FuncId, args: Vec<Value>) -> Result<Value, Stop> {
        self.finish(Ready::Nomi(func.into(), args))
    }

    /// Runs a call to its answer.
    pub(crate) fn finish(&mut self, call: Ready) -> Result<Value, Stop> {
        let mut progress = self.begin(call);
        loop {
            match progress {
                Ok(Some(answer)) => return Ok(answer),
                Ok(None) if self.steps_left == 0 => return Err(Stop::OverBudget),
                Ok(None) => {
                    self.steps_left -= 1;
                    progress = self.step();
                }
                Err(halt) => progress = self.fail(halt).map_err(Stop::Halt)?,
            }
        }
    }

    /// Starts a call. Answers its value when the engine has it at once.
    fn begin(&mut self, call: Ready) -> Progress {
        match call {
            Ready::Nomi(callee, args) => self.go_on(Step::Call(callee, args)),
            Ready::Native(native, pos, args) => {
                let answer = native(&mut self.cx, pos, args)?;
                self.accept(answer)
            }
        }
    }

    /// Puts an operation that waits for a function on the stack, and the
    /// function above it.
    fn accept(&mut self, answer: Answer) -> Progress {
        match answer {
            Answer::Value(value) => Ok(Some(value)),
            Answer::Wait(op, callee, args) => {
                self.stack.wait(op);
                self.go_on(Step::Call(callee, args))
            }
        }
    }

    /// Starts a call from the innermost Nomi call in progress. A call that no
    /// frame starts for answers what the top of the stack is given.
    fn enter(&mut self, callee: Callee, mut args: Vec<Value>) -> Result<Option<Given>, Halt> {
        let test = matches!(callee.runs, Runs::Test(_));
        let (func, walk) = match callee.runs {
            Runs::Func(func) | Runs::Test(func) => (func, None),
            Runs::Walk(func, walk) => (func, Some(walk)),
            Runs::Yield(walk) => {
                let item = args.pop().unwrap_or_default();
                return Ok(Some(match self.stack.pause(walk)? {
                    Some(paused) => Given::Element(paused, item),
                    None => Given::Answer(Value::Bool(false)),
                }));
            }
            Runs::Paused(paused) => {
                let more = args.pop().unwrap_or_default();
                self.stack.resume(match more {
                    Value::Bool(true) => paused,
                    _ => paused.stopped(),
                });
                return Ok(Some(Given::Answer(more)));
            }
            Runs::Failed(paused, fault) => {
                self.stack.resume(paused.crossed());
                return Err(Halt::Fault(fault));
            }
        };
        let depth = self.stack.activation().map_or(0, |at| at.depth);
        if depth >= MAX_DEPTH {
            let text = format!("stack overflow: more than {MAX_DEPTH} nested calls");
            return Err(Halt::Fault(Fault::new(text)));
        }
        if let Some(walk) = walk {
            self.stack.walk(walk);
        }
        self.activate(func, callee.within, args, depth + 1, None)?;
        if let Some(Frame::Nomi(at)) = self.stack.top() {
            at.test = test;
        }
        Ok(None)
    }

    fn activate(
        &mut self,
        func: FuncId,
        within: Within,
        args: Vec<Value>,
        depth: u32,
        entry_line: Option<i32>,
    ) -> Result<(), Halt> {
        let code = self.cx.program.code(func)?;
        let mut scope = self.scope().of_call(within);
        if code.boot {
            scope = scope.unkept();
        }
        self.stack.enter(func, code, args, depth, entry_line, scope)
    }

    /// The scope a call made now is made from.
    fn scope(&mut self) -> Scope {
        match self.stack.context() {
            Some(context) => context.scope.clone(),
            None => Scope::new(self.cx.app.clone()),
        }
    }

    /// Runs one instruction or terminator, or what is next of a call that is
    /// leaving. Answers the call's value when the outermost frame returns.
    fn step(&mut self) -> Progress {
        let Some(&at) = self.stack.activation() else {
            return Err(Halt::malformed("a step with no call in progress"));
        };
        if at.leaving {
            return self.leave(&at);
        }
        match self.run(&at)? {
            Flow::Next => self.advance(&at, None)?,
            Flow::Answer(answer) => {
                if let Some(value) = self.accept(answer)? {
                    self.advance(&at, Some(value))?;
                }
            }
            Flow::Goto(block) => {
                if let Some(Frame::Nomi(top)) = self.stack.top() {
                    top.block = block.0 as usize;
                    top.index = 0;
                }
            }
            Flow::Call(callee, args) => {
                self.go_on(Step::Call(callee, args))?;
            }
            Flow::Cleanup(deferred) => {
                if let Some(value) = self.clean(deferred)? {
                    self.advance(&at, Some(value))?;
                }
            }
            Flow::End(end) => return self.end(&at, end),
        }
        Ok(None)
    }

    /// Writes the current instruction's answer and goes to the next one, or
    /// ends the call when the answer came with a verdict. A call that is
    /// leaving stays where it is.
    fn advance(&mut self, at: &Activation, answer: Option<Value>) -> Result<(), Halt> {
        if at.leaving {
            return Ok(());
        }
        if let Some(verdict) = self.cx.verdict.take() {
            return self.close(
                at,
                match at.test {
                    true => End::Verdict(verdict),
                    // A function's failed assertion is what it returns.
                    false => End::Return(verdict.returned(&self.cx.program.prelude)),
                },
            );
        }
        if let Some(value) = answer {
            match (self.instr(at), self.stack.context()) {
                (Some(Instr::Record(record)), Some(context)) => {
                    let func = &self.cx.program.image[at.func];
                    let trace = &mut context.trace;
                    assertion::observe(self.cx.program, func, record, &value, trace)?;
                }
                (instr, _) => {
                    let dst = instr.map_or(Temp::NONE, destination);
                    self.stack.write(at, dst, value)?;
                }
            }
        }
        if let Some(Frame::Nomi(top)) = self.stack.top() {
            top.index += 1;
        }
        Ok(())
    }

    /// Ends the frame on top of the stack with its answer.
    fn answered(&mut self, value: Value) -> Progress {
        self.go_on(Step::Done(value))
    }

    /// Goes on with what the frame on top of the stack came to, until a
    /// function runs.
    fn go_on(&mut self, mut next: Next) -> Progress {
        loop {
            let given = match next {
                Step::Call(callee, args) => match self.enter(callee, args)? {
                    Some(given) => given,
                    None => return Ok(None),
                },
                Step::Done(value) => {
                    self.stack.pop();
                    Given::Answer(value)
                }
            };
            next = match self.give(given)? {
                Taken::Native(next) => next,
                Taken::Nomi => return Ok(None),
                Taken::Outside(value) => return Ok(Some(value)),
            };
        }
    }

    fn give(&mut self, given: Given) -> Result<Taken, Halt> {
        Ok(match (self.stack.top(), given) {
            (Some(Frame::Native(op)), Given::Answer(value)) => {
                Taken::Native(op.resume(&mut self.cx, Some(value))?)
            }
            (Some(Frame::Native(op)), Given::Element(walk, item)) => {
                Taken::Native(op.element(&mut self.cx, walk, item)?)
            }
            (Some(Frame::Nomi(at)), Given::Answer(value)) => {
                let at = *at;
                self.advance(&at, Some(value))?;
                Taken::Nomi
            }
            (None, Given::Answer(value)) => Taken::Outside(value),
            (_, Given::Element(..)) => return Err(Halt::malformed("a walk that nothing drives")),
        })
    }

    /// Ends the innermost call, after what it deferred (`finish` and
    /// `transfer` in internal/vm/exec.go).
    fn end(&mut self, at: &Activation, end: End) -> Progress {
        self.close(at, end)?;
        self.leave(at)
    }

    /// Settles how the innermost call ends. What it deferred is still to run.
    fn close(&mut self, at: &Activation, end: End) -> Result<(), Halt> {
        let Some(context) = self.stack.context() else {
            return Err(Halt::malformed("the end of no call"));
        };
        if !context.deferred.is_empty() {
            let keeps_errors = match &end {
                End::Return(value) => failed(value) == Some(true),
                End::Fault(_) | End::Verdict(_) => true,
                End::Tail(..) => false,
            };
            context.deferred.retain(|d| keeps_errors || !d.on_error);
            let boot = self.cx.program.code(at.func).is_ok_and(|code| code.boot);
            if boot && !matches!(end, End::Fault(_)) {
                self.cx.boot_cleanup.append(&mut context.deferred);
            }
        }
        context.end = end;
        if let Some(Frame::Nomi(top)) = self.stack.top() {
            top.leaving = true;
        }
        Ok(())
    }

    /// Runs the next call that a call that is leaving deferred, or ends it.
    fn leave(&mut self, at: &Activation) -> Progress {
        let Some(context) = self.stack.context() else {
            return Err(Halt::malformed("the end of no call"));
        };
        if let Some(deferred) = context.deferred.pop() {
            self.clean(deferred)?;
            return Ok(None);
        }
        match std::mem::replace(&mut context.end, End::Return(Value::Unit)) {
            End::Return(value) => self.answered(value),
            End::Fault(fault) => {
                self.stack.pop();
                Err(Halt::Fault(fault))
            }
            End::Tail(callee, args) => self.replace(at, callee, args).map(|()| None),
            End::Verdict(verdict) => {
                self.cx.verdict = Some(verdict);
                self.answered(Value::Unit)
            }
        }
    }

    /// Starts a deferred call.
    fn clean(&mut self, deferred: Deferred) -> Progress {
        if let Some(context) = self.stack.context() {
            context.cleaning = deferred.line;
        }
        self.begin(deferred.call)
    }

    /// Runs a call in the place of the frame that makes it.
    fn replace(&mut self, at: &Activation, callee: Callee, args: Vec<Value>) -> Result<(), Halt> {
        let Runs::Func(func) = callee.runs else {
            return Err(Halt::malformed("a tail call of no function"));
        };
        let image = &self.cx.program.image;
        let entry_line = if !image[func].pos.stdlib {
            None
        } else if image[at.func].pos.stdlib {
            at.entry_line
        } else {
            let site = self.site(at);
            match site.stdlib {
                true => at.entry_line,
                false => Some(site.line),
            }
        };
        let within = Within::Scope(self.scope().of_call(callee.within));
        self.stack.vacate();
        self.activate(func, within, args, at.depth, entry_line)
    }

    /// Takes a halt out through the calls in progress, up to one that goes
    /// on after it: a native operation that answers for a failure, or a call
    /// that has deferred others. An `Err` has ended them all.
    fn fail(&mut self, halt: Halt) -> Result<Progress, Halt> {
        let mut fault = match halt {
            Halt::Fault(fault) => fault,
            Halt::Malformed(what) => {
                let place = self.stack.activation().map(|at| {
                    let name = &**self.cx.program.func_name(at.func);
                    format!("{name}, block {}, instruction {}: ", at.block, at.index)
                });
                self.stack = Stack::default();
                return Err(Halt::Malformed(place.unwrap_or_default() + &what));
            }
            unsupported => {
                self.stack = Stack::default();
                return Err(unsupported);
            }
        };
        loop {
            let at = match self.stack.top() {
                None => return Err(Halt::Fault(fault)),
                Some(Frame::Nomi(at)) => *at,
                Some(Frame::Native(op)) => match op.fail(&mut self.cx, fault) {
                    Ok(next) => return Ok(self.go_on(next)),
                    Err(Halt::Fault(passed)) => {
                        self.stack.pop();
                        self.stack.uncross();
                        fault = passed;
                        continue;
                    }
                    Err(halt) => return Ok(Err(halt)),
                },
            };
            if at.leaving {
                self.cleanup_failed(fault);
                return Ok(Ok(None));
            }
            if !self.stack.crossed() {
                fault = self.pass(&at, fault)?;
            }
            if self.stack.context().is_some_and(|c| !c.deferred.is_empty()) {
                return Ok(self.end(&at, End::Fault(fault)));
            }
            self.stack.pop();
        }
    }

    /// Adds the fault of a deferred call to how its caller ends. A fault that
    /// only crosses the caller keeps its text.
    fn cleanup_failed(&mut self, fault: Fault) {
        if self.stack.crossed() {
            return;
        }
        if let Some(context) = self.stack.context() {
            let cleanup = fault.of_cleanup(context.cleaning);
            let end = std::mem::replace(&mut context.end, End::Return(Value::Unit));
            context.end = match end {
                End::Fault(first) => End::Fault(first.and_cleanup(&cleanup)),
                End::Return(_) | End::Tail(..) => End::Fault(cleanup),
                // The report is the test's own failure.
                End::Verdict(verdict) => End::Verdict(verdict),
            };
        }
    }

    /// Places a fault as it leaves a call (`place` and `leaving` in
    /// internal/vm/stdlibfault.go).
    fn pass(&mut self, at: &Activation, mut fault: Fault) -> Result<Fault, Halt> {
        let blocks = &self.cx.program.image[at.func].blocks;
        if blocks.get(at.block).is_some_and(|b| b.fault.is_some()) {
            self.stack = Stack::default();
            return Err(Halt::unsupported("fault edge"));
        }
        let instr = self.instr(at);
        if let (Some(Instr::RunDefer(_)), Some(context)) = (instr, self.stack.context()) {
            fault = fault.of_cleanup(context.cleaning);
        }
        let site = self.site(at);
        fault.pass(
            site.line,
            site.stdlib,
            matches!(instr, Some(Instr::Todo(_))),
        );
        if let Some(line) = at.entry_line {
            fault.place(line);
        }
        Ok(fault)
    }

    fn instr(&self, at: &Activation) -> Option<&'p Instr> {
        let block = self.cx.program.image[at.func].blocks.get(at.block)?;
        block.instrs.get(at.index)
    }

    /// Where a call stands.
    fn site(&self, at: &Activation) -> Pos {
        let func = &self.cx.program.image[at.func];
        let term = || {
            let block = func.blocks.get(at.block)?;
            Some(match block.term.as_ref()? {
                Term::Jump(t) => t.pos,
                Term::Branch(t) => t.pos,
                Term::Return(t) => t.pos,
            })
        };
        let pos = self.instr(at).map(position).or_else(term);
        pos.unwrap_or(func.pos)
    }

    /// Runs the instruction `at` stands at, or its block's terminator.
    fn run(&mut self, at: &Activation) -> Result<Flow, Halt> {
        let program = self.cx.program;
        let func = &program.image[at.func];
        let code = program.code(at.func)?;
        let (Some(block), Some(links)) = (func.blocks.get(at.block), code.blocks.get(at.block))
        else {
            return Err(Halt::malformed(format!("no block b{}", at.block)));
        };
        let (Some(instr), Some(link)) = (block.instrs.get(at.index), links.get(at.index)) else {
            return self.terminate(at, block.term.as_ref());
        };
        let temps = self.stack.temps(at);
        let value = match (instr, link) {
            (_, Link::Stop(halt)) => return Err(halt.clone()),
            (_, Link::Value(value)) => value.clone(),
            (_, Link::Local(temp)) => temps.get(*temp)?.clone(),
            (_, &Link::Binding(binding)) => {
                return self.cx.start(Read { binding }).map(Flow::Answer)
            }
            (Instr::Make(make), Link::Make(plan)) => {
                return plan.run(&mut self.cx, make, temps).map(Flow::Answer);
            }
            (Instr::Call(call), Link::Call { target, tail }) => {
                return match ready(program, call, target, temps)? {
                    Ready::Nomi(callee, args)
                        if *tail && !at.test && matches!(callee.runs, Runs::Func(_)) =>
                    {
                        Ok(Flow::End(End::Tail(callee, args)))
                    }
                    Ready::Nomi(callee, args) => Ok(Flow::Call(callee, args)),
                    Ready::Native(native, pos, args) => {
                        native(&mut self.cx, pos, args).map(Flow::Answer)
                    }
                };
            }
            (Instr::Defer(defer), Link::Defer(target)) => {
                let mut call = ready(program, &defer.call, target, temps)?;
                let deferred = self.stack.context();
                let context = deferred.ok_or_else(|| Halt::malformed("a defer in no call"))?;
                if let Ready::Nomi(callee, _) = &mut call {
                    // It has the app fields in force here.
                    let within = std::mem::replace(&mut callee.within, Within::Caller);
                    callee.within = Within::Scope(context.scope.of_call(within));
                }
                context.deferred.push(Deferred {
                    id: defer.id,
                    line: defer.call.pos.line,
                    on_error: defer.on_error,
                    call,
                });
                return Ok(Flow::Next);
            }
            (Instr::RunDefer(run), _) => {
                let last = self.stack.context().and_then(|c| c.deferred.pop());
                return match last.filter(|d| d.id == run.id) {
                    Some(d) if d.on_error => Ok(Flow::Next),
                    Some(d) => Ok(Flow::Cleanup(d)),
                    None => Err(Halt::malformed("the end of a defer that is not the last")),
                };
            }
            (Instr::FuncValue(f), _) => {
                let captures = temps.all(&f.captures)?;
                let scope = f.keeps.then(|| self.scope());
                let scope = scope.as_ref();
                function::value(program, f.body, f.self_capture, captures, scope)?
            }
            (_, Link::Keeping(body)) => {
                let scope = self.scope();
                function::value(program, *body, false, Vec::new(), Some(&scope))?
            }
            (_, Link::AppField(name)) => self.scope().field(name)?,
            (Instr::Store(store), Link::Replace(name)) => {
                let value = temps.get(store.src)?.clone();
                if let Some(context) = self.stack.context() {
                    context.scope.replace(name, value)?;
                }
                return Ok(Flow::Next);
            }
            (Instr::Store(store), Link::Saved) => {
                let saved = temps.get(store.src)?.clone();
                if let Some(context) = self.stack.context() {
                    context.scope.restore(&saved)?;
                }
                return Ok(Flow::Next);
            }
            (_, Link::Saved) => self.scope().save(),
            (_, Link::Embedded(file)) => {
                let handle = self.cx.embed(file.clone());
                Value::Int((handle as i64).into())
            }
            (Instr::Render(render), Link::Render(parts)) => {
                let value = temps.get(render.src)?;
                return render::run(&mut self.cx, parts, value, at.func).map(Flow::Answer);
            }
            (Instr::Compare(c), _) => {
                return compare::run(&mut self.cx, c, temps).map(Flow::Answer);
            }
            (Instr::Iter(n), _) => {
                return iter::run(&mut self.cx, n, temps, at.func).map(Flow::Answer);
            }
            (Instr::CtlRead(read), _) => control::read(temps.get(read.src)?, read.part)?,
            (Instr::Copy(copy), _) => temps.get(copy.src)?.clone(),
            (Instr::Bind(bind), _) => temps.get(bind.src)?.clone(),
            (Instr::Slot(_), _) => return Ok(Flow::Next),
            (Instr::Arith(a), _) => arith::run(a, temps)?,
            (Instr::Not(not), _) => Value::Bool(!temps.bool(not.val)?),
            (Instr::Concat(concat), _) => {
                let mut out = String::new();
                for &part in concat.parts.iter() {
                    let part = temps.get(part)?;
                    let wrong = || Halt::malformed(format!("{part:?} where a String belongs"));
                    out.push_str(part.as_str().ok_or_else(wrong)?);
                }
                Value::string(out)
            }
            (Instr::Match(m), _) => {
                let subject = program.temp_type(func, m.subj);
                Value::Bool(parts::matches(program, m, subject, temps)?)
            }
            (Instr::Proj(proj), _) => parts::project(program, proj, temps)?,
            (Instr::Try(t), _) => {
                let value = temps.get(t.src)?;
                return match failed(value) {
                    Some(true) if at.test => {
                        let verdict = Verdict::of_try(program, t, value)?;
                        Ok(Flow::End(End::Verdict(verdict)))
                    }
                    Some(true) => Ok(Flow::End(End::Return(value.clone()))),
                    Some(false) => Ok(Flow::Next),
                    None => Err(Halt::malformed(format!("try of {value:?}"))),
                };
            }
            (Instr::Record(record), _) => {
                let value = temps.get(record.val)?;
                return render::row(&mut self.cx, value, at.func).map(Flow::Answer);
            }
            (Instr::Assert(assert), _) => {
                let trace = self.stack.context().map(|c| std::mem::take(&mut c.trace));
                let trace = trace.unwrap_or_default();
                let temps = self.stack.temps(at);
                let judging = assertion::Judging::new(assert, temps, at.func, trace)?;
                return self.cx.start(judging).map(Flow::Answer);
            }
            (Instr::Subtests(n), _) => {
                return subtests::run(&mut self.cx, n, temps, at.func).map(Flow::Answer);
            }
            (Instr::NoMatch(_), _) => {
                return Err(Halt::Fault(Fault::new("no matching case branch")));
            }
            (Instr::Todo(todo), _) => return Err(Halt::Fault(reached(program, todo))),
            (Instr::Unreachable(u), _) => {
                let text = format!("unreachable: {}", &**program.str(u.reason));
                return Err(Halt::Fault(Fault::new(text)));
            }
            (_, _) => {
                return Err(Halt::malformed(format!("{} did not link", instr.kind())));
            }
        };
        Ok(Flow::Answer(Answer::Value(value)))
    }

    /// Runs a block's terminator.
    fn terminate(&self, at: &Activation, term: Option<&Term>) -> Result<Flow, Halt> {
        let temps = self.stack.temps(at);
        match term {
            Some(Term::Jump(jump)) => Ok(Flow::Goto(jump.target)),
            Some(Term::Branch(branch)) => Ok(Flow::Goto(match temps.bool(branch.cond)? {
                true => branch.if_true,
                false => branch.if_false,
            })),
            Some(Term::Return(ret)) => {
                let value = match ret.has_val {
                    true => temps.get(ret.val)?.clone(),
                    false => Value::Unit,
                };
                Ok(Flow::End(End::Return(control::answer(ret.ctl, value)?)))
            }
            None => Err(Halt::malformed("a block with no end")),
        }
    }
}

/// Reads a call's operands and settles what it reaches.
fn ready(program: &Program, call: &Call, target: &Target, temps: Temps<'_>) -> Result<Ready, Halt> {
    let args = temps.all(&call.args)?;
    Ok(match target {
        Target::Direct(func) => Ready::Nomi((*func).into(), args),
        Target::Dispatched => {
            let (func, args) = dispatch(program, call, args)?;
            Ready::Nomi(func.into(), args)
        }
        Target::Indirect => {
            let (callee, args) = function::call(temps.get(call.func)?, args)?;
            Ready::Nomi(callee, args)
        }
        Target::Native(native) => Ready::Native(native.clone(), call.pos, args),
    })
}

/// Selects a dispatched call's function by its receiver. The function takes
/// what a box holds wherever it takes a value of a declared type.
fn dispatch(
    program: &Program,
    call: &Call,
    mut args: Vec<Value>,
) -> Result<(FuncId, Vec<Value>), Halt> {
    let method = call.callee.map(|sym| (sym, &**program.symbol(sym)));
    let receiver = usize::try_from(call.key_at).ok().and_then(|i| args.get(i));
    let (Some((method, name)), Some(receiver)) = (method, receiver) else {
        return Err(Halt::malformed("a dispatched call with no receiver"));
    };
    let Some(func) = program.dispatch(method, receiver)? else {
        return Err(Halt::malformed(format!("no {name} for {receiver:?}")));
    };
    if receiver.is_boxed() {
        let image = &program.image[func];
        for (param, arg) in image.params.iter().zip(&mut args) {
            let ty = program.temp_type(image, param.temp);
            if !ty.is_some_and(|ty| program.is_erased(ty)) {
                *arg = arg.unboxed().clone();
            }
        }
    }
    Ok((func, args))
}

/// Whether a `try` of `value` returns it, or `None` for a value it does not
/// take.
fn failed(value: &Value) -> Option<bool> {
    let record = value.as_variant()?;
    let variant = record
        .variant_of(OPTION)
        .or_else(|| record.variant_of(RESULT))?;
    match variant {
        "Some" | "Ok" => Some(false),
        "None" | "Err" => Some(true),
        _ => None,
    }
}

/// The fault of a `todo`, whose text names its own place (`TodoError` in
/// rt/trap.go).
fn reached(program: &Program, todo: &Todo) -> Fault {
    let file = &**program.str(todo.pos.file);
    let below = std::env::current_dir().ok().and_then(|dir| {
        let path = std::path::Path::new(file).strip_prefix(dir).ok()?;
        path.to_str().map(str::to_owned)
    });
    let file = below.as_deref().unwrap_or(file);
    let mut text = format!("todo reached at {file}:{}", todo.pos.line);
    let reason = &**program.str(todo.reason);
    if !reason.is_empty() {
        text.push_str(": ");
        text.push_str(reason);
    }
    Fault::new(text)
}

/// Where an instruction writes its answer.
fn destination(instr: &Instr) -> Temp {
    macro_rules! dst {
        ($($kind:ident)*; none: $($none:ident)*) => {
            match instr {
                $(Instr::$kind(i) => i.dst,)*
                $(Instr::$none(_))|* => Temp::NONE,
            }
        };
    }
    dst!(Arith Call Concat FuncValue Assert Iter Compare Const Bind Match Not Proj Make Ref Copy
         Render Todo CtlRead Unreachable;
         none: Defer RunDefer Record NoMatch Slot Store Try Subtests)
}

fn position(instr: &Instr) -> Pos {
    macro_rules! pos {
        ($($kind:ident)*) => {
            match instr { $(Instr::$kind(i) => i.pos,)* }
        };
    }
    pos!(Arith Call Concat Defer RunDefer FuncValue Assert Record Iter Compare Const Bind Match
         NoMatch Not Proj Make Slot Store Ref Copy Render Try Todo Subtests CtlRead Unreachable)
}

#[cfg(test)]
mod tests {
    use nomi_image::{ArithOp, IterDomain, IterOp, ProjKind, ValShape};

    use super::*;
    use crate::testing::Build;

    const STEPS: u64 = 20_000_000;

    fn answer(program: &Program, func: FuncId) -> Result<String, Stop> {
        let mut machine = Machine::new(program, STEPS);
        let answer = machine.call(func, Vec::new());
        assert_eq!(machine.stack.len(), 0, "frames are left");
        answer.map(|value| format!("{value:?}"))
    }

    fn fault(program: &Program, func: FuncId) -> String {
        match answer(program, func) {
            Err(Stop::Halt(Halt::Fault(fault))) => fault.to_string(),
            other => panic!("want a fault, got {other:?}"),
        }
    }

    /// `count(n, total)`: adds one to `total`, `n` times, by a call in tail
    /// position when `tail` is set.
    fn counting(tail: bool, n: i64) -> (Program, FuncId) {
        let mut b = Build::new();
        let count = b.symbol("count");
        b.func(count, 2, false, |f| {
            let (n, total) = (Temp(1), Temp(2));
            let zero = f.int(0);
            let done = f.equal(ValShape::Int, n, zero);
            let more = f.branch(done);
            f.ret(total);
            f.otherwise(more);
            let one = f.int(1);
            let left = f.arith(ArithOp::Sub, n, one);
            let total = f.arith(ArithOp::Add, total, one);
            if tail {
                f.tail(count, &[left, total]);
            } else {
                f.line = 7;
                let answer = f.call(count, &[left, total]);
                f.ret(answer);
            }
        });
        let start = b.symbol("start");
        let start = b.func(start, 0, false, |f| {
            f.line = 9;
            let (n, zero) = (f.int(n), f.int(0));
            let answer = f.call(count, &[n, zero]);
            f.ret(answer);
        });
        (b.program(), start)
    }

    #[test]
    fn calls_answer_the_frame_that_waits() {
        let (program, start) = counting(false, 1000);
        assert_eq!(answer(&program, start), Ok("1000".to_owned()));
    }

    #[test]
    fn a_tail_call_replaces_its_frame() {
        let (program, start) = counting(true, 2_000_000);
        let mut machine = Machine::new(&program, STEPS);
        machine.enter(start.into(), Vec::new()).unwrap();
        let (mut deepest, mut answer) = (0, None);
        while answer.is_none() {
            answer = machine.step().unwrap();
            deepest = deepest.max(machine.stack.len());
        }
        assert_eq!(deepest, 2);
        assert_eq!(format!("{answer:?}"), "Some(2000000)");
    }

    #[test]
    fn calls_nest_a_hundred_thousand_deep() {
        // `start` is one call and `count(n, 0)` is n + 1 more.
        let (program, start) = counting(false, 99_998);
        assert_eq!(answer(&program, start), Ok("99998".to_owned()));
        let (program, start) = counting(false, 99_999);
        assert_eq!(
            fault(&program, start),
            "line 7: stack overflow: more than 100000 nested calls"
        );
    }

    #[test]
    fn a_run_stops_at_its_budget() {
        let (program, start) = counting(true, 1000);
        let mut machine = Machine::new(&program, 100);
        assert_eq!(
            machine.call(start, Vec::new()).err(),
            Some(Stop::OverBudget)
        );
    }

    /// The program calls `outer` in the library at line 5, in tail position
    /// when `tail` is set, and `outer` calls `inner`, which fails.
    fn failing_in_std(tail: bool, inner_in_std: bool) -> String {
        let mut b = Build::new();
        let [inner, outer, middle, start] =
            ["inner", "outer", "middle", "start"].map(|n| b.symbol(n));
        b.func(inner, 0, inner_in_std, |f| {
            f.line = 300;
            let never = f.unreachable("no");
            f.ret(never);
        });
        b.func(outer, 0, true, |f| {
            f.line = 200;
            let answer = f.call(inner, &[]);
            f.ret(answer);
        });
        b.func(middle, 0, false, |f| {
            f.line = 5;
            match tail {
                true => f.tail(outer, &[]),
                false => {
                    let answer = f.call(outer, &[]);
                    f.ret(answer);
                }
            }
        });
        let start = b.func(start, 0, false, |f| {
            f.line = 9;
            let answer = f.call(middle, &[]);
            f.ret(answer);
        });
        fault(&b.program(), start)
    }

    #[test]
    fn a_fault_in_the_stdlib_names_the_programs_call() {
        assert_eq!(failing_in_std(false, true), "line 5: unreachable: no");
        // The tail call left no frame for line 5.
        assert_eq!(failing_in_std(true, true), "line 5: unreachable: no");
        // The program's own code, called back from the library.
        assert_eq!(failing_in_std(false, false), "line 300: unreachable: no");
        assert_eq!(failing_in_std(true, false), "line 300: unreachable: no");
    }

    #[test]
    fn a_malformed_image_says_where() {
        let mut b = Build::new();
        let start = b.symbol("start");
        let start = b.func(start, 0, false, |f| {
            f.int(1);
            f.ret(Temp(9));
        });
        let what = "start, block 0, instruction 1: t9 is read before it is written";
        assert_eq!(
            answer(&b.program(), start),
            Err(Stop::Halt(Halt::malformed(what)))
        );
    }

    /// A program with `say(text)`, which prints, and `fail(text)`, which
    /// prints and fails at line 3.
    fn cleanups() -> (Build, [nomi_image::SymbolId; 2]) {
        let mut b = Build::new();
        let [say, fail] = ["say", "fail"].map(|n| b.symbol(n));
        for (sym, fails) in [(say, false), (fail, true)] {
            b.func(sym, 1, false, |f| {
                f.line = 3;
                f.intrinsic("io.print", &[Temp(1)]);
                if fails {
                    f.unreachable("cleanup");
                }
                f.unit();
            });
        }
        (b, [say, fail])
    }

    #[test]
    fn deferred_calls_run_last_first_after_the_body() {
        let (b, [say, _]) = cleanups();
        let out = b.printed(|f| {
            let texts = ["a", "b", "c", "body"].map(|t| f.text(t));
            f.defer(1, false, say, &[texts[0]]);
            f.defer(2, false, say, &[texts[1]]);
            // This one's scope ends before the body does.
            f.defer(3, false, say, &[texts[2]]);
            f.run_defer(3);
            f.call(say, &[texts[3]]);
        });
        assert_eq!(out, "c\nbody\nb\na\n");
    }

    #[test]
    fn a_deferred_call_runs_before_a_call_in_tail_position() {
        let (mut b, [say, _]) = cleanups();
        let outer = b.symbol("outer");
        b.func(outer, 0, false, |f| {
            let texts = ["deferred", "last"].map(|t| f.text(t));
            f.defer(1, false, say, &[texts[0]]);
            f.tail(say, &[texts[1]]);
        });
        let out = b.printed(|f| {
            f.call(outer, &[]);
        });
        assert_eq!(out, "deferred\nlast\n");
    }

    #[test]
    fn a_call_deferred_on_error_runs_on_an_error() {
        let (mut b, [say, _]) = cleanups();
        let names = ["none", "some", "trap"];
        let syms = names.map(|n| b.symbol(n));
        for (name, sym) in names.into_iter().zip(syms) {
            b.func(sym, 0, false, |f| {
                let text = f.text(name);
                f.defer(1, true, say, &[text]);
                f.line = 8;
                if name == "trap" {
                    f.unreachable("body");
                }
                let items: &[Temp] = if name == "some" { &[text] } else { &[] };
                let items = f.list(items);
                let answer = f.intrinsic("List.first", &[items]);
                f.ret(answer);
            });
        }
        let out = b.printed(|f| {
            for sym in syms {
                f.call(sym, &[]);
            }
        });
        assert_eq!(out, "none\ntrap\nline 8: unreachable: body");
    }

    #[test]
    fn the_rest_of_the_deferred_calls_run_after_one_fails() {
        let failing = |early: bool, trap: bool| {
            let (b, [say, fail]) = cleanups();
            b.printed(|f| {
                let texts = ["a", "b"].map(|t| f.text(t));
                f.line = 6;
                f.defer(1, false, say, &[texts[0]]);
                f.line = 7;
                f.defer(2, false, fail, &[texts[1]]);
                f.line = 8;
                if early {
                    f.run_defer(2);
                }
                if trap {
                    f.unreachable("body");
                }
            })
        };
        let cleanup = "line 7: deferred cleanup failed: line 3: unreachable: cleanup";
        assert_eq!(failing(false, false), format!("b\na\n{cleanup}"));
        assert_eq!(failing(true, false), format!("b\na\n{cleanup}"));
        let both = format!("b\na\nline 8: unreachable: body; cleanup error: {cleanup}");
        assert_eq!(failing(false, true), both);
    }

    #[test]
    fn a_temporary_of_type_unit_needs_no_write() {
        let mut b = Build::new();
        let start = b.symbol("start");
        let start = b.func(start, 0, false, |f| {
            let never_written = f.temp();
            f.ret(never_written);
        });
        b.unit_typed(start, Temp(1));
        assert_eq!(
            answer(&b.program(), start),
            Ok(format!("{:?}", Value::Unit))
        );
    }

    /// A user's walk and a count from 0, zipped, mapped and filtered, a
    /// million elements of each.
    #[test]
    fn a_long_iteration_stands_on_a_fixed_number_of_frames() {
        const ELEMENTS: i64 = 1_000_000;
        let mut b = Build::new();
        let [source, each, go, same, start] =
            ["m.Source", "each", "go", "same", "start"].map(|n| b.symbol(n));
        b.func(go, 2, false, |f| {
            let on = f.indirect(Temp(2), &[Temp(1)]);
            let stopped = f.branch(on);
            let one = f.int(1);
            let next = f.arith(ArithOp::Add, Temp(1), one);
            f.tail(go, &[next, Temp(2)]);
            f.otherwise(stopped);
            f.ret(on);
        });
        b.func(each, 2, false, |f| {
            let zero = f.int(0);
            f.tail(go, &[zero, Temp(2)]);
        });
        b.func(same, 1, false, |f| {
            let [a, b] = [0, 1].map(|at| f.proj(ProjKind::Slot, Temp(1), "", at));
            let same = f.equal(ValShape::Int, a, b);
            f.ret(same);
        });
        let start = b.func(start, 0, false, |f| {
            let source = f.structure(source, &[], &[]);
            let [each, same] = [each, same].map(|s| f.function(s, false, &[]));
            let left = f.iter(IterOp::View, IterDomain::UserImpl, &[source, each]);
            let (zero, many) = (f.int(0), f.int(ELEMENTS));
            let right = f.iter(IterOp::From, IterDomain::Nothing, &[zero]);
            let zip = f.iter(IterOp::Zip, IterDomain::Seq, &[left, right]);
            let some = f.iter(IterOp::Take, IterDomain::Seq, &[zip, many]);
            let kept = f.iter(IterOp::Filter, IterDomain::Seq, &[some, same]);
            let count = f.iter(IterOp::Count, IterDomain::Seq, &[kept]);
            f.ret(count);
        });
        let program = b.program();
        let mut machine = Machine::new(&program, u64::MAX);
        let mut progress = machine.begin(Ready::Nomi(start.into(), Vec::new()));
        let answer = loop {
            match progress.unwrap() {
                Some(answer) => break answer,
                None => progress = machine.step(),
            }
            // `start`, the operation, and one call of the walk or `same`.
            assert!(machine.stack.len() <= 3);
        };
        assert_eq!(
            format!("{answer:?}"),
            format!("{:?}", Value::Int(ELEMENTS.into()))
        );
    }
}
