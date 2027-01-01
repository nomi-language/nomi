//! A program that stays loaded for a host to call what it exports.
//!
//! Its boot runs once. What is asked of it after that runs in the world that
//! the boot left, one thing at a time, so a call reads the app fields and the
//! bindings that those before it did. A call that fails, or runs past its
//! limit, ends as a task that is canceled does, and the next runs as if it had
//! not been.
//!
//! An argument is the JSON text that the parameter's `FromJson` reads, and the
//! answer is the text that the result's `ToJson` writes. The image has the
//! functions that do both beside each export (`Export` in nomi-image).

use std::future::Future;
use std::time::Duration;

use nomi_image::{Export, StrId};
use nomi_rt::{Halt, Shared, Value, RESULT};

use crate::drive::{Drive, Pumped};
use crate::parts::whole_payload;
use crate::program::Program;
use crate::run::{boot_run, clean_up, ended, faulted, main_run, Ending, Outcome};
use crate::schedule::{Clock, MainLine, Stop};
use crate::world::{Host, World};

/// A loaded program, which whoever holds it drives as it does a
/// [`Session`](crate::Session).
pub struct Instance {
    program: Shared<Program>,
    drive: Shared<Drive<(MainLine, Answer)>>,
    /// Its main line, unless something is asked of it.
    line: Option<MainLine>,
}

/// What came of something that was asked: the JSON text of a call's result, or
/// `null` for what has none.
pub type Answer = Result<String, Unanswered>;

const NOTHING: &str = "null";

pub(crate) const NO_MAIN: &str =
    "this program has no `fn main`; it is called through its exported functions";

/// Why there is no answer. The program is as it was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unanswered {
    /// `Exited` with a status when the program failed, and `Stopped` when it
    /// ran past its limit.
    pub outcome: Outcome,
    /// What `nomi run` prints for it, without its last line end.
    pub why: String,
    /// What is wrong with what the host asked, when that is why.
    pub refusal: Option<Refusal>,
}

/// What is wrong with what a host asked of a program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// It exports no such function, or has no `main`.
    Unknown,
    /// The arguments are not the ones that the function takes.
    Arguments,
}

/// One exported function, as a host is told of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exported {
    pub name: String,
    /// The name and the type of each parameter.
    pub params: Vec<(String, String)>,
    /// The type of its result as Nomi writes it, or "" for Unit.
    pub result: String,
    /// Its declaration without `export fn`.
    pub signature: String,
}

impl From<Outcome> for Unanswered {
    fn from(outcome: Outcome) -> Unanswered {
        let why = outcome.end().1.unwrap_or_default();
        Unanswered {
            outcome,
            why,
            refusal: None,
        }
    }
}

impl From<Ending> for Unanswered {
    fn from(ending: Ending) -> Unanswered {
        Unanswered {
            outcome: Outcome::Exited(ending.status),
            why: ending.report.trim_end_matches('\n').to_owned(),
            refusal: None,
        }
    }
}

impl From<Stop> for Unanswered {
    fn from(stop: Stop) -> Unanswered {
        match faulted("", stop) {
            Ok(ending) => ending.into(),
            Err(stop) => ended(stop).into(),
        }
    }
}

fn refused(refusal: Refusal, why: String) -> Unanswered {
    Unanswered {
        refusal: Some(refusal),
        ..Ending::failed(why).into()
    }
}

impl Instance {
    /// Loads `program`. Its first answer is that of its boot, and of its
    /// `main` when it `runs_main` and has one, which may take `limit`. One that
    /// has none did not start, and is not to be asked anything.
    pub fn start(
        program: Shared<Program>,
        host: Host,
        runs_main: bool,
        limit: Option<Duration>,
    ) -> Instance {
        let runs_main = runs_main && program.image.has_main;
        let pace = Clock::Real.into();
        let world = Shared::new(World::new(program.clone(), u64::MAX, pace, host));
        let mut instance = Instance {
            program,
            drive: Drive::standing(world.clone()),
            line: Some(MainLine::new(world)),
        };
        if let Some(line) = instance.line.take() {
            instance.ask(line, limit, move |mut line| async move {
                let answer = start(&mut line, runs_main).await;
                (line, answer)
            });
        }
        instance
    }

    /// The functions that it exports, in the order they are declared.
    pub fn exports(&self) -> Vec<Exported> {
        let exports = self.program.image.exports.iter();
        exports.map(|x| self.exported(x)).collect()
    }

    fn exported(&self, export: &Export) -> Exported {
        let text = |id: StrId| self.program.str(id).to_string();
        let params = export.params.iter().map(|x| (x.name, x.ty));
        let of = params.clone().map(|(name, ty)| (text(name), text(ty)));
        Exported {
            name: text(export.name),
            params: of.collect(),
            result: text(export.result),
            signature: self.program.signature(export.name, params, export.result),
        }
    }

    /// Starts a call of the function that is exported as `name`, with the
    /// arguments that the JSON array `args` holds. It may take `limit`.
    pub fn call(
        &mut self,
        name: &str,
        args: &str,
        limit: Option<Duration>,
    ) -> Result<(), Unanswered> {
        let exports = &self.program.image.exports;
        let at = exports
            .iter()
            .position(|x| **self.program.str(x.name) == *name);
        let at = at.ok_or_else(|| self.unknown(name))?;
        let signature = self.exported(&exports[at]).signature;
        let wanted = exports[at].params.len();
        let texts = nomi_host::json_elements(args);
        let texts = texts.ok_or_else(|| {
            let why = format!("the arguments to `{signature}` must be a JSON array");
            refused(Refusal::Arguments, why)
        })?;
        if texts.len() != wanted {
            let s = if wanted == 1 { "" } else { "s" };
            let given = texts.len();
            let why =
                format!("`{signature}` takes {wanted} argument{s}, and was called with {given}");
            return Err(refused(Refusal::Arguments, why));
        }
        let texts: Vec<_> = texts.into_iter().map(Value::string).collect();
        let line = self.idle()?;
        self.ask(line, limit, move |mut line| async move {
            let answer = call(&mut line, at, &signature, texts).await;
            (line, answer)
        });
        Ok(())
    }

