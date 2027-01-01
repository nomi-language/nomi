//! Work the engine does itself that may need Nomi code to run.
//!
//! Native code never calls the interpreter. An operation that needs a
//! program's function answers [`Step::Call`]; the machine puts the operation
//! on the frame stack, runs the function above it in the same loop, and
//! resumes the operation with the function's answer. So an impl that renders
//! a value whose impl renders another nests in the machine's own data.
//!
//! An operation that drives a walk asks for it as it asks for a function. The
//! walk answers when it is over, and until then gives the operation each
//! element with its own frames ([`Native::element`]).

use std::sync::Mutex;
use std::task::Waker;
use std::time::Duration;

use nomi_host::{
    Context, Display, Embedded, Ending, FakeProcesses, FileSystem, Got, LocaleFiles, Locales,
    PhraseTables, Standard,
};
use nomi_rt::{Fault, Halt, Handle, Shared, Step, Value};

use crate::capture::Capture;
use crate::frame::Paused;
use crate::function;
use crate::pipeline::Node;
use crate::program::Program;
use crate::scope::{Callee, Runs};
use crate::task::{Own, Request, Task};
use crate::within::Stops;
use crate::world::World;

/// What an operation comes to: its answer, or a function to run first.
pub(crate) type Next = Step<Value, Callee>;

/// A resumable operation. The run it is part of can go on on another thread.
pub(crate) trait Native: Send {
    /// Goes on until the operation has its answer or a function must run.
    /// `answer` is `None` the first time, then what each function it asked
    /// for answered.
    fn resume(&mut self, cx: &mut Cx<'_>, answer: Option<Value>) -> Result<Next, Halt>;

    /// Goes on after what it waits for failed with a fault or was canceled,
    /// which most operations do by failing with it.
    fn fail(&mut self, _cx: &mut Cx<'_>, halt: Halt) -> Result<Next, Halt> {
        Err(halt)
    }

    /// Takes an element from the walk it waits for. The walk goes on when the
    /// operation asks for it with True, and ends when it asks with False.
    fn element(&mut self, _: &mut Cx<'_>, _: Paused, _: Value) -> Result<Next, Halt> {
        Err(Halt::malformed("an element that nothing walks for"))
    }

    /// Gives up the walks it holds, when it is never to go on.
    fn paused(&mut self) -> Vec<Paused> {
        Vec::new()
    }

    /// Those walks, for a debugger to look at.
    fn walks(&self) -> Vec<&Paused> {
        Vec::new()
    }

    /// The capture that the function above it writes to, when it opened one.
    fn capture(&self) -> Option<&Shared<Mutex<Capture>>> {
        None
    }

    /// Which `Iter` operation called the function above it, as a debugger
    /// names it. Without an answer the program's own instruction says.
    fn called(&self) -> Option<&'static str> {
        None
    }
}

/// What native code reaches of a run: everything but the frame stack.
pub(crate) struct Cx<'a> {
    pub(crate) program: &'a Program,
    pub(crate) world: &'a World,
    pub(crate) task: &'a Shared<Task>,
    pub(crate) own: &'a mut Own,
    /// The call that a stage or a terminal asked for with [`Cx::asks`], until
    /// the operation it is part of passes it on.
    pub(crate) call: Option<(Callee, Vec<Value>)>,
    /// An empty list, whose memory the next call's arguments take.
    pub(crate) spare: Vec<Value>,
    /// The same for the nodes of the next run of a sequence.
    pub(crate) nodes: Vec<Option<Node>>,
    /// And for the text of the next join ([`Cx::gathered`]).
    pub(crate) text: String,
}

impl Cx<'_> {
    /// What ended `who`, a function that runs under a token of its own. A cancel
    /// that nobody asked of that token is of a task that the function awaited.
    /// There is no task of its own for it to end, so the function trapped.
    pub(crate) fn ended_by(&self, halt: Halt, who: &str) -> Halt {
        match halt {
            Halt::Canceled if !self.own.token.is_canceled() => Halt::Fault(Fault::new(format!(
                "task canceled: {who} awaited a task that was canceled, so it did not finish; \
                 use `Task.outcome` to read a cancellation you asked for"
            ))),
            halt => halt,
        }
    }
}

