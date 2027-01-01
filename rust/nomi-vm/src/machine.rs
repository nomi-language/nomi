//! The machine: one loop over the innermost frame, whichever that is after
//! each call and return ([`Machine::run`]).

use nomi_image::{Assert, FuncId, Instr, Pos, Term, Todo};
use nomi_rt::{Body, Fault, Halt, Handle, Shared, Step, Value, Values, OPTION, RESULT};

use crate::assertion::{self, Verdict};
use crate::debug::{self, Debug, Thread};
use crate::frame::{
    clear_at, Activation, Caller, Deferred, End, Entry, Frame, Function, Paused, Ready, Stack,
};
use crate::link::{Calling, Code, Deferring, Exit, Link, Target, Test};
use crate::make::wrong_kind;
use crate::native::{Answer, Cx, Next};
use crate::once::Read;
use crate::profile::Standing;
use crate::program::Program;
use crate::region::Inlined;
use crate::schedule::place;
use crate::scope::{Callee, Runs, Scope};
use crate::served::ConcurrentScope;
use crate::task::{Due, Request, Run, Starts, Wait, Who};
use crate::world::World;
use crate::{arith, compare, concurrency, control, function, iter, parts, render, subtests};

/// How many Nomi calls may be in progress.
pub(crate) const MAX_DEPTH: u32 = 100_000;

/// Why a run gave its worker back.
pub(crate) enum Stopped {
    /// It answered, or this ended it.
    Ended(Result<Value, Halt>),
    Parked(Wait),
    /// It has had its turn, and does this in the next one.
    Quota(Due),
    /// The debugger stopped it, and it does this when it goes on.
    Halted(Due),
}

/// One worker's turn with a run.
struct Machine<'a> {
    cx: Cx<'a>,
    stack: &'a mut Stack,
    /// The steps to take before it looks whether to go on.
    steps_left: u64,
    /// Those of its turn after them, when the program is profiled.
    later: u64,
    /// The answer that the step the innermost call stands at waited for. The
    /// loop puts it where the step has it go.
    answer: Option<Value>,
    /// The run's, which the tasks it starts are of too.
    era: u64,
    /// What a run that the debugger stopped does when it goes on.
    then: Due,
}

/// What the frame on top of the stack is given.
enum Given {
    /// The answer of what it waits for.
    Answer(Value),
    /// An element of the walk it waits for.
    Element(Paused, Value),
}

/// What starting a call comes to.
enum Entered {
    /// A function runs.
    Runs,
    /// No frame starts for it. The top of the stack is given this.
    Gives(Given),
    /// The top of the stack waits, and is given Unit then.
    Waits(Box<Wait>),
    /// The others have their turn, and then the top is given Unit.
    Rests,
    /// The debugger stops the run, and then the top is given Unit.
    Halts,
}

/// What a call from the innermost function comes to.
enum Made<'a> {
    /// The function of this code is innermost, and starts.
    Runs(&'a Code),
    Came(Came),
}

/// How far a run has come.
enum Came {
    /// There is a next step.
    On,
    /// The call that was started has its answer already, or the outermost
    /// call has.
    Answer(Value),
    Waits(Box<Wait>),
    Rests,
    /// The debugger stops the run.
    Halted,
}

/// What a step comes to, or why the innermost call cannot go on.
type Progress = Result<Came, Halt>;

impl Run {
    /// Goes on for at most `quota` steps. Answers why it stopped, and how
    /// many it took.
    pub(crate) fn slice(&mut self, world: &World, quota: u64) -> (Stopped, u64) {
        let profile = world.program.profile.as_ref();
        let steps = profile.map_or(quota, |x| x.stride().min(quota));
        let mut machine = Machine {
            cx: Cx {
                program: &world.program,
                world,
                task: &self.task,
                own: &mut self.own,
                call: None,
                spare: Vec::new(),
                nodes: Vec::new(),
                text: String::new(),
            },
            stack: &mut self.stack,
            steps_left: steps,
            later: quota - steps,
            answer: None,
            era: self.era,
            then: Due::GoOn,
        };
        let stopped = machine.go(std::mem::replace(&mut self.due, Due::GoOn));
        (stopped, quota - machine.later - machine.steps_left)
    }
}

impl<'a> Machine<'a> {
    fn go(&mut self, due: Due) -> Stopped {
        if let Some(waited) = self.cx.own.waits.take() {
            if let Some(profile) = &self.cx.program.profile {
                profile.charge(*waited, profile.takes());
            }
        }
        let mut progress = match due {
            Due::Start(call) => self.begin(call),
            Due::GoOn => Ok(Came::On),
            Due::Woken(Ok(answer)) => self.given(Given::Answer(answer)),
            Due::Woken(Err(halt)) => Err(halt),
        };
        loop {
            match progress {
                Ok(Came::Answer(answer)) => return Stopped::Ended(Ok(answer)),
                Ok(Came::Waits(wait)) => {
                    self.profiled(Some(&wait));
                    return Stopped::Parked(*wait);
                }
                Ok(Came::On) if self.steps_left == 0 && self.later > 0 => {
                    self.profiled(None);
                    progress = Ok(Came::On);
                }
                Ok(Came::On) if self.steps_left == 0 => {
                    let answer = self.answer.take();
                    return Stopped::Quota(answer.map_or(Due::GoOn, |a| Due::Woken(Ok(a))));
                }
                Ok(Came::Rests) => return Stopped::Quota(Due::Woken(Ok(Value::Unit))),
                Ok(Came::On) => progress = self.run(),
                Ok(Came::Halted) => {
                    return Stopped::Halted(std::mem::replace(&mut self.then, Due::GoOn));
                }
                Err(halt) if self.stops_for(&halt) => {
                    return Stopped::Halted(Due::Woken(Err(halt)));
                }
                Err(halt) => match self.fail(halt) {
                    Ok(next) => progress = next,
                    Err(halt) => return Stopped::Ended(Err(halt)),
                },
            }
        }
    }

