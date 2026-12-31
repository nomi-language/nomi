//! The pictures that run on the page: programs that draw or play a sound, each
//! run a step at a time. The page's script gives one the input of a tick and
//! gets what it showed (`nomiBuildPicture` and `nomiPictureEnd` in
//! cmd/nomi-wasm, and cmd/nomi-draw).

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use nomi_host::FileSystem;
use nomi_page::run::Run;
use nomi_vm::Host;
use serde_json::{json, Value};

use crate::block::ROOT;
use crate::run::{ended, refused, Ready};

struct Picture {
    ready: Ready,
    /// The files that its runs have, each as the one before left them.
    files: Arc<FileSystem>,
    /// The run of it that goes on.
    run: Option<Run>,
}

thread_local! {
    static PICTURES: RefCell<BTreeMap<u64, Picture>> = const { RefCell::new(BTreeMap::new()) };
}

/// Compiles a block that the page can draw, which the page calls `key` from
/// then on. One with no `main` is a run of its tests.
pub fn build(key: u64, source: &str) -> Value {
    let ready = match Ready::of(Path::new(ROOT), source) {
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
    let (draws, plays) = ready.presents();
    let sounds = plays && !draws;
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
        let host = Host {
            files: picture.files.clone(),
            ..Host::default()
        };
        let program = picture.ready.main().program.clone();
        picture.run = Some(Run::start(program, true, host));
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
        let (mut out, outcome) = run.step(input);
        if let Some(outcome) = outcome {
            let written = run.screen.written.take();
            let (written, why) = ended(picture.ready.main(), &outcome, written);
            run.screen.tell(written);
            out["error"] = why.unwrap_or_default().into();
        }
        out["shown"] = run.shown();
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
