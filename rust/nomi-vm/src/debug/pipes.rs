//! The pipeline that a frame is in, stage by stage
//! (internal/vm/debugpipe.go).
//!
//! The compiler lists the stages of each pipeline and the temporary that
//! holds the value of each. A lazy stage's value is a sequence that has not
//! run, so the debugger lists such sequences, and a run of one that is listed
//! notes the elements it gives.

use std::collections::HashMap;
use std::sync::{Mutex, Weak};

use nomi_image::{Func, Pipe, Pos};
use nomi_rt::{List, Seq, Shared, Value};

use super::frames::{read, Defined, Point, Position, Variable, GIVEN_AWAY};
use super::inspect::Inspected;
use super::Debug;
use crate::frame::Activation;
use crate::program::Program;
use crate::world::locked;

/// How many elements of a lazy stage are kept.
const KEPT: usize = 100;

/// What a lazy stage gave in its latest run.
#[derive(Default)]
pub(crate) struct Tap(Mutex<Gave>);

#[derive(Default)]
struct Gave {
    ran: bool,
    items: Vec<Value>,
    more: usize,
}

impl Tap {
    pub(crate) fn starts(&self) {
        *locked(&self.0) = Gave {
            ran: true,
            ..Gave::default()
        };
    }

    pub(crate) fn gives(&self, item: &Value) {
        let mut gave = locked(&self.0);
        match gave.items.len() < KEPT {
            true => gave.items.push(item.clone()),
            false => gave.more += 1,
        }
    }
}

/// The lazy stages there are, each by the place of its sequence, which the
/// pointer to it keeps from being used again.
#[derive(Default)]
pub(super) struct Taps {
    all: HashMap<usize, (Weak<Seq>, Shared<Tap>)>,
    /// How many there were after the ones that are gone were last dropped.
    left: usize,
}

fn place(seq: &Shared<Seq>) -> usize {
    Shared::as_ptr(seq) as usize
}

impl Debug {
    /// Lists the value of a pipeline's stage when it is a lazy sequence. One
    /// that only shows a collection has nothing to note.
    pub(crate) fn taps(&self, value: Option<&Value>) {
        let Some(Value::Seq(seq)) = value else {
            return;
        };
        if seq.source().is_some() {
            return;
        }
        let mut taps = locked(&self.taps);
        if taps.all.len() >= 64.max(2 * taps.left) {
            taps.all.retain(|_, (seq, _)| seq.strong_count() > 0);
            taps.left = taps.all.len();
        }
        let new = || (Shared::downgrade(seq), Shared::default());
        taps.all.entry(place(seq)).or_insert_with(new);
    }

    /// What notes the elements of a sequence that is about to run.
    pub(crate) fn tap(&self, value: &Value) -> Option<Shared<Tap>> {
        let Value::Seq(seq) = value else {
            return None;
        };
        let taps = locked(&self.taps);
        taps.all.get(&place(seq)).map(|(_, tap)| tap.clone())
    }

    /// Each stage of the pipeline that a call is in, or of the one it
    /// finished last.
    pub(super) fn pipeline(
        &self,
        defined: &Defined,
        at: &Activation,
        cells: &[Option<Value>],
        point: Point,
    ) -> Vec<Variable> {
        let program = &self.program;
        let func = &program.image[at.func];
        let Some(pipe) = pipe_at(func, point.pos) else {
            return Vec::new();
        };
        let stages = pipe.stages.iter().map(|stage| {
            let value = read(program, at.func, cells, stage.temp);
            let value = value.filter(|_| defined.before(func, point, stage.temp));
            let (ty, value, text) = match value {
                None => ("", Value::Unit, Some("not run yet".to_owned())),
                Some(Value::Skip) => ("", Value::Unit, Some(GIVEN_AWAY.to_owned())),
                Some(value @ Value::Seq(seq)) if seq.source().is_none() => {
                    let (value, text) = self.gave(program, value);
                    ("Iter", value, Some(text))
                }
                Some(value) => ("", value.clone(), None),
            };
            Variable {
                name: program.str(stage.text).to_string(),
                ty: ty.to_owned(),
                value: Inspected::new(program, &value),
                text,
                bound: Some(Position::of(program, stage.pos)),
            }
        });
        stages.collect()
    }

    /// What a lazy stage gave, and how that reads.
    fn gave(&self, program: &Shared<Program>, seq: &Value) -> (Value, String) {
        let Some(tap) = self.tap(seq) else {
            return (seq.clone(), "lazy".to_owned());
        };
        let gave = locked(&tap.0);
        if !gave.ran {
            return (seq.clone(), "lazy; not run yet".to_owned());
        }
        let items = Value::List(List::onto(gave.items.iter().cloned(), List::EMPTY));
        let mut text = Inspected::new(program, &items).text();
        if gave.more > 0 {
            text.push_str(&format!(" and {} more", gave.more));
        }
        (items, text)
    }
}

/// The innermost pipeline that a place is in, or else the one that ended last
/// before it.
fn pipe_at(func: &Func, pos: Pos) -> Option<&Pipe> {
    let at = (pos.line, pos.col);
    let start = |pipe: &Pipe| (pipe.pos.line, pipe.pos.col);
    let end = |pipe: &Pipe| (pipe.pos.end_line, pipe.pos.end_col);
    // The first of those that are equal.
    let later = |best: Option<&'_ Pipe>, key: (i32, i32), of: &dyn Fn(&Pipe) -> (i32, i32)| {
        best.is_none_or(|best| key > of(best))
    };
    let (mut inner, mut last) = (None, None);
    for pipe in func.pipes.iter() {
        if start(pipe) <= at && at <= end(pipe) && later(inner, start(pipe), &start) {
            inner = Some(pipe);
        }
        if end(pipe) < at && later(last, end(pipe), &end) {
            last = Some(pipe);
        }
    }
    inner.or(last)
}
