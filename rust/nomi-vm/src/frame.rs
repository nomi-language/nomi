//! The frame stack. Everything a call in progress holds is here, so a stack
//! may be put aside between any two steps and taken up again.

use nomi_image::{FuncId, Temp};
use nomi_rt::{Halt, List, Value};

use crate::link::Code;
use crate::native::Native;

#[derive(Default)]
pub(crate) struct Stack {
    frames: Vec<Frame>,
    /// Every Nomi frame's cells, the innermost frame's last.
    cells: Vec<Option<Value>>,
}

pub(crate) enum Frame {
    Nomi(Activation),
    /// A native operation waiting for the function above it to answer.
    Native(Box<dyn Native>),
}

/// One Nomi call in progress. It stands at the instruction it runs next, or
/// at the call whose answer it waits for.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Activation {
    pub(crate) func: FuncId,
    pub(crate) block: usize,
    pub(crate) index: usize,
    /// How many Nomi calls are in progress, this one counted.
    pub(crate) depth: u32,
    /// The line of the program's own call that a tail call from it into the
    /// standard library left no frame for. A fault that never leaves the
    /// library is placed there.
    pub(crate) entry_line: Option<i32>,
    /// Where its cells start.
    base: usize,
    /// How many it has.
    temps: usize,
}

impl Stack {
    /// The innermost frame.
    pub(crate) fn top(&mut self) -> Option<&mut Frame> {
        self.frames.last_mut()
    }

    /// The innermost Nomi call, which a native operation above it serves.
    pub(crate) fn activation(&self) -> Option<&Activation> {
        self.frames.iter().rev().find_map(|frame| match frame {
            Frame::Nomi(at) => Some(at),
            Frame::Native(_) => None,
        })
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.frames.len()
    }

    /// Starts a call, with its arguments in its parameters' cells.
    pub(crate) fn enter(
        &mut self,
        func: FuncId,
        code: &Code,
        args: Vec<Value>,
        depth: u32,
        entry_line: Option<i32>,
    ) -> Result<(), Halt> {
        if args.len() != code.params.len() {
            let (given, taken) = (args.len(), code.params.len());
            return Err(Halt::malformed(format!(
                "{given} arguments for a function of {taken} parameters"
            )));
        }
        let at = Activation {
            func,
            block: 0,
            index: 0,
            depth,
            entry_line,
            base: self.cells.len(),
            temps: code.temps,
        };
        self.cells.resize(at.base + at.temps, None);
        self.frames.push(Frame::Nomi(at));
        for (&param, arg) in code.params.iter().zip(args) {
            self.write(&at, param, arg)?;
        }
        Ok(())
    }

    /// Puts a native operation above the call it serves.
    pub(crate) fn wait(&mut self, op: Box<dyn Native>) {
        self.frames.push(Frame::Native(op));
    }

    pub(crate) fn pop(&mut self) -> Option<Frame> {
        let frame = self.frames.pop()?;
        if let Frame::Nomi(at) = &frame {
            self.cells.truncate(at.base);
        }
        Some(frame)
    }

    pub(crate) fn temps(&self, at: &Activation) -> Temps<'_> {
        Temps(&self.cells[at.base..at.base + at.temps])
    }

    /// Writes a temporary of `at`. `Temp::NONE` is an answer nothing reads.
    pub(crate) fn write(&mut self, at: &Activation, temp: Temp, value: Value) -> Result<(), Halt> {
        if temp == Temp::NONE {
            return Ok(());
        }
        let cells = &mut self.cells[at.base..at.base + at.temps];
        match cells.get_mut(temp.0 as usize) {
            Some(cell) => {
                *cell = Some(value);
                Ok(())
            }
            None => Err(Halt::malformed(format!("no temporary t{}", temp.0))),
        }
    }
}

/// One call's temporaries, to read.
#[derive(Clone, Copy)]
pub(crate) struct Temps<'a>(&'a [Option<Value>]);

impl<'a> Temps<'a> {
    pub(crate) fn get(self, temp: Temp) -> Result<&'a Value, Halt> {
        let cell = self.0.get(temp.0 as usize).and_then(Option::as_ref);
        cell.ok_or_else(|| Halt::malformed(format!("t{} is read before it is written", temp.0)))
    }

    pub(crate) fn all(self, temps: &[Temp]) -> Result<Vec<Value>, Halt> {
        temps.iter().map(|&t| self.get(t).cloned()).collect()
    }

    pub(crate) fn list(self, temp: Temp) -> Result<&'a List, Halt> {
        let value = self.get(temp)?;
        let wrong = || Halt::malformed(format!("{value:?} where a List belongs"));
        value.as_list().ok_or_else(wrong)
    }

    pub(crate) fn bool(self, temp: Temp) -> Result<bool, Halt> {
        let value = self.get(temp)?;
        let wrong = || Halt::malformed(format!("{value:?} where a Bool belongs"));
        value.as_bool().ok_or_else(wrong)
    }
}
