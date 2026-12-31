//! A debugged program that another process drives, over a pipe each way. The
//! crate's documentation has the protocol ("The debugger's protocol").
//!
//! One thread does everything here: it answers the requests that came, then
//! pumps the program for a few steps. So a request is answered between two
//! statements, whether the program runs, waits or is stopped, and requests
//! take effect in the order they were sent. Another thread reads them, and a
//! third the program's input.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, TryRecvError};
use std::sync::Mutex;
use std::time::Duration;

use nomi_host::Standard;
use nomi_rt::Shared;

use super::session::read_path;
use super::{
    Arrival, Breakpoint, DebugSession, Debugged, Debuggee, Debugger, Decides, Exceptions, FrameId,
    FunctionBreakpoint, Hit, Inspected, Position, Resume, Stop, TargetId, Variable,
};
use crate::drive::Pumped;
use crate::json::Json;
use crate::output::Sink;
use crate::program::Program;
use crate::run::{Outcome, Ran};
use crate::schedule::Clock;
use crate::suite::text_report;
use crate::world::{locked, Host};

/// The pipes to and from what drives the debugger.
pub struct Wires {
    pub requests: Box<dyn Read + Send>,
    pub events: Box<dyn Write + Send>,
}

/// How many steps run between two looks at the requests. A program that waits
/// for input takes one each time it looks for some, and rests between, so this
/// is also how soon a pause stops it.
const STEPS: u64 = 1_000;

/// A request, or why a line is none.
type Line = Result<Json, String>;

struct Wire {
    to: Mutex<Box<dyn Write + Send>>,
    from: Mutex<Requests>,
}

struct Requests {
    /// `None` says that a task of the program can go on again.
    came: Receiver<Option<Line>>,
    /// Those that came while a breakpoint was to be decided, and wait for the
    /// pump to end.
    held: VecDeque<Line>,
}

/// What to do when there is no request.
#[derive(Clone, Copy)]
enum Rest {
    /// The program has more to do.
    Runs,
    /// It has when this has passed, or never.
    Waits(Option<Duration>),
}

enum Next {
    Request(Json),
    None,
    /// Nothing drives the debugger any more, or what does is broken.
    Over(Outcome),
}

/// Runs a program under the debugger that `wires` lead to, once that says to
/// start. `host` has the ends of the program's own input and output.
pub fn debug_over(program: Program, mut host: Host, wires: Wires) -> Result<Outcome, String> {
    let (sends, came) = channel();
    // The thread that reads alone keeps the channel, which ends with the driver.
    let sends = Shared::new(sends);
    let wakes = Shared::downgrade(&sends);
    let requests = BufReader::new(wires.requests);
    on_a_thread(move || {
        for line in requests.lines() {
            let line = line.map_err(|e| e.to_string());
            if sends
                .send(Some(line.and_then(|line| Json::parse(&line))))
                .is_err()
            {
                return;
            }
        }
    })?;
    let held = VecDeque::new();
    let wire = Shared::new(Wire {
        to: Mutex::new(wires.events),
        from: Mutex::new(Requests { came, held }),
    });
    host.input = Box::new(Input::new(host.input, wire.clone())?);
    host.output = host.output.map(|sink| announced(sink, wire.clone()));
    let debugger = Debugger::new(program);
    debugger.on_wake(move || {
        if let Some(wakes) = wakes.upgrade() {
            let _ = wakes.send(None);
        }
    });
    let mut driven = Driven {
        debugger,
        host: Some(host),
        session: None,
        shown: Handed::default(),
        wire,
    };
    Ok(driven.run())
}

fn on_a_thread(work: impl FnOnce() + Send + 'static) -> Result<(), String> {
    let started = std::thread::Builder::new().spawn(work);
    started.map(drop).map_err(|e| format!("no thread: {e}"))
}

/// Says what stream the next bytes are on, and how many they are.
fn announced(mut sink: Sink, wire: Shared<Wire>) -> Sink {
    Box::new(move |on, octets| {
        let to = match on {
            Standard::Output => "stdout",
            Standard::Error => "stderr",
        };
        wire.event("wrote", [("to", to.into()), ("bytes", octets.len().into())]);
        sink(on, octets);
    })
}

