//! Single functions of an image, called for their values: while a program is
//! compiled (`Evaluate` in internal/vm/evaluate.go), or for a debugger where a
//! program stands (`Scope.Run` in internal/vm/debugeval.go).

use std::fmt;
use std::sync::{Arc, Weak};
use std::time::Duration;

use nomi_host::Locales;
use nomi_image::{FuncId, Image};
use nomi_rt::{Halt, Record, Shared, Value};

use crate::debug::{Debugger, Inspected};
use crate::drive::Drive;
use crate::frame::{Activation, Ready};
use crate::parts::whole_payload;
use crate::program::Program;
use crate::render::row_text;
use crate::run::Outcome;
use crate::schedule::{Clock, MainLine, Pace, Stop};
use crate::scope::{Callee, Runs, Scope, Within};
use crate::world::{Host, World};

/// An image whose functions are called one at a time. It does what a function
/// asks of the world, so one that has effects is not to be called.
pub struct Evaluator {
    program: Shared<Program>,
    steps: u64,
}

/// Where a debugged program stands, for a function to be called there.
#[derive(Clone, Default)]
pub struct Standing {
    /// The program, until its run is over.
    world: Weak<World>,
    /// The app fields in force.
    app: Option<Shared<Record>>,
}

impl fmt::Debug for Standing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Standing").finish_non_exhaustive()
    }
}

impl Standing {
    pub(crate) fn of(world: &World, at: &Activation) -> Standing {
        Standing {
            world: world.shared(),
            app: at.scope.app(),
        }
    }
}

/// Why a function has no value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stopped {
    /// It failed, as this says.
    Failed(String),
    /// It took more steps, or longer, than it may.
    OverBudget,
    /// The engine could not call it to its end.
    Unable(Outcome),
}

impl From<Halt> for Stopped {
    fn from(halt: Halt) -> Stopped {
        match halt {
            Halt::Fault(fault) => Stopped::Failed(fault.to_string()),
            halt => Stopped::Unable(halt.into()),
        }
    }
}

impl From<Stop> for Stopped {
    fn from(stop: Stop) -> Stopped {
        match stop {
            Stop::Halt(halt) => halt.into(),
            Stop::OverBudget | Stop::OverTime(_) | Stop::Asked => Stopped::OverBudget,
        }
    }
}

impl Evaluator {
    /// Each call may take `steps` instructions. `locales` reads the locale
    /// data, when a function first asks for it.
    pub fn new(
        image: Image,
        steps: u64,
        locales: impl Fn() -> Result<Arc<Locales>, String> + Send + Sync + 'static,
    ) -> Result<Evaluator, Stopped> {
        let mut program = Program::new(image)?;
        program.rules_fail = true;
        program.read_locales_with(move || locales().map_err(Halt::malformed));
        Ok(Evaluator {
            program: Shared::new(program),
            steps,
        })
    }

    /// One for functions to be called where the program of `debugger` stands.
    /// `image` has that program's functions first, by the same numbers, and
    /// then more.
    pub fn of_debugged(
        debugger: &Debugger,
        image: Image,
        steps: u64,
    ) -> Result<Evaluator, Stopped> {
        let program = Program::extending(debugger.program(), image)?;
        Ok(Evaluator {
            program: Shared::new(program),
            steps,
        })
    }

    /// What `func` answers for `args`.
    pub fn call(&self, func: FuncId, args: Vec<Value>) -> Result<Value, Stopped> {
        let pace = Pace::from(Clock::Virtual);
        let world = World::new(self.program.clone(), self.steps, pace, Host::default());
        run(world, None, Ready::Nomi(func.into(), args))
    }

    /// What `func` answers for `args` where a program stands, in at most
    /// `limit`. The program is as it was after it, but for what an effect did
    /// to the world around it: what it read of the program's input is read.
    pub fn call_at(
        &self,
        standing: &Standing,
        func: FuncId,
        args: &[&Inspected],
        limit: Duration,
    ) -> Result<Inspected, Stopped> {
        let gone = || Halt::malformed("a call where no program stands");
        let whole = args.iter().map(|x| x.value().cloned());
        let args = whole.collect::<Option<Vec<Value>>>().ok_or_else(gone)?;
        let live = standing.world.upgrade().ok_or_else(gone)?;
        let callee = Callee {
            runs: Runs::Func(func),
            within: Within::Scope(Scope::new(standing.app.clone())),
        };
        let world = live.beside(self.program.clone(), self.steps);
        // Whichever reads it, it is one input.
        let world = Shared::new(world);
        std::mem::swap(&mut *live.input(), &mut *world.input());
        let answer = run(world.clone(), Some(limit), Ready::Nomi(callee, args));
        std::mem::swap(&mut *live.input(), &mut *world.input());
        Ok(Inspected::new(&self.program, &answer?))
    }

    /// `value` as a row of a failed test's report shows it.
    pub fn row(&self, value: Value) -> Result<String, Stopped> {
        Ok(row_text(&self.program, value)?.to_string())
    }
}

fn run(
    world: impl Into<Shared<World>>,
    limit: Option<Duration>,
    call: Ready,
) -> Result<Value, Stopped> {
    let world = world.into();
    let mut line = MainLine::new(world.clone());
    let drive = Drive::start(world, async move {
        line.allow(limit);
        line.finish(call).await
    });
    drive.finish(1);
    let answer = drive.take().unwrap_or_else(|| Err(Stop::unended()));
    Ok(answer?)
}

/// The variant of an enum's value, and what it holds as one value.
pub fn held(value: &Value) -> Option<(&str, Option<Value>)> {
    let record = value.as_variant()?;
    let variant = record.variant_desc()?;
    Some((&variant.name, whole_payload(record)))
}

#[cfg(test)]
mod tests {
    use nomi_image::Temp;

    use super::*;
    use crate::testing::Build;

    fn evaluator(b: Build) -> Evaluator {
        let program = b.program();
        let none = || Err("no locale".to_owned());
        Evaluator::new(program.image.clone(), 10_000, none).unwrap()
    }

    fn found(e: &Evaluator, name: &str) -> FuncId {
        let ids = (0..e.program.image.funcs.len()).map(|x| FuncId(x as u32));
        let mut ids = ids.filter(|&x| **e.program.func_name(x) == *name);
        ids.next().unwrap()
    }

    #[test]
    fn a_function_answers_or_says_why_it_does_not() {
        let mut b = Build::new();
        let names = ["same", "fails", "turns", "main"];
        let [same, fails, turns, main] = names.map(|n| b.symbol(n));
        b.func(same, 1, false, |f| f.ret(Temp(1)));
        b.func(fails, 0, false, |f| {
            f.line = 3;
            f.unreachable("no");
            f.unit();
        });
        b.func(turns, 0, false, |f| {
            let again = f.call(turns, &[]);
            f.ret(again);
        });
        b.func(main, 0, false, |f| f.unit());
        let e = evaluator(b);
        let call = |name, args| e.call(found(&e, name), args);
        let text = Value::string("a");
        assert!(matches!(call("same", vec![text]), Ok(Value::String(x)) if &*x == "a"));
        assert_eq!(
            call("fails", vec![]).unwrap_err(),
            Stopped::Failed("line 3: unreachable: no".into())
        );
        assert_eq!(call("turns", vec![]).unwrap_err(), Stopped::OverBudget);
    }
}