    /// Charges the time since the last look to where the run stands, and has it
    /// go on until the next. One that `waits` is charged for that when it goes
    /// on.
    #[cold]
    fn profiled(&mut self, waits: Option<&Wait>) {
        let program = self.cx.program;
        let Some(profile) = &program.profile else {
            return;
        };
        let ticks = profile.takes();
        if ticks > 0 {
            profile.charge(Standing::of(program, self.stack, None), ticks);
        }
        if waits.is_some() {
            let waits = Standing::of(program, self.stack, waits);
            self.cx.own.waits = Some(Box::new(waits));
            return;
        }
        self.steps_left = profile.stride().min(self.later);
        self.later -= self.steps_left;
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
    ///
    /// Every native call goes through here and `came`. Left to itself the
    /// compiler inlines neither, and a run takes a tenth longer.
    #[inline(always)]
    fn accept(&mut self, answer: Answer) -> Progress {
        match answer {
            Answer::Value(value) => Ok(Came::Answer(value)),
            Answer::Wait(op, callee, args) => {
                self.stack.wait(op);
                self.go_on(Step::Call(callee, args))
            }
            Answer::Ask(request) => self.go_on(request.ask()),
        }
    }

    /// Whether the innermost call is part of a deferred one, which the cancel
    /// of the task does not stop.
    fn shielded(&mut self) -> bool {
        self.stack.caller().is_some_and(|at| at.shielded())
    }

    /// Stops the task here if it was canceled.
    #[inline(always)]
    fn safe_point(&mut self) -> Result<(), Halt> {
        match self.cx.own.token.is_canceled() && !self.shielded() {
            true => Err(Halt::Canceled),
            false => Ok(()),
        }
    }

    fn ask(&mut self, request: Request) -> Result<Entered, Halt> {
        let answer = match request {
            Request::Open => {
                let shielded = self.shielded();
                let under = (!shielded).then_some(&self.cx.own.token);
                Value::Handle(Handle::new(Shared::new(ConcurrentScope::block(under))))
            }
            Request::Start {
                scope,
                body,
                at,
                kind,
            } => self.start(&scope, body, at, kind)?,
            Request::Failing => {
                let end = self.stack.caller().and_then(|at| at.end());
                Value::Bool(matches!(end, Some(End::Failed(_))))
            }
            Request::Rest(turns) => {
                self.steps_left = self.steps_left.saturating_sub(turns);
                self.safe_point()?;
                return Ok(Entered::Rests);
            }
            Request::Halt => return Ok(Entered::Halts),
            Request::Took(took) => {
                let (crossing, answer) = *took;
                if let Some(profile) = &self.cx.program.profile {
                    profile.crossed(self.cx.program, self.stack, crossing);
                }
                answer
            }
            Request::Wait(mut wait, with_task) => {
                if with_task && !self.shielded() {
                    wait.stop = Some(self.cx.own.token.clone());
                }
                if wait.stop.as_ref().is_some_and(|token| token.is_canceled()) {
                    return Err(Halt::Canceled);
                }
                return Ok(Entered::Waits(Box::new(wait)));
            }
        };
        Ok(Entered::Gives(Given::Answer(answer)))
    }

    /// Queues a task that runs `body` on `scope`. It has the app fields, the
    /// captures and the bindings being computed of this call.
    fn start(
        &mut self,
        scope: &Shared<ConcurrentScope>,
        body: Value,
        at: Pos,
        kind: Starts,
    ) -> Result<Value, Halt> {
        let within = self.scope();
        let world = self.cx.world;
        let program = scope.on.draining().is_some();
        let background = match self.cx.task.who {
            Who::Spawned { background, .. } => background,
            Who::Main | Who::Test => false,
        } || program;
        let who = Who::Spawned { at, background };
        let (reads, ended, discarded) = match kind {
            Starts::Task { discarded } => (None, None, discarded),
            Starts::Server { reads, ended } => (Some(reads), Some(ended), false),
        };
        let (task, member) = scope.admit(world, who, reads, discarded);
        let answer = match ended {
            Some(_) => Value::Bool(member.is_some()),
            None => Value::Handle(Handle::new(task.clone())),
        };
        let Some(member) = member else {
            return Ok(answer);
        };
        let call = match ended {
            Some(ended) => concurrency::serve(body, ended, within, program),
            None => {
                let callee = Callee {
                    runs: function::runs(&body)?,
                    scope: Some(within),
                    shielded: false,
                };
                Ready::Nomi(callee, Vec::new())
            }
        };
        world.queue(Box::new(Run {
            era: self.era,
            own: self.cx.own.inherit(task.token.clone()),
            task,
            member_of: Some(member),
            stack: Stack::default(),
            due: Due::Start(call),
            turn: 0,
        }));
        Ok(answer)
    }

    /// Starts a call from the innermost Nomi call in progress. Its arguments
    /// stand on the cells, from `base` on.
    #[inline(always)]
    fn enter(&mut self, callee: Callee, base: usize) -> Result<Entered, Halt> {
        let Callee {
            runs,
            scope,
            shielded,
        } = callee;
        let scope = scope.as_ref();
        let region = match &runs {
            Runs::Value(f) => self.region(f)?,
            _ => None,
        };
        let (function, walk, test) = match runs {
            Runs::Func(func) => (Function::of(func), None, false),
            Runs::Test(func) => (Function::of(func), None, true),
            // It reads its captures where they are.
            Runs::Value(f) if region.is_some() => {
                let kept = self.kept(&f, scope);
                let func = self.stack.served().ok_or_else(nothing)?.func;
                (Function { func, kept }, None, false)
            }
            Runs::Value(f) => match self.reach(&f, base, scope)? {
                Reached::Function(function) => (function, None, false),
                Reached::Walk(given) => return Ok(Entered::Gives(given)),
            },
            Runs::Row(f) => (self.reach(&f, base, scope)?.function()?, None, true),
            Runs::Walk(f, walk) => (self.reach(&f, base, scope)?.function()?, Some(walk), false),
            Runs::Paused(paused) => {
                let more = self.stack.argument(base);
                self.stack.resume(match more {
                    Value::Bool(true) => paused,
                    _ => paused.stopped(),
                });
                return Ok(Entered::Gives(Given::Answer(more)));
            }
            Runs::Failed(failed) => {
                self.stack.argument(base);
                let (paused, halt) = *failed;
                self.stack.resume(paused.crossed());
                return Err(halt);
            }
            Runs::Ask(request) => {
                self.stack.argument(base);
                return self.ask(*request);
            }
        };
        let (depth, around) = match self.stack.caller() {
            Some(at) => (at.depth, at.shielded()),
            None => (0, false),
        };
        let ready = match shielded {
            true => Ok(()),
            false => self.safe_point(),
        };
        let depth = match ready.and_then(|()| deeper(depth)) {
            Ok(depth) => depth,
            Err(halt) => {
                // What made the call may go on, and its frame holds no more than
                // its own cells when it ends.
                self.stack.argument(base);
                return Err(halt);
            }
        };
        let mut entry = Entry {
            func: function.func,
            region,
            base,
            depth,
            test,
            shielded: shielded || around,
        };
        if let Some(walk) = walk {
            self.stack.walk(walk, base);
            entry.base = 0;
        }
        self.activate(entry, scope, function.kept)?;
        Ok(Entered::Runs)
    }

    /// What a function value runs. The captures go after its arguments, which
    /// stand on the cells from `base` on. A call of a walk's `yield` is over
    /// at once. Without app fields that it kept the call has those of `scope`,
    /// or its caller's.
    #[inline(always)]
    fn reach(
        &mut self,
        f: &Shared<nomi_rt::Function>,
        base: usize,
        scope: Option<&Scope>,
    ) -> Result<Reached, Halt> {
        let given = self.stack.arguments(base).len();
        if given != f.arity {
            let takes = f.arity;
            let what = format!("{given} arguments for a function value of {takes}");
            return Err(Halt::malformed(what));
        }
        let func = match f.body {
            Body::Func(func) => FuncId(func),
            Body::Yield(walk) => {
                let item = self.stack.argument(base);
                return Ok(Reached::Walk(match self.stack.pause(walk)? {
                    Some(paused) => Given::Element(paused, item),
                    None => Given::Answer(Value::Bool(false)),
                }));
            }
        };
        let kept = self.kept(f, scope);
        let itself = f.recursive.then(|| Value::Function(f.clone()));
        self.stack.give(itself);
        self.stack.give(f.captures.iter().cloned());
        Ok(Reached::Function(Function { func, kept }))
    }

    /// The app fields that a function value kept, unless a call of it from here
    /// has those anyway.
    #[inline(always)]
    fn kept(&self, f: &Shared<nomi_rt::Function>, scope: Option<&Scope>) -> Option<Shared<Value>> {
        let kept = f.app.as_ref().filter(|app| {
            let scope = scope.or_else(|| self.stack.scope());
            !scope.is_some_and(|scope| scope.has(app))
        });
        kept.cloned()
    }

    /// The region that a function value runs, when its body is one, and where
    /// the cells start that it reads and writes. What calls it is an operation
    /// of the function that the region is in, or of another of its regions.
    fn region(&self, f: &nomi_rt::Function) -> Result<Option<(usize, usize)>, Halt> {
        let Body::Func(func) = f.body else {
            return Ok(None);
        };
        let image = &self.cx.program.image;
        if !image[FuncId(func)].blocks.is_empty() {
            return Ok(None);
        }
        let place = self.stack.served().and_then(|at| {
            let mut regions = image[at.func].regions.iter();
            let region = regions.position(|region| region.func == FuncId(func))?;
            Some((region, at.as_caller().base))
        });
        let outside = || Halt::malformed("a region is called outside its function");
        place.map(Some).ok_or_else(outside)
    }

    /// Starts a function, and answers its code. It has the app fields that
    /// its function value kept, or those of `scope`, or its caller's.
    #[inline(always)]
    fn activate(
        &mut self,
        entry: Entry,
        scope: Option<&Scope>,
        kept: Option<Shared<Value>>,
    ) -> Result<&'a Code, Halt> {
        let code = self.cx.program.code(entry.func)?;
        let boot = code.boot && entry.region.is_none();
        let changes = scope.is_some() || kept.is_some() || boot;
        let scope = match changes || !self.stack.has_scope() {
            true => Some(self.scope_of(scope, kept, boot)),
            false => None,
        };
        self.stack.enter(entry, code, scope)?;
        Ok(code)
    }

