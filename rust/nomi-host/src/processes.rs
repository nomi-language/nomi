//! std's `process/host`: programs the operating system runs, and the fake a
//! test runs its starts against (internal/stdprocess).
//!
//! A thread of its own moves what goes through each pipe to a program, since
//! the standard library can only wait for one. An operation looks whether it
//! is done and comes back later (`ask::later`), so a wait for a program holds
//! up no other task. A kill waits for the program to be gone, which it is at
//! once.
//!
//! A signal goes to one program that has not been waited for, whose number is
//! still its own, or to the group that a program leads, which may go on after
//! it.

#[cfg(unix)]
use std::os::unix::process::{CommandExt, ExitStatusExt};

use std::io::{Error, ErrorKind, Read, Write};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::mpsc::{channel, sync_channel, Receiver, Sender, TryRecvError};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use nomi_num::Int;
use nomi_rt::{Bytes, Halt, Opaque, Shared, Str, Value};

use crate::ask::{begin, later, Operation, Turn};
use crate::asked::Asked;
use crate::files::FileSystem;
use crate::io_error::{answered, reply, settle, At, Did, IoError};
use crate::streams::{locked, Input, Much, ReadOp, Reader, Reading, CHUNK};
#[cfg(not(unix))]
use crate::system::platform;
use crate::system::process_id;
use crate::value::Answer;
use crate::writers::{Sink, Standard, Then, Writer, Writing};
use crate::{argument, fault, Acting, Context, Reply};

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
    Going(Box<Going>),
}

impl Opaque for Child {
    fn type_name(&self) -> &str {
        "process/host.Child"
    }
}

/// A program the operating system runs.
struct Going {
    child: std::process::Child,
    /// What a wait moves of its output and its errors, and where to.
    flows: [Option<(Flow, Output)>; 2],
    /// What a wait gives it to read. A wait that does so has it.
    feed: Option<Feed>,
    /// How it exited, and when that was seen.
    exited: Option<(ExitStatus, Instant)>,
}

/// What a program writes to a pipe, as a thread reads it.
struct Flow {
    chunks: Receiver<std::io::Result<Vec<u8>>>,
    /// What was read and not taken.
    rest: Vec<u8>,
}

impl Flow {
    fn new(mut pipe: impl Read + Send + 'static) -> std::io::Result<Flow> {
        // One waits here while the thread reads the next, so a program that
        // nobody reads is held up.
        let (sender, chunks) = sync_channel(1);
        thread::Builder::new().spawn(move || loop {
            let mut chunk = vec![0; CHUNK];
            let read = match pipe.read(&mut chunk) {
                Ok(0) => break,
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                read => read,
            };
            let failed = read.is_err();
            let sent = sender.send(read.map(|count| {
                chunk.truncate(count);
                chunk
            }));
            if failed || sent.is_err() {
                break;
            }
        })?;
        let rest = Vec::new();
        Ok(Flow { chunks, rest })
    }

    /// What there is, or `WouldBlock`, or nothing at the end.
    fn chunk(&mut self) -> std::io::Result<Vec<u8>> {
        if !self.rest.is_empty() {
            return Ok(std::mem::take(&mut self.rest));
        }
        match self.chunks.try_recv() {
            Ok(read) => read,
            Err(TryRecvError::Empty) => Err(ErrorKind::WouldBlock.into()),
            Err(TryRecvError::Disconnected) => Ok(Vec::new()),
        }
    }
}

impl Read for Flow {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        let mut chunk = self.chunk()?;
        let count = chunk.len().min(into.len());
        into[..count].copy_from_slice(&chunk[..count]);
        self.rest = chunk.split_off(count);
        Ok(count)
    }
}

impl Input for Flow {}

/// The pipe to a program's standard input, which a thread writes to. It
/// closes when this is dropped and all of it is written.
struct Pipe {
    name: String,
    chunks: Option<Sender<Vec<u8>>>,
    ends: Receiver<std::io::Result<()>>,
    writing: bool,
}

