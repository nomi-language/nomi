//! Holds each conversation that the tests of the Go adapter have with it
//! (`internal/dap/export_test.go` writes them) with `nomi-dap`, and requires
//! the same answers and events. `differs.txt` lists each step that comes out
//! otherwise, with what this adapter says there, under a `#` line that says
//! why. `NOMI_DAP_BOTH=1` prints what both say.
//!
//! `NOMI_DAP_CONVERSATIONS` names the directory that the Go tests wrote, in
//! this checkout: the paths in it are the checkout's.

use std::collections::{HashMap, VecDeque};
use std::fmt::Write as _;
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use nomi_lsp::rpc;
use serde_json::{json, Value};

const BINARY: &str = env!("CARGO_BIN_EXE_nomi-dap");

/// How long the adapter has for each message.
const WAITS: Duration = Duration::from_secs(20);

/// How much the list has of what this adapter says at a step.
const LONGEST: usize = 160;

/// The conversation whose program reads the clock and draws numbers. Its
/// values are other ones each time, and what is held is which are the same.
const CHANCE: &str = "TestTravel_TheClockAndRandomnessReplayExactly-1";

#[test]
fn conversations() {
    let Some(root) = std::env::var_os("NOMI_DAP_CONVERSATIONS").map(PathBuf::from) else {
        println!("skipped: NOMI_DAP_CONVERSATIONS names no directory of conversations");
        return;
    };
    let entries = std::fs::read_dir(&root).unwrap();
    let mut files: Vec<PathBuf> = entries.map(|x| x.unwrap().path()).collect();
    files.sort();
    assert!(!files.is_empty(), "no conversation in {}", root.display());

    let next = AtomicUsize::new(0);
    let found = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                while let Some(file) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let (steps, differ) = hold(file);
                    found.lock().unwrap().push((steps, differ));
                }
            });
        }
    });
    let found = found.into_inner().unwrap();
    let steps: usize = found.iter().map(|x| x.0).sum();
    let other = found.iter().filter(|x| !x.1.is_empty()).count();
    let mut differ: Vec<String> = found.into_iter().flat_map(|x| x.1).collect();
    differ.sort();
    println!(
        "{} conversations, {steps} steps: {} the same, {other} different in {} steps",
        files.len(),
        files.len() - other,
        differ.len()
    );
    let listed = include_str!("differs.txt").lines();
    let listed: Vec<&str> = listed
        .filter(|x| !x.is_empty() && !x.starts_with('#'))
        .collect();
    let new = differ.iter().filter(|x| !listed.contains(&&***x));
    let new: Vec<_> = new.collect();
    let gone = listed.iter().filter(|x| !differ.iter().any(|d| d == *x));
    let gone: Vec<_> = gone.collect();
    assert!(
        new.is_empty() && gone.is_empty(),
        "not listed:\n{}\nlisted, and does not differ:\n{}",
        lines(&new),
        lines(&gone)
    );
}

fn checkout() -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    dir.canonicalize().unwrap()
}

fn lines(of: &[impl std::fmt::Display]) -> String {
    of.iter().fold(String::new(), |mut out, x| {
        writeln!(out, "{x}").unwrap();
        out
    })
}

/// Holds the conversation in `file`, and answers how many steps it has and a
/// line for each that differs.
fn hold(file: &Path) -> (usize, Vec<String>) {
    let name = file.file_stem().unwrap().to_str().unwrap().to_string();
    let text = std::fs::read_to_string(file).unwrap();
    let steps: Vec<Value> = text
        .lines()
        .map(|x| serde_json::from_str(x).unwrap())
        .collect();
    let mut adapter = Adapter::start();
    let mut names = (Names::default(), Names::default());
    let mut differ = Vec::new();
    for (at, step) in steps.iter().enumerate() {
        let (mut want, seen) = adapter.take(step);
        let mut seen = match seen {
            Ok(seen) => seen,
            Err(why) => {
                differ.push(format!("{name} step {}: {why}", at + 1));
                break;
            }
        };
        if name == CHANCE {
            names.0.name(&mut want);
            names.1.name(&mut seen);
        }
        let (want, seen) = (told(want), told(seen));
        if want == seen {
            continue;
        }
        if std::env::var_os("NOMI_DAP_BOTH").is_some() {
            eprintln!(
                "{name} step {}:\n  Go   {}\n  Rust {}",
                at + 1,
                json!(want),
                json!(seen)
            );
        }
        let first = (0..).find(|&n| want.get(n) != seen.get(n)).unwrap();
        let what = seen.get(first).map_or("nothing".to_string(), |x| {
            let message = x["message"].as_str().map(str::to_string);
            message.unwrap_or_else(|| x.to_string())
        });
        let checkout = format!("{}/", checkout().display());
        let mut what = what.replace(&checkout, "");
        if let Some((end, _)) = what.char_indices().nth(LONGEST) {
            what.truncate(end);
            what += "…";
        }
        differ.push(format!("{name} step {}: {what}", at + 1));
    }
    adapter.end();
    (steps.len(), differ)
}