    /// The scope of a call that has its own.
    #[inline(never)]
    fn scope_of(&self, scope: Option<&Scope>, kept: Option<Shared<Value>>, boot: bool) -> Scope {
        let mut scope = scope.cloned().unwrap_or_else(|| self.scope());
        scope.become_call(kept, boot);
        scope
    }

    /// The scope a call made now is made from.
    fn scope(&self) -> Scope {
        let scope = self.stack.scope().cloned();
        scope.unwrap_or_else(|| Scope::new(self.cx.world.app()))
    }

    /// Makes a call from the innermost function, whose code and frame these
    /// are. A call that nothing follows ends that function.
    #[inline(always)]
    fn call(&mut self, calling: &Calling, code: &Code, from: Caller) -> Result<Made<'a>, Halt> {
        let (called, base) = self.read(calling, code, from.base)?;
        let function = match called {
            Called::Func(func) => Function::of(func),
            Called::Value(f) => match self.reach(&f, base, None)? {
                Reached::Function(function) => function,
                Reached::Walk(given) => return self.given(given).map(Made::Came),
            },
        };
        if calling.tail && !from.test {
            if from.defers {
                return self.end(End::Tail(function, base)).map(Made::Came);
            }
            let replaced = self.replace(function, base, Some(&calling.frees));
            return replaced.map(Made::Runs);
        }
        self.safe_point()?;
        let entry = Entry {
            func: function.func,
            region: None,
            base,
            depth: deeper(from.depth)?,
            test: false,
            shielded: from.shielded,
        };
        self.activate(entry, None, function.kept).map(Made::Runs)
    }

    /// Goes on with what native work of the innermost function's came to.
    fn answered(&mut self, answer: Answer) -> Progress {
        let came = self.accept(answer)?;
        self.came(came)
    }

    /// Reads a call's operands onto the cells and settles what the call
    /// reaches. `code` is the innermost function's, whose cells start at `own`.
    /// Answers where the call's do.
    #[inline(always)]
    fn read(
        &mut self,
        calling: &Calling,
        code: &Code,
        own: usize,
    ) -> Result<(Called, usize), Halt> {
        let program = self.cx.program;
        let call = &calling.call;
        let base = self.stack.pass(own, code, &call.args)?;
        let called = match &calling.target {
            Target::Direct(func) => Called::Func(*func),
            Target::Dispatched => {
                Called::Func(dispatch(program, calling, self.stack.arguments(base))?)
            }
            Target::Indirect => {
                let cells = self.stack.cells(own);
                match code.temps(cells).take(call.func)? {
                    Value::Function(f) => Called::Value(f),
                    other => return Err(wrong_kind(&other, "function")),
                }
            }
            Target::Native(_) => return Err(Halt::malformed("a call of the engine itself")),
        };
        Ok((called, base))
    }

    /// Registers a deferred call, whose operands are read here.
    fn defer(&mut self, defer: &Deferring, code: &Code) -> Result<(), Halt> {
        let call = &defer.calling.call;
        let call = match &defer.calling.target {
            Target::Native(native) => {
                let (_, cells, _) = self.stack.running().ok_or_else(nothing)?;
                let args = code.temps(cells).all(&call.args)?;
                Ready::Native(native.clone(), call.pos, args)
            }
            _ => {
                let own = self.stack.nomi().ok_or_else(nothing)?.as_caller().base;
                let (called, base) = self.read(&defer.calling, code, own)?;
                let args = self.stack.take_arguments(base);
                // It has the app fields in force here.
                let callee = Callee {
                    runs: called.into(),
                    scope: Some(self.scope()),
                    shielded: false,
                };
                Ready::Nomi(callee, args)
            }
        };
        let deferred = Deferred {
            id: defer.id,
            pos: defer.calling.call.pos,
            block: defer.block,
            on_error: defer.on_error,
            call,
        };
        let at = self.stack.nomi().ok_or_else(nothing)?;
        at.rest().deferred.push(deferred);
        Ok(())
    }

    /// Goes past a call that has its answer already.
    #[inline(always)]
    fn came(&mut self, came: Came) -> Progress {
        match came {
            Came::Answer(value) => self.come_back(value),
            came => Ok(came),
        }
    }

    /// Ends the innermost call with the verdict that its assertion came to.
    #[cold]
    fn judged(&mut self, verdict: Verdict) -> Progress {
        if let (Some((debug, thread)), Verdict::Assertion(failure)) =
            (debugged(&mut self.cx), &verdict)
        {
            if debug.failing(|| debug.asserts(thread, self.stack, failure)) {
                self.cx.own.verdict = Some(verdict);
                self.then = Due::Woken(Ok(Value::Unit));
                return Ok(Came::Halted);
            }
        }
        let test = self.stack.nomi().is_some_and(|at| at.test);
        self.close(match test {
            true => End::Verdict(verdict),
            // A function's failed assertion is what it returns.
            false => End::Return(verdict.returned(&self.cx.program.prelude)),
        })?;
        Ok(Came::On)
    }

    /// Whether the debugger stops the run at a statement that the innermost
    /// call is at.
    #[cold]
    fn stops_at(&mut self, statement: u32, entered: bool) -> bool {
        let world = self.cx.world;
        debugged(&mut self.cx).is_some_and(|(debug, thread)| {
            let id = thread.id;
            debug.reaches(statement, entered, id, self.stack, world)
        })
    }

    /// Whether it does for a halt that is about to unwind the run.
    #[cold]
    fn stops_for(&mut self, halt: &Halt) -> bool {
        match (debugged(&mut self.cx), halt) {
            (Some((debug, thread)), Halt::Fault(fault)) => {
                debug.failing(|| debug.faults(thread, self.stack, fault))
            }
            _ => false,
        }
    }

    /// Whether it does for what the innermost call is about to return.
    #[cold]
    fn stops_before(&mut self, returns: &Value, cleaned: bool) -> bool {
        debugged(&mut self.cx).is_some_and(|(debug, thread)| {
            debug.failing(|| debug.returns(thread, self.stack, returns, cleaned))
        })
    }

    /// Goes on with what an operation came to, until a function runs.
    fn go_on(&mut self, next: Next) -> Progress {
        let entered = self.follow(next)?;
        self.settle(entered)
    }

    /// Goes on with what the top of the stack waited for.
    #[inline(always)]
    fn given(&mut self, given: Given) -> Progress {
        match (self.stack.nomi(), given) {
            (Some(_), Given::Answer(value)) => self.come_back(value),
            (_, given) => self.settle(Entered::Gives(given)),
        }
    }

    /// Goes on in the innermost call, whose step has its answer.
    #[inline(always)]
    fn come_back(&mut self, answer: Value) -> Progress {
        self.answer = Some(answer);
        Ok(Came::On)
    }

    /// Does what the frame on top of the stack came to: starts the call it
    /// asks for, or ends it with its answer.
    ///
    /// An iteration comes through here and `enter` for each call of its
    /// function. Inlined, they save and restore no registers of their own.
    #[inline(always)]
    fn follow(&mut self, next: Next) -> Result<Entered, Halt> {
        match next {
            Step::Call(callee, mut args) => {
                let base = self.stack.start(&mut args);
                self.cx.spares(args);
                self.enter(callee, base)
            }
            Step::Done(value) => {
                self.stack.pop(self.cx.program);
                Ok(Entered::Gives(Given::Answer(value)))
            }
        }
    }

    /// Gives each frame what it waited for, until a function runs.
    fn settle(&mut self, mut entered: Entered) -> Progress {
        loop {
            let given = match entered {
                Entered::Gives(given) => given,
                Entered::Runs => return Ok(Came::On),
                Entered::Waits(wait) => return Ok(Came::Waits(wait)),
                Entered::Rests => return Ok(Came::Rests),
                Entered::Halts => {
                    self.then = Due::Woken(Ok(Value::Unit));
                    return Ok(Came::Halted);
                }
            };
            let next = match (self.stack.top(), given) {
                (Some(Frame::Native(op)), Given::Answer(value)) => {
                    op.resume(&mut self.cx, Some(value))?
                }
                (Some(Frame::Native(op)), Given::Element(walk, item)) => {
                    op.element(&mut self.cx, walk, item)?
                }
                (Some(Frame::Nomi(_)), Given::Answer(value)) => return self.come_back(value),
                (None, Given::Answer(value)) => return Ok(Came::Answer(value)),
                (_, Given::Element(..)) => {
                    return Err(Halt::malformed("a walk that nothing drives"));
                }
            };
            entered = self.follow(next)?;
        }
    }

    /// Gives the answer of a region, whose frame is the innermost, to the
    /// operation that called it. That mostly calls a region of the same
    /// function again, which then has the frame that is there.
    #[inline(always)]
    fn yields(&mut self, answer: Value) -> Progress {
        let Some(op) = self.stack.caller_of_region() else {
            self.stack.end();
            return self.settle(Entered::Gives(Given::Answer(answer)));
        };
        let mut next = op.resume(&mut self.cx, Some(answer));
        if let Ok(Step::Call(callee, args)) = &mut next {
            if let Some((at, region)) = self.next_region(callee) {
                if let Err(halt) = self.safe_point() {
                    self.stack.end();
                    return Err(halt);
                }
                self.stack.start_region(at, region, args.drain(..))?;
                self.cx.spares(std::mem::take(args));
                return Ok(Came::On);
            }
        }
        self.stack.end();
        self.go_on(next?)
    }

    /// The region that `callee` is, when the frame of the region that ends can
    /// be its own: it is in the same function and has the same app fields.
    #[inline(always)]
    fn next_region(&mut self, callee: &Callee) -> Option<(usize, &'a Inlined)> {
        let Callee {
            runs: Runs::Value(f),
            scope: None,
            shielded: false,
        } = callee
        else {
            return None;
        };
        let Body::Func(func) = f.body else {
            return None;
        };
        if self.kept(f, None).is_some() {
            return None;
        }
        let code = self.cx.program.code(self.stack.nomi()?.func).ok()?;
        let mut regions = code.regions.iter().enumerate();
        regions.find(|(_, region)| region.func.0 == func)
    }

    /// Ends the innermost call, after what it deferred.
    #[inline(always)]
    fn end(&mut self, end: End) -> Progress {
        if self.stack.nomi().is_some_and(|at| at.defers()) {
            self.close(end)?;
            return self.leave();
        }
        self.finish(end)
    }

    /// Settles how the innermost call ends. What it deferred is still to run.
    fn close(&mut self, end: End) -> Result<(), Halt> {
        let at = self.stack.nomi().ok_or_else(nothing)?;
        at.leaving = true;
        let boot = self.cx.program.code(at.func)?.boot && at.region.is_none();
        let rest = at.rest();
        if boot && !matches!(end, End::Failed(_)) {
            let mut cleanup = self.cx.world.boot_cleanup();
            cleanup.extend(rest.deferred.drain(..).filter(|d| d.runs(end.fails())));
        }
        rest.end = Some(end);
        Ok(())
    }

    /// Runs the next call that a call that is leaving deferred, or ends it.
    fn leave(&mut self) -> Progress {
        let at = self.stack.nomi().ok_or_else(nothing)?;
        if at.unshield() {
            self.safe_point()?;
        }
        let at = self.stack.nomi().ok_or_else(nothing)?;
        let rest = at.rest();
        // A deferred call that failed, or a cancel, is an error for the rest.
        let fails = rest.end.as_ref().is_some_and(End::fails);
        while let Some(deferred) = rest.deferred.pop() {
            if deferred.runs(fails) {
                let came = self.clean(deferred)?;
                return self.came(came);
            }
        }
        let end = rest.end.take().unwrap_or(End::Return(Value::Unit));
        if let End::Return(value) = &end {
            if self.stops_before(value, true) {
                if let Some(at) = self.stack.nomi() {
                    at.rest().end = Some(end);
                }
                return Ok(Came::Halted);
            }
        }
        self.finish(end)
    }

    /// Takes the innermost call off the stack.
    fn finish(&mut self, end: End) -> Progress {
        let value = match end {
            End::Return(value) => value,
            End::Failed(halt) => {
                self.stack.pop(self.cx.program);
                passes(&mut self.cx, &halt);
                return Err(halt);
            }
            End::Tail(function, base) => {
                let replaced = self.replace(function, base, None);
                return replaced.map(|_| Came::On);
            }
            End::Verdict(verdict) => {
                self.cx.own.verdict = Some(verdict);
                Value::Unit
            }
        };
        self.stack.pop(self.cx.program);
        self.given(Given::Answer(value))
    }

    /// Starts a deferred call, which the cancel of the task does not stop. The
    /// end of a `concurrent` block waits for the block's tasks by the block's
    /// own token, and what cancels the task ends that wait.
    fn clean(&mut self, deferred: Deferred) -> Progress {
        if let Some(at) = self.stack.nomi() {
            let rest = at.rest();
            rest.cleaning = (deferred.pos, deferred.block);
            rest.shielded = !deferred.block;
        }
        self.begin(deferred.call)
    }

    /// Runs a call in the place of the frame that makes it, of whose cells
    /// at most `frees` hold something to free, when it is known. Answers the
    /// code that runs.
    #[inline(always)]
    fn replace(
        &mut self,
        function: Function,
        base: usize,
        frees: Option<&[u32]>,
    ) -> Result<&'a Code, Halt> {
        self.safe_point()?;
        let program = self.cx.program;
        let at = self.stack.nomi().ok_or_else(nothing)?;
        let code = program.code(function.func)?;
        let region = match at.region {
            Some(region) => program.code(at.func)?.regions.get(region),
            None => None,
        };
        let entered = if !code.outside {
            None
        } else if program.image[at.func].pos.stdlib {
            at.entered
        } else {
            let site = site(program, at);
            match site.stdlib {
                true => at.entered,
                false => Some((at.called(program), site.line)),
            }
        };
        at.become_call(function.func, entered);
        if function.kept.is_some() || code.boot {
            let (at, _, scopes) = self.stack.running().ok_or_else(nothing)?;
            let scope = scopes.own(&mut at.scoped)?;
            scope.become_call(function.kept, code.boot);
        }
        self.stack.vacate(base, frees, region, code)?;
        Ok(code)
    }

    /// Takes a halt out through the calls in progress, up to one that goes
    /// on after it: a native operation that answers for a failure, or a call
    /// that has deferred others. An `Err` has ended them all.
    fn fail(&mut self, halt: Halt) -> Result<Progress, Halt> {
        let program = self.cx.program;
        let mut halt = match halt {
            Halt::Fault(_) | Halt::Canceled => halt,
            Halt::Malformed(what) => {
                let place = self.stack.caller().map(|at| {
                    let name = &**program.func_name(at.called(program));
                    let index = instruction(program, at);
                    format!("{name}, block {}, instruction {index}: ", at.block)
                });
                *self.stack = Stack::default();
                return Err(Halt::Malformed(place.unwrap_or_default() + &what));
            }
            unsupported => {
                *self.stack = Stack::default();
                return Err(unsupported);
            }
        };
        loop {
            let crossed = self.stack.crossed();
            let at = match self.stack.top() {
                None => return Err(halt),
                Some(Frame::Nomi(at)) => at,
                Some(Frame::Native(op)) => {
                    passes(&mut self.cx, &halt);
                    match op.fail(&mut self.cx, halt) {
                        Ok(next) => return Ok(self.go_on(next)),
                        Err(passed @ (Halt::Fault(_) | Halt::Canceled)) => {
                            self.stack.pop(self.cx.program);
                            self.stack.uncross();
                            halt = passed;
                            continue;
                        }
                        Err(halt) => return Ok(Err(halt)),
                    }
                }
            };
            if at.leaving {
                if !crossed {
                    cleanup_failed(at, halt);
                }
                return Ok(Ok(Came::On));
            }
            halt = match halt {
                Halt::Fault(fault) if !crossed => match pass(program, at, fault) {
                    Ok(fault) => Halt::Fault(fault),
                    Err(halt) => {
                        *self.stack = Stack::default();
                        return Err(halt);
                    }
                },
                halt => halt,
            };
            if at.defers() {
                return Ok(self.end(End::Failed(halt)));
            }
            self.stack.pop(self.cx.program);
        }
    }

    /// Steps the innermost function, and whichever is innermost after it,
    /// until the run waits, is over or has had its turn.
    ///
    /// Everything a function's steps read is resolved once, when it becomes
    /// the innermost: its code, its frame and its cells.
    fn run(&mut self) -> Progress {
        // The code of the function that has just become the innermost, when
        // what started it had it.
        let mut started = None;
        'innermost: loop {
            /// Goes on in the function that this leaves innermost.
            macro_rules! goes_on {
                ($progress:expr) => {
                    match $progress {
                        // It holds nothing. Rust would call a function to
                        // find that out.
                        on @ Ok(Came::On) => {
                            std::mem::forget(on);
                            continue 'innermost;
                        }
                        came => return came,
                    }
                };
            }
            let Machine {
                cx,
                stack,
                steps_left,
                answer,
                ..
            } = self;
            let program = cx.program;
            let Some((at, cells, scopes)) = stack.running() else {
                // An operation waits for the answer of the call that has
                // returned, or the run is over.
                let answer = answer.take().ok_or_else(nothing)?;
                goes_on!(self.settle(Entered::Gives(Given::Answer(answer))));
            };
            if at.leaving {
                if *steps_left == 0 {
                    return Ok(Came::On);
                }
                *steps_left -= 1;
                // What a deferred call answers goes nowhere.
                *answer = None;
                goes_on!(self.leave());
            }
            if answer.is_some() {
                if let Some(verdict) = cx.own.verdict.take() {
                    *answer = None;
                    goes_on!(self.judged(verdict));
                }
            }
            let func = at.func;
            let code = match started.take() {
                Some(code) => code,
                None => program.code(func)?,
            };
            let mut temps = code.temps(cells);
            let block_of = |block: u32| {
                let steps = code.blocks.get(block as usize);
                steps.ok_or_else(|| Halt::malformed(format!("no block b{block}")))
            };
            let mut block = block_of(at.block)?;
            if let Some(answer) = answer.take() {
                let step = block.steps.get(at.index as usize);
                let step =
                    step.ok_or_else(|| Halt::malformed("an answer that no step waits for"))?;
                match &step.link {
                    Link::Record(_) => {
                        let record = match program.instr(func, at.block, step.at) {
                            Some(Instr::Record(record)) => record,
                            _ => return Err(nothing()),
                        };
                        let trace = &mut at.rest().trace;
                        assertion::observe(program, &program.image[func], record, &answer, trace)?;
                    }
                    Link::RunDefer(..) => {
                        if at.unshield() && cx.own.token.is_canceled() && !at.shielded() {
                            return Err(Halt::Canceled);
                        }
                    }
                    _ => temps.write(step.dst, answer)?,
                }
                at.index += 1;
            }
            /// An operation's answer, when it has it at once.
            macro_rules! now {
                ($answer:expr) => {
                    match $answer? {
                        Answer::Value(value) => value,
                        waits => goes_on!(self.answered(waits)),
                    }
                };
            }
            // The steps from `at.index` on. The frame keeps its place for what
            // reads it from outside: a fault's line, a debugger, the answer a
            // step waits for.
            let mut steps = block
                .steps
                .get(at.index as usize..)
                .unwrap_or_default()
                .iter();
            loop {
                if *steps_left == 0 {
                    return Ok(Came::On);
                }
                *steps_left -= 1;
                let Some(step) = steps.next() else {
                    let target = match &block.exit {
                        Exit::Jump(target) => *target,
                        Exit::Branch(test, yes, no) => {
                            let holds = match test {
                                Test::Is(cond) => temps.bool(*cond)?,
                                Test::Compare(c) => {
                                    compare::decide(c, &temps)?.ok_or_else(nothing)?
                                }
                                Test::Match(m) => parts::matches(program, m, &temps)?,
                                Test::Found(cell) => temps.peek(*cell).is_some(),
                            };
                            match holds {
                                true => *yes,
                                false => *no,
                            }
                        }
                        Exit::Return(value, ctl, frees) => {
                            let value = match value {
                                Some(value) => temps.take(*value)?,
                                None => Value::Unit,
                            };
                            let value = control::answer(*ctl, value)?;
                            if at.defers() {
                                goes_on!(self.end(End::Return(value)));
                            }
                            let base = at.as_caller().base;
                            stack.leave(base, frees);
                            *answer = Some(value);
                            continue 'innermost;
                        }
                        Exit::Yields(value, ctl, frees) => {
                            let value = match value {
                                Some(value) => temps.take(*value)?,
                                None => Value::Unit,
                            };
                            let value = control::answer(*ctl, value)?;
                            if at.defers() {
                                goes_on!(self.end(End::Return(value)));
                            }
                            let base = at.as_caller().base;
                            clear_at(stack.cells(base), frees);
                            goes_on!(self.yields(value));
                        }
                        Exit::Missing => return Err(Halt::malformed("a block with no end")),
                    };
                    if target.0 <= at.block && cx.own.token.is_canceled() && !at.shielded() {
                        return Err(Halt::Canceled);
                    }
                    block = block_of(target.0)?;
                    steps = block.steps.iter();
                    at.block = target.0;
                    at.index = 0;
                    continue;
                };
                // A step with no answer to give gives Unit, which goes nowhere.
                let value = match &step.link {
                    Link::Value(value) => value.clone(),
                    Link::Move(src) => temps.take(*src)?,
                    Link::Arith(quick, a) => match quick.run(a, &temps) {
                        Some(value) => value,
                        None => arith::run(a, &temps)?,
                    },
                    Link::Compare(c) => now!(compare::run(cx, c, &temps)),
                    Link::Not(src) => Value::Bool(!temps.bool(*src)?),
                    Link::Proj(reading, takes) => {
                        parts::project(program, reading, *takes, &mut temps)?
                    }
                    Link::Match(m) => Value::Bool(parts::matches(program, m, &temps)?),
                    Link::Make(plan) => now!(plan.run(cx, &mut temps)),
                    Link::Call(calling) => match &calling.target {
                        Target::Native(native) => {
                            let args = temps.all(&calling.call.args)?;
                            now!(native(cx, calling.call.pos, args))
                        }
                        _ => {
                            if let (Some(again), true) = (&calling.again, at.is_plain()) {
                                if cx.own.token.is_canceled() && !at.shielded() {
                                    return Err(Halt::Canceled);
                                }
                                temps.again(again)?;
                                block = block_of(0)?;
                                steps = block.steps.iter();
                                at.block = 0;
                                at.index = 0;
                                continue;
                            }
                            let from = at.as_caller();
                            match self.call(calling, code, from)? {
                                Made::Runs(code) => {
                                    started = Some(code);
                                    continue 'innermost;
                                }
                                Made::Came(came) => goes_on!(Ok(came)),
                            }
                        }
                    },
                    Link::Search(search) => {
                        search.run(&mut temps, step.dst)?;
                        at.index += 1;
                        continue;
                    }
                    Link::Iter(n) => now!(iter::run(cx, n, &mut temps, at.called(program))),
                    Link::Function(f) => {
                        let captures = temps.all(&f.captures)?;
                        let scope = scopes.innermost().filter(|_| f.keeps);
                        function::value(program, f.body, f.self_capture, captures, scope)?
                    }
                    Link::Keeping(body) => {
                        let scope = scopes.innermost();
                        function::value(program, *body, false, Values::None, scope)?
                    }
                    Link::Concat(parts) => {
                        let mut out = String::new();
                        for &part in parts {
                            match temps.get(part)? {
                                Value::String(text) => out.push_str(text),
                                other => return Err(wrong_kind(other, "String")),
                            }
                        }
                        Value::string(out)
                    }
                    Link::CtlRead(src, part) => control::read(temps.get(*src)?, *part)?,
                    Link::Render(src, parts) => {
                        now!(render::run(cx, parts, temps.get(*src)?, at.called(program)))
                    }
                    &Link::Binding(binding, at) => now!(cx.start(Read {
                        binding,
                        at,
                        forces: None,
                    })),
                    Link::AppField(name) => scopes.innermost().ok_or_else(nothing)?.field(name)?,
                    Link::Replace(name, src) => {
                        let value = temps.take(*src)?;
                        scopes.own(&mut at.scoped)?.replace(name, value)?;
                        Value::Unit
                    }
                    Link::Save => scopes.innermost().ok_or_else(nothing)?.save(),
                    Link::Restore(src) => {
                        scopes.own(&mut at.scoped)?.restore(temps.get(*src)?)?;
                        Value::Unit
                    }
                    Link::Embedded(file) => {
                        let handle = cx.world.embed((**file).clone());
                        Value::Int((handle as i64).into())
                    }
                    Link::Try(t) => {
                        let value = temps.get(t.src)?;
                        match failed(value) {
                            Some(true) if at.test => {
                                let verdict = Verdict::of_try(program, t, value)?;
                                goes_on!(self.end(End::Verdict(verdict)));
                            }
                            Some(true) => {
                                let value = value.clone();
                                goes_on!(self.end(End::Return(value)))
                            }
                            Some(false) => Value::Unit,
                            None => return Err(Halt::malformed(format!("try of {value:?}"))),
                        }
                    }
                    Link::Defer(defer) => {
                        self.defer(defer, code)?;
                        self.answer = Some(Value::Unit);
                        continue 'innermost;
                    }
                    Link::RunDefer(id, returns) => {
                        let last = at.rest().deferred.pop();
                        match last.filter(|d| d.id == *id) {
                            Some(d) if d.runs(temps.peek(*returns).is_some_and(fails)) => {
                                let came = self.clean(d)?;
                                goes_on!(self.came(came))
                            }
                            Some(_) => Value::Unit,
                            None => {
                                let what = "the end of a defer that is not the last";
                                return Err(Halt::malformed(what));
                            }
                        }
                    }
                    Link::Record(value) => {
                        let value = temps.get(*value)?;
                        let row = render::row(cx, value, at.called(program))?;
                        goes_on!(self.answered(row))
                    }
                    Link::Assert(assert) => {
                        let written: Option<&Assert> = match program.instr(func, at.block, step.at)
                        {
                            Some(Instr::Assert(written)) => Some(written),
                            _ => None,
                        };
                        let written = written.ok_or_else(nothing)?;
                        let trace = std::mem::take(&mut at.rest().trace);
                        let of = (func, at.called(program));
                        let judging = assertion::Judging::new(written, assert, &temps, of, trace)?;
                        let judged = cx.start(judging)?;
                        goes_on!(self.answered(judged))
                    }
                    Link::Subtests(n) => {
                        let ran = subtests::run(cx, n, &mut temps, at.called(program))?;
                        goes_on!(self.answered(ran))
                    }
                    Link::NoMatch => {
                        return Err(Halt::Fault(Fault::new("no matching case branch")));
                    }
                    Link::Todo(todo) => return Err(Halt::Fault(reached(program, todo))),
                    Link::Unreachable(reason) => {
                        let text = format!("unreachable: {}", &**reason);
                        return Err(Halt::Fault(Fault::new(text)));
                    }
                    Link::Stop(halt) => return Err((**halt).clone()),
                    &Link::Mark(statement) => {
                        let entered = !std::mem::replace(&mut at.begun, true);
                        let debug = cx.world.debug.as_ref();
                        if debug.is_some_and(|debug| debug.comes_to(statement)) {
                            at.index += 1;
                            if self.stops_at(statement, entered) {
                                return Ok(Came::Halted);
                            }
                            continue 'innermost;
                        }
                        Value::Unit
                    }
                    &Link::Keep(from) => debug::kept(temps.peek(step.dst), temps.peek(from)),
                    &Link::Tap(stage) => {
                        if let Some(debug) = &cx.world.debug {
                            debug.taps(temps.peek(stage));
                        }
                        Value::Unit
                    }
                    &Link::Leaves(value) => {
                        let value = temps.get(value)?.clone();
                        at.index += 1;
                        if self.stops_before(&value, false) {
                            return Ok(Came::Halted);
                        }
                        continue 'innermost;
                    }
                };
                temps.write(step.dst, value)?;
                at.index += 1;
            }
        }
    }
}

