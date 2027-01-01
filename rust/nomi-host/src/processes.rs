//! std's `process/host`: programs the operating system runs, and the fake a
//! test runs its starts against.
//!
//! A thread of its own moves what goes through each pipe to a program, since the
//! standard library can only wait for one of them. What tells of its end is the
//! system's own: a thread that waits for it on Unix, and a call that Windows
//! makes. Each wakes the tasks that wait for the program, which are parked
//! and look again. A program has one list of them (`ask::Waiting`), so a wake
//! may be for another. A kill waits for the program to be gone, which it is at
//! once.
//!
//! A signal goes to one program that has not been waited for, whose number is
//! still its own, or to the group that a program leads, which may go on after
//! it.
//!
//! All of this is written once, over a module for each kind of system (`unix`,
//! `windows`, or `none` for a module in WebAssembly).

#[cfg(not(target_family = "wasm"))]
use std::{
    io::Write,
    process::{ChildStderr, ChildStdin, ChildStdout, Stdio},
    sync::mpsc::channel,
};

use std::borrow::Cow;
use std::cell::RefCell;
use std::io::{Error, ErrorKind, Read};
use std::process::ExitStatus;
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use nomi_num::Int;
use nomi_rt::{Bytes, Halt, Opaque, Shared, Str, Value};

#[cfg(not(target_family = "wasm"))]
use crate::ask::Tells;
use crate::ask::{begin, Operation, Outside, Turn, Waiting, Wants};
use crate::asked::Asked;
use crate::files::FileSystem;
use crate::io_error::{answered, reply, settle, At, Did, IoError};
use crate::streams::{locked, Input, Much, ReadOp, Reader, Reading, CHUNK};
#[cfg(target_family = "wasm")]
use crate::system::platform;
use crate::system::{arch, os, process_id};
use crate::value::Answer;
use crate::writers::{Sink, Standard, Then, Writer, Writing};
use crate::{argument, fault, Acting, Context, Reply};
use system::Process;

#[cfg(test)]
mod acts;
#[cfg_attr(unix, path = "processes/unix.rs")]
#[cfg_attr(windows, path = "processes/windows.rs")]
#[cfg_attr(target_family = "wasm", path = "processes/none.rs")]
mod system;
#[cfg(any(windows, test))]
mod windows_rules;

/// How long a wait goes on for what goes through a program's pipes when the
/// program is gone. Another that it started may hold them open.
const LINGER: Duration = Duration::from_secs(1);

/// What a program's standard input is, by std's number.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Given {
    Nothing,
    /// The calling program's own.
    Inherited,
    /// The `Reader` that `start` is given.
    From,
    /// A `Writer` the caller has.
    Piped,
}

/// Where its standard output or its standard error goes, by std's number.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Output {
    Nowhere,
    /// The calling program's own.
    Inherited,
    /// It is kept for `captured`.
    Captured,
    /// A `Reader` the caller has.
    Piped,
}

const STREAMS: [Standard; 2] = [Standard::Output, Standard::Error];

/// A program to start.
struct Start {
    program: Str,
    args: Vec<String>,
    /// What it adds to the environment.
    env: Value,
    #[cfg(not(target_family = "wasm"))]
    clear_env: bool,
    /// Where it runs, or "".
    dir: String,
    stdin: Given,
    input: Shared<Reader>,
    outputs: [Output; 2],
    new_group: bool,
}

impl Start {
    fn read(a: &[Value]) -> Result<Start, Halt> {
        let wrong = || fault("process: a stream mode is out of range");
        let output = |at| {
            Ok(match argument(a, at)? {
                0i64 => Output::Nowhere,
                1 => Output::Inherited,
                2 => Output::Captured,
                3 => Output::Piped,
                _ => return Err(wrong()),
            })
        };
        Ok(Start {
            program: argument::<&str>(a, 0)?.into(),
            args: words(a, 1)?,
            env: argument::<&Value>(a, 2)?.clone(),
            #[cfg(not(target_family = "wasm"))]
            clear_env: argument(a, 3)?,
            dir: argument::<&str>(a, 4)?.to_owned(),
            stdin: match argument(a, 5)? {
                0i64 => Given::Nothing,
                1 => Given::Inherited,
                2 => Given::From,
                3 => Given::Piped,
                _ => return Err(wrong()),
            },
            input: argument(a, 6)?,
            outputs: [output(7)?, output(8)?],
            new_group: argument(a, 9)?,
        })
    }

    /// What the program is to read, unless the caller writes it.
    fn reader(&self) -> Option<Shared<Reader>> {
        match self.stdin {
            Given::Inherited => Some(Reader::standard()),
            Given::From => Some(self.input.clone()),
            Given::Nothing | Given::Piped => None,
        }
    }

    /// What one of its streams is called in an error.
    #[cfg(not(target_family = "wasm"))]
    fn stream(&self, name: &str) -> String {
        format!("<{} {name}>", &*self.program)
    }
}

fn words(a: &[Value], at: usize) -> Result<Vec<String>, Halt> {
    Ok(argument::<Vec<&str>>(a, at)?
        .into_iter()
        .map(str::to_owned)
        .collect())
}

/// std's `Child`.
struct Child {
    program: Str,
    id: i64,
    /// The number the operating system knows it by. A fake's program has
    /// none, and no signal is sent for it.
    real: Option<u32>,
    /// It leads a group of its own.
    group: bool,
    stdin: Option<Shared<Writer>>,
    /// Its standard output and its standard error.
    piped: [Option<Shared<Reader>>; 2],
    /// Those who wait for its end or for its pipes.
    waiting: Shared<Waiting>,
    state: Mutex<State>,
}

struct State {
    captured: [Vec<u8>; 2],
    run: Run,
}

enum Run {
    /// How it ended: 0 and the code it exited with, or 1 and the signal that
    /// ended it.
    Over(Did<[i64; 2]>),
    /// It goes on, which only one that `launch` starts does, and it starts none
    /// for a module in WebAssembly.
    #[cfg_attr(target_family = "wasm", allow(dead_code))]
    Going(Box<Going>),
}