/// Gives each value of a variable and each output a name, the same one to the same value.
#[derive(Default)]
struct Names(HashMap<String, usize>);

impl Names {
    fn name(&mut self, messages: &mut [Value]) {
        for message in messages {
            let Some(body) = message["body"].as_object_mut() else {
                continue;
            };
            let mut values = Vec::new();
            for (name, of) in body {
                match (&**name, of) {
                    ("output", of) => values.push(of),
                    ("variables", Value::Array(variables)) => {
                        values.extend(variables.iter_mut().map(|x| &mut x["value"]));
                    }
                    _ => {}
                }
            }
            for value in values {
                let count = self.0.len();
                let text = value.as_str().unwrap().trim().to_string();
                let named = *self.0.entry(text).or_insert(count);
                *value = format!("value {named}").into();
            }
        }
    }
}

/// What messages say, without their numbers and with the same name for each
/// terminal. What a program writes to one stream in several pieces that follow
/// each other is one piece, since the engines do not divide it alike.
fn told(messages: Vec<Value>) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    for mut message in messages {
        let of = message.as_object_mut().unwrap();
        of.remove("seq");
        of.remove("request_seq");
        if message["command"] == "runInTerminal" {
            let args = message["arguments"]["args"].as_array_mut().unwrap();
            assert!(args[2].as_str().unwrap().contains("nomi-dap-"));
            args[0] = "nomi".into();
            args[2] = "the socket".into();
        }
        let stream = |x: &Value| {
            let category = x["body"]["category"].as_str()?;
            let is_program = x["event"] == "output" && category.starts_with("std");
            is_program.then(|| category.to_string())
        };
        match out.last_mut() {
            Some(last) if stream(last).is_some() && stream(last) == stream(&message) => {
                let more = message["body"]["output"].as_str().unwrap();
                let text = last["body"]["output"].as_str().unwrap().to_string() + more;
                last["body"]["output"] = text.into();
            }
            _ => out.push(message),
        }
    }
    out
}

struct Adapter {
    process: Child,
    to: Option<ChildStdin>,
    came: Receiver<Value>,
    /// Those that came before the response that was waited for.
    held: VecDeque<Value>,
    seq: i64,
    terminal: Option<Terminal>,
}

/// What runs in the terminal that the adapter asked for.
struct Terminal {
    process: Child,
    types: Option<ChildStdin>,
    shows: Arc<Mutex<Vec<u8>>>,
    reader: std::thread::JoinHandle<()>,
}

type Seen = Result<Vec<Value>, String>;