impl Pipe {
    fn new(name: String, mut pipe: impl Write + Send + 'static) -> std::io::Result<Pipe> {
        let (sender, chunks) = channel::<Vec<u8>>();
        let (end, ends) = channel();
        thread::Builder::new().spawn(move || {
            for chunk in chunks {
                if end.send(pipe.write_all(&chunk)).is_err() {
                    break;
                }
            }
        })?;
        Ok(Pipe {
            name,
            chunks: Some(sender),
            ends,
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

    fn written(&mut self, _: &mut dyn Context) -> Turn<Did<()>> {
        self.ended().map_or_else(|| Turn::Wait(later()), Turn::Done)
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
                match Reading::start(self.from.clone())? {
                    Ok(reading) => self.reading.insert(reading),
                    Err(_) => return Ok(Turn::Done(Fed::End)),
                }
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

/// The file a program's name stands for. One without a slash is looked for in
/// the directories of `PATH`.
#[cfg(unix)]
fn look_up(program: &str) -> Did<std::path::PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    if program.contains('/') {
        return Ok(program.into());
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    for dir in std::env::split_paths(&path) {
        let file = dir.join(program);
        let runs = file
            .metadata()
            .is_ok_and(|m| !m.is_dir() && m.permissions().mode() & 0o111 != 0);
        if runs && !file.is_absolute() {
            // Go runs nothing that it finds in the current directory.
            return Err(IoError::other("process.start", program, "unknown"));
        }
        if runs {
            return Ok(file);
        }
    }
    Err(IoError::at(At::NotFound, program))
}

#[cfg(not(unix))]
fn launch(_: &FileSystem, _: i64, _: &Start) -> Did<Child> {
    match platform() {
        Some(target) => {
            let operation = "process.start";
            Err(IoError::Unsupported { operation, target })
        }
        None => Err(Halt::unsupported("a program on this operating system").into()),
    }
}

#[cfg(unix)]
fn launch(files: &FileSystem, now: i64, start: &Start) -> Did<Child> {
    let program = &*start.program;
    let mut command = Command::new(look_up(program)?);
    command.arg0(program).args(&start.args);
    if start.new_group {
        command.process_group(0);
    }
    if let Some(dir) = files.working_dir(now, &start.dir) {
        command.current_dir(dir);
    }
    if start.clear_env {
        command.env_clear();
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
    let mut child = command.spawn().map_err(|error| refused(program, &error))?;
    let connected = connect(start, &mut child);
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

type Pipes = (Option<Pipe>, Option<Feed>, [Option<(Flow, Output)>; 2]);

/// The pipes of a program that has started.
fn connect(start: &Start, child: &mut std::process::Child) -> std::io::Result<Pipes> {
    let stdin = child.stdin.take();
    let stdin = stdin.map(|pipe| Pipe::new(start.stream("stdin"), pipe));
    let mut stdin = stdin.transpose()?;
    let feed = start.reader().and_then(|from| {
        let to = stdin.take()?;
        let reading = None;
        Some(Feed { from, to, reading })
    });
    let [out, err] = start.outputs;
    let stdout = child.stdout.take().map(Flow::new).transpose()?;
    let stderr = child.stderr.take().map(Flow::new).transpose()?;
    let flows = [stdout.map(|f| (f, out)), stderr.map(|f| (f, err))];
    Ok((stdin, feed, flows))
}

impl State {
    /// Moves on what the program has written, and answers how it ended when
    /// it has and that is all.
    fn look(&mut self, cx: &mut dyn Context, program: &str) -> Result<Option<Did<[i64; 2]>>, Halt> {
        let going = match &mut self.run {
            Run::Over(did) => return Ok(Some(did.clone())),
            Run::Going(going) => going,
        };
        for (at, slot) in going.flows.iter_mut().enumerate() {
            // One that never stops writing leaves the rest of the program its
            // turn.
            for _ in 0..16 {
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
        let over = match going.child.try_wait() {
            Err(error) => Err(refused(program, &error)),
            Ok(None) => return Ok(None),
            Ok(Some(status)) => {
                let (_, seen) = going.exited.get_or_insert((status, Instant::now()));
                if going.flows.iter().any(Option::is_some) && seen.elapsed() < LINGER {
                    return Ok(None);
                }
                Ok(ending(status))
            }
        };
        self.run = Run::Over(over.clone());
        Ok(Some(over))
    }
}

#[cfg(unix)]
fn ending(status: ExitStatus) -> [i64; 2] {
    match status.signal() {
        Some(signal) => [1, signal.into()],
        None => [0, status.code().unwrap_or(-1).into()],
    }
}

#[cfg(not(unix))]
fn ending(status: ExitStatus) -> [i64; 2] {
    [0, status.code().unwrap_or(-1).into()]
}

impl Child {
    /// Ends it when it goes on, and waits until it is gone.
    fn kill(&self, cx: &mut dyn Context) -> Result<(), Halt> {
        let mut state = locked(&self.state);
        if let Run::Going(going) = &mut state.run {
            // One that is gone cannot be killed.
            let _ = going.child.kill();
            let _ = going.child.wait();
        }
        while state.look(cx, &self.program)?.is_none() {
            thread::sleep(Duration::from_millis(1));
        }
        Ok(())
    }

    fn signal(&self, name: &str, group: bool) -> Did<()> {
        let operation = match group {
            true => "process.signal_group",
            false => "process.signal",
        };
        if group && !self.group {
            let target = "a child not started with new_group";
            return Err(IoError::Unsupported { operation, target });
        }
        // It is not waited for in the middle of this, so its number stays its
        // own.
        let state = locked(&self.state);
        let goes_on = matches!(&state.run, Run::Going(going) if going.exited.is_none());
        match self.real.filter(|_| group || goes_on) {
            Some(id) => send(id, name, group)?
                .map_err(|error| IoError::of(operation, &self.program, &error)),
            None => Err(IoError::other(operation, &self.program, "ESRCH")),
        }
    }
}

type Sent = Result<std::io::Result<()>, Halt>;

/// Sends a signal to a program, or to the group it leads.
#[cfg(unix)]
fn send(id: u32, name: &str, group: bool) -> Sent {
    use rustix::process::{kill_process, kill_process_group, Pid, Signal};
    let signal = match name {
        "SIGTERM" => Signal::TERM,
        "SIGINT" => Signal::INT,
        "SIGHUP" => Signal::HUP,
        "SIGKILL" => Signal::KILL,
        "SIGUSR1" => Signal::USR1,
        "SIGUSR2" => Signal::USR2,
        "SIGSTOP" => Signal::STOP,
        "SIGCONT" => Signal::CONT,
        "SIGQUIT" => Signal::QUIT,
        _ => return Err(Halt::malformed(format!("the signal {name}"))),
    };
    let id = i32::try_from(id).ok().and_then(Pid::from_raw);
    // The first process is no child, and its number names every group.
    let id = id.filter(|id| !id.is_init());
    let id = id.ok_or_else(|| Halt::malformed("the number of a program"))?;
    let sent = match group {
        true => kill_process_group(id, signal),
        false => kill_process(id, signal),
    };
    Ok(sent.map_err(Into::into))
}

#[cfg(not(unix))]
fn send(_: u32, _: &str, _: bool) -> Sent {
    Err(Halt::unsupported("a signal on this operating system"))
}

/// `Child.wait` in progress.
struct Waiting {
    child: Shared<Child>,
    /// The end of what the caller writes to it, which comes first.
    closing: Option<Writing>,
    feed: Option<Feed>,
}

impl Waiting {
    fn new(child: Shared<Child>) -> Result<Waiting, Halt> {
        let closing = match &child.stdin {
            Some(stdin) => Writing::start(stdin.clone(), Vec::new(), Then::Close)?.ok(),
            None => None,
        };
        let feed = match &mut locked(&child.state).run {
            Run::Going(going) => going.feed.take(),
            Run::Over(_) => None,
        };
        Ok(Waiting {
            child,
            closing,
            feed,
        })
    }
}

impl Operation for Waiting {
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
            if let Some(did) = locked(&self.child.state).look(cx, &self.child.program)? {
                self.feed = None;
                return settle(did.map(|status| status.to_vec())).map(Turn::Done);
            }
            let fed = match &mut self.feed {
                Some(feed) => feed.step(cx, answer.take())?,
                None => Turn::Done(Fed::Full),
            };
            match fed {
                Turn::Wait(wants) => return Ok(Turn::Wait(wants)),
                Turn::Done(Fed::Full) => return Ok(Turn::Wait(later())),
                Turn::Done(Fed::More) => {}
                Turn::Done(Fed::End) => self.feed = None,
            }
        }
    }
}

/// A wait that is given up, as a canceled task's is, kills the program.
impl Drop for Waiting {
    fn drop(&mut self) {
        if let Run::Going(going) = &mut locked(&self.child.state).run {
            let _ = going.child.kill();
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
    let input = match start.reader().map(ReadOp::all).transpose()? {
        Some(Err(error)) => return reply(Err::<(), _>(error)),
        Some(Ok(input)) => Some(input),
        None => None,
    };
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
        "process/host.wait" => |cx, a| begin(cx, Waiting::new(argument(a, 0)?)?),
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

#[cfg(all(test, unix))]
mod tests {
    use std::slice::from_ref;

    use nomi_rt::Map;

    use super::*;
    use crate::testing::{shown, Caller};

    /// The arguments of `start` for a script of the shell.
    fn shell(script: &str, stdin: i64, input: &[u8], output: i64) -> Vec<Value> {
        vec![
            "sh".answer(),
            vec!["-c", script].answer(),
            Value::Map(Map::default()),
            false.answer(),
            "".answer(),
            stdin.answer(),
            Reader::held("<bytes>", input).answer(),
            output.answer(),
            output.answer(),
            false.answer(),
        ]
    }

    fn bytes(octets: &[u8]) -> Value {
        Bytes::from(octets).answer()
    }

    fn holds(value: &Value, octets: &[u8]) -> bool {
        matches!(value, Value::Bytes(held) if held[..] == *octets)
    }

    #[test]
    fn what_a_program_reads_and_writes_is_longer_than_a_pipe() {
        let long = vec![b'x'; 1 << 20];
        let mut caller = Caller::default();
        let start = shell("cat; echo no >&2; exit 3", 2, &long, 2);
        let child = caller.must("process/host.start", &start);
        let ended = caller.must("process/host.wait", from_ref(&child));
        assert_eq!(shown(&ended), "[0, 3]");
        let captured = caller.call("process/host.captured", &[child.clone(), 1i64.answer()]);
        assert!(holds(&captured, &long));
        let captured = caller.call("process/host.captured", &[child, 2i64.answer()]);
        assert!(holds(&captured, b"no\n"));
    }

    #[test]
    fn what_a_program_wrote_ends_and_stays_at_its_end() {
        let mut caller = Caller::default();
        let start = shell("printf 'one\\ntwo'", 0, b"", 3);
        let child = caller.must("process/host.start", &start);
        let stdout = [caller.call("process/host.child_stdout", from_ref(&child))];
        for all in ["one\ntwo", "", ""] {
            let read = caller.must("io.Reader.read_all", &stdout);
            assert!(holds(&read, all.as_bytes()), "{read:?}");
        }
        caller.must("process/host.wait", &[child]);
        let line = caller.must("io.Reader.read_line", &stdout);
        assert_eq!(shown(&line), shown(&None::<&str>.answer()));
    }

    /// A read of a program's output leaves the caller to write its input.
    #[test]
    fn a_read_that_waits_holds_up_no_write() {
        let mut caller = Caller::default();
        let child = caller.must("process/host.start", &shell("cat", 3, b"", 3));
        let stdin = caller.call("process/host.child_stdin", from_ref(&child));
        let stdout = caller.call("process/host.child_stdout", from_ref(&child));
        let read = caller.begin("io.Reader.read_all", &[stdout]);
        assert!(matches!(read, Reply::Ask(_)));
        caller.must("io.Writer.write", &[stdin.clone(), bytes(b"one")]);
        caller.must("io.Writer.close", &[stdin]);
        let read = caller.finish(read);
        assert!(matches!(answered(&read), Ok(Ok(octets)) if holds(octets, b"one")));
        let ended = caller.must("process/host.wait", &[child]);
        assert_eq!(shown(&ended), "[0, 0]");
    }

    #[test]
    fn a_program_that_is_killed_says_so() {
        let mut caller = Caller::default();
        let child = caller.must("process/host.start", &shell("sleep 30", 0, b"", 0));
        let signal = |name: &str| [child.clone(), name.answer(), false.answer()];
        caller.must("process/host.signal", &signal("SIGKILL"));
        let ended = caller.must("process/host.wait", from_ref(&child));
        assert_eq!(shown(&ended), "[1, 9]");
        let late = caller.call("process/host.signal", &signal("SIGTERM"));
        let late = shown(&late);
        assert!(late.contains("ESRCH"), "{late}");
    }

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
        let late = caller.call("process/host.signal", &group("SIGTERM"));
        assert!(shown(&late).starts_with("Err("), "{}", shown(&late));
    }

    #[test]
    fn a_program_has_the_environment_and_the_directory_it_is_given() {
        let mut caller = Caller::default();
        let mut start = shell("echo $NAME $HOME; pwd", 0, b"", 1);
        let env = crate::json::put(Map::default(), "NAME".answer(), "é".answer());
        start[2] = Value::Map(env.unwrap_or_default());
        start[3] = true.answer();
        start[4] = "/".answer();
        let child = caller.must("process/host.start", &start);
        caller.must("process/host.wait", &[child]);
        assert_eq!(caller.printed, "é\n/\n".as_bytes());
    }

    #[test]
    fn a_program_that_is_not_there_is_not_found() {
        let mut caller = Caller::default();
        for name in ["no-program-has-this-name", "./no/such/file"] {
            let mut start = shell("", 0, b"", 0);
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