    /// Starts its `main`, which may take `limit`. The program stays loaded
    /// after it.
    pub fn main(&mut self, limit: Option<Duration>) -> Result<(), Unanswered> {
        if !self.program.image.has_main {
            return Err(refused(Refusal::Unknown, NO_MAIN.to_owned()));
        }
        let line = self.idle()?;
        self.ask(line, limit, |mut line| async move {
            let ran = main_run(&mut line).await.map_err(Unanswered::from);
            (line, ran.and_then(done).map(|()| NOTHING.to_owned()))
        });
        Ok(())
    }

    fn unknown(&self, name: &str) -> Unanswered {
        let mut names: Vec<_> = self.exports().into_iter().map(|x| x.name).collect();
        names.sort();
        let why = match names.is_empty() {
            true => format!("no exported function `{name}`: this program exports no functions"),
            false => {
                let names = names.join(", ");
                format!("no exported function `{name}`; the exported functions are {names}")
            }
        };
        refused(Refusal::Unknown, why)
    }

    fn idle(&mut self) -> Result<MainLine, Unanswered> {
        let busy = "the program has not answered what it was asked before";
        let busy = || Ending::failed(busy.to_owned()).into();
        self.line.take().ok_or_else(busy)
    }

    fn ask<F>(&self, mut line: MainLine, limit: Option<Duration>, what: impl FnOnce(MainLine) -> F)
    where
        F: Future<Output = (MainLine, Answer)> + Send + 'static,
    {
        let world = line.world.clone();
        world.stopper.renew();
        line.can_be_stopped(true);
        world.schedule(|scheduler| scheduler.stop_after(limit));
        self.drive.ask(what(line));
    }

    /// Runs what can run, for at most `quota` instructions: what is asked of
    /// it, and the tasks that go on beside. It is over when there is an answer.
    /// A program that is asked nothing goes on with its tasks alone.
    pub fn pump(&mut self, quota: u64) -> Pumped {
        self.drive.pump(quota)
    }

    /// What came of what was asked, once it is over. The next may be asked
    /// then.
    pub fn answer(&mut self) -> Option<Answer> {
        let (line, answer) = self.drive.take()?;
        line.world.schedule(|scheduler| scheduler.stop_after(None));
        self.line = Some(line);
        self.drive.stands();
        Some(answer)
    }

    /// Runs what is asked to its end on this thread, and answers what came of
    /// it.
    pub fn finish(&mut self) -> Answer {
        self.drive.finish(1);
        let unended = || Err(ended(Stop::unended()).into());
        self.answer().unwrap_or_else(unended)
    }
}

/// Runs a program's boot, and its `main` when it `runs_main`. One that fails
/// shuts the program down.
async fn start(line: &mut MainLine, runs_main: bool) -> Answer {
    let ran = match boot_run(line).await {
        Ok(None) if runs_main => main_run(line).await.map(Some),
        booted => booted,
    };
    let failed = match ran {
        Ok(ending) => match ending.map_or(Ok(()), done) {
            Ok(()) => return Ok(NOTHING.to_owned()),
            Err(failed) => failed,
        },
        Err(stop) => stop.into(),
    };
    line.can_be_stopped(false);
    line.drain().await?;
    let Some(cleanup) = clean_up(line).await? else {
        return Err(failed);
    };
    Err(Unanswered {
        why: format!("{}; cleanup error: {cleanup}", failed.why),
        ..failed
    })
}

/// How a `main` ended, when it failed.
fn done(ending: Ending) -> Result<(), Unanswered> {
    match ending.status == 0 && ending.report.is_empty() {
        true => Ok(()),
        false => Err(ending.into()),
    }
}

/// Reads the arguments, runs the function and writes its result.
async fn call(line: &mut MainLine, at: usize, signature: &str, texts: Vec<Value>) -> Answer {
    let program = line.world.program.clone();
    let export = &program.image.exports[at];
    let mut args = Vec::new();
    for (param, text) in export.params.iter().zip(texts) {
        let read = line.call(param.decode, vec![text]).await?;
        let read = read.as_variant();
        let held = read.and_then(|x| Some((x.variant_of(RESULT)?, whole_payload(x)?)));
        args.push(match held {
            Some(("Ok", value)) => value,
            Some((_, Value::String(why))) => {
                let (name, why) = (&**program.str(param.name), &*why);
                let why = format!("argument `{name}` of `{signature}`: {why}");
                return Err(refused(Refusal::Arguments, why));
            }
            _ => return Err(malformed("an argument that is read as no Result")),
        });
    }
    let result = line.call(export.func, args).await?;
    let Some(encode) = export.encode else {
        return Ok(NOTHING.to_owned());
    };
    match line.call(encode, vec![result]).await? {
        Value::String(text) => Ok(text.to_string()),
        _ => Err(malformed("a result that is written as no String")),
    }
}

fn malformed(what: &str) -> Unanswered {
    Stop::Halt(Halt::malformed(what)).into()
}