impl Opaque for Child {
    fn type_name(&self) -> &str {
        "process/host.Child"
    }
}

/// A program the operating system runs.
struct Going {
    child: Process,
    /// What a wait moves of its output and its errors, and where to.
    flows: [Option<(Flow, Output)>; 2],
    /// What a wait gives it to read. A wait that does so has it.
    feed: Option<Feed>,
    /// How it exited, and when that was seen.
    exited: Option<(ExitStatus, Instant)>,
}

impl Going {
    /// Kills it and waits until it is gone.
    fn end(&mut self) {
        // One that is gone cannot be killed.
        let _ = self.child.kill();
        if let Ok(status) = self.child.wait() {
            self.exited.get_or_insert((status, Instant::now()));
        }
    }
}

/// What a program writes to a pipe, as a thread reads it.
struct Flow {
    chunks: Receiver<std::io::Result<Vec<u8>>>,
    waiting: Shared<Waiting>,
    /// What came and was not taken: a chunk, or nothing at the end.
    rest: RefCell<Option<std::io::Result<Vec<u8>>>>,
}

impl Flow {
    #[cfg(not(target_family = "wasm"))]
    fn new(
        mut pipe: impl Read + Send + 'static,
        waiting: &Shared<Waiting>,
    ) -> std::io::Result<Flow> {
        // One waits here while the thread reads the next, so a program that
        // nobody reads is held up.
        let (tells, chunks) = Tells::new(waiting.clone());
        thread::Builder::new().spawn(move || loop {
            let mut chunk = vec![0; CHUNK];
            let read = match pipe.read(&mut chunk) {
                Ok(0) => break,
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                read => read,
            };
            let failed = read.is_err();
            let is_taken = tells.tell(read.map(|count| {
                chunk.truncate(count);
                chunk
            }));
            if failed || !is_taken {
                break;
            }
        })?;
        Ok(Flow {
            chunks,
            waiting: waiting.clone(),
            rest: RefCell::default(),
        })
    }

    /// Whether there is something to take, be it the end.
    fn is_ready(&self) -> bool {
        let mut rest = self.rest.borrow_mut();
        if rest.is_none() {
            *rest = match self.chunks.try_recv() {
                Ok(read) => Some(read),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(Ok(Vec::new())),
            };
        }
        rest.is_some()
    }

    /// What there is, or `WouldBlock`, or nothing at the end.
    fn chunk(&mut self) -> std::io::Result<Vec<u8>> {
        self.is_ready();
        let blocked = || Err(ErrorKind::WouldBlock.into());
        self.rest.take().unwrap_or_else(blocked)
    }
}

impl Read for Flow {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        let mut chunk = self.chunk()?;
        let count = chunk.len().min(into.len());
        into[..count].copy_from_slice(&chunk[..count]);
        let rest = chunk.split_off(count);
        self.rest = RefCell::new((!rest.is_empty()).then_some(Ok(rest)));
        Ok(count)
    }
}

impl Input for Flow {
    fn wait(&self, cx: &mut dyn Context) -> Wants {
        let wait = self.waiting.list(&cx.waker());
        match self.is_ready() {
            true => Wants::Time(0),
            false => Wants::Outside(wait),
        }
    }
}

/// The pipe to a program's standard input, which a thread writes to. It
/// closes when this is dropped and all of it is written.
struct Pipe {
    name: String,
    chunks: Option<Sender<Vec<u8>>>,
    ends: Receiver<std::io::Result<()>>,
    waiting: Shared<Waiting>,
    writing: bool,
}

impl Pipe {
    #[cfg(not(target_family = "wasm"))]
    fn new(
        name: String,
        mut pipe: impl Write + Send + 'static,
        waiting: &Shared<Waiting>,
    ) -> std::io::Result<Pipe> {
        let (sender, chunks) = channel::<Vec<u8>>();
        let (tells, ends) = Tells::new(waiting.clone());
        thread::Builder::new().spawn(move || {
            for chunk in chunks {
                if !tells.tell(pipe.write_all(&chunk)) {
                    break;
                }
            }
        })?;
        Ok(Pipe {
            name,
            chunks: Some(sender),
            ends,
            waiting: waiting.clone(),
            writing: false,
        })
    }

    fn failed(&self, error: &Error) -> IoError {
        IoError::of("write", &self.name, error)
    }

    /// How the last write ended, or `None` when it has not.
    fn ended(&mut self) -> Option<Did<()>> {
        if !self.writing {
            return Some(Ok(()));
        }
        let end = match self.ends.try_recv() {
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err(ErrorKind::BrokenPipe.into()),
            Ok(end) => end,
        };
        self.writing = false;
        Some(end.map_err(|error| self.failed(&error)))
    }
}

impl Sink for Pipe {
    fn write(&mut self, _: i64, octets: &[u8]) -> Did<()> {
        let gone = || self.failed(&ErrorKind::BrokenPipe.into());
        let chunks = self.chunks.as_ref().ok_or_else(gone)?;
        chunks.send(octets.to_vec()).map_err(|_| gone())?;
        self.writing = true;
        Ok(())
    }

    fn written(&mut self, cx: &mut dyn Context) -> Turn<Did<()>> {
        let wait = self.waiting.list(&cx.waker());
        let waits = || Turn::Wait(Wants::Outside(wait));
        self.ended().map_or_else(waits, Turn::Done)
    }

    fn commit(&mut self) -> Did<()> {
        self.chunks = None;
        Ok(())
    }
}

/// What a `Reader` gives a program to read, a chunk at a time.
struct Feed {
    from: Shared<Reader>,
    to: Pipe,
    reading: Option<Reading>,
}

enum Fed {
    /// The program has yet to take the last chunk.
    Full,
    More,
    /// There is no more for it, or it takes none.
    End,
}

