//! Single functions of an image, called for their values while a program is
//! compiled (`Evaluate` in internal/vm/evaluate.go).

use std::sync::Arc;

use nomi_host::Locales;
use nomi_image::{FuncId, Image};
use nomi_rt::{Halt, Impure, Shared, Value};

use crate::drive::Drive;
use crate::parts::whole_payload;
use crate::program::Program;
use crate::render::row_text;
use crate::run::Outcome;
use crate::schedule::{Clock, MainLine, Pace, Stop};
use crate::world::{Host, World};

/// An image whose functions are called one at a time.
pub struct Evaluator {
    program: Shared<Program>,
    steps: u64,
}

/// Why a function has no value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stopped {
    /// It failed, as this says.
    Failed(String),
    /// It came to what only a program that runs may do.
    Impure(Impure),
    /// It took more steps than it may.
    OverBudget,
    /// The engine could not call it to its end.
    Unable(Outcome),
}

impl From<Halt> for Stopped {
    fn from(halt: Halt) -> Stopped {
        match halt {
            Halt::Fault(fault) => Stopped::Failed(fault.to_string()),
            Halt::Impure(what) => Stopped::Impure(what),
            halt => Stopped::Unable(halt.into()),
        }
    }
}

impl From<Stop> for Stopped {
    fn from(stop: Stop) -> Stopped {
        match stop {
            Stop::Halt(halt) => halt.into(),
            Stop::OverBudget => Stopped::OverBudget,
            Stop::OverTime(_) => Stopped::Unable(crate::run::ended(stop)),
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
        program.only_values = true;
        program.read_locales_with(move || locales().map_err(Halt::malformed));
        Ok(Evaluator {
            program: Shared::new(program),
            steps,
        })
    }

    /// What `func` answers for `args`.
    pub fn call(&self, func: FuncId, args: Vec<Value>) -> Result<Value, Stopped> {
        let pace = Pace::from(Clock::Virtual);
        let world = World::new(self.program.clone(), self.steps, pace, Host::default());
        let world = Shared::new(world);
        let mut line = MainLine::new(world.clone());
        let drive = Drive::start(world, async move { line.call(func, args).await });
        drive.finish(pace.workers);
        let answer = drive.take().unwrap_or_else(|| Err(Stop::unended()));
        Ok(answer?)
    }

    /// `value` as a row of a failed test's report shows it.
    pub fn row(&self, value: Value) -> Result<String, Stopped> {
        Ok(row_text(&self.program, value)?.to_string())
    }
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
        let names = ["same", "prints", "reads", "fails", "turns", "main"];
        let [same, prints, reads, fails, turns, main] = names.map(|n| b.symbol(n));
        b.func(same, 1, false, |f| f.ret(Temp(1)));
        b.func(prints, 1, false, |f| {
            f.intrinsic("io.print", &[Temp(1)]);
            f.unit();
        });
        b.func(reads, 0, false, |f| {
            let name = f.app_field("$name");
            f.ret(name);
        });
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
        assert!(matches!(call("same", vec![text.clone()]), Ok(Value::String(x)) if &*x == "a"));
        let [func, acts] = ["prints", "io.print"].map(Into::into);
        let calls = Impure::Calls { func, acts };
        assert_eq!(
            call("prints", vec![text]).unwrap_err(),
            Stopped::Impure(calls)
        );
        assert_eq!(
            call("reads", vec![]).unwrap_err(),
            Stopped::Impure(Impure::Reads("name".into()))
        );
        assert_eq!(
            call("fails", vec![]).unwrap_err(),
            Stopped::Failed("line 3: unreachable: no".into())
        );
        assert_eq!(call("turns", vec![]).unwrap_err(), Stopped::OverBudget);
    }
}