impl Adapter {
    /// Starts one where the Go tests run, which a message's paths are from.
    fn start() -> Adapter {
        let mut process = Command::new(BINARY)
            .current_dir(checkout().join("internal/dap"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut from = BufReader::new(process.stdout.take().unwrap());
        let (sends, came) = channel();
        std::thread::spawn(move || {
            while let Ok(rpc::Read::Message(message)) = rpc::read(&mut from) {
                if sends.send(message).is_err() {
                    return;
                }
            }
        });
        Adapter {
            to: process.stdin.take(),
            process,
            came,
            held: VecDeque::new(),
            seq: 0,
            terminal: None,
        }
    }

    fn write(&mut self, message: &Value) {
        // One that has gone answers nothing, which is what is told.
        _ = rpc::write(self.to.as_mut().unwrap(), message);
    }

    fn next(&mut self, what: &str) -> Result<Value, String> {
        let message = self.came.recv_timeout(WAITS);
        let message = message.map_err(|_| format!("no {what}"))?;
        if message["command"] == "runInTerminal" {
            self.opens(&message);
        }
        Ok(message)
    }

    fn opens(&mut self, asked: &Value) {
        let args = asked["arguments"]["args"].as_array().unwrap();
        let args: Vec<&str> = args.iter().map(|x| x.as_str().unwrap()).collect();
        let mut process = Command::new(args[0])
            .args(&args[1..])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let shows = Arc::new(Mutex::new(Vec::new()));
        let mut from = process.stdout.take().unwrap();
        let shown = shows.clone();
        let reader = std::thread::spawn(move || {
            let mut chunk = [0; 4096];
            while let Ok(count @ 1..) = from.read(&mut chunk) {
                shown.lock().unwrap().extend_from_slice(&chunk[..count]);
            }
        });
        self.terminal = Some(Terminal {
            types: process.stdin.take(),
            process,
            shows,
            reader,
        });
        self.write(&json!({
            "type": "response",
            "request_seq": asked["seq"],
            "command": "runInTerminal",
            "success": true,
            "body": {},
        }));
    }

    /// Takes a step, and answers what the Go adapter said and what this one
    /// does.
    fn take(&mut self, step: &Value) -> (Vec<Value>, Seen) {
        if let Some(command) = step["request"].as_str() {
            let want = vec![step["response"].clone()];
            return (want, self.request(command, &step["arguments"]));
        }
        if let Some(event) = step["wait"].as_str() {
            let want = step["seen"].as_array().unwrap().clone();
            return (want, self.wait(event));
        }
        if let Some(text) = step["terminal"].as_str() {
            let shown = |text: &str| vec![json!({"terminal": text})];
            return (shown(text), self.terminal_ends().map(|x| shown(&x)));
        }
        let Some(terminal) = &mut self.terminal else {
            return (Vec::new(), Err("no terminal was asked for".to_string()));
        };
        if let Some(text) = step["shows"].as_str() {
            let by = Instant::now() + WAITS;
            let shows = || String::from_utf8_lossy(&terminal.shows.lock().unwrap()).contains(text);
            while !shows() {
                if Instant::now() > by {
                    return (
                        Vec::new(),
                        Err(format!("the terminal does not show {text}")),
                    );
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            // The program goes on to read.
            std::thread::sleep(Duration::from_millis(300));
        } else if let Some(text) = step["type"].as_str() {
            let types = terminal.types.as_mut().unwrap();
            types.write_all(text.as_bytes()).unwrap();
        } else {
            terminal.types = None;
        }
        (Vec::new(), Ok(Vec::new()))
    }

    fn request(&mut self, command: &str, arguments: &Value) -> Seen {
        self.seq += 1;
        let seq = self.seq;
        let mut request = json!({"seq": seq, "type": "request", "command": command});
        if !arguments.is_null() {
            request["arguments"] = arguments.clone();
        }
        self.write(&request);
        loop {
            let message = self.next("response")?;
            if message["type"] == "response" && message["request_seq"] == seq {
                return Ok(vec![message]);
            }
            self.held.push_back(message);
        }
    }

    fn wait(&mut self, event: &str) -> Seen {
        let mut seen = Vec::new();
        loop {
            let message = match self.held.pop_front() {
                Some(message) => message,
                None => self.next(&format!("event {event}"))?,
            };
            let is_it = message["event"] == event;
            seen.push(message);
            if is_it {
                return Ok(seen);
            }
        }
    }

    fn terminal_ends(&mut self) -> Result<String, String> {
        let Some(mut terminal) = self.terminal.take() else {
            return Err("no terminal was asked for".to_string());
        };
        if !ends(&mut terminal.process) {
            _ = terminal.process.kill();
            return Err("the terminal does not end".to_string());
        }
        terminal.reader.join().unwrap();
        let shown = terminal.shows.lock().unwrap();
        Ok(String::from_utf8_lossy(&shown).into_owned())
    }

    /// The adapter ends with the conversation, and so does its terminal.
    fn end(mut self) {
        self.to = None;
        let terminal = self.terminal.take().map(|x| x.process);
        for mut process in terminal.into_iter().chain([self.process]) {
            if !ends(&mut process) {
                _ = process.kill();
                panic!("a process does not end with its conversation");
            }
        }
    }
}

fn ends(process: &mut Child) -> bool {
    let by = Instant::now() + WAITS;
    while Instant::now() < by {
        if process.try_wait().unwrap().is_some() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    false
}