/// What a call of the program's reaches.
enum Called {
    Func(FuncId),
    Value(Shared<nomi_rt::Function>),
}

impl From<Called> for Runs {
    fn from(called: Called) -> Runs {
        match called {
            Called::Func(func) => Runs::Func(func),
            Called::Value(f) => Runs::Value(f),
        }
    }
}

/// What a function value comes to when it is called.
enum Reached {
    Function(Function),
    /// It is the `yield` of a walk, and this is what the top of the stack is
    /// given for the call.
    Walk(Given),
}

impl Reached {
    fn function(self) -> Result<Function, Halt> {
        match self {
            Reached::Function(function) => Ok(function),
            Reached::Walk(_) => Err(Halt::malformed("a walk or a row that runs no function")),
        }
    }
}

/// How many calls are in progress in one that a call at `depth` makes.
#[inline(always)]
fn deeper(depth: u32) -> Result<u32, Halt> {
    match depth < MAX_DEPTH {
        true => Ok(depth + 1),
        false => Err(too_deep()),
    }
}

#[cold]
fn too_deep() -> Halt {
    let text = format!("stack overflow: more than {MAX_DEPTH} nested calls");
    Halt::Fault(Fault::new(text))
}

/// The frame that something must stand on is not there.
fn nothing() -> Halt {
    Halt::malformed("a step with no call in progress")
}

