//! A program whose exported functions the page's script calls.

use std::sync::Arc;

use nomi_vm::{Answer, Host, Instance, Program};
use serde_json::{json, Value};

use crate::run::{go_on, QUOTA};
use crate::screen::Live;

pub struct Calls {
    instance: Instance,
    written: Live,
}

impl Calls {
    /// Starts a program with `host` around it, whose output is the page's. Its
    /// boot and its `main` run in the steps, and what they come to is the first
    /// answer.
    pub fn start(program: Arc<Program>, host: Host) -> Calls {
        let written = Live::default();
        let host = Host {
            output: Some(written.written.sink()),
            ..host
        };
        Calls {
            instance: Instance::start(program, host, true, None),
            written,
        }
    }

    /// What the program exports, as `exports` in `nomi.js` answers it.
    pub fn exports(&self) -> Value {
        let exports = self.instance.exports().into_iter().map(|x| {
            let param = |(name, ty)| json!({"name": name, "type": ty});
            let params: Vec<Value> = x.params.into_iter().map(param).collect();
            json!({"name": x.name, "params": params, "result": x.result, "signature": x.signature})
        });
        exports.collect()
    }

    /// Starts the call of the function `name`, or answers why it cannot.
    pub fn call(&mut self, name: &str, args: &str) -> Value {
        match self.instance.call(name, args, None) {
            Ok(()) => json!({}),
            Err(no) => told(Err(no)),
        }
    }

    /// Runs what is asked and the tasks beside it until they wait, and answers
    /// what was written, how the page goes on, and the `answer` when it came.
    pub fn step(&mut self) -> Value {
        let mut out = go_on(self.instance.pump(QUOTA));
        if let Some(answer) = self.instance.answer() {
            out["answer"] = told(answer);
            // The tasks that are left may have more to do.
            out["again"] = true.into();
        }
        out["shown"] = self.written.shown();
        out
    }
}

fn told(answer: Answer) -> Value {
    match answer {
        Ok(text) => json!({"ok": text}),
        Err(no) => json!({"error": no.why}),
    }
}