/// The program's input, which the debugger's driver gives when the program
/// reads. A read that has nothing yet says so, and the program goes on.
struct Input {
    wire: Shared<Wire>,
    came: Receiver<Vec<u8>>,
    left: VecDeque<u8>,
    asked: bool,
}

impl Input {
    fn new(mut from: Box<dyn Read + Send>, wire: Shared<Wire>) -> Result<Input, String> {
        let (sends, came) = channel();
        on_a_thread(move || {
            let mut chunk = [0; 4096];
            while let Ok(count @ 1..) = from.read(&mut chunk) {
                if sends.send(chunk[..count].to_vec()).is_err() {
                    return;
                }
            }
        })?;
        Ok(Input {
            wire,
            came,
            left: VecDeque::new(),
            asked: false,
        })
    }
}

impl Read for Input {
    fn read(&mut self, to: &mut [u8]) -> std::io::Result<usize> {
        if self.left.is_empty() {
            match self.came.try_recv() {
                Ok(chunk) => {
                    self.asked = false;
                    self.left.extend(chunk);
                }
                Err(TryRecvError::Disconnected) => return Ok(0),
                Err(TryRecvError::Empty) => {
                    if !std::mem::replace(&mut self.asked, true) {
                        self.wire.event("reads", []);
                    }
                    return Err(ErrorKind::WouldBlock.into());
                }
            }
        }
        self.left.read(to)
    }
}

impl Wire {
    /// A line that nobody reads is lost, and the requests say that it is.
    fn send(&self, message: &Json) {
        let line = format!("{message}\n");
        let mut to = locked(&self.to);
        let _ = to.write_all(line.as_bytes()).and_then(|()| to.flush());
    }

    fn event<const N: usize>(&self, name: &str, with: [(&str, Json); N]) {
        let Json::Object(with) = Json::object(with) else {
            return;
        };
        let mut members = vec![("event".to_owned(), name.into())];
        members.extend(with);
        self.send(&Json::Object(members));
    }

    fn answer(&self, request: &Json, with: Result<Json, String>) {
        let id = request.get("id").cloned().unwrap_or(Json::Null);
        let with = match with {
            Ok(answer) => ("ok", answer),
            Err(why) => ("error", why.into()),
        };
        self.send(&Json::object([("id", id), with]));
    }

    fn next(&self, rest: Rest) -> Next {
        let mut from = locked(&self.from);
        let line = match (from.held.pop_front(), rest) {
            (Some(line), _) => line,
            (None, Rest::Runs) => match from.came.try_recv() {
                Ok(Some(line)) => line,
                Ok(None) | Err(TryRecvError::Empty) => return Next::None,
                Err(TryRecvError::Disconnected) => return Next::Over(Outcome::Exited(1)),
            },
            (None, Rest::Waits(time)) => {
                let time = time.unwrap_or(Duration::MAX);
                match from.came.recv_timeout(time) {
                    Ok(Some(line)) => line,
                    Ok(None) | Err(RecvTimeoutError::Timeout) => return Next::None,
                    Err(RecvTimeoutError::Disconnected) => return Next::Over(Outcome::Exited(1)),
                }
            }
        };
        match line {
            Ok(request) => Next::Request(request),
            Err(why) => Next::Over(Outcome::MachineError(format!(
                "a debugger's request: {why}"
            ))),
        }
    }

    /// Has the driver decide whether a breakpoint stops the program that has
    /// come to it, and answers what it reads meanwhile. Any other request waits.
    fn asks(&self, breakpoint: i32, arrival: &Arrival<'_>) -> Hit {
        let run = usize::try_from(arrival.run).unwrap_or(usize::MAX);
        self.event(
            "arrived",
            [
                ("breakpoint", breakpoint.into()),
                ("pos", place(arrival.pos)),
                ("run", run.into()),
                ("replays", arrival.replays.into()),
            ],
        );
        let mut from = locked(&self.from);
        while let Ok(line) = from.came.recv() {
            // The program is pumped when this is over.
            let Some(line) = line else {
                continue;
            };
            let request = match &line {
                Ok(request) => request,
                Err(_) => {
                    from.held.push_back(line);
                    break;
                }
            };
            match request.get("do").and_then(Json::str) {
                Some("decide") => {
                    let stops = request.get("stops").and_then(Json::bool);
                    let text = request.get("text").and_then(Json::str);
                    return Hit {
                        stops: stops.unwrap_or(false),
                        text: text.unwrap_or_default().to_owned(),
                    };
                }
                Some("read") => {
                    // Nothing can ask for the parts of what is read here.
                    let mut handed = Handed::default();
                    self.answer(request, handed.read(arrival.names, request));
                }
                _ => from.held.push_back(line),
            }
        }
        Hit::default()
    }
}

