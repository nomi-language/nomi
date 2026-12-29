//! Module-level bindings, which are computed when first read
//! (internal/vm/once.go).

use std::sync::{Mutex, OnceLock};

use nomi_image::Pos;
use nomi_rt::{Fault, Halt, Shared, Step, Value};

use crate::native::{Cx, Native, Next};
use crate::scope::{Callee, Runs, Scope, Within};
use crate::task::{Event, Wait, What};
use crate::world::locked;

/// One binding.
#[derive(Default)]
pub(crate) struct Cell {
    value: OnceLock<Value>,
    /// Happens when the task that computes it is done, with a value or
    /// without.
    forced: Mutex<Option<Shared<Event>>>,
}

impl Cell {
    /// The binding, once something has computed it.
    pub(crate) fn value(&self) -> Option<&Value> {
        self.value.get()
    }

    /// One that has a value already.
    pub(crate) fn of(value: Value) -> Cell {
        Cell {
            value: value.into(),
            forced: Mutex::default(),
        }
    }

    /// The task that computes it is no more.
    pub(crate) fn abandon(&self) {
        *locked(&self.forced) = None;
    }
}

/// Reads a binding.
pub(crate) struct Read {
    /// Its place among the program's.
    pub(crate) binding: usize,
    pub(crate) at: Pos,
    /// This read computes it, and then this happens.
    pub(crate) forces: Option<Shared<Event>>,
}

impl Native for Read {
    fn resume(&mut self, cx: &mut Cx<'_>, answer: Option<Value>) -> Result<Next, Halt> {
        let cell = &cx.world.bindings[self.binding];
        if let (Some(value), true) = (answer, self.forces.is_some()) {
            // Nothing else computes it, so this is its first value.
            let value = cell.value.get_or_init(|| value).clone();
            self.end(cx);
            return Ok(Step::Done(value));
        }
        if let Some(value) = cell.value.get() {
            return Ok(Step::Done(value.clone()));
        }
        let Some((sym, initializer)) = cx.program.initializer(self.binding) else {
            return Err(Halt::malformed("a binding nothing initializes"));
        };
        if cx.own.forcing.contains(&self.binding) {
            let name = &**cx.program.symbol(sym);
            let text = format!("cyclic 'once' binding: '{name}' depends on itself");
            return Err(Halt::Fault(Fault::new(text)));
        }
        let done = Shared::<Event>::default();
        let mut forced = locked(&cell.forced);
        // The task that computed it may just have ended.
        if let Some(value) = cell.value.get() {
            return Ok(Step::Done(value.clone()));
        }
        if let Some(done) = &*forced {
            // Another task computes it. No cancel ends this wait, as in the
            // Go engine.
            return Ok(Wait::of(done.clone(), What::Once, self.at).ask());
        }
        *forced = Some(done.clone());
        drop(forced);
        self.forces = Some(done);
        cx.own.forcing.push(self.binding);
        // Its value is every reader's, so it has the app fields the boot
        // answered, whatever a test replaced at this read.
        let scope = Scope::new(cx.world.app()).unkept();
        let callee = Callee {
            runs: Runs::Func(initializer),
            within: Within::Scope(scope),
        };
        Ok(Step::Call(callee, Vec::new()))
    }

    /// A failed initializer leaves no value, so the next read runs it again.
    fn fail(&mut self, cx: &mut Cx<'_>, halt: Halt) -> Result<Next, Halt> {
        self.end(cx);
        Err(halt)
    }
}

impl Read {
    /// The initializer is over, with a value or without, if this read ran it.
    fn end(&mut self, cx: &mut Cx<'_>) {
        if let Some(done) = self.forces.take() {
            cx.own.forcing.pop();
            let mut forced = locked(&cx.world.bindings[self.binding].forced);
            // A test that is over may still run while the next computes it.
            if forced.as_ref().is_some_and(|of| Shared::ptr_eq(of, &done)) {
                *forced = None;
            }
            drop(forced);
            done.happen(cx.world);
        }
    }
}

#[cfg(test)]
mod tests {
    use nomi_image::{ArithOp, FuncId};

    use super::*;
    use crate::program::Program;
    use crate::schedule::Stop;
    use crate::testing::{Build, Calls};

    /// Calls `func` twice in one run.
    fn twice(program: &Shared<Program>, func: FuncId) -> (String, [String; 2]) {
        let mut main = Calls::new(program, 1000);
        let answers = [(); 2].map(|()| match main.call(func, Vec::new()) {
            Ok(value) => format!("{value:?}"),
            Err(Stop::Halt(Halt::Fault(fault))) => fault.to_string(),
            Err(other) => panic!("{other:?}"),
        });
        let stdout = main.printed();
        (stdout, answers)
    }

    #[test]
    fn a_binding_is_computed_once() {
        let mut b = Build::new();
        let [answer, make, start] = ["answer", "make", "start"].map(|n| b.symbol(n));
        let make = b.func(make, 0, false, |f| {
            let text = f.text("computing");
            f.intrinsic("io.print", &[text]);
            let n = f.int(21);
            f.ret(n);
        });
        b.once(answer, make);
        let start = b.func(start, 0, false, |f| {
            let (a, b) = (f.once(answer), f.once(answer));
            let sum = f.arith(ArithOp::Add, a, b);
            f.ret(sum);
        });
        let (stdout, answers) = twice(&b.program(), start);
        assert_eq!(stdout, "computing\n");
        assert_eq!(answers, ["42", "42"]);
    }

    #[test]
    fn a_failed_binding_runs_again() {
        let mut b = Build::new();
        let [answer, make, start] = ["answer", "make", "start"].map(|n| b.symbol(n));
        let make = b.func(make, 0, false, |f| {
            let text = f.text("computing");
            f.intrinsic("io.print", &[text]);
            f.line = 3;
            let never = f.unreachable("no");
            f.ret(never);
        });
        b.once(answer, make);
        let start = b.func(start, 0, false, |f| {
            let value = f.once(answer);
            f.ret(value);
        });
        let (stdout, answers) = twice(&b.program(), start);
        assert_eq!(stdout, "computing\ncomputing\n");
        assert_eq!(answers, ["line 3: unreachable: no"; 2]);
    }

    #[test]
    fn a_binding_that_reads_itself_fails() {
        let mut b = Build::new();
        let [a, c, make_a, make_c] = ["a", "c", "make_a", "make_c"].map(|n| b.symbol(n));
        let make_a = b.func(make_a, 0, false, |f| {
            f.line = 3;
            let value = f.once(c);
            f.ret(value);
        });
        let make_c = b.func(make_c, 0, false, |f| {
            f.line = 4;
            let value = f.once(a);
            f.ret(value);
        });
        b.once(a, make_a);
        b.once(c, make_c);
        let (_, answers) = twice(&b.program(), make_c);
        assert_eq!(
            answers,
            ["line 4: cyclic 'once' binding: 'a' depends on itself"; 2]
        );
    }
}
