//! The machine: one loop over the innermost frame.

use nomi_image::{Call, Ctl, FuncId, Instr, Pos, Temp, Term, Todo};
use nomi_rt::{Fault, Halt, Step, Value, OPTION, RESULT};

use crate::frame::{Activation, Frame, Stack};
use crate::link::Link;
use crate::native::{Answer, Cx};
use crate::once::{Binding, Read};
use crate::output::Output;
use crate::program::Program;
use crate::{arith, compare, parts, render};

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
    Call(FuncId, Vec<Value>),
    /// A call that replaces the frame.
    Tail(FuncId, Vec<Value>),
    Return(Value),
}

impl<'p> Machine<'p> {
    pub(crate) fn new(program: &'p Program, steps: u64) -> Machine<'p> {
        Machine {
            cx: Cx {
                program,
                bindings: vec![Binding::Unread; program.bindings()],
                output: Output::default(),
            },
            stack: Stack::default(),
            steps_left: steps,
        }
    }

    /// Runs a function to its answer.
    pub(crate) fn call(&mut self, func: FuncId, args: Vec<Value>) -> Result<Value, Stop> {
        let mut outcome = self.enter(func, args).map(|()| None);
        loop {
            match outcome {
                Ok(Some(answer)) => return Ok(answer),
                Ok(None) => {}
                Err(halt) => return Err(Stop::Halt(self.unwind(halt))),
            }
            if self.steps_left == 0 {
                return Err(Stop::OverBudget);
            }
            self.steps_left -= 1;
            outcome = self.step();
        }
    }

    /// Starts a call from the innermost Nomi call in progress.
    fn enter(&mut self, func: FuncId, args: Vec<Value>) -> Result<(), Halt> {
        let depth = self.stack.activation().map_or(0, |at| at.depth);
        if depth >= MAX_DEPTH {
            let text = format!("stack overflow: more than {MAX_DEPTH} nested calls");
            return Err(Halt::Fault(Fault::new(text)));
        }
        let code = self.cx.program.code(func)?;
        self.stack.enter(func, code, args, depth + 1, None)
    }

    /// Runs one instruction or terminator. Answers the call's value when the
    /// outermost frame returns.
    fn step(&mut self) -> Result<Option<Value>, Halt> {
        let Some(&at) = self.stack.activation() else {
            return Err(Halt::malformed("a step with no call in progress"));
        };
        match self.run(&at)? {
            Flow::Next => self.advance(&at, None)?,
            Flow::Answer(Answer::Value(value)) => self.advance(&at, Some(value))?,
            Flow::Answer(Answer::Wait(op, func, args)) => {
                self.stack.wait(op);
                self.enter(func, args)?;
            }
            Flow::Goto(block) => {
                if let Some(Frame::Nomi(top)) = self.stack.top() {
                    top.block = block.0 as usize;
                    top.index = 0;
                }
            }
            Flow::Call(func, args) => self.enter(func, args)?,
            Flow::Tail(func, args) => self.replace(&at, func, args)?,
            Flow::Return(value) => {
                self.stack.pop();
                return self.deliver(value);
            }
        }
        Ok(None)
    }

    /// Writes the current instruction's answer and goes to the next one.
    fn advance(&mut self, at: &Activation, answer: Option<Value>) -> Result<(), Halt> {
        if let Some(value) = answer {
            let dst = self.instr(at).map_or(Temp::NONE, destination);
            self.stack.write(at, dst, value)?;
        }
        if let Some(Frame::Nomi(top)) = self.stack.top() {
            top.index += 1;
        }
        Ok(())
    }

    /// Gives a returned value to the frame that waits for it.
    fn deliver(&mut self, mut value: Value) -> Result<Option<Value>, Halt> {
        loop {
            let step = match self.stack.top() {
                None => return Ok(Some(value)),
                Some(Frame::Nomi(at)) => {
                    let at = *at;
                    self.advance(&at, Some(value))?;
                    return Ok(None);
                }
                Some(Frame::Native(op)) => op.resume(&mut self.cx, Some(value))?,
            };
            match step {
                Step::Done(answer) => {
                    self.stack.pop();
                    value = answer;
                }
                Step::Call(func, args) => {
                    self.enter(func, args)?;
                    return Ok(None);
                }
            }
        }
    }

    /// Runs a call in the place of the frame that makes it.
    fn replace(&mut self, at: &Activation, func: FuncId, args: Vec<Value>) -> Result<(), Halt> {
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
        let code = self.cx.program.code(func)?;
        self.stack.pop();
        self.stack.enter(func, code, args, at.depth, entry_line)
    }

    /// Ends every call in progress. A fault is placed as it leaves each one
    /// (`place` and `leaving` in internal/vm/stdlibfault.go).
    fn unwind(&mut self, halt: Halt) -> Halt {
        let mut fault = match halt {
            Halt::Fault(fault) => fault,
            Halt::Malformed(what) => {
                let place = self.stack.activation().map(|at| {
                    let name = &**self.cx.program.func_name(at.func);
                    format!("{name}, block {}, instruction {}: ", at.block, at.index)
                });
                self.stack = Stack::default();
                return Halt::Malformed(place.unwrap_or_default() + &what);
            }
            unsupported => {
                self.stack = Stack::default();
                return unsupported;
            }
        };
        while let Some(frame) = self.stack.pop() {
            let at = match frame {
                Frame::Nomi(at) => at,
                Frame::Native(mut op) => {
                    op.unwind(&mut self.cx);
                    continue;
                }
            };
            let blocks = &self.cx.program.image[at.func].blocks;
            if blocks.get(at.block).is_some_and(|b| b.fault.is_some()) {
                self.stack = Stack::default();
                return Halt::unsupported("fault edge");
            }
            let site = self.site(&at);
            let todo = matches!(self.instr(&at), Some(Instr::Todo(_)));
            fault.pass(site.line, site.stdlib, todo);
            if let Some(line) = at.entry_line {
                fault.place(line);
            }
        }
        Halt::Fault(fault)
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
            return self.leave(at, block.term.as_ref());
        };
        let temps = self.stack.temps(at);
        let value = match (instr, link) {
            (_, Link::Stop(halt)) => return Err(halt.clone()),
            (_, Link::Value(value)) => value.clone(),
            (_, Link::Local(temp)) => temps.get(*temp)?.clone(),
            (_, &Link::Binding(binding)) => {
                return self.cx.start(Read { binding }).map(Flow::Answer)
            }
            (Instr::Make(make), Link::Make(plan)) => plan.run(make, temps)?,
            (Instr::Call(call), Link::Native(answer)) => {
                let args = temps.all(&call.args)?;
                return answer(&mut self.cx, call.pos, args).map(Flow::Answer);
            }
            (Instr::Call(call), &Link::Direct { func, tail }) => {
                return Ok(call_of(tail, func, temps.all(&call.args)?));
            }
            (Instr::Call(call), &Link::Dispatched { tail }) => {
                let (func, args) = dispatch(program, call, temps.all(&call.args)?)?;
                return Ok(call_of(tail, func, args));
            }
            (Instr::Render(render), Link::Render(parts)) => {
                let value = temps.get(render.src)?;
                return render::run(&mut self.cx, parts, value, at.func).map(Flow::Answer);
            }
            (Instr::Compare(c), _) => {
                return compare::run(&mut self.cx, c, temps).map(Flow::Answer);
            }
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
                    Some(true) => Ok(Flow::Return(value.clone())),
                    Some(false) => Ok(Flow::Next),
                    None => Err(Halt::malformed(format!("try of {value:?}"))),
                };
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
    fn leave(&self, at: &Activation, term: Option<&Term>) -> Result<Flow, Halt> {
        let temps = self.stack.temps(at);
        match term {
            Some(Term::Jump(jump)) => Ok(Flow::Goto(jump.target)),
            Some(Term::Branch(branch)) => Ok(Flow::Goto(match temps.bool(branch.cond)? {
                true => branch.if_true,
                false => branch.if_false,
            })),
            Some(Term::Return(ret)) if ret.ctl != Ctl::None => {
                Err(Halt::unsupported(format!("return {:?}", ret.ctl)))
            }
            Some(Term::Return(ret)) if ret.has_val => Ok(Flow::Return(temps.get(ret.val)?.clone())),
            Some(Term::Return(_)) => Ok(Flow::Return(Value::Unit)),
            None => Err(Halt::malformed("a block with no end")),
        }
    }
}

fn call_of(tail: bool, func: FuncId, args: Vec<Value>) -> Flow {
    match tail {
        true => Flow::Tail(func, args),
        false => Flow::Call(func, args),
    }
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
    use nomi_image::{ArithOp, ValShape};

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
        machine.enter(start, Vec::new()).unwrap();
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
}