impl Feed {
    fn step(&mut self, cx: &mut dyn Context, answer: Option<&Value>) -> Result<Turn<Fed>, Halt> {
        let reading = match &mut self.reading {
            Some(reading) => reading,
            None => {
                match self.to.ended() {
                    None => return Ok(Turn::Done(Fed::Full)),
                    Some(Err(_)) => return Ok(Turn::Done(Fed::End)),
                    Some(Ok(())) => {}
                }
                self.reading.insert(Reading::of(self.from.clone()))
            }
        };
        let octets = match reading.next(cx, Much::UpTo(CHUNK / 2), answer)? {
            Turn::Wait(wants) => return Ok(Turn::Wait(wants)),
            Turn::Done(Ok(Some(octets))) => octets,
            // The program sees the end of its input either way.
            Turn::Done(Ok(None) | Err(_)) => return Ok(Turn::Done(Fed::End)),
        };
        self.reading = None;
        Ok(Turn::Done(match self.to.write(0, &octets) {
            Ok(()) => Fed::More,
            Err(_) => Fed::End,
        }))
    }
}

/// The error of a program that could not be started.
fn refused(program: &str, error: &Error) -> IoError {
    match error.kind() {
        // A name that holds a NUL.
        ErrorKind::InvalidInput => IoError::other("process.start", program, "EINVAL"),
        _ => IoError::of("process.start", program, error),
    }
}

