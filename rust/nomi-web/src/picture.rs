//! The pictures that run on the page: programs that draw or play a sound, each
//! run a step at a time. The page's script gives one the input of a tick and
//! gets what it showed (`nomiBuildPicture` and `nomiPictureEnd` in
//! cmd/nomi-wasm, and cmd/nomi-draw).

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::Arc;

use nomi_host::{Controller, Display, FileSystem, Input};
use nomi_vm::{Clock, Outcome, Pumped, Session};
use serde_json::{json, Value};

use crate::run::{refused, Ready};
use crate::screen::Live;

/// How many instructions run before the page's script has a turn.
const QUOTA: u64 = 20_000_000;

/// The host function that is given a sound alone.
const PLAY: &str = "canvas/host.play";

struct Picture {
    ready: Ready,
    /// The files that its runs have, each as the one before left them.
    files: Arc<FileSystem>,
    /// The run of it that goes on.
    run: Option<Run>,
}

struct Run {
    session: Session,
    screen: Live,
    display: Arc<Display>,
}

thread_local! {
    static PICTURES: RefCell<BTreeMap<u64, Picture>> = const { RefCell::new(BTreeMap::new()) };
}

/// Compiles a block that the page can draw, which the page calls `key` from
/// then on. One with no `main` is a run of its tests.
pub fn build(key: u64, source: &str) -> Value {
    let ready = match Ready::of(source) {
        Ok(ready) => ready,
        Err(why) => return refused(&why),
    };
    if !ready.has_main() {
        return ready.finish(Vec::new(), None);
    }
    if ready.calls(|x| x.starts_with("compiler.")) {
        let why = "a program that draws on this page cannot use std::compiler";
        return ready.finish(Vec::new(), Some(why.to_string()));
    }
    let is_sound = |x: &str| x == PLAY;
    let sounds = ready.calls(is_sound) && !ready.calls(|x| x.starts_with("canvas/") && x != PLAY);
    let tests = ready.has_tests();
    PICTURES.with_borrow_mut(|all| {
        let files = ready.files();
        let run = None;
        all.insert(key, Picture { ready, files, run });
        json!({"key": key, "tests": tests, "sound": sounds})
    })
}

/// Starts a picture's program, again when it ran before.
pub fn start(key: u64) -> Value {
    PICTURES.with_borrow_mut(|all| {
        let Some(picture) = all.get_mut(&key) else {
            return gone();
        };
        let screen = Live::default();
        let display = Display::on(screen.clone());
        let host = screen.written.host(picture.files.clone(), display.clone());
        let program = picture.ready.main().program.clone();
        picture.run = Some(Run {
            session: Session::start(program, u64::MAX, Clock::Real, host),
            screen,
            display,
        });
        json!({})
    })
}

fn gone() -> Value {
    json!({"over": true, "output": "", "error": "the picture is gone"})
}

/// Runs a picture's program until it waits, with `input` as what is held at
/// the tick that it waits for.
pub fn pump(key: u64, input: &Value) -> Value {
    PICTURES.with_borrow_mut(|all| {
        let Some(picture) = all.get_mut(&key) else {
            return gone();
        };
        let Some(run) = &mut picture.run else {
            return gone();
        };
        if input.is_object() {
            run.screen.give(input_of(input));
            run.display.wake();
        }
        let pumped = run.session.pump(QUOTA);
        let mut out = json!({"waits": run.screen.is_waiting()});
        let written = match pumped {
            Pumped::Over => {
                let outcome = run.session.ran().map(|x| x.outcome);
                let outcome = outcome.unwrap_or(Outcome::Stopped);
                let (written, why) = run.screen.written.ended(picture.ready.main(), &outcome);
                out["over"] = true.into();
                out["error"] = why.unwrap_or_default().into();
                written
            }
            Pumped::Quota => {
                out["again"] = true.into();
                run.screen.written.take()
            }
            Pumped::Idle(time) => {
                out["idle"] = time.map(|x| x.as_secs_f64() * 1e3).into();
                run.screen.written.take()
            }
        };
        run.screen.tell(written);
        out["shown"] = json!(run.screen.take());
        out
    })
}

/// Ends a picture. With `stopped`, why its program failed or "", its tests run
/// and the answer is that of a run that printed `output`.
pub fn end(key: u64, output: &str, stopped: Option<&str>) -> Value {
    let picture = PICTURES.with_borrow_mut(|all| all.remove(&key));
    let Some(picture) = picture else {
        return gone();
    };
    let Some(stopped) = stopped else {
        return Value::Null;
    };
    let stopped = Some(stopped.to_string()).filter(|x| !x.is_empty());
    picture.ready.finish(output.into(), stopped)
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