/// Adds how a deferred call failed to how its caller ends. A fault that only
/// crosses the caller keeps its text.
fn cleanup_failed(at: &mut Activation, halt: Halt) {
    let rest = at.rest();
    let (pos, block) = rest.cleaning;
    let end = rest.end.take().unwrap_or(End::Return(Value::Unit));
    rest.end = Some(match (end, halt) {
        (End::Failed(Halt::Canceled), _) => End::Failed(Halt::Canceled),
        // The end of a block fails with a task's fault, which is no
        // cleanup's. One with no line yet gets its caller's.
        (_, halt @ Halt::Fault(_)) if block => End::Failed(halt),
        (End::Failed(Halt::Fault(first)), Halt::Fault(fault)) => {
            let both = first.and_cleanup(&fault.of_cleanup(pos.line));
            End::Failed(Halt::Fault(both))
        }
        (End::Return(_) | End::Tail(..), Halt::Fault(fault)) => {
            End::Failed(Halt::Fault(fault.of_cleanup(pos.line)))
        }
        (End::Return(_) | End::Tail(..), halt) => End::Failed(halt),
        // A failure keeps its text when a cleanup is canceled, and the
        // report of a test's verdict is the test's own failure.
        (end, _) => end,
    });
}

/// Places a fault as it leaves a call.
fn pass(program: &Program, at: &Activation, mut fault: Fault) -> Result<Fault, Halt> {
    let blocks = &program.image[at.func].blocks;
    if blocks
        .get(at.block as usize)
        .is_some_and(|b| b.fault.is_some())
    {
        return Err(Halt::unsupported("fault edge"));
    }
    let instr = program.instr(at.func, at.block, instruction(program, at));
    if let Some(Instr::RunDefer(_)) = instr {
        let (pos, block) = at.cleaning();
        if !block {
            fault = fault.of_cleanup(pos.line);
        }
    }
    placed(program, at, &mut fault);
    Ok(fault)
}