/// What the driver was given names for since the program went on last. Each is
/// named by its place, from 1.
#[derive(Default)]
struct Handed {
    frames: Vec<FrameId>,
    values: Vec<Inspected>,
    /// Those of the latest request for them.
    targets: Vec<TargetId>,
}

impl Handed {
    fn frame(&self, request: &Json) -> Result<FrameId, String> {
        let id = int(request, "frame")?;
        let resumed = || format!("no frame {id}; the program resumed");
        named(&self.frames, id).copied().ok_or_else(resumed)
    }

    fn value(&mut self, value: &Inspected) -> Json {
        self.value_as(value, value.text())
    }

    fn value_as(&mut self, value: &Inspected, text: String) -> Json {
        let parts = value.len();
        let named = (parts > 0).then(|| {
            self.values.push(value.clone());
            self.values.len()
        });
        Json::object([
            ("type", value.type_name().into()),
            ("text", text.into()),
            ("parts", parts.into()),
            ("ref", named.into()),
        ])
    }

    fn variables(&mut self, variables: &[Variable]) -> Json {
        let shown = variables.iter().map(|v| {
            Json::object([
                ("name", v.name.as_str().into()),
                ("type", v.ty.as_str().into()),
                ("value", self.value(&v.value)),
                ("text", v.text.clone().into()),
                ("bound", v.bound.as_ref().map(place).into()),
            ])
        });
        Json::object([("variables", shown.collect())])
    }

    /// What a request reads among `names`.
    fn read(&mut self, names: &[Variable], request: &Json) -> Result<Json, String> {
        let path = text(request, "path")?;
        let Some((name, value)) = read_path(names, path) else {
            return Ok(Json::object([("value", Json::Null)]));
        };
        let whole = match request.get("as").and_then(Json::str) {
            None => value.text(),
            Some("row") => value.whole(),
            Some("characters") => value.characters().unwrap_or_else(|| value.text()),
            Some(other) => return Err(format!("no text of a value as {other:?}")),
        };
        // Of a field only the value is known.
        let ty = match path.contains('.') {
            true => value.type_name(),
            false => name.ty.clone(),
        };
        let value = self.value_as(&value, whole);
        Ok(Json::object([("type", ty.into()), ("value", value)]))
    }
}

/// What a place from 1 names.
fn named<T>(all: &[T], id: i32) -> Option<&T> {
    all.get(usize::try_from(id).ok()?.checked_sub(1)?)
}

struct Driven {
    debugger: Debugger,
    /// Until the program starts.
    host: Option<Host>,
    session: Option<DebugSession>,
    shown: Handed,
    wire: Shared<Wire>,
}

impl Driven {
    fn run(&mut self) -> Outcome {
        const HALTED: Rest = Rest::Waits(None);
        let mut rest = HALTED;
        loop {
            match self.wire.next(rest) {
                Next::Request(request) => {
                    let answer = self.take(&request);
                    self.wire.answer(&request, answer);
                    let stands = |s: &DebugSession| s.stopped().is_some();
                    rest = match self.session.as_ref().is_none_or(stands) {
                        true => HALTED,
                        false => Rest::Runs,
                    };
                    continue;
                }
                Next::Over(outcome) => return outcome,
                Next::None => {}
            }
            let Some(session) = &mut self.session else {
                continue;
            };
            if session.stopped().is_some() {
                // A task was woken, and has its turn when the program goes on.
                rest = HALTED;
                continue;
            }
            rest = match session.pump(STEPS) {
                Debugged::Stopped(stop) => {
                    self.wire.event("stopped", stopped(&stop));
                    HALTED
                }
                Debugged::Ran(Pumped::Quota) => Rest::Runs,
                Debugged::Ran(Pumped::Idle(time)) => Rest::Waits(time),
                Debugged::Ran(Pumped::Over) => return self.ended(),
            };
        }
    }

