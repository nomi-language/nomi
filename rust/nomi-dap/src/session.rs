//! A launched program: how it starts, goes on, stops and ends
//! (internal/dap/session.go).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use nomi_host::FileSystem;
use nomi_lsp::library::Library;
use nomi_vm::{
    Clock, DebugSession, Debugged, Debuggee, Debugger, Exceptions, Host, Outcome, Pumped, Reason,
    Resume, Sink, Standard, Stop,
};
use serde_json::{json, Value};

use crate::breakpoints::Breakpoints;
use crate::client::{some, Answer, Client, Request};
use crate::evaluate::Expressions;
use crate::inspect::{Handed, Places};
use crate::launch::{Config, Launched};
use crate::terminal::Streams;

/// How many steps run between two looks at the requests.
const STEPS: u64 = 1_000;

const WENT_BACK: &str = "Going back runs the program again from its start, answering input, the clock, randomness and files from what this session recorded; nothing is printed or read again until it passes the point it had reached.\n";

const NO_DEBUGGING: &str = "the program runs without debugging";

pub struct Session {
    pub client: Arc<Client>,
    pub std: Arc<Library>,
    pub config: Config,
    pub debugger: Debugger,
    debuggee: Debuggee,
    /// Until the program starts.
    host: Option<Host>,
    /// From then until it is over.
    pub run: Option<DebugSession>,
    rest: Rest,
    streams: Streams,
    /// Another way to the program's output, for what the engine has to say.
    output: Sink,
    is_over: bool,
    /// The next pause is the one that the launch asked for.
    enters: bool,
    went_back: bool,
    pub handed: Handed,
    pub places: Places,
    pub breakpoints: Breakpoints,
    /// The last failure that stopped each thread.
    failures: HashMap<u32, Stop>,
    pub expressions: Arc<Expressions>,
}

/// What the program does until a request comes.
#[derive(Clone, Copy)]
enum Rest {
    /// It is stopped, not started or over.
    Stands,
    Runs,
    /// It has more to do when this has passed, or when it is woken.
    Waits(Option<Duration>),
}

impl Session {
    pub fn new(
        client: Arc<Client>,
        std: Arc<Library>,
        config: Config,
        launched: Launched,
        streams: Streams,
        wakes: impl Fn() + Send + Sync + 'static,
    ) -> std::io::Result<Session> {
        let debugger = Debugger::new(launched.program);
        debugger.on_wake(wakes);
        debugger.skip_library(config.just_my_code);
        debugger.set_exceptions(match config.no_debug {
            true => stopping_at(&[]),
            false => Exceptions::default(),
        });
        let host = Host {
            input: streams.input()?,
            output: Some(streams.output()?),
            args: config.args.clone(),
            files: FileSystem::disk(launched.directory),
            ..Host::default()
        };
        let files = launched.names.iter();
        let expressions = Expressions {
            sources: launched.sources,
            files: files.map(|(&file, name)| (name.clone(), file)).collect(),
            names: launched.names,
            root: launched.root,
            manifest: launched.manifest,
            debugger: debugger.clone(),
            compiled: Mutex::default(),
        };
        Ok(Session {
            client,
            std,
            config,
            debugger,
            debuggee: launched.debuggee,
            host: Some(host),
            run: None,
            rest: Rest::Stands,
            output: streams.output()?,
            streams,
            is_over: false,
            enters: false,
            went_back: false,
            handed: Handed::default(),
            places: Places::default(),
            breakpoints: Breakpoints::default(),
            failures: HashMap::new(),
            expressions: Arc::new(expressions),
        })
    }

    /// How long the program needs no pump, or `None` when it needs none before
    /// the next request.
    pub fn rest(&self) -> Option<Duration> {
        match self.rest {
            Rest::Stands | Rest::Waits(None) => None,
            Rest::Runs => Some(Duration::ZERO),
            Rest::Waits(time) => time,
        }
    }

    /// Starts the program, once the client has said all it has to say first.
    pub fn start(&mut self) {
        let Some(host) = self.host.take() else {
            return;
        };
        if self.config.stops_on_entry && !self.config.no_debug {
            self.enters = true;
            self.debugger.pause();
        }
        let debuggee = self.debuggee.clone();
        let run = DebugSession::start(&self.debugger, debuggee, u64::MAX, Clock::Real, host);
        self.run = Some(run);
        self.rest = Rest::Runs;
    }