/// The file a program's name stands for. One that is no path is looked for in
/// the directories of `PATH`.
#[cfg(not(target_family = "wasm"))]
fn look_up(program: &str, dir: Option<&str>) -> Did<std::path::PathBuf> {
    let missing = || IoError::at(At::NotFound, program);
    if system::is_path(program) {
        return system::at(program, dir).ok_or_else(missing);
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    let names = system::files_of(program);
    let mut files =
        std::env::split_paths(&path).flat_map(|dir| names.iter().map(move |name| dir.join(name)));
    let file = files.find(|file| system::runs(file)).ok_or_else(missing)?;
    match file.is_absolute() {
        true => Ok(file),
        // Go runs nothing that it finds in the current directory.
        false => Err(IoError::other("process.start", program, "unknown")),
    }
}

/// The file that the command `name` is, as a program is looked for that is to
/// start.
#[cfg(not(target_family = "wasm"))]
pub fn command_file(name: &str) -> Option<std::path::PathBuf> {
    let file = look_up(name, None).ok()?;
    (file.is_absolute() && system::runs(&file)).then_some(file)
}

#[cfg(target_family = "wasm")]
fn launch(_: &FileSystem, _: i64, _: &Start) -> Did<Child> {
    Err(IoError::Unsupported {
        operation: "process.start".into(),
        target: platform().unwrap_or("wasm").into(),
    })
}

#[cfg(not(target_family = "wasm"))]
fn launch(files: &FileSystem, now: i64, start: &Start) -> Did<Child> {
    let program = &*start.program;
    let dir = files.working_dir(now, &start.dir);
    let file = look_up(program, dir.as_deref())?;
    let mut command = system::command(file, program, start.new_group);
    command.args(&start.args);
    if let Some(dir) = dir {
        command.current_dir(dir);
    }
    if start.clear_env {
        command.env_clear();
        let kept = system::KEPT.iter();
        command.envs(kept.filter_map(|name| Some((name, std::env::var_os(name)?))));
    }
    if let Value::Map(env) = &start.env {
        for (name, value) in env.iter() {
            if let (Value::String(name), Value::String(value)) = (name, value) {
                command.env(&**name, &**value);
            }
        }
    }
    command.stdin(match start.stdin {
        Given::Nothing => Stdio::null(),
        Given::Inherited | Given::From | Given::Piped => Stdio::piped(),
    });
    let piped = |output| match output {
        Output::Nowhere => Stdio::null(),
        Output::Inherited | Output::Captured | Output::Piped => Stdio::piped(),
    };
    command.stdout(piped(start.outputs[0]));
    command.stderr(piped(start.outputs[1]));
    let mut child = system::spawn(command).map_err(|error| refused(program, &error))?;
    let waiting = Shared::<Waiting>::default();
    let connected = connect(start, &mut child, &waiting);
    let (stdin, feed, mut flows) = connected.map_err(|error| {
        // Nothing can wait for a program that has started and has no pipes.
        let _ = child.kill();
        let _ = child.wait();
        refused(program, &error)
    })?;
    let piped = [0, 1].map(|at| {
        let (flow, _) = flows[at].take_if(|(_, to)| *to == Output::Piped)?;
        let name = start.stream(["stdout", "stderr"][at]);
        Some(Reader::over(&name, Box::new(flow)))
    });
    Ok(Child {
        program: start.program.clone(),
        id: child.id().into(),
        real: Some(child.id()),
        group: start.new_group,
        stdin: stdin.map(|pipe| Writer::over(Box::new(pipe), true)),
        piped,
        waiting,
        state: Mutex::new(State {
            captured: Default::default(),
            run: Run::Going(Box::new(Going {
                child,
                flows,
                feed,
                exited: None,
            })),
        }),
    })
}

/// The ends of a program's pipes that this one has.
#[cfg(not(target_family = "wasm"))]
type Pipes = (Option<ChildStdin>, Option<ChildStdout>, Option<ChildStderr>);

/// What goes through them: what the caller writes, what a `Reader` gives, and
/// what the program writes.
#[cfg(not(target_family = "wasm"))]
type Connected = (Option<Pipe>, Option<Feed>, [Option<(Flow, Output)>; 2]);

/// The threads of a program that has started, and its pipes.
#[cfg(not(target_family = "wasm"))]
fn connect(
    start: &Start,
    child: &mut Process,
    waiting: &Shared<Waiting>,
) -> std::io::Result<Connected> {
    let (stdin, stdout, stderr) = system::pipes(child)?;
    system::watch(child, waiting.clone())?;
    let stdin = stdin.map(|pipe| Pipe::new(start.stream("stdin"), pipe, waiting));
    let mut stdin = stdin.transpose()?;
    let feed = start.reader().and_then(|from| {
        let to = stdin.take()?;
        let reading = None;
        Some(Feed { from, to, reading })
    });
    let [out, err] = start.outputs;
    let stdout = stdout.map(|x| Flow::new(x, waiting));
    let stderr = stderr.map(|x| Flow::new(x, waiting));
    let (stdout, stderr) = (stdout.transpose()?, stderr.transpose()?);
    let flows = [stdout.map(|f| (f, out)), stderr.map(|f| (f, err))];
    Ok((stdin, feed, flows))
}

/// What a look at a program finds.
enum Look {
    Over(Did<[i64; 2]>),
    /// There is more that it has written.
    More,
    /// It goes on, or something holds its pipes, for which nobody waits after
    /// this time.
    Waits(Option<Instant>),
}

impl State {
    /// Moves on what the program has written, and answers how it ended when
    /// it has and that is all.
    fn look(&mut self, cx: &mut dyn Context, program: &str) -> Result<Look, Halt> {
        let going = match &mut self.run {
            Run::Over(did) => return Ok(Look::Over(did.clone())),
            Run::Going(going) => going,
        };
        let mut has_more = false;
        for (at, slot) in going.flows.iter_mut().enumerate() {
            // One that never stops writing leaves the rest of the program its
            // turn.
            for turn in 1.. {
                if turn > 16 {
                    has_more = true;
                    break;
                }
                let Some((flow, to)) = slot else {
                    break;
                };
                let chunk = match flow.chunk() {
                    Err(error) if error.kind() == ErrorKind::WouldBlock => break,
                    // What could be read is what there is.
                    Err(_) => Vec::new(),
                    Ok(chunk) => chunk,
                };
                let ended = chunk.is_empty();
                match to {
                    Output::Inherited => cx.write(STREAMS[at], &chunk),
                    _ => self.captured[at].extend(chunk),
                }
                if ended {
                    *slot = None;
                }
            }
        }
        let goes_on = |until| match has_more {
            true => Look::More,
            false => Look::Waits(until),
        };
        let over = match going.child.try_wait() {
            Err(error) => Err(refused(program, &error)),
            Ok(None) => return Ok(goes_on(None)),
            Ok(Some(status)) => {
                let (_, seen) = going.exited.get_or_insert((status, Instant::now()));
                let until = *seen + LINGER;
                if going.flows.iter().any(Option::is_some) && Instant::now() < until {
                    return Ok(goes_on(Some(until)));
                }
                Ok(system::ending(status))
            }
        };
        self.run = Run::Over(over.clone());
        Ok(Look::Over(over))
    }
}

impl Child {
    /// Ends it when it goes on, and waits until it is gone.
    fn kill(&self, cx: &mut dyn Context) -> Result<(), Halt> {
        let mut state = locked(&self.state);
        if let Run::Going(going) = &mut state.run {
            going.end();
        }
        loop {
            match state.look(cx, &self.program)? {
                Look::Over(_) => return Ok(()),
                Look::More => {}
                Look::Waits(_) => thread::sleep(Duration::from_millis(1)),
            }
        }
    }

    fn signal(&self, name: &str, group: bool) -> Did<()> {
        let operation = match group {
            true => "process.signal_group",
            false => "process.signal",
        };
        let unsupported = |operation: String, target: String| {
            let [operation, target] = [operation, target].map(Cow::Owned);
            Err(IoError::Unsupported { operation, target })
        };
        if group && !self.group {
            let target = "a child not started with new_group";
            return unsupported(operation.into(), target.into());
        }
        let ended = || IoError::other(operation, &self.program, "ESRCH");
        let id = self.real.ok_or_else(ended)?;
        if !system::sends(name, group) {
            return unsupported(
                format!("{operation} {name}"),
                format!("{}/{}", os(), arch()),
            );
        }
        // It is not waited for in the middle of this, so its number stays its
        // own.
        let mut state = locked(&self.state);
        let child = match &mut state.run {
            Run::Going(going) if going.exited.is_none() => Some(&mut going.child),
            _ if group => None,
            _ => return Err(ended()),
        };
        system::send(child, id, name, group)?
            .map_err(|error| IoError::of(operation, &self.program, &error))
    }
}

/// How a signal went, or that there is none of its name.
type Sent = Result<std::io::Result<()>, Halt>;

/// `Child.wait` in progress.
struct Await {
    child: Shared<Child>,
    /// The end of what the caller writes to it, which comes first.
    closing: Option<Writing>,
    feed: Option<Feed>,
}

impl Await {
    fn new(child: Shared<Child>) -> Result<Await, Halt> {
        let close = |stdin: &Shared<Writer>| Writing::of(stdin.clone(), Vec::new(), Then::Close);
        let closing = child.stdin.as_ref().map(close);
        let feed = match &mut locked(&child.state).run {
            Run::Going(going) => going.feed.take(),
            Run::Over(_) => None,
        };
        Ok(Await {
            child,
            closing,
            feed,
        })
    }
}

impl Operation for Await {
    fn go(
        &mut self,
        cx: &mut dyn Context,
        mut answer: Option<&Value>,
    ) -> Result<Turn<Value>, Halt> {
        if let Some(closing) = &mut self.closing {
            if let Turn::Wait(wants) = closing.step(cx, answer.take())? {
                return Ok(Turn::Wait(wants));
            }
            // That it could not be closed is no failure of the wait.
            self.closing = None;
        }
        loop {
            let wait = self.child.waiting.list(&cx.waker());
            let look = locked(&self.child.state).look(cx, &self.child.program)?;
            let own = match look {
                Look::Over(did) => {
                    self.feed = None;
                    return settle(did.map(|status| status.to_vec())).map(Turn::Done);
                }
                Look::More => Outside::at(Some(Instant::now())),
                Look::Waits(until) => wait.by(until),
            };
            let fed = match &mut self.feed {
                Some(feed) => feed.step(cx, answer.take())?,
                None => Turn::Done(Fed::Full),
            };
            return Ok(Turn::Wait(match fed {
                // The program is looked at while its input is yet to come.
                Turn::Wait(Wants::Outside(input)) => Wants::Outside(own.or(input)),
                Turn::Wait(wants) => wants,
                Turn::Done(Fed::Full) => Wants::Outside(own),
                Turn::Done(Fed::More) => continue,
                Turn::Done(Fed::End) => {
                    self.feed = None;
                    continue;
                }
            }));
        }
    }
}

/// A wait that is given up, as a canceled task's is, kills the program.
impl Drop for Await {
    fn drop(&mut self) {
        if let Run::Going(going) = &mut locked(&self.child.state).run {
            going.end();
        }
    }
}

/// The fake that `std::process::testing.run` has in the place of the operating
/// system.
#[derive(Default)]
pub struct Fake(Mutex<Script>);

#[derive(Default)]
struct Script {
    answers: Vec<Scripted>,
    calls: Vec<Call>,
}

/// What a start of a program comes to.
#[derive(Clone)]
struct Scripted {
    program: String,
    /// The arguments it is an answer to, or `None` for any.
    args: Option<Vec<String>>,
    comes: Did<Ran>,
}

#[derive(Clone)]
struct Ran {
    code: i64,
    outputs: [Bytes; 2],
}

struct Call {
    command: Vec<String>,
    dir: String,
    env: Value,
    input: Vec<u8>,
}

impl Opaque for Fake {
    fn type_name(&self) -> &str {
        "process/host.Fake"
    }
}

/// The input of a call of a fake, which the caller writes.
struct Recorder {
    fake: Shared<Fake>,
    call: usize,
}

impl Sink for Recorder {
    fn write(&mut self, _: i64, octets: &[u8]) -> Did<()> {
        self.fake.record(self.call, octets);
        Ok(())
    }

    fn commit(&mut self) -> Did<()> {
        Ok(())
    }
}

impl Fake {
    fn record(&self, call: usize, octets: &[u8]) {
        if let Some(call) = locked(&self.0).calls.get_mut(call) {
            call.input.extend_from_slice(octets);
        }
    }

    fn call<T>(&self, at: &Int, read: impl FnOnce(&Call) -> T) -> Result<T, Halt> {
        let script = locked(&self.0);
        let at = usize::try_from(at.saturated()).ok();
        let call = at.and_then(|at| script.calls.get(at));
        let missing = || fault("std::process::testing: no such call");
        call.map(read).ok_or_else(missing)
    }

    /// Records a start and answers its number and what it comes to.
    fn begin(&self, start: &Start) -> (usize, Did<Ran>) {
        let mut script = locked(&self.0);
        let mut command = vec![start.program.to_string()];
        command.extend(start.args.iter().cloned());
        script.calls.push(Call {
            command,
            dir: start.dir.clone(),
            env: start.env.clone(),
            input: Vec::new(),
        });
        let mut answers = script.answers.iter();
        let found = answers.find(|a| {
            *a.program == *start.program && a.args.as_ref().is_none_or(|args| *args == start.args)
        });
        let missing = || Err(IoError::at(At::NotFound, &start.program));
        let comes = found.map_or_else(missing, |a| a.comes.clone());
        (script.calls.len() - 1, comes)
    }
}

/// A start that a fake answers.
struct Pretending {
    fake: Shared<Fake>,
    call: usize,
    start: Start,
    ran: Ran,
    /// The read of what the program is given.
    input: Option<ReadOp>,
}

impl Operation for Pretending {
    fn go(&mut self, cx: &mut dyn Context, answer: Option<&Value>) -> Result<Turn<Value>, Halt> {
        if let Some(input) = &mut self.input {
            let read = match input.go(cx, answer)? {
                Turn::Wait(wants) => return Ok(Turn::Wait(wants)),
                Turn::Done(read) => read,
            };
            match answered(&read)? {
                Ok(Value::Bytes(octets)) => self.fake.record(self.call, octets),
                Ok(_) => return Err(Halt::malformed("a read that answers no Bytes")),
                Err(error) => return settle(Err::<(), _>(error)).map(Turn::Done),
            }
            self.input = None;
        }
        let mut captured = [Vec::new(), Vec::new()];
        let mut piped = [None, None];
        for (at, mode) in self.start.outputs.into_iter().enumerate() {
            let octets = &self.ran.outputs[at];
            match mode {
                Output::Nowhere => {}
                Output::Inherited => cx.write(STREAMS[at], octets),
                Output::Captured => captured[at] = octets.to_vec(),
                Output::Piped => piped[at] = Some(Reader::held("<bytes>", octets)),
            }
        }
        let recorder = || {
            let (fake, call) = (self.fake.clone(), self.call);
            Writer::over(Box::new(Recorder { fake, call }), false)
        };
        let child = Child {
            program: self.start.program.clone(),
            id: self.call as i64 + 1,
            real: None,
            group: self.start.new_group,
            stdin: (self.start.stdin == Given::Piped).then(recorder),
            piped,
            waiting: Shared::default(),
            state: Mutex::new(State {
                captured,
                run: Run::Over(Ok([0, self.ran.code])),
            }),
        };
        settle(Ok(Shared::new(child))).map(Turn::Done)
    }
}

fn start(cx: &mut dyn Context, a: &[Value]) -> Result<Reply, Halt> {
    let start = Start::read(a)?;
    if start.program.is_empty() {
        return reply(Err::<(), _>(IoError::InvalidPath {
            path: start.program,
            reason: "the program name is empty",
        }));
    }
    let Some(fake) = cx.processes() else {
        Asked::Processes.note();
        let child = launch(&cx.files(), cx.now(), &start);
        return reply(child.map(Shared::new));
    };
    let (call, comes) = fake.begin(&start);
    let ran = match comes {
        Ok(ran) => ran,
        Err(error) => return reply(Err::<(), _>(error)),
    };
    let input = start.reader().map(ReadOp::all);
    let pretending = Pretending {
        fake,
        call,
        start,
        ran,
        input,
    };
    begin(cx, pretending)
}

/// Adds an answer to a fake.
fn script(a: &[Value], comes: Did<Ran>) -> Result<Reply, Halt> {
    let fake: Shared<Fake> = argument(a, 0)?;
    let any: bool = argument(a, 3)?;
    let args = words(a, 2)?;
    locked(&fake.0).answers.push(Scripted {
        program: argument::<&str>(a, 1)?.to_owned(),
        args: (!any).then_some(args),
        comes,
    });
    Ok(Reply::Value(Value::Unit))
}

/// What a fake says of the call at a position.
fn told<T: Answer>(a: &[Value], read: impl FnOnce(&Call) -> T) -> Result<Reply, Halt> {
    let fake: Shared<Fake> = argument(a, 0)?;
    let answer = fake.call(argument(a, 1)?, read)?;
    Ok(Reply::Value(answer.answer()))
}

/// One of a program's streams the caller has.
fn piped<T: Answer>(stream: Option<T>, name: &str) -> Result<Reply, Halt> {
    let missing = || fault(format!("process: the child's standard {name} is not piped"));
    Ok(Reply::Value(stream.ok_or_else(missing)?.answer()))
}

pub(crate) fn acting(name: &str) -> Option<Acting> {
    Some(match name {
        "process/host.start" => start,
        "process/host.child_stdin" => {
            |_, a| piped(argument::<Shared<Child>>(a, 0)?.stdin.clone(), "input")
        }
        "process/host.child_stdout" => {
            |_, a| piped(argument::<Shared<Child>>(a, 0)?.piped[0].clone(), "output")
        }
        "process/host.child_stderr" => {
            |_, a| piped(argument::<Shared<Child>>(a, 0)?.piped[1].clone(), "error")
        }
        "process/host.wait" => |cx, a| begin(cx, Await::new(argument(a, 0)?)?),
        "process/host.captured" => |_, a| {
            let child: Shared<Child> = argument(a, 0)?;
            let at = match argument(a, 1)? {
                1i64 => 0,
                2 => 1,
                _ => return Err(fault("process: stream must be 1 or 2")),
            };
            let octets = Bytes::from(&locked(&child.state).captured[at][..]);
            Ok(Reply::Value(octets.answer()))
        },
        "process/host.kill" => |cx, a| {
            argument::<Shared<Child>>(a, 0)?.kill(cx)?;
            Ok(Reply::Value(Value::Unit))
        },
        "process/host.id" => |_, _| Ok(Reply::Value(i64::from(process_id()).answer())),
        "process/host.child_id" => {
            |_, a| Ok(Reply::Value(argument::<Shared<Child>>(a, 0)?.id.answer()))
        }
        "process/host.signal" => |_, a| {
            let child: Shared<Child> = argument(a, 0)?;
            reply(child.signal(argument(a, 1)?, argument(a, 2)?))
        },

        "process/host.new_fake" => |_, _| Ok(Reply::Value(Shared::new(Fake::default()).answer())),
        "process/host.fake_answer" => |_, a| {
            let output = |at| argument::<&[u8]>(a, at).map(Bytes::from);
            let ran = Ran {
                code: argument(a, 4)?,
                outputs: [output(5)?, output(6)?],
            };
            script(a, Ok(ran))
        },
        "process/host.fake_refuse" => |_, a| {
            let error: &Value = argument(a, 4)?;
            script(a, Err(IoError::Made(error.clone())))
        },
        "process/host.fake_calls" => |_, a| {
            let fake: Shared<Fake> = argument(a, 0)?;
            let count = locked(&fake.0).calls.len();
            Ok(Reply::Value(count.answer()))
        },
        "process/host.fake_command" => |_, a| told(a, |call| call.command.clone()),
        "process/host.fake_dir" => |_, a| told(a, |call| call.dir.clone()),
        "process/host.fake_env" => |_, a| told(a, |call| call.env.clone()),
        "process/host.fake_input" => |_, a| told(a, |call| Bytes::from(&call.input[..])),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use std::slice::from_ref;

    use nomi_rt::Map;

    use super::acts::{act, program, ACTS, HEADER};
    use super::*;
    use crate::testing::{shown, Caller};

    #[test]
    fn acts() {
        act();
    }

    /// The arguments of `start` for a program that takes these steps.
    fn acting(steps: &str, stdin: i64, input: &[u8], output: i64) -> Vec<Value> {
        let (program, args) = program("processes::tests::acts");
        vec![
            program.answer(),
            args.to_vec().answer(),
            variables(&[(ACTS, steps)]),
            false.answer(),
            "".answer(),
            stdin.answer(),
            Reader::held("<bytes>", input).answer(),
            output.answer(),
            output.answer(),
            false.answer(),
        ]
    }

    fn variables(all: &[(&str, &str)]) -> Value {
        let env = all.iter().try_fold(Map::default(), |env, (name, value)| {
            crate::json::put(env, name.answer(), value.answer())
        });
        Value::Map(env.unwrap_or_default())
    }

    /// The arguments of `start` for a script of the shell.
    #[cfg(unix)]
    fn shell(script: &str, stdin: i64, input: &[u8], output: i64) -> Vec<Value> {
        let mut start = acting("", stdin, input, output);
        start[0] = "sh".answer();
        start[1] = vec!["-c", script].answer();
        start
    }

    fn bytes(octets: &[u8]) -> Value {
        Bytes::from(octets).answer()
    }

    fn holds(value: &Value, octets: &[u8]) -> bool {
        matches!(value, Value::Bytes(held) if held[..] == *octets)
    }

    /// Whether that is all that a program which takes steps has written.
    fn wrote(value: &Value, octets: &[u8]) -> bool {
        holds(value, &[HEADER.as_bytes(), octets].concat())
    }

    #[test]
    fn what_a_program_reads_and_writes_is_longer_than_a_pipe() {
        let long = vec![b'x'; 1 << 20];
        let mut caller = Caller::default();
        let start = acting("copy;complain no;exit 3", 2, &long, 2);
        let child = caller.must("process/host.start", &start);
        let ended = caller.must("process/host.wait", from_ref(&child));
        assert_eq!(shown(&ended), "[0, 3]");
        let captured = caller.call("process/host.captured", &[child.clone(), 1i64.answer()]);
        assert!(wrote(&captured, &long));
        let captured = caller.call("process/host.captured", &[child, 2i64.answer()]);
        assert!(holds(&captured, b"no\n"));
    }

    #[test]
    fn what_a_program_wrote_ends_and_stays_at_its_end() {
        let mut caller = Caller::default();
        let start = acting("write one\ntwo", 0, b"", 3);
        let child = caller.must("process/host.start", &start);
        let stdout = [caller.call("process/host.child_stdout", from_ref(&child))];
        let read = caller.must("io.Reader.read_all", &stdout);
        assert!(wrote(&read, b"one\ntwo"), "{read:?}");
        for _ in 0..2 {
            let read = caller.must("io.Reader.read_all", &stdout);
            assert!(holds(&read, b""), "{read:?}");
        }
        caller.must("process/host.wait", &[child]);
        let line = caller.must("io.Reader.read_line", &stdout);
        assert_eq!(shown(&line), shown(&None::<&str>.answer()));
    }

    /// A read of a program's output leaves the caller to write its input.
    #[test]
    fn a_read_that_waits_holds_up_no_write() {
        let mut caller = Caller::default();
        let child = caller.must("process/host.start", &acting("copy", 3, b"", 3));
        let stdin = caller.call("process/host.child_stdin", from_ref(&child));
        let stdout = caller.call("process/host.child_stdout", from_ref(&child));
        let read = caller.begin("io.Reader.read_all", &[stdout]);
        assert!(matches!(read, Reply::Ask(_)));
        caller.must("io.Writer.write", &[stdin.clone(), bytes(b"one")]);
        caller.must("io.Writer.close", &[stdin]);
        let read = caller.finish(read);
        assert!(matches!(answered(&read), Ok(Ok(octets)) if wrote(octets, b"one")));
        let ended = caller.must("process/host.wait", &[child]);
        assert_eq!(shown(&ended), "[0, 0]");
    }

    /// Windows ends it with the code 1, and has no other signal for it.
    #[test]
    fn a_program_that_is_killed_says_so() {
        let mut caller = Caller::default();
        let start = acting("sleep 30000", 0, b"", 0);
        let child = caller.must("process/host.start", &start);
        let signal = |name: &str| [child.clone(), name.answer(), false.answer()];
        if cfg!(windows) {
            let other = shown(&caller.call("process/host.signal", &signal("SIGTERM")));
            let why = ["Unsupported", "process.signal SIGTERM", "windows/"];
            assert!(why.iter().all(|x| other.contains(x)), "{other}");
        }
        caller.must("process/host.signal", &signal("SIGKILL"));
        let ended = caller.must("process/host.wait", from_ref(&child));
        let killed = if cfg!(windows) { "[0, 1]" } else { "[1, 9]" };
        assert_eq!(shown(&ended), killed);
        let late = shown(&caller.call("process/host.signal", &signal("SIGKILL")));
        assert!(late.contains("ESRCH"), "{late}");
    }

    /// Goes on with a call, and answers how often that was tried.
    fn looks(caller: &mut Caller, mut reply: Reply) -> (Value, usize) {
        const MOST: Duration = Duration::from_secs(20);
        for looks in 0.. {
            let ask = match reply {
                Reply::Value(value) => return (value, looks),
                Reply::Ask(ask) => ask,
            };
            match ask.wants() {
                Wants::Time(0) => {}
                Wants::Outside(wait) => {
                    let left = wait
                        .until
                        .map(|x| x.saturating_duration_since(Instant::now()));
                    let began = Instant::now();
                    thread::park_timeout(left.unwrap_or(MOST));
                    assert!(began.elapsed() < MOST, "nothing woke it");
                }
                _ => panic!("it waits for the program"),
            }
            reply = ask.answer(caller, &Value::Unit).unwrap();
        }
        unreachable!()
    }

    /// Each wait is parked until something comes: the end, a line, and room for
    /// more input. The program sleeps for half a second in each.
    #[test]
    fn a_wait_looks_again_only_when_it_is_woken() {
        const MOST: usize = 10;
        let mut caller = Caller::default();
        let child = caller.must("process/host.start", &acting("sleep 500", 0, b"", 0));
        let wait = caller.begin("process/host.wait", &[child]);
        let (ended, count) = looks(&mut caller, wait);
        assert!(shown(&ended).contains("[0, 0]"), "{ended:?}");
        assert!(count <= MOST, "it looked {count} times for the end");

        let script = "sleep 500;say one;sleep 500;drain";
        let child = caller.must("process/host.start", &acting(script, 3, b"", 3));
        let stdout = caller.call("process/host.child_stdout", from_ref(&child));
        for line in HEADER.lines() {
            let read = caller.must("io.Reader.read_line", from_ref(&stdout));
            assert_eq!(shown(&read), shown(&Some(line).answer()));
        }
        let read = caller.begin("io.Reader.read_line", &[stdout]);
        let (line, count) = looks(&mut caller, read);
        assert!(shown(&line).contains("one"), "{line:?}");
        assert!(count <= MOST, "it looked {count} times for a line");
        let stdin = caller.call("process/host.child_stdin", from_ref(&child));
        let long = bytes(&vec![b'x'; 200_000]);
        let write = caller.begin("io.Writer.write", &[stdin, long]);
        let (_, count) = looks(&mut caller, write);
        assert!(count <= MOST, "it looked {count} times for room");
        caller.must("process/host.wait", &[child]);
    }

    /// What it has written when it exits is more than one look takes.
    #[test]
    fn all_that_a_program_writes_is_captured() {
        let mut caller = Caller::default();
        let start = acting("zeros 5000000", 0, b"", 2);
        let child = caller.must("process/host.start", &start);
        caller.must("process/host.wait", from_ref(&child));
        let captured = caller.call("process/host.captured", &[child, 1i64.answer()]);
        assert!(wrote(&captured, &vec![0; 5_000_000]));
    }

    /// A program that is stopped has not ended.
    #[cfg(unix)]
    #[test]
    fn a_program_that_is_stopped_is_waited_for() {
        let mut caller = Caller::default();
        let child = caller.must("process/host.start", &shell("sleep 0.2", 0, b"", 0));
        let signal = |name: &str| [child.clone(), name.answer(), false.answer()];
        caller.must("process/host.signal", &signal("SIGSTOP"));
        let wait = caller.begin("process/host.wait", from_ref(&child));
        thread::sleep(Duration::from_millis(500));
        let goes_on = matches!(&wait, Reply::Ask(_));
        assert!(goes_on, "it ended while it was stopped");
        caller.must("process/host.signal", &signal("SIGCONT"));
        let (ended, _) = looks(&mut caller, wait);
        assert!(shown(&ended).contains("[0, 0]"), "{ended:?}");
    }

    /// It is listed nowhere, and the program is gone and has been waited for.
    #[cfg(unix)]
    #[test]
    fn a_wait_that_is_given_up_leaves_nothing() {
        use rustix::process::{test_kill_process, Pid};
        let mut caller = Caller::default();
        let value = caller.must("process/host.start", &shell("sleep 30", 0, b"", 3));
        let child: Shared<Child> = argument(from_ref(&value), 0).unwrap();
        let stdout = caller.call("process/host.child_stdout", from_ref(&value));
        let read = caller.begin("io.Reader.read_line", &[stdout]);
        let wait = caller.begin("process/host.wait", from_ref(&value));
        assert_eq!(child.waiting.count(), 2);
        drop(read);
        assert_eq!(child.waiting.count(), 1);
        let id = Pid::from_raw(child.id as i32).unwrap();
        assert!(test_kill_process(id).is_ok());
        drop(wait);
        assert_eq!(child.waiting.count(), 0);
        assert!(test_kill_process(id).is_err(), "it is still there");
        // Its flows' threads and the one that watches it have let go of it.
        let began = Instant::now();
        while Shared::strong_count(&child.waiting) > 3 {
            assert!(
                began.elapsed() < Duration::from_secs(20),
                "a thread goes on"
            );
            thread::sleep(Duration::from_millis(1));
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_signal_reaches_a_program_or_its_group() {
        let mut caller = Caller::default();
        let script =
            "trap 'echo hup; exit 4' HUP; echo up; for i in $(seq 500); do sleep 0.01; done";
        let child = caller.must("process/host.start", &shell(script, 0, b"", 3));
        let stdout = caller.call("process/host.child_stdout", from_ref(&child));
        let up = caller.must("io.Reader.read_line", from_ref(&stdout));
        assert!(shown(&up).contains("up"), "{}", shown(&up));
        let signal = [child.clone(), "SIGHUP".answer(), false.answer()];
        caller.must("process/host.signal", &signal);
        caller.must("io.Reader.read_all", &[stdout]);
        let ended = caller.must("process/host.wait", &[child]);
        assert_eq!(shown(&ended), "[0, 4]");

        // The group goes on after the program that leads it.
        let mut start = shell("sleep 30 & echo $!", 0, b"", 3);
        start[9] = true.answer();
        let child = caller.must("process/host.start", &start);
        let stdout = caller.call("process/host.child_stdout", from_ref(&child));
        let ended = caller.must("process/host.wait", from_ref(&child));
        assert_eq!(shown(&ended), "[0, 0]");
        let group = |name: &str| [child.clone(), name.answer(), true.answer()];
        caller.must("process/host.signal", &group("SIGTERM"));
        // Its output ends with the last program that holds it.
        caller.must("io.Reader.read_all", &[stdout]);
        // It is gone once the system has waited for it, which takes a while.
        let began = Instant::now();
        loop {
            let late = shown(&caller.call("process/host.signal", &group("SIGTERM")));
            if late.starts_with("Err(") {
                break;
            }
            assert!(began.elapsed() < Duration::from_secs(20), "{late}");
            thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn a_program_has_the_environment_and_the_directory_it_is_given() {
        let mut caller = Caller::default();
        let mut start = acting("", 0, b"", 1);
        let steps = "variable NAME;variable PATH;where";
        start[2] = variables(&[(ACTS, steps), ("NAME", "é")]);
        start[3] = true.answer();
        let dir = std::env::temp_dir().canonicalize().unwrap();
        start[4] = dir.to_str().unwrap().answer();
        let child = caller.must("process/host.start", &start);
        caller.must("process/host.wait", &[child]);
        let said = String::from_utf8(caller.printed).unwrap();
        let said = said.strip_prefix(HEADER).unwrap();
        let dir = dir.to_str().unwrap();
        let dir = dir.strip_prefix(r"\\?\").unwrap_or(dir);
        assert_eq!(said, format!("é\n\n{dir}\n"));
    }

    /// Windows runs a program by the ending of its file, which its name may be
    /// without.
    #[test]
    fn a_program_is_found_on_the_path() {
        for name in ["cargo", if cfg!(windows) { "cargo.exe" } else { "cargo" }] {
            let file = command_file(name).unwrap();
            assert!(file.is_absolute() && file.is_file(), "{file:?}");
            assert_eq!(file.file_stem(), Some("cargo".as_ref()));
        }
        assert_eq!(command_file("no-program-has-this-name"), None);
    }

    #[test]
    fn a_program_that_is_not_there_is_not_found() {
        let mut caller = Caller::default();
        for name in ["no-program-has-this-name", "./no/such/file"] {
            let mut start = acting("", 0, b"", 0);
            start[0] = name.answer();
            let failed = caller.call("process/host.start", &start);
            let failed = shown(&failed);
            assert!(
                failed.contains("NotFound") && failed.contains(name),
                "{failed}"
            );
        }
    }
}
