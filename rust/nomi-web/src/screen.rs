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

use crate::text;

/// How many ticks a recorded run sees before its display closes.
const TICKS: u64 = 30;

/// What was shown, for the page's script, which reads the texts.
#[derive(Default)]
pub struct Seen {
    /// Each time that the program asked for a tick.
    asked: u64,
    first: Option<String>,
    shown: Option<String>,
    /// The frame that was there when it asked for the tick after the last.
    later: Option<String>,
    /// Each list of what sounds, with the tick it was said at.
    sounding: Vec<(u64, String)>,
    /// The last sound that was played alone.
    played: Option<String>,
}

#[derive(Clone, Default)]
pub struct Recorder(Arc<Mutex<Seen>>);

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
        let mut seen = locked(&self.0);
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
        let mut seen = locked(&self.0);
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
    /// What it kept, as the page's script reads it.
    pub fn json(&self) -> serde_json::Value {
        let seen = locked(&self.0);
        json!({
            "frame": seen.first,
            "later": seen.later,
            "sounding": seen.sounding,
            "sound": seen.played,
            "asked": seen.asked > 0,
        })
    }
}

/// What the page and a picture's program hand each other.
#[derive(Default)]
pub struct Stage {
    /// What was shown since the page last looked, in order.
    shown: Vec<(&'static str, String)>,
    /// The input of the next tick, when it has come.
    input: Option<Input>,
    /// Whether the program waits for it.
    is_waiting: bool,
}

#[derive(Clone, Default)]
pub struct Live(Arc<Mutex<Stage>>);

impl Screen for Live {
    fn show(&self, what: Shown) {
        locked(&self.0).shown.push(told(&what));
    }

    fn next_input(&self) -> Option<Input> {
        let mut stage = locked(&self.0);
        let input = stage.input.take();
        stage.is_waiting = input.is_none();
        input
    }
}

impl Live {
    pub fn give(&self, input: Input) {
        locked(&self.0).input = Some(input);
    }

    /// What was shown since this was last asked.
    pub fn take(&self) -> Vec<(&'static str, String)> {
        std::mem::take(&mut locked(&self.0).shown)
    }

    pub fn is_waiting(&self) -> bool {
        locked(&self.0).is_waiting
    }
}