    fn ended(&mut self) -> Outcome {
        let ran = self.session.as_mut().and_then(DebugSession::ran);
        let outcome = ran.map_or(Outcome::Exited(1), |Ran { outcome, .. }| outcome);
        let (status, error) = outcome.end();
        let ended = [("status", status.into()), ("error", error.into())];
        self.wire.event("ended", ended);
        // The driver has been told why.
        Outcome::Exited(status)
    }

    fn session(&mut self) -> Result<&mut DebugSession, String> {
        let none = || "the program has not started".to_owned();
        self.session.as_mut().ok_or_else(none)
    }

    fn decides(&self, asked: &Json) -> Option<Decides> {
        let breakpoint = asked.get("asks")?.int()?;
        let wire = self.wire.clone();
        Some(Shared::new(move |arrival: &Arrival<'_>| {
            wire.asks(breakpoint, arrival)
        }))
    }

    /// Does what a request says, and answers what it came to.
    fn take(&mut self, request: &Json) -> Result<Json, String> {
        let done = || Ok(Json::object([]));
        match text(request, "do")? {
            "breakpoints" => {
                let at = items(request, "at")?.iter().map(|asked| {
                    let line = int(asked, "line")?;
                    let decides = self.decides(asked);
                    Ok(Breakpoint { line, decides })
                });
                let at = at.collect::<Result<_, String>>()?;
                let lines = self.debugger.set_breakpoints(text(request, "file")?, at);
                Ok(Json::object([("lines", lines.into_iter().collect())]))
            }
            "functions" => {
                let at = items(request, "at")?.iter().map(|asked| {
                    let name = text(asked, "name")?.to_owned();
                    let decides = self.decides(asked);
                    Ok(FunctionBreakpoint { name, decides })
                });
                let at = at.collect::<Result<_, String>>()?;
                let named = self.debugger.set_function_breakpoints(at).into_iter();
                let named = named.map(|named| {
                    Json::object([
                        ("functions", named.functions.into_iter().collect()),
                        ("pos", named.pos.as_ref().map(place).into()),
                        ("similar", named.similar.into_iter().collect()),
                    ])
                });
                Ok(Json::object([("functions", named.collect())]))
            }
            "exceptions" => {
                self.debugger.set_exceptions(Exceptions {
                    faults: flag(request, "faults")?,
                    assertions: flag(request, "assertions")?,
                    main_errors: flag(request, "main_errors")?,
                    task_failures: flag(request, "task_failures")?,
                });
                done()
            }
            "skip" => {
                self.debugger.skip_library(flag(request, "library")?);
                done()
            }
            "start" => {
                let host = self.host.take();
                let host = host.ok_or("the program has started")?;
                let debuggee = debuggee(request)?;
                let clock = Clock::Real;
                let session = DebugSession::start(&self.debugger, debuggee, u64::MAX, clock, host);
                self.session = Some(session);
                done()
            }
            "pause" => {
                self.debugger.pause();
                done()
            }
            "resume" => {
                let how = self.resume(request)?;
                if !self.session()?.go_on(how) {
                    return Err("the program is not stopped".to_owned());
                }
                self.shown = Handed::default();
                done()
            }
            "back" => {
                let thread = thread(request)?;
                self.session()?.step_back(thread)?;
                self.shown = Handed::default();
                done()
            }
            "reverse" => {
                let thread = thread(request)?;
                self.session()?.reverse_continue(thread)?;
                self.shown = Handed::default();
                done()
            }
            "restart" => {
                let frame = self.shown.frame(request)?;
                let name = self.session()?.restart(frame)?;
                self.shown = Handed::default();
                Ok(Json::object([("name", name.into())]))
            }
            "threads" => {
                let threads = self.session.as_ref().map(DebugSession::threads);
                let threads = threads.unwrap_or_default().into_iter().map(|thread| {
                    let id = usize::try_from(thread.id).unwrap_or(usize::MAX);
                    Json::object([("id", id.into()), ("name", thread.name.into())])
                });
                Ok(Json::object([("threads", threads.collect())]))
            }
            "stack" => self.stack(thread(request)?),
            "variables" => {
                let frame = self.shown.frame(request)?;
                let variables = self.session()?.variables(frame);
                Ok(self.shown.variables(&variables))
            }
            "pipeline" => {
                let frame = self.shown.frame(request)?;
                let stages = self.session()?.pipeline(frame);
                Ok(self.shown.variables(&stages))
            }
            "read" => {
                let frame = self.shown.frame(request)?;
                let names = self.session()?.variables(frame);
                self.shown.read(&names, request)
            }
            "children" => {
                let id = int(request, "ref")?;
                let resumed = || format!("no value {id}; the program resumed");
                let value = named(&self.shown.values, id).ok_or_else(resumed)?;
                let [from, count] = ["from", "count"].map(|name| int(request, name));
                let whole = |n: i32| usize::try_from(n).unwrap_or(0);
                let children = value.children(whole(from?), whole(count?));
                let children = children.into_iter().map(|child| {
                    let value = self.shown.value(&child.value);
                    Json::object([("name", child.name.into()), ("value", value)])
                });
                Ok(Json::object([("children", children.collect())]))
            }
            "captured" => {
                let frame = self.shown.frame(request)?;
                let captured = self.session()?.captured(frame).into_iter();
                let captured = captured.map(|captured| {
                    let view = captured.view;
                    let replay = view.replay.map(|replay| {
                        Json::object([
                            ("read", replay.read.into_iter().collect()),
                            ("unread", replay.unread.into_iter().collect()),
                            ("diverged", replay.diverged.into()),
                        ])
                    });
                    Json::object([
                        ("label", captured.label.into()),
                        ("site", captured.site.as_ref().map(place).into()),
                        ("output", view.output.into()),
                        ("errors", view.errors.into()),
                        ("transcript", view.transcript.into()),
                        ("replay", replay.into()),
                    ])
                });
                Ok(Json::object([("captured", captured.collect())]))
            }
            "targets" => {
                let frame = self.shown.frame(request)?;
                let targets = self.session()?.targets(frame);
                self.shown.targets = targets.iter().map(|target| target.id).collect();
                let targets = targets.into_iter().enumerate().map(|(i, target)| {
                    Json::object([
                        ("id", (i + 1).into()),
                        ("label", target.label.into()),
                        ("pos", place(&target.pos)),
                    ])
                });
                Ok(Json::object([("targets", targets.collect())]))
            }
            other => Err(format!("no request {other:?}")),
        }
    }

    fn resume(&self, request: &Json) -> Result<Resume, String> {
        Ok(match text(request, "how")? {
            "continue" => Resume::Continue,
            "in" => Resume::In(thread(request)?),
            "over" => Resume::Over(thread(request)?),
            "out" => Resume::Out(thread(request)?),
            "into" => {
                let id = int(request, "target")?;
                let none = || {
                    format!(
                        "no step-in target {id} for this thread's current statement; ask for \
                         the targets again"
                    )
                };
                Resume::Into(*named(&self.shown.targets, id).ok_or_else(none)?)
            }
            other => return Err(format!("no way to go on {other:?}")),
        })
    }

    fn stack(&mut self, thread: u32) -> Result<Json, String> {
        let frames = self.session()?.stack(thread);
        if frames.is_empty() {
            return Err(format!("thread {thread} is not stopped"));
        }
        let handed = &mut self.shown.frames;
        let frames = frames.into_iter().map(|frame| {
            handed.push(frame.id);
            Json::object([
                ("id", handed.len().into()),
                ("name", frame.name.into()),
                ("pos", place(&frame.pos)),
                ("replaced", frame.replaced.into()),
                ("native", frame.native.into()),
            ])
        });
        Ok(Json::object([("frames", frames.collect())]))
    }
}