/// Gives a fault that leaves a call the line it passes there.
pub(crate) fn placed(program: &Program, at: &Activation, fault: &mut Fault) {
    let instr = program.instr(at.func, at.block, instruction(program, at));
    let site = site(program, at);
    let todo = matches!(instr, Some(Instr::Todo(_)));
    let outside = site.stdlib || program.code(at.func).is_ok_and(|code| code.outside);
    fault.pass(site.line, outside, todo);
    if let Some((_, line)) = at.entered {
        fault.place(line);
    }
}

/// What debugs a run, and what it keeps of it.
#[inline(always)]
fn debugged<'a, 'r>(cx: &'r mut Cx<'a>) -> Option<(&'a Debug, &'r mut Thread)> {
    let debug = cx.world.debug.as_deref()?;
    Some((debug, cx.own.thread.as_deref_mut()?))
}

/// Tells what debugs a run how a halt leaves a call, or goes to an operation
/// that passes it on.
fn passes(cx: &mut Cx<'_>, halt: &Halt) {
    if let (Some((_, thread)), Halt::Fault(fault)) = (debugged(cx), halt) {
        thread.passes(fault);
    }
}

/// The place in the image's block of the step a call stands at.
pub(crate) fn instruction(program: &Program, at: &Activation) -> u32 {
    let code = program.code(at.func);
    code.map_or(at.index, |code| code.place(at.block, at.index))
}

