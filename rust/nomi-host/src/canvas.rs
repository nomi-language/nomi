//! std's `canvas/host`: the display a program draws on, and the one sound
//! `std::sound.play` hands it (internal/stdcanvas).
//!
//! The one display here has no window. It takes each frame and each sound and
//! keeps none, and a program sees a number of ticks with nothing held before
//! it closes. A program whose run has no display ends at its first frame.

use std::sync::Mutex;

use nomi_rt::{Halt, List, Shared, Value};

use crate::streams::locked;
use crate::value::Answer;
use crate::{argument, fault, Acting, Context, Reply};

/// A display without a window.
pub struct Display {
    /// How many ticks it stays open for.
    ticks: Mutex<u64>,
}

impl Display {
    /// One that closes after so many ticks, in which nothing is held
    /// (`TourScreen` in internal/stdcanvas/tour.go).
    pub fn idle(ticks: u64) -> Shared<Display> {
        Shared::new(Display {
            ticks: Mutex::new(ticks),
        })
    }

    /// Goes on to the next tick, or answers that it has closed.
    fn tick(&self) -> bool {
        let mut ticks = locked(&self.ticks);
        let open = *ticks > 0;
        *ticks = ticks.saturating_sub(1);
        open
    }
}

fn display(cx: &dyn Context) -> Result<Shared<Display>, Halt> {
    let missing = || fault("this program draws, and nothing here can show it");
    cx.display().ok_or_else(missing)
}

pub(crate) fn acting(name: &str) -> Option<Acting> {
    Some(match name {
        "canvas/host.present" => |cx, a| {
            argument::<Vec<&Value>>(a, 2)?;
            display(cx).map(|_| Reply::Value(Value::Unit))
        },
        "canvas/host.sounding" => |cx, a| {
            argument::<Vec<&Value>>(a, 0)?;
            display(cx).map(|_| Reply::Value(Value::Unit))
        },
        "canvas/host.play" => |cx, a| {
            argument::<Vec<&Value>>(a, 1)?;
            display(cx).map(|_| Reply::Value(Value::Unit))
        },
        "canvas/host.next_input" => |cx, _| {
            let open = display(cx)?.tick();
            let nothing = || Value::List(List::EMPTY);
            let (keys, pressed, controllers) = (nothing(), nothing(), nothing());
            let input = (open, keys, pressed, 0.0, 0.0, false, false, controllers);
            Ok(Reply::Value(input.answer()))
        },
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{shown, Caller};

    #[test]
    fn a_display_is_open_for_its_ticks() {
        let mut caller = Caller::default();
        caller.display = Some(Display::idle(2));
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
