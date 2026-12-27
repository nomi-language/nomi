//! Who runs next. One worker takes a run, goes on with it for a slice of
//! steps, and hears why it stopped.

use nomi_image::FuncId;
use nomi_rt::{Halt, Value};

use crate::frame::Ready;
use crate::machine::Stopped;
use crate::program::Program;
use crate::task::{Own, Run};
use crate::world::World;

/// How many steps a run takes before the next one has its turn.
const SLICE: u64 = 10_000;

/// Why a call did not answer.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Stop {
    Halt(Halt),
    /// The program took more steps than it was allowed.
    OverBudget,
}

/// One run of a program: the calls its start and its end are made of, one
/// after another, over the world they share.
pub(crate) struct MainLine<'p> {
    pub(crate) world: World<'p>,
    /// What each call takes up from the one before it.
    pub(crate) own: Own,
    /// How many steps every run of the program together may still take.
    steps_left: u64,
}

impl<'p> MainLine<'p> {
    pub(crate) fn new(program: &'p Program, steps: u64) -> MainLine<'p> {
        MainLine {
            world: World::new(program),
            own: Own::default(),
            steps_left: steps,
        }
    }

    /// Runs a function to its answer.
    pub(crate) fn call(&mut self, func: FuncId, args: Vec<Value>) -> Result<Value, Stop> {
        self.finish(Ready::Nomi(func.into(), args))
    }

    /// Runs a call to its answer.
    pub(crate) fn finish(&mut self, call: Ready) -> Result<Value, Stop> {
        let mut run = Run::new(std::mem::take(&mut self.own), call);
        let ended = loop {
            let quota = SLICE.min(self.steps_left);
            let (stopped, taken) = run.slice(&self.world, quota);
            self.steps_left -= taken;
            match stopped {
                Stopped::Finished(value) => break Ok(value),
                Stopped::Faulted(halt) => break Err(Stop::Halt(halt)),
                Stopped::Quota if self.steps_left == 0 => return Err(Stop::OverBudget),
                Stopped::Quota => {}
            }
        };
        #[cfg(test)]
        assert_eq!(run.stack.len(), 0, "frames are left");
        self.own = run.own;
        ended
    }
}
