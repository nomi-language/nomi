//! std's `canvas/host`: the display a program draws on, and the one sound
//! `std::sound.play` hands it (internal/stdcanvas).
//!
//! A [`Display`] gives what a program shows to its [`Screen`], and asks it for
//! the input of each tick. The one screen here has no window. It takes each
//! frame and each sound and keeps none, and a program sees a number of ticks
//! with nothing held before it closes. A program whose run has no display ends
//! at its first frame.

use std::sync::Mutex;

use nomi_num::Int;
use nomi_rt::{Halt, List, Shared, Value};

use crate::ask::{begin, Operation, Turn, Waiting};
use crate::streams::locked;
use crate::value::{structure, Answer};
use crate::{argument, fault, Acting, Context, Reply, Wants};

/// What a program hands its display.
pub enum Shown<'a> {
    /// A frame: the size of its stage and its steps.
    Frame(&'a Int, &'a Int, &'a List),
    /// All that sounds now.
    Sounding(&'a List),
    /// One sound alone: its length in seconds and its voices.
    Sound(f64, &'a List),
}

/// What is held at a tick. The default is that nothing is, and that the
/// display has closed.
#[derive(Clone, Debug, Default)]
pub struct Input {
    pub is_open: bool,
    pub keys: Vec<String>,
    pub keys_pressed: Vec<String>,
    pub pointer: (f64, f64),
    pub is_down: bool,
    pub is_pressed: bool,
    pub controllers: Vec<Controller>,
}

/// A controller as `canvas/host.Controller` has it.
#[derive(Clone, Debug, Default)]
pub struct Controller {
    pub slot: i64,
    /// Each stick's x and y, the left one's first, and then each trigger.
    pub axes: [f64; 6],
    pub buttons: Vec<i64>,
    pub buttons_pressed: Vec<i64>,
}

/// What a [`Display`] shows things on.
pub trait Screen: Send + Sync {
    fn show(&self, what: Shown);

    /// The input of the next tick, or `None` when that has not come. Whoever
    /// has it come calls [`Display::wake`].
    fn next_input(&self) -> Option<Input>;
}

/// What a program draws on.
pub struct Display {
    screen: Box<dyn Screen>,
    waiting: Shared<Waiting>,
}

impl Display {
    pub fn on(screen: impl Screen + 'static) -> Shared<Display> {
        Shared::new(Display {
            screen: Box::new(screen),
            waiting: Shared::default(),
        })
    }

    /// One without a window that closes after so many ticks, in which nothing
    /// is held (`TourScreen` in internal/stdcanvas/tour.go).
    pub fn idle(ticks: u64) -> Shared<Display> {
        Display::on(Idle(Mutex::new(ticks)))
    }

    /// Has the program that waits for a tick ask its screen again.
    pub fn wake(&self) {
        self.waiting.wake_all();
    }
}

/// How many ticks it stays open for.
struct Idle(Mutex<u64>);

impl Screen for Idle {
    fn show(&self, _: Shown) {}

    fn next_input(&self) -> Option<Input> {
        let mut ticks = locked(&self.0);
        let is_open = *ticks > 0;
        *ticks = ticks.saturating_sub(1);
        Some(Input {
            is_open,
            ..Input::default()
        })
    }
}

impl Answer for Input {
    fn answer(self) -> Value {
        let (x, y) = self.pointer;
        let keys = self.keys.answer();
        let pressed = self.keys_pressed.answer();
        let controllers = self.controllers.answer();
        let (down, up) = (self.is_down, self.is_pressed);
        (self.is_open, keys, pressed, x, y, down, up, controllers).answer()
    }
}

impl Answer for Controller {
    fn answer(self) -> Value {
        let [left_x, left_y, right_x, right_y, left_trigger, right_trigger] = self.axes;
        let fields = [
            ("slot", self.slot.answer()),
            ("left_x", left_x.answer()),
            ("left_y", left_y.answer()),
            ("right_x", right_x.answer()),
            ("right_y", right_y.answer()),
            ("left_trigger", left_trigger.answer()),
            ("right_trigger", right_trigger.answer()),
            ("buttons", self.buttons.answer()),
            ("buttons_pressed", self.buttons_pressed.answer()),
        ];
        structure("canvas/host.Controller", fields)
    }
}

/// The wait for a tick.
struct NextInput(Shared<Display>);

impl Operation for NextInput {
    fn go(&mut self, cx: &mut dyn Context, _: Option<&Value>) -> Result<Turn<Value>, Halt> {
        // It is listed before it looks, so that no tick comes unseen.
        let listed = self.0.waiting.list(&cx.waker());
        Ok(match self.0.screen.next_input() {
            Some(input) => Turn::Done(input.answer()),
            None => Turn::Wait(Wants::Outside(listed)),
        })
    }
}

fn display(cx: &dyn Context) -> Result<Shared<Display>, Halt> {
    let missing = || fault("this program draws, and nothing here can show it");
    cx.display().ok_or_else(missing)
}

pub(crate) fn acting(name: &str) -> Option<Acting> {
    Some(match name {
        "canvas/host.present" => |cx, a| {
            let (width, height) = (argument(a, 0)?, argument(a, 1)?);
            show(cx, Shown::Frame(width, height, argument(a, 2)?))
        },
        "canvas/host.sounding" => |cx, a| show(cx, Shown::Sounding(argument(a, 0)?)),
        "canvas/host.play" => |cx, a| show(cx, Shown::Sound(argument(a, 0)?, argument(a, 1)?)),
        "canvas/host.next_input" => |cx, _| {
            let display = display(cx)?;
            begin(cx, NextInput(display))
        },
        _ => return None,
    })
}

fn show(cx: &dyn Context, what: Shown) -> Result<Reply, Halt> {
    display(cx)?.screen.show(what);
    Ok(Reply::Value(Value::Unit))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{shown, Caller};

    #[test]
    fn a_display_is_open_for_its_ticks() {
        let mut caller = Caller {
            display: Some(Display::idle(2)),
            ..Caller::default()
        };
        let mut open = || shown(&caller.call("canvas/host.next_input", &[]));
        let closed = "(false, [], [], 0, 0, false, false, [])";
        let idle = closed.replacen("false", "true", 1);
        assert_eq!([open(), open(), open()], [&idle, &idle, closed]);
    }

    #[test]
    fn a_program_that_draws_on_nothing_fails() {
        let mut caller = Caller::default();
        let steps = [400i64.answer(), 300i64.answer(), Value::List(List::EMPTY)];
        let present = crate::find("canvas/host.present");
        match present.map(|present| present.call(&mut caller, &steps)) {
            Some(Err(Halt::Fault(fault))) => {
                let want = "this program draws, and nothing here can show it";
                assert_eq!(fault.to_string(), want);
            }
            _ => panic!("no fault"),
        }
    }
}