    /// Runs the program for a while, and tells the client when it stops or
    /// ends.
    pub fn pump(&mut self) {
        let Some(run) = &mut self.run else {
            self.rest = Rest::Stands;
            return;
        };
        if let Rest::Stands = self.rest {
            return;
        }
        self.rest = match run.pump(STEPS) {
            Debugged::Stopped(stop) => {
                self.stopped(stop);
                Rest::Stands
            }
            Debugged::Ran(Pumped::Quota) => Rest::Runs,
            Debugged::Ran(Pumped::Idle(time)) => Rest::Waits(time),
            Debugged::Ran(Pumped::Over) => {
                let ran = run.ran();
                self.over(ran.map_or(Outcome::Exited(1), |x| x.outcome));
                Rest::Stands
            }
        };
    }

    fn over(&mut self, outcome: Outcome) {
        let (status, why) = outcome.end();
        if let Some(why) = why {
            (self.output)(Standard::Error, format!("{why}\n").as_bytes());
        }
        self.run = None;
        self.is_over = true;
        self.streams.close();
        self.client.event("exited", json!({"exitCode": status}));
        self.client.event("terminated", json!({}));
    }

    /// Ends the program where it stands.
    pub fn kill(&mut self) {
        if let Some(mut run) = self.run.take() {
            run.stop();
        }
        self.host = None;
        self.rest = Rest::Stands;
        self.streams.close();
    }

    fn stopped(&mut self, stop: Stop) {
        let mut body = json!({
            "threadId": stop.thread,
            "allThreadsStopped": true,
            "description": some(described(stop.reason)),
        });
        body["reason"] = match stop.reason {
            Reason::Breakpoint => {
                let hit = self.breakpoints.of(&stop);
                body["hitBreakpointIds"] = match hit.is_empty() {
                    true => Value::Null,
                    false => hit.into(),
                };
                if !stop.text.is_empty() {
                    body["description"] = "Breakpoint condition failed".into();
                    body["text"] = stop.text.clone().into();
                }
                match stop.at_line || stop.functions.is_empty() {
                    true => "breakpoint",
                    false => "function breakpoint",
                }
            }
            Reason::Step => {
                // It says why a step into a target is somewhere else.
                if !stop.text.is_empty() {
                    self.client.output("console", &format!("{}\n", stop.text));
                }
                "step"
            }
            Reason::Restart => "restart",
            Reason::Pause => match std::mem::take(&mut self.enters) {
                true => "entry",
                false => "pause",
            },
            Reason::Start => {
                body["text"] = "No breakpoint stopped the program before this point, so going back stopped at its first statement.".into();
                "entry"
            }
            Reason::Fault
            | Reason::Assertion
            | Reason::MainError
            | Reason::TaskFailure
            | Reason::Diverged => {
                body["text"] = some(&stop.text);
                self.failures.insert(stop.thread, stop.clone());
                "exception"
            }
        }
        .into();
        self.client.event("stopped", body);
    }

    /// Refuses what a launch without debugging has not.
    fn debugged(&self) -> Result<(), String> {
        match self.config.no_debug {
            true => Err(NO_DEBUGGING.to_string()),
            false => Ok(()),
        }
    }

    pub fn answer(&mut self, request: &Request) -> Answer {
        let thread = request.thread();
        match &*request.command {
            "configurationDone" => Ok(Value::Null),
            "terminate" => {
                self.kill();
                if !std::mem::replace(&mut self.is_over, true) {
                    self.client.event("terminated", json!({}));
                }
                Ok(Value::Null)
            }
            "setBreakpoints" => Ok(self.set_breakpoints(request)),
            "setFunctionBreakpoints" => Ok(self.set_function_breakpoints(request)),
            "setExceptionBreakpoints" => {
                if !self.config.no_debug {
                    let filters = request.items("filters").iter();
                    let filters: Vec<&str> = filters.filter_map(Value::as_str).collect();
                    self.debugger.set_exceptions(stopping_at(&filters));
                }
                Ok(json!({}))
            }
            "threads" => Ok(self.threads()),
            "stackTrace" => self.debugged().and_then(|()| self.stack(request)),
            "scopes" => self.scopes(request),
            "variables" => self.variables(request),
            "locations" => self.location(request),
            "evaluate" => self.debugged().and_then(|()| self.evaluate(request)),
            "exceptionInfo" => self.failure(thread),
            "pause" => {
                self.debugged()?;
                self.debugger.pause();
                Ok(Value::Null)
            }
            "continue" => {
                self.go_on(Resume::Continue)?;
                Ok(json!({"allThreadsContinued": true}))
            }
            "next" => self.go_on(Resume::Over(thread)),
            "stepOut" => self.go_on(Resume::Out(thread)),
            "stepInTargets" => self.debugged().and_then(|()| self.targets(request)),
            "stepIn" => match request.int("targetId") {
                0 => self.go_on(Resume::In(thread)),
                id => {
                    self.debugged()?;
                    let gone = || {
                        format!("Cannot step into that target: no step-in target {id} for this thread's current statement; ask for the targets again.")
                    };
                    let target = self.handed.target(id).ok_or_else(gone)?;
                    match self.resume(Resume::Into(target)) {
                        true => Ok(Value::Null),
                        false => Err(gone()),
                    }
                }
            },
            "restartFrame" => self.restart(request),
            "stepBack" => self.go_back(|run| run.step_back(thread)),
            "reverseContinue" => self.go_back(|run| run.reverse_continue(thread)),
            other => Err(format!("{other} is not supported")),
        }
    }