/// Where a call stands.
pub(crate) fn site(program: &Program, at: &Activation) -> Pos {
    let func = &program.image[at.func];
    let term = || {
        let block = func.blocks.get(at.block as usize)?;
        Some(match block.term.as_ref()? {
            Term::Jump(t) => t.pos,
            Term::Branch(t) => t.pos,
            Term::Return(t) => t.pos,
        })
    };
    let instr = program.instr(at.func, at.block, instruction(program, at));
    let pos = instr.map(position).or_else(term);
    pos.unwrap_or(func.pos)
}

/// Selects a dispatched call's function by its receiver. The function takes
/// what a box holds wherever it takes a value of a declared type.
fn dispatch(
    program: &Program,
    calling: &Calling,
    args: &mut [Option<Value>],
) -> Result<FuncId, Halt> {
    let call = &calling.call;
    let method = call.callee.map(|sym| (sym, &**program.symbol(sym)));
    let receiver = usize::try_from(call.key_at)
        .ok()
        .and_then(|i| args.get(i)?.as_ref());
    let (Some((method, name)), Some(receiver)) = (method, receiver) else {
        return Err(Halt::malformed("a dispatched call with no receiver"));
    };
    let Some(func) = program.dispatch(method, receiver)? else {
        return Err(Halt::malformed(format!("no {name} for {receiver:?}")));
    };
    if receiver.is_boxed() {
        let image = &program.image[func];
        for (param, arg) in image.params.iter().zip(args.iter_mut().flatten()) {
            let ty = program.temp_type(image, param.temp);
            if !ty.is_some_and(|ty| program.is_erased(ty)) {
                *arg = arg.unboxed().clone();
            }
        }
    }
    Ok(func)
}

