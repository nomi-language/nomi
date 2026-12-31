//! What the programs of the site draw on.
//!
//! A run that is judged or recorded has a [`Recorder`], which keeps what the
//! site's record of a block holds and hands out ticks at which nothing is held
//! (`Watch` and `TourScreen` in internal/stdcanvas). A picture on the page has
//! a [`Live`] one, whose ticks and input come from the page.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use nomi_host::{Input, Screen, Shown};
use nomi_rt::Value;
use serde_json::json;

use crate::run::Written;
use crate::text;

/// How many ticks a recorded run sees before its display closes.
pub const TICKS: u64 = 30;

/// What was shown, each as its text.
#[derive(Default)]
pub struct Seen {
    /// Each time that the program asked for a tick.
    pub asked: u64,
    /// How many bytes it had written when it first did.
    pub written: usize,
    pub first: Option<String>,
    shown: Option<String>,
    /// The frame that was there when it asked for the tick after the last.
    pub later: Option<String>,
    /// Each list of what sounds, a sound to a line, with the tick it was said
    /// at.
    pub sounding: Vec<(u64, String)>,
    /// The last sound that was played alone.
    pub played: Option<String>,
}

#[derive(Clone, Default)]
pub struct Recorder {
    seen: Arc<Mutex<Seen>>,
    /// What its program writes.
    written: Written,
}

fn locked<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A shown thing as the page's script is told of it: its kind and its text.
fn told(what: &Shown) -> (&'static str, String) {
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

impl Screen for Recorder {
    fn show(&self, what: Shown) {
        let mut seen = locked(&self.seen);
        let (kind, text) = told(&what);
        match kind {
            "frame" => {
                seen.first.get_or_insert_with(|| text.clone());
                seen.shown = Some(text);
            }
            "sounding" => {
                let tick = seen.asked;
                seen.sounding.push((tick, text));
            }
            _ => seen.played = Some(text),
        }
    }

    fn next_input(&self) -> Option<Input> {
        let mut seen = locked(&self.seen);
        if seen.asked == 0 {
            seen.written = self.written.len();
        }
        seen.asked += 1;
        if seen.asked == TICKS + 1 {
            seen.later = seen.shown.clone();
        }
        Some(Input {
            is_open: seen.asked <= TICKS,
            ..Input::default()
        })
    }
}

impl Recorder {
    /// For a program that writes to `written`.
    pub fn of(written: Written) -> Recorder {
        Recorder {
            written,
            ..Recorder::default()
        }
    }

    /// What it kept.
    pub fn take(&self) -> Seen {
        std::mem::take(&mut locked(&self.seen))
    }

    /// The same, as the page's script reads it.
    pub fn json(&self) -> serde_json::Value {
        let seen = locked(&self.seen);
        json!({
            "frame": seen.first,
            "later": seen.later,
            "sounding": seen.sounding,
            "sound": seen.played,
            "asked": seen.asked > 0,
            "written": seen.written,
        })
    }
}

/// What the page and a picture's program hand each other.
#[derive(Default)]
pub struct Stage {
    /// What was written and shown since the page last looked, in order.
    shown: Vec<(&'static str, String)>,
    /// The input of the next tick, when it has come.
    input: Option<Input>,
    /// Whether the program waits for it.
    is_waiting: bool,
}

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

    /// Tells the page that `written` was, before what is shown next.
    pub fn tell(&self, written: Vec<u8>) {
        if !written.is_empty() {
            let text = String::from_utf8_lossy(&written).into_owned();
            locked(&self.stage).shown.push(("written", text));
        }
    }

    /// What was written and shown since this was last asked.
    pub fn take(&self) -> Vec<(&'static str, String)> {
        std::mem::take(&mut locked(&self.stage).shown)
    }

    pub fn is_waiting(&self) -> bool {
        locked(&self.stage).is_waiting
    }
}