fn stopped(stop: &Stop) -> [(&'static str, Json); 6] {
    let thread = usize::try_from(stop.thread).unwrap_or(usize::MAX);
    [
        ("reason", stop.reason.to_string().into()),
        ("text", stop.text.as_str().into()),
        ("thread", thread.into()),
        ("pos", place(&stop.pos)),
        ("at_line", stop.at_line.into()),
        ("functions", stop.functions.iter().copied().collect()),
    ]
}

/// A place in the source, or null for one that the source does not have.
fn place(pos: &Position) -> Json {
    if pos.line < 1 {
        return Json::Null;
    }
    Json::object([
        ("file", pos.file.as_str().into()),
        ("line", pos.line.into()),
        ("col", pos.col.into()),
        ("end_line", pos.end_line.into()),
        ("end_col", pos.end_col.into()),
    ])
}

fn debuggee(request: &Json) -> Result<Debuggee, String> {
    let Some(tests) = request.get("tests") else {
        return Ok(Debuggee::Main);
    };
    let only = tests.get("only").and_then(Json::items).map(|names| {
        let names = names.iter().filter_map(Json::str);
        names.map(str::to_owned).collect()
    });
    let reports = text_report(text(tests, "label")?.to_owned());
    let main = false;
    Ok(Debuggee::Tests {
        main,
        only,
        reports,
    })
}

fn missing(name: &str) -> String {
    format!("a request without {name}")
}

fn int(of: &Json, name: &str) -> Result<i32, String> {
    let n = of.get(name).and_then(Json::int);
    n.ok_or_else(|| missing(name))
}

fn text<'a>(of: &'a Json, name: &str) -> Result<&'a str, String> {
    let text = of.get(name).and_then(Json::str);
    text.ok_or_else(|| missing(name))
}