/// What a host function reaches of a run.
impl Context for Cx<'_> {
    fn locales(&self) -> Result<&Locales, Halt> {
        let carried = self.program.locales()?;
        let files = self.world.locale_files.as_ref();
        Ok(files.map_or(carried, |x| x.with_loaded(carried)))
    }

    fn now(&self) -> i64 {
        self.world.wall_clock()
    }

    fn files(&self) -> Shared<FileSystem> {
        let files = self.own.replaced.files.as_ref();
        files.unwrap_or(&self.world.files).clone()
    }

    fn processes(&self) -> Option<Shared<FakeProcesses>> {
        self.own.replaced.processes.clone()
    }

    fn ending(&self) -> Shared<Ending> {
        self.world.scope().on.ending()
    }

    fn stop(&mut self, call: &Handle) {
        if let Some(Stops(token)) = call.get().as_deref() {
            token.cancel(self.world);
        }
    }

    fn display(&self) -> Option<Shared<Display>> {
        self.world.display.clone()
    }

    fn locale_files(&self) -> Option<Shared<LocaleFiles>> {
        self.world.locale_files.clone()
    }

    fn embedded(&self, handle: usize) -> Option<Embedded> {
        let file = self.world.embedded(handle)?;
        let held = self.program.embedded(&file.sum);
        let missing = "the compiled program does not hold it";
        Some(Embedded {
            held: held.cloned().ok_or(missing),
            sum: file.sum,
        })
    }

    fn root(&self) -> String {
        self.program.root()
    }

    fn phrases(&self) -> &PhraseTables {
        self.program.phrases()
    }

    fn is_canceled(&self) -> bool {
        self.own.token.is_canceled()
    }

    fn waker(&self) -> Waker {
        Waker::from(self.own.signal(self.world))
    }

    fn away(&mut self, work: &mut dyn FnMut()) {
        self.world.away(work)
    }

    fn tasks(&self) -> (u64, u64) {
        self.world.tasks.counts()
    }

    fn terminal(&self, stream: i64) -> Option<bool> {
        if self.own.captures.any() {
            return None;
        }
        match self.world.standard {
            true => Some(nomi_host::is_terminal(stream)),
            // The engine keeps what the program writes, and its input may be
            // anything that can be read.
            false => (stream == 0).then_some(false),
        }
    }

    fn write(&mut self, to: Standard, octets: &[u8]) {
        match to {
            Standard::Output => self.print(octets),
            Standard::Error => self.eprint(octets),
        }
    }

    fn read_line(&mut self) -> Result<Got, Halt> {
        self.input_line()
    }

    fn input_is_ready(&mut self, within: Duration) -> bool {
        // A test's input, and what is read ahead, are there. The wait leaves
        // the input to other tasks.
        !self.world.standard
            || self.own.captures.any()
            || self.world.input().has_some()
            || nomi_host::input_is_ready(within)
    }

    fn read_chunk(&mut self, max: usize) -> Result<Got, Halt> {
        self.input_chunk(max)
    }
}

/// What native work came to.
pub(crate) enum Answer {
    Value(Value),
    /// The operation waits for this function's answer.
    Wait(Box<dyn Native>, Callee, Vec<Value>),
    /// What the machine says to this.
    Ask(Request),
}

impl Request {
    /// Asks it for an operation, which goes on with what the machine says.
    pub(crate) fn ask(self) -> Next {
        Step::Call(Runs::Ask(Box::new(self)).into(), Vec::new())
    }
}

/// How long a text may be for the next one to take over its memory.
const KEPT_TEXT: usize = 256;

