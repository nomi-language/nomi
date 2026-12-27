//! Module-level bindings, which are computed when first read
//! (internal/vm/once.go).

use nomi_rt::{Fault, Halt, Step, Value};

use crate::native::{Cx, Native, Next};
use crate::scope::{Callee, Runs, Scope, Within};

/// The state of one binding.
#[derive(Clone, Debug, Default)]
pub(crate) enum Binding {
    #[default]
    Unread,
    /// Its initializer is running.
    Running,
    Value(Value),
}

/// Reads a binding.
pub(crate) struct Read {
    /// Its place among the program's.
    pub(crate) binding: usize,
}

impl Native for Read {
    fn resume(&mut self, cx: &mut Cx<'_>, answer: Option<Value>) -> Result<Next, Halt> {
        let Some((sym, initializer)) = cx.program.initializer(self.binding) else {
            return Err(Halt::malformed("a binding nothing initializes"));
        };
        let state = &mut cx.bindings[self.binding];
        if let Some(value) = answer {
            *state = Binding::Value(value.clone());
            return Ok(Step::Done(value));
        }
        match state {
            Binding::Value(value) => Ok(Step::Done(value.clone())),
            Binding::Running => {
                let name = &**cx.program.symbol(sym);
                let text = format!("cyclic 'once' binding: '{name}' depends on itself");
                Err(Halt::Fault(Fault::new(text)))
            }
            Binding::Unread => {
                *state = Binding::Running;
                // Its value is every reader's, so it has the app fields the
                // boot answered, whatever a test replaced at this read.
                let scope = Scope::new(cx.app.clone()).unkept();
                let callee = Callee {
                    runs: Runs::Func(initializer),
                    within: Within::Scope(scope),
                };
                Ok(Step::Call(callee, Vec::new()))
            }
        }
    }

    /// A failed initializer leaves no value, so the next read runs it again.
    fn fail(&mut self, cx: &mut Cx<'_>, fault: Fault) -> Result<Next, Halt> {
        cx.bindings[self.binding] = Binding::Unread;
        Err(Halt::Fault(fault))
    }
}

#[cfg(test)]
mod tests {
    use nomi_image::{ArithOp, FuncId};

    use super::*;
    use crate::machine::{Machine, Stop};
    use crate::program::Program;
    use crate::testing::Build;

    /// Calls `func` twice in one run.
    fn twice(program: &Program, func: FuncId) -> (String, [String; 2]) {
        let mut machine = Machine::new(program, 1000);
        let answers = [(); 2].map(|()| match machine.call(func, Vec::new()) {
            Ok(value) => format!("{value:?}"),
            Err(Stop::Halt(Halt::Fault(fault))) => fault.to_string(),
            Err(other) => panic!("{other:?}"),
        });
        (machine.cx.output.stdout, answers)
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