fn flag(of: &Json, name: &str) -> Result<bool, String> {
    let flag = of.get(name).and_then(Json::bool);
    flag.ok_or_else(|| missing(name))
}

fn items<'a>(of: &'a Json, name: &str) -> Result<&'a [Json], String> {
    let items = of.get(name).and_then(Json::items);
    items.ok_or_else(|| missing(name))
}

fn thread(request: &Json) -> Result<u32, String> {
    let thread = int(request, "thread")?;
    u32::try_from(thread).map_err(|_| missing("thread"))
}

#[cfg(test)]
mod tests {
    use std::io::{pipe, PipeReader, PipeWriter};
    use std::thread::JoinHandle;

    use super::super::tests::doubling;
    use super::*;
    use crate::testing::Build;

    /// The other end of the pipes.
    struct Driver {
        requests: PipeWriter,
        events: BufReader<PipeReader>,
        /// The program's input.
        types: PipeWriter,
        ends: JoinHandle<Result<Outcome, String>>,
    }

    impl Driver {
        fn of(program: Shared<Program>) -> Driver {
            let program = Shared::into_inner(program).unwrap();
            let (requests, asks) = pipe().unwrap();
            let (events, says) = pipe().unwrap();
            let (input, types) = pipe().unwrap();
            let wires = Wires {
                requests: Box::new(requests),
                events: Box::new(says),
            };
            let host = Host {
                input: Box::new(input),
                output: Some(Box::new(|_, _| {})),
                ..Host::default()
            };
            Driver {
                requests: asks,
                events: BufReader::new(events),
                types,
                ends: std::thread::spawn(move || debug_over(program, host, wires)),
            }
        }

        fn ask(&mut self, request: &str) {
            writeln!(self.requests, "{request}").unwrap();
        }

        /// The next line the engine writes.
        fn hears(&mut self) -> String {
            let mut line = String::new();
            self.events.read_line(&mut line).unwrap();
            line.trim_end().to_owned()
        }

        fn does(&mut self, request: &str) {
            self.ask(request);
            assert_eq!(self.hears(), r#"{"id":null,"ok":{}}"#, "{request}");
        }
    }

    /// Stopped at a line of `doubling`, whose text names no file.
    fn stop(reason: &str, line: i32, at_line: bool) -> String {
        format!(
            r#"{{"event":"stopped","reason":"{reason}","text":"","thread":1,"pos":{{"file":"","line":{line},"col":0,"end_line":0,"end_col":0}},"at_line":{at_line},"functions":[]}}"#
        )
    }