impl Cx<'_> {
    /// A text that was put together in the memory of `text`, which gets it
    /// back. The value has as much as it needs.
    pub(crate) fn gathered(&mut self, mut text: String) -> Value {
        if text.capacity() > KEPT_TEXT {
            return Value::string(text);
        }
        let value = Value::string(&*text);
        text.clear();
        self.text = text;
        value
    }

    /// The arguments of a call, in memory that earlier ones had.
    #[inline]
    pub(crate) fn args<const N: usize>(&mut self, args: [Value; N]) -> Vec<Value> {
        let mut list = std::mem::take(&mut self.spare);
        list.extend(args);
        list
    }

    /// Keeps the memory of a list of arguments that is empty now for the next
    /// call's.
    #[inline(always)]
    pub(crate) fn spares(&mut self, args: Vec<Value>) {
        if self.spare.capacity() == 0 {
            // Rust would call a function to free the one without memory.
            std::mem::forget(std::mem::replace(&mut self.spare, args));
        }
    }

    /// Notes the call that a stage or a terminal needs the answer of. What
    /// they come to for each element says only that there is one, so it stays
    /// small.
    #[inline]
    pub(crate) fn asks(&mut self, callee: Callee, args: Vec<Value>) {
        let none = self.call.replace((callee, args));
        // Rust would call a function to free it.
        debug_assert!(none.is_none());
        std::mem::forget(none);
    }

    /// The same, for a function value.
    #[inline]
    pub(crate) fn asks_of<const N: usize>(
        &mut self,
        function: &Value,
        args: [Value; N],
    ) -> Result<(), Halt> {
        let runs = function::runs(function)?;
        let args = self.args(args);
        self.asks(runs.into(), args);
        Ok(())
    }

    /// The call that was asked for.
    #[inline]
    pub(crate) fn asked(&mut self) -> Result<Next, Halt> {
        let (callee, args) = self.call.take().ok_or_else(|| {
            // What answers that there is one has asked for it.
            Halt::malformed("a call that nothing asked for")
        })?;
        Ok(Step::Call(callee, args))
    }

    /// Starts an operation. One that needs no function never reaches the
    /// frame stack.
    pub(crate) fn start(&mut self, mut op: impl Native + 'static) -> Result<Answer, Halt> {
        Ok(match op.resume(self, None)? {
            Step::Done(value) => Answer::Value(value),
            Step::Call(func, args) => Answer::Wait(Box::new(op), func, args),
        })
    }
}

#[cfg(test)]
mod tests {
    use nomi_image::{FuncId, Temp, ValShape};

    use super::*;
    use crate::schedule::Stop;
    use crate::testing::{Build, Calls};

    /// A `Tree` holds a list of `Tree`s. Its Display is its name and what
    /// `shown` answers for that list, which renders each tree by the Display
    /// again. A tree named "x" fails when `fails` is set. `start` renders a
    /// tree that stands `depth` deep, with `width` of the next in each.
    fn trees(depth: usize, width: usize, fails: bool) -> (Shared<Program>, FuncId) {
        let mut b = Build::new();
        let [tree, to_string, shown, start] =
            ["m.Tree", "to_string", "shown", "start"].map(|n| b.symbol(n));
        b.func(to_string, 1, false, |f| {
            let name = f.field(Temp(1), "name");
            let leaf = f.text(if fails { "x" } else { "none" });
            let found = f.equal(ValShape::String, name, leaf);
            let more = f.branch(found);
            f.line = 6;
            let never = f.unreachable("a leaf");
            f.ret(never);
            f.otherwise(more);
            let kids = f.field(Temp(1), "kids");
            let kids = f.call(shown, &[kids]);
            let text = f.concat(&[name, kids]);
            f.ret(text);
        });
        b.func(shown, 1, false, |f| {
            let text = f.display(Temp(1), &[("m.Tree", to_string)]);
            f.ret(text);
        });
        let start = b.func(start, 0, false, |f| {
            let mut kids = f.list(&[]);
            for level in 0..=depth {
                let name = f.text(if level == 0 { "x" } else { "t" });
                let root = f.structure(tree, &["name", "kids"], &[name, kids]);
                kids = f.list(&vec![root; if level == depth { 1 } else { width }]);
            }
            let text = f.call(shown, &[kids]);
            f.ret(text);
        });
        (b.program(), start)
    }

