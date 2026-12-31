//! A run of a program that the page's script steps. It gives a step the input
//! of a tick and gets what the program showed.

use std::sync::Arc;

use nomi_host::{Controller, Display, Input};
use nomi_vm::{Clock, Host, Outcome, Program, Pumped, Session};
use serde_json::{json, Value};

use crate::screen::Live;

/// How many instructions run before the page's script has a turn.
pub(crate) const QUOTA: u64 = 20_000_000;

pub struct Run {
    session: Session,
    pub screen: Live,
    display: Arc<Display>,
}

impl Run {
    /// Starts a program with `host` around it, whose output is the page's. None
    /// of it runs before the first step. One that has no canvas `draws` on
    /// nothing.
    pub fn start(program: Arc<Program>, draws: bool, host: Host) -> Run {
        let screen = Live::default();
        let display = Display::on(screen.clone());
        let host = Host {
            display: Some(display.clone()).filter(|_| draws),
            output: Some(screen.written.sink()),
            ..host
        };
        Run {
            session: Session::start(program, u64::MAX, Clock::Real, host),
            screen,
            display,
        }
    }

    /// Runs the program until it waits, with `input` as what is held at the tick
    /// that it waits for, and answers what the page is told but for what was
    /// written and shown ([`Run::shown`]), and how the run ended when it did.
    pub fn step(&mut self, input: &Value) -> (Value, Option<Outcome>) {
        if input.is_object() {
            self.screen.give(input_of(input));
            self.display.wake();
        }
        let pumped = self.session.pump(QUOTA);
        let is_over = pumped == Pumped::Over;
        let mut out = go_on(pumped);
        out["waits"] = self.screen.is_waiting().into();
        let outcome = is_over.then(|| {
            out["over"] = true.into();
            let ran = self.session.ran().map(|x| x.outcome);
            ran.unwrap_or(Outcome::Stopped)
        });
        (out, outcome)
    }

    /// What was written and shown since this was last asked, in order.
    pub fn shown(&self) -> Value {
        self.screen.shown()
    }
}

/// When the page's script is to step a program again: at once, or after some
/// milliseconds, or with neither when no time will help.
pub(crate) fn go_on(pumped: Pumped) -> Value {
    match pumped {
        Pumped::Over => json!({}),
        Pumped::Quota => json!({"again": true}),
        Pumped::Idle(time) => json!({"idle": time.map(|x| x.as_secs_f64() * 1e3)}),
    }
}

fn input_of(x: &Value) -> Input {
    let words = |x: &Value| {
        let all = x.as_array().into_iter().flatten();
        all.filter_map(|x| x.as_str().map(str::to_string)).collect()
    };
    let numbers = |x: &Value| {
        let all = x.as_array().into_iter().flatten();
        all.filter_map(Value::as_i64).collect()
    };
    let number = |x: &Value| x.as_f64().unwrap_or_default();
    let is = |name: &str| x[name].as_bool().unwrap_or_default();
    let controllers = x["controllers"].as_array().into_iter().flatten();
    let controllers = controllers.map(|x| Controller {
        slot: x["slot"].as_i64().unwrap_or_default(),
        axes: std::array::from_fn(|i| number(&x["axes"][i])),
        buttons: numbers(&x["buttons"]),
        buttons_pressed: numbers(&x["pressed"]),
    });
    Input {
        is_open: is("open"),
        keys: words(&x["keys"]),
        keys_pressed: words(&x["keysPressed"]),
        pointer: (number(&x["x"]), number(&x["y"])),
        is_down: is("down"),
        is_pressed: is("pressed"),
        controllers: controllers.collect(),
    }
}