    #[test]
    fn a_program_that_is_paused_before_it_starts_stops_at_its_first_statement() {
        let mut driver = Driver::of(doubling());
        driver.does(r#"{"do":"pause"}"#);
        driver.does(r#"{"do":"start"}"#);
        assert_eq!(driver.hears(), stop("pause", 11, false));
        driver.does(r#"{"do":"resume","how":"continue"}"#);
        assert_eq!(
            driver.hears(),
            r#"{"event":"wrote","to":"stdout","bytes":4}"#
        );
        assert_eq!(
            driver.hears(),
            r#"{"event":"ended","status":0,"error":null}"#
        );
        assert_eq!(driver.ends.join().unwrap(), Ok(Outcome::Exited(0)));
    }

    #[test]
    fn a_breakpoint_that_asks_stops_when_it_is_told_to() {
        let mut driver = Driver::of(doubling());
        driver.ask(r#"{"do":"breakpoints","file":"","at":[{"line":3,"asks":7},{"line":99}]}"#);
        assert_eq!(driver.hears(), r#"{"id":null,"ok":{"lines":[3,null]}}"#);
        driver.does(r#"{"do":"start"}"#);
        let pos = r#"{"file":"","line":3,"col":0,"end_line":0,"end_col":0}"#;
        let arrived =
            format!(r#"{{"event":"arrived","breakpoint":7,"pos":{pos},"run":1,"replays":false}}"#);
        assert_eq!(driver.hears(), arrived);
        // This one waits until it is decided.
        driver.ask(r#"{"id":1,"do":"threads"}"#);
        driver.ask(r#"{"id":2,"do":"read","path":"m"}"#);
        let two = r#"{"type":"Int","text":"2","parts":0,"ref":null}"#;
        // The names of a program built here have no types.
        let read = format!(r#"{{"id":2,"ok":{{"type":"","value":{two}}}}}"#);
        assert_eq!(driver.hears(), read);
        driver.ask(r#"{"id":3,"do":"read","path":"m + 1"}"#);
        assert_eq!(driver.hears(), r#"{"id":3,"ok":{"value":null}}"#);
        driver.ask(r#"{"do":"decide","stops":true,"text":""}"#);
        assert_eq!(driver.hears(), stop("breakpoint", 3, true));
        let threads = r#"{"id":1,"ok":{"threads":[{"id":1,"name":"main"}]}}"#;
        assert_eq!(driver.hears(), threads);
    }

    #[test]
    fn a_program_that_waits_for_input_pauses_there() {
        let mut b = Build::new();
        let main = b.symbol("main");
        b.func(main, 0, false, |f| {
            f.line = 10;
            f.statement();
            f.intrinsic("io.read_line", &[]);
            f.statement();
            f.unit();
        });
        let mut driver = Driver::of(b.program());
        driver.does(r#"{"do":"start"}"#);
        assert_eq!(driver.hears(), r#"{"event":"reads"}"#);
        driver.does(r#"{"do":"pause"}"#);
        assert_eq!(driver.hears(), stop("pause", 11, false));
        driver.ask(r#"{"do":"back","thread":1}"#);
        assert!(driver.hears().contains("waiting for input"));
        driver.does(r#"{"do":"resume","how":"over","thread":1}"#);
        driver.types.write_all(b"typed\n").unwrap();
        assert_eq!(driver.hears(), stop("step", 12, false));
    }

    #[test]
    fn the_engine_ends_with_what_drives_it() {
        let Driver {
            mut requests, ends, ..
        } = Driver::of(doubling());
        writeln!(requests, r#"{{"do":"skip","library":true}}"#).unwrap();
        drop(requests);
        assert_eq!(ends.join().unwrap(), Ok(Outcome::Exited(1)));
        let mut driver = Driver::of(doubling());
        driver.ask("{");
        let why = "a debugger's request: byte 1: expected \"".to_owned();
        assert_eq!(driver.ends.join().unwrap(), Ok(Outcome::MachineError(why)));
    }
}