    #[test]
    fn an_impl_runs_inside_the_rendering_its_own_rendering_started() {
        let (program, start) = trees(2, 2, false);
        let answer = Calls::new(&program, 10_000).call(start, Vec::new());
        assert_eq!(
            answer.unwrap().as_str().map(|s| &**s),
            Some("[t[t[x[], x[]], t[x[], x[]]]]")
        );
    }

    #[test]
    fn renderings_nest_in_the_machines_data() {
        let depth = 5_000;
        let (program, start) = trees(depth, 1, false);
        let mut main = Calls::new(&program, 1_000_000);
        let answer = main.call(start, Vec::new()).unwrap();
        let want = "[t".repeat(depth) + "[x[]" + &"]".repeat(depth + 1);
        assert!(answer.as_str().is_some_and(|s| **s == *want));
    }

    #[test]
    fn an_impl_that_renders_its_own_value_does_so_by_shape() {
        let mut b = Build::new();
        let [tag, to_string, start] = ["m.Tag", "to_string", "start"].map(|n| b.symbol(n));
        b.func(to_string, 1, false, |f| {
            let text = f.display(Temp(1), &[("m.Tag", to_string)]);
            f.ret(text);
        });
        let start = b.func(start, 0, false, |f| {
            let name = f.text("a");
            let value = f.structure(tag, &["name"], &[name]);
            let text = f.display(value, &[("m.Tag", to_string)]);
            f.ret(text);
        });
        let program = b.program();
        let answer = Calls::new(&program, 100).call(start, Vec::new());
        assert_eq!(answer.unwrap().as_str().map(|s| &**s), Some("Tag{name: a}"));
    }

    #[test]
    fn a_fault_in_an_impl_leaves_through_the_rendering() {
        let (program, start) = trees(3, 2, true);
        let mut main = Calls::new(&program, 10_000);
        match main.call(start, Vec::new()) {
            Err(Stop::Halt(Halt::Fault(fault))) => {
                assert_eq!(fault.to_string(), "line 6: unreachable: a leaf");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn an_equatable_impl_answers_for_the_elements_of_a_list() {
        let mut b = Build::new();
        let [tag, equal, start] = ["m.Tag", "equal?", "start"].map(|n| b.symbol(n));
        // Two tags are equal by name. The impl says what it was asked.
        b.func(equal, 2, false, |f| {
            let (a, b) = (f.field(Temp(1), "name"), f.field(Temp(2), "name"));
            let asked = f.concat(&[a, b]);
            f.intrinsic("io.print", &[asked]);
            let same = f.equal(ValShape::String, a, b);
            f.ret(same);
        });
        b.equates(tag, equal);
        let start = b.func(start, 0, false, |f| {
            let texts = ["a", "b", "1", "2"].map(|t| f.text(t));
            let [a1, a2, b1, b2] = [(0, 2), (0, 3), (1, 2), (1, 3)].map(|(name, note)| {
                f.structure(tag, &["name", "note"], &[texts[name], texts[note]])
            });
            let (xs, ys) = (f.list(&[a1, b1, a1]), f.list(&[a2, b2, b2]));
            let lists = f.equal(ValShape::Container, xs, ys);
            let found = f.intrinsic("List.contains?", &[xs, b2]);
            let (lists, found) = (f.display(lists, &[]), f.display(found, &[]));
            let text = f.concat(&[lists, found]);
            f.ret(text);
        });
        let program = b.program();
        let mut main = Calls::new(&program, 1000);
        let answer = main.call(start, Vec::new()).unwrap();
        assert_eq!(answer.as_str().map(|s| &**s), Some("FalseTrue"));
        assert_eq!(main.printed(), "aa\nbb\nab\nab\nbb\n");
    }
}
