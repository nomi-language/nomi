//! What a program on a page draws on and writes to. Its ticks and their input
//! come from the page's script.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use nomi_host::{Input, Screen, Shown, Standard};
use nomi_rt::Value;
use nomi_vm::Sink;
use serde_json::{json, Value as Json};

use crate::text;

fn locked<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A part of what a program wrote, and where it went.
pub type Part = (Standard, Vec<u8>);

/// What a program wrote, in order.
#[derive(Clone, Default)]
pub struct Written(Arc<Mutex<Vec<Part>>>);

impl Written {
    /// Where a program with this output writes.
    pub fn sink(&self) -> Sink {
        let to = self.0.clone();
        Box::new(move |on, octets| {
            let mut parts = locked(&to);
            match parts.last_mut() {
                // Each write to the standard error is a part, since how the
                // program failed is the last of them.
                Some((Standard::Output, part)) if on == Standard::Output => {
                    part.extend_from_slice(octets)
                }
                _ => parts.push((on, octets.to_vec())),
            }
        })
    }

    /// What was written since this was last asked.
    pub fn take(&self) -> Vec<Part> {
        std::mem::take(&mut *locked(&self.0))
    }

    /// How many bytes were written since then.
    pub fn len(&self) -> usize {
        locked(&self.0).iter().map(|x| x.1.len()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// A shown thing as the page's script is told of it: its kind and its text.
pub fn told(what: &Shown) -> (&'static str, String) {
    match what {
        Shown::Frame(width, height, steps) => {
            let size = |x: &nomi_num::Int| Value::Int(x.clone());
            let (width, height) = (size(width), size(height));
            ("frame", text::frame(&width, &height, steps))
        }
        Shown::Sounding(playing) => ("sounding", text::lines(playing)),
        Shown::Sound(seconds, voices) => {
            let seconds = text::value(&Value::Float(*seconds));
            let voices = text::lines(voices);
            ("sound", format!("seconds: {seconds}\n{voices}"))
        }
    }
}

/// What the page and a program hand each other.
#[derive(Default)]
struct Stage {
    /// What was written and shown since the page last looked, in order.
    shown: Vec<(&'static str, String)>,
    /// The input of the next tick, when it has come.
    input: Option<Input>,
    /// Whether the program waits for it.
    is_waiting: bool,
}

/// The screen of a program on a page.
#[derive(Clone, Default)]
pub struct Live {
    stage: Arc<Mutex<Stage>>,
    /// What its program writes.
    pub written: Written,
}

impl Screen for Live {
    fn show(&self, what: Shown) {
        self.tell(self.written.take());
        locked(&self.stage).shown.push(told(&what));
    }

    fn next_input(&self) -> Option<Input> {
        let mut stage = locked(&self.stage);
        let input = stage.input.take();
        stage.is_waiting = input.is_none();
        input
    }
}

impl Live {
    pub fn give(&self, input: Input) {
        locked(&self.stage).input = Some(input);
    }

    /// Tells the page that `written` was, before what is shown next: `written`
    /// for the standard output and `warned` for the standard error.
    pub fn tell(&self, written: Vec<Part>) {
        for (on, octets) in written {
            let kind = match on {
                Standard::Output => "written",
                Standard::Error => "warned",
            };
            let text = String::from_utf8_lossy(&octets).into_owned();
            locked(&self.stage).shown.push((kind, text));
        }
    }

    /// What was written and shown since this was last asked.
    pub fn take(&self) -> Vec<(&'static str, String)> {
        std::mem::take(&mut locked(&self.stage).shown)
    }

    /// The same with what was written last, as the page's script is told it.
    pub fn shown(&self) -> Json {
        self.tell(self.written.take());
        json!(self.take())
    }

    pub fn is_waiting(&self) -> bool {
        locked(&self.stage).is_waiting
    }
}