/// Whether a function that returns `value` fails.
pub(crate) fn fails(value: &Value) -> bool {
    failed(value) == Some(true)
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

/// The fault of a `todo`, whose text names its own place.
fn reached(program: &Program, todo: &Todo) -> Fault {
    let mut text = format!("todo reached at {}", place(program, todo.pos));
    let reason = &**program.str(todo.reason);
    if !reason.is_empty() {
        text.push_str(": ");
        text.push_str(reason);
    }
    Fault::new(text)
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
    use nomi_image::{ArithOp, IterDomain, IterOp, ProjKind, Temp, ValShape};

    use super::*;

    use crate::schedule::Stop;
    use crate::testing::{Build, Calls};

    const STEPS: u64 = 20_000_000;

    fn answer(program: &Shared<Program>, func: FuncId) -> Result<String, Stop> {
        let answer = Calls::new(program, STEPS).call(func, Vec::new());
        answer.map(|value| format!("{value:?}"))
    }

    /// Runs `func` a step at a time. Answers its value, and how many frames
    /// the stack held at most.
    fn stepped(program: &Shared<Program>, func: FuncId) -> (String, usize) {
        let mut deepest = 0;
        let look = |run: &mut Run| deepest = deepest.max(run.stack.len());
        let value = crate::testing::stepped(program, func, Vec::new(), look);
        (format!("{:?}", value.unwrap()), deepest)
    }

    fn fault(program: &Shared<Program>, func: FuncId) -> String {
        match answer(program, func) {
            Err(Stop::Halt(Halt::Fault(fault))) => fault.to_string(),
            other => panic!("want a fault, got {other:?}"),
        }
    }

    /// `count(n, total)`: adds one to `total`, `n` times, by a call in tail
    /// position when `tail` is set.
    fn counting(tail: bool, n: i64) -> (Shared<Program>, FuncId) {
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

    /// The compiler writes no such function. What an earlier call left in the
    /// cell must not be the answer.
    #[test]
    fn a_cell_that_an_earlier_call_left_an_int_in_is_not_read() {
        let mut b = Build::new();
        let leaves = b.symbol("leaves");
        b.func(leaves, 1, false, |f| {
            let two = f.int(2);
            let more = f.arith(ArithOp::Add, Temp(1), two);
            let more = f.arith(ArithOp::Add, more, two);
            f.ret(more);
        });
        let reads = b.symbol("reads");
        b.func(reads, 1, false, |f| {
            let never = f.temp();
            let sum = f.arith(ArithOp::Add, never, Temp(1));
            f.ret(sum);
        });
        let start = b.symbol("start");
        let start = b.func(start, 0, false, |f| {
            let one = f.int(1);
            let left = f.call(leaves, &[one]);
            let answer = f.call(reads, &[left]);
            f.ret(answer);
        });
        match answer(&b.program(), start) {
            Err(Stop::Halt(halt)) => {
                let said = format!("{halt:?}");
                assert!(said.contains("read before it is written"), "{said}");
            }
            other => panic!("want a refusal, got {other:?}"),
        }
    }

    /// A turn of one step ends between a return and the call that it answers.
    #[test]
    fn an_answer_reaches_its_caller_in_a_later_turn() {
        let (program, start) = counting(false, 50);
        assert_eq!(stepped(&program, start), ("50".to_owned(), 52));
    }

    #[test]
    fn a_tail_call_replaces_its_frame() {
        let (program, start) = counting(true, 2_000_000);
        assert_eq!(stepped(&program, start), ("2000000".to_owned(), 2));
    }

    /// An operation goes on after a call that is one too deep, and the
    /// function that asked for it returns. The call's argument and its capture
    /// are on no cell then, which the return looks at in a debug build.
    #[test]
    fn a_call_that_does_not_start_leaves_nothing_on_the_cells() {
        let mut b = Build::new();
        let [rule, count, start] = ["rule", "count", "start"].map(|n| b.symbol(n));
        b.func(rule, 2, false, |f| {
            let same = f.equal(ValShape::String, Temp(1), Temp(2));
            f.ret(same);
        });
        b.func(count, 1, false, |f| {
            let zero = f.int(0);
            let done = f.equal(ValShape::Int, Temp(1), zero);
            let more = f.branch(done);
            let text = f.text("text");
            let function = f.function(rule, false, &[text]);
            let holds = f.intrinsic("vm.when_rule", &[function, text]);
            f.ret(holds);
            f.otherwise(more);
            let one = f.int(1);
            let left = f.arith(ArithOp::Sub, Temp(1), one);
            let answer = f.call(count, &[left]);
            f.ret(answer);
        });
        // `start` is one call and `count(n)` is n + 1 more.
        let func = b.func(start, 1, false, |f| {
            let answer = f.call(count, &[Temp(1)]);
            f.ret(answer);
        });
        let program = b.program();
        for (n, holds) in [(99_997_i64, true), (99_998, false)] {
            let mut calls = Calls::new(&program, STEPS);
            let answer = calls.call(func, vec![Value::Int(n.into())]);
            assert!(matches!(answer, Ok(Value::Bool(b)) if b == holds), "{n}");
        }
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
        let ended = Calls::new(&program, 100).call(start, Vec::new());
        assert_eq!(ended.err(), Some(Stop::OverBudget));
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
        let what = "start, block 0, instruction 1: a temporary is read before it is written";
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

    /// What ends the scope of a deferred call.
    #[derive(Clone, Copy, Debug)]
    enum Ends {
        /// The function's return.
        Return,
        /// The end of its block, where the function returns.
        Returning,
        /// The end of its block, after which the function goes on.
        Within,
    }

    #[test]
    fn a_call_deferred_on_error_runs_on_an_error() {
        for (ends, out) in [
            (Ends::Return, "none\ntrap\n"),
            (Ends::Returning, "none\ntrap\n"),
            (Ends::Within, "trap\n"),
        ] {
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
                    match ends {
                        Ends::Return => {}
                        Ends::Returning => f.returns_as_ends(1, answer),
                        Ends::Within => f.run_defer(1),
                    }
                    f.ret(answer);
                });
            }
            let printed = b.printed(|f| {
                for sym in syms {
                    f.call(sym, &[]);
                }
            });
            let out = format!("{out}line 8: unreachable: body");
            assert_eq!(printed, out, "{ends:?}");
        }
    }

    #[test]
    fn a_deferred_call_that_fails_is_an_error_for_those_before_it() {
        for ends in [Ends::Return, Ends::Returning, Ends::Within] {
            let (b, [say, fail]) = cleanups();
            let out = b.printed(|f| {
                let texts = ["a", "b"].map(|t| f.text(t));
                f.defer(1, true, say, &[texts[0]]);
                f.line = 7;
                f.defer(2, false, fail, &[texts[1]]);
                match ends {
                    Ends::Return => {}
                    Ends::Returning => f.returns_as_ends(2, texts[0]),
                    Ends::Within => f.run_defer(2),
                }
            });
            let cleanup = "line 7: deferred cleanup failed: line 3: unreachable: cleanup";
            assert_eq!(out, format!("b\na\n{cleanup}"), "{ends:?}");
        }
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

    /// The task gives its turn away after each step, those between the read
    /// that takes a field and the update that replaces it too.
    #[test]
    fn an_update_of_a_field_it_took_goes_on_in_a_later_turn() {
        let mut b = Build::new();
        let [ty, same, start] = ["m.P", "same", "start"].map(|n| b.symbol(n));
        b.func(same, 1, false, |f| f.ret(Temp(1)));
        let start = b.func(start, 0, false, |f| {
            let ten = f.int(10);
            let mut p = f.structure(ty, &["n"], &[ten]);
            for _ in 0..3 {
                let n = f.field(p, "n");
                let n = f.call(same, &[n]);
                let n = f.arith(ArithOp::Add, n, ten);
                p = f.update(p, &["n"], &[n]);
            }
            let n = f.field(p, "n");
            f.ret(n);
        });
        let program = b.program();
        let marked = crate::testing::operands(&program, start);
        assert_eq!(marked[0].matches("takes").count(), 3, "{marked:?}");
        assert_eq!(stepped(&program, start), ("40".to_owned(), 2));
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
        // `start`, the operation, and one call of the walk or `same`.
        assert_eq!(stepped(&program, start), (ELEMENTS.to_string(), 3));
    }
}
