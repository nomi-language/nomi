//! What the client did while it sent a request, for a program to read after
//! (`tracer` in internal/stdhttp/client.go, and Go's net/http/httptrace).

use std::sync::Mutex;

use nomi_rt::{Halt, Opaque, Shared, Value};

use crate::connection::answer;
use crate::streams::locked;
use crate::{argument, Acting};

/// An event's name and fields, and then what is known of the TLS it is about.
type Event = Vec<Vec<String>>;

/// `http/host`'s `Handle` of a tracer.
#[derive(Default)]
pub(crate) struct Tracer(Mutex<Vec<Event>>);

impl Opaque for Tracer {
    fn type_name(&self) -> &str {
        "http/host.Handle"
    }
}

/// The tracer of a request, if it has one.
#[derive(Clone, Default)]
pub(crate) struct Trace(pub(crate) Option<Shared<Tracer>>);

impl Trace {
    pub(crate) fn is_on(&self) -> bool {
        self.0.is_some()
    }

    /// The tracer, if `is_told`.
    pub(crate) fn filter(self, is_told: bool) -> Trace {
        Trace(self.0.filter(|_| is_told))
    }

    pub(crate) fn event(&self, event: &[&str]) {
        self.with(|| vec![event.iter().map(|&part| part.to_owned()).collect()]);
    }

    /// Records an event that is only made for a tracer.
    pub(crate) fn with(&self, event: impl FnOnce() -> Event) {
        if let Some(tracer) = &self.0 {
            locked(&tracer.0).push(event());
        }
    }

    /// Records each header of a request's head as it is sent, and its end.
    pub(crate) fn head(&self, head: &str) {
        if !self.is_on() {
            return;
        }
        let mut events: Vec<Vec<&str>> = Vec::new();
        for line in head.split("\r\n").skip(1) {
            let Some((name, value)) = line.split_once(": ") else {
                continue;
            };
            match events.last_mut() {
                Some(last) if last[1] == name => last.push(value),
                _ if name == "Trailer" => {
                    let names = value.split(',');
                    events.push(["WroteHeader", name].into_iter().chain(names).collect());
                }
                _ => events.push(vec!["WroteHeader", name, value]),
            }
        }
        for event in events {
            self.event(&event);
        }
        self.event(&["WroteHeaders"]);
    }
}

pub(crate) fn acting(name: &str) -> Option<Acting> {
    Some(match name {
        "http/host.new_tracer" => |_, _| answer(Shared::new(Tracer::default())),
        "http/host.tracer_events" => |_, a: &[Value]| {
            let tracer: Result<Shared<Tracer>, Halt> = argument(a, 0);
            answer(locked(&tracer?.0).clone())
        },
        _ => return None,
    })
}