    /// Has the program go on. What was handed out of it is then forgotten.
    fn go_on(&mut self, how: Resume) -> Answer {
        self.debugged()?;
        self.resume(how);
        self.handed.forget();
        Ok(Value::Null)
    }

    /// False when the program is not stopped, or not where the target is.
    fn resume(&mut self, how: Resume) -> bool {
        let goes = self.run.as_mut().is_some_and(|run| run.go_on(how));
        if goes {
            self.handed.forget();
            self.rest = Rest::Runs;
        }
        goes
    }

    fn restart(&mut self, request: &Request) -> Answer {
        self.debugged()?;
        let id = request.int("frameId");
        let gone = || format!("no frame {id}; the program resumed");
        let frame = self.handed.frame(id).and_then(|x| x.id());
        let restarted = match (frame, &mut self.run) {
            (Some(frame), Some(run)) => run.restart(frame),
            _ => Err(gone()),
        };
        let name = restarted.map_err(|why| format!("Cannot restart this frame: {why}."))?;
        self.handed.forget();
        self.rest = Rest::Runs;
        let text = format!("Restarted {name} from its first statement with the same arguments. What it already did outside the program, such as output, is not undone.\n");
        self.client.output("console", &text);
        Ok(Value::Null)
    }

    /// Has the program go back. It runs again up to the stop that `back` finds.
    fn go_back(&mut self, back: impl FnOnce(&mut DebugSession) -> Result<(), String>) -> Answer {
        self.debugged()?;
        let went = match &mut self.run {
            Some(run) => back(run),
            None => Err("the program is not running".to_string()),
        };
        went.map_err(|why| {
            if why.starts_with("there is no history") {
                "No more history: this is the first statement the program ran.".to_string()
            } else if why.starts_with("Step back is off") {
                why
            } else {
                format!("Cannot go back: {why}.")
            }
        })?;
        self.handed.forget();
        self.rest = Rest::Runs;
        if !std::mem::replace(&mut self.went_back, true) {
            self.client.output("console", WENT_BACK);
        }
        Ok(Value::Null)
    }

    fn failure(&self, thread: u32) -> Answer {
        let none = || format!("thread {thread} stopped for no exception");
        let stop = self.failures.get(&thread).ok_or_else(none)?;
        let id = match stop.reason {
            Reason::Assertion => "assertion",
            Reason::MainError => "mainError",
            Reason::TaskFailure => "taskFailure",
            Reason::Diverged => "replayDiverged",
            _ => "trap",
        };
        let text = some(&stop.text);
        let details = json!({"message": text, "typeName": described(stop.reason)});
        Ok(json!({
            "exceptionId": id,
            "description": text,
            "breakMode": "always",
            "details": details,
        }))
    }
}

/// What a stop is called beside its reason, or "".
fn described(reason: Reason) -> &'static str {
    match reason {
        Reason::Fault => "Trap",
        Reason::Assertion => "Failed assertion",
        Reason::MainError => "main returned Err",
        Reason::TaskFailure => "Task failed",
        Reason::Diverged => "Replay diverged",
        Reason::Start => "Start of the program",
        Reason::Breakpoint | Reason::Step | Reason::Pause | Reason::Restart => "",
    }
}

/// The failures that the client's filters name.
fn stopping_at(filters: &[&str]) -> Exceptions {
    Exceptions {
        faults: filters.contains(&"trap"),
        assertions: filters.contains(&"assertion"),
        main_errors: filters.contains(&"mainError"),
        task_failures: filters.contains(&"taskFailure"),
    }
}
