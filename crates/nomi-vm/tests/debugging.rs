//! Runs scripts of a debugger's actions over programs, and compares what a
//! client sees: where the program stops and why, the stack, and the names of
//! each frame with their values. The client is another process than the
//! program's, and speaks the debugger's protocol to `nomi-engine debug`.
//!
//! `cases/scripts.txt` has each program (`source`), its script and what a
//! client is to see (`seen`), in the form of nomi-syntax's `tests/sources`.
//! `NOMI_CASES_WRITE=1` writes what it sees there.
//!
//! Only on Unix, where `nomi-engine debug` has descriptors to speak over.
//! nomi-dap's conversations hold the debugger on every system.

#![cfg(unix)]

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::{BufRead, BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use nomi_check::arena::FileId;
use nomi_compile::{Refused, Setting};
use nomi_vm::Json;

#[allow(dead_code)]
#[path = "../../nomi-text/tests/json/mod.rs"]
mod json;
#[allow(dead_code)]
#[path = "../../nomi-syntax/tests/sources/mod.rs"]
mod sources;
use sources::Answer;

/// Every script's standard input.
const INPUT: &str = "alpha\nbeta\n";

/// Requires a client to see the same of each committed script.
#[test]
fn scripts() {
    let mut scripts = sources::cases("scripts.txt");
    let own = Own::new();
    let mut different = Vec::new();
    for script in &mut scripts {
        let name = script.name.clone();
        let image = own.0.join(format!("{name}.image"));
        let source = std::str::from_utf8(&script.source).unwrap();
        std::fs::write(&image, compiled(&name, source)).unwrap();
        let [actions, want] = ["script", "seen"].map(|of| match &script.answers[of] {
            Answer::Text(text) => String::from_utf8(text.clone()).unwrap(),
            Answer::Digest(_) => unreachable!("a whole text"),
        });
        let seen = run(&image, &actions, &name, &own);
        different.extend(first_difference(&name, &want, &seen));
        let seen = Answer::Text(seen.into_bytes());
        script.answers.insert("seen".to_string(), seen);
    }
    if json::is_writing() {
        let file = sources::written(&scripts, &["script", "seen"]);
        std::fs::write(json::committed("scripts.txt"), file).unwrap();
        return;
    }
    println!("{} scripts, {} different", scripts.len(), different.len());
    assert!(different.is_empty(), "{}", different.join("\n"));
}

/// The image of the program `text`, whose one file is `dbg.nomi`.
fn compiled(name: &str, text: &str) -> Vec<u8> {
    let mut sources = nomi_compile::std::shared().clone();
    let main = sources.add("", "dbg", text).expect("it parses");
    sources.entry = Some(main);
    let names: BTreeMap<FileId, String> = BTreeMap::from([(main, "dbg.nomi".to_string())]);
    let setting = Setting {
        names: &names,
        paths: &names,
        root: "",
        manifest: None,
    };
    let made = nomi_compile::compile(&sources, setting).unwrap_or_else(|why| match why {
        Refused::Checker(all) => panic!("{name}: {}", nomi_compile::lines(&all)),
        Refused::Builder(gap) => panic!("{name}: {}", gap.0),
    });
    made.bytes().unwrap()
}

/// A directory of this process's, which goes with it.
struct Own(PathBuf);

impl Own {
    fn new() -> Own {
        let own = std::env::temp_dir().join(format!("nomi-debugging-{}", std::process::id()));
        std::fs::create_dir_all(&own).unwrap();
        Own(own)
    }
}

impl Drop for Own {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The first line that differs.
fn first_difference(name: &str, want: &str, seen: &str) -> Option<String> {
    let (mut want, mut seen) = (want.lines(), seen.lines());
    let mut number = 0;
    loop {
        number += 1;
        match (want.next(), seen.next()) {
            (None, None) => return None,
            (want, seen) if want != seen => {
                let [want, seen] = [want, seen].map(|x| x.unwrap_or("nothing"));
                return Some(format!("{name}:{number}\n  want: {want}\n  got:  {seen}"));
            }
            _ => {}
        }
    }
}

struct Script {
    engine: Child,
    requests: Option<ChildStdin>,
    events: BufReader<ChildStdout>,
    /// Where the program's standard output goes.
    output: PathBuf,
    /// How many bytes of it were announced.
    wrote: usize,
    asked: i32,
    tests: bool,
    seen: String,
    thread: i32,
}

fn run(image: &Path, script: &str, name: &str, own: &Own) -> String {
    let mut actions = script.lines();
    let tests = actions.next() == Some("test");
    let [input, output] = ["input", "output"].map(|kind| own.0.join(format!("{name}.{kind}")));
    std::fs::write(&input, INPUT).unwrap();
    // A shell gives the engine the two descriptors that a debugger is on.
    let mut engine = Command::new("sh")
        .args(["-c", r#"exec "$0" debug "$1" 3<&0 4>&1 <"$2" >"$3""#])
        .arg(env!("CARGO_BIN_EXE_nomi-engine"))
        .arg(image)
        .args([&input, &output])
        // The seed that the committed answers are of.
        .env("NOMI_HASH_SEED", "nomi-test")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut script = Script {
        requests: engine.stdin.take(),
        events: BufReader::new(engine.stdout.take().unwrap()),
        engine,
        output,
        wrote: 0,
        asked: 0,
        tests,
        seen: String::new(),
        thread: 0,
    };
    actions.for_each(|line| script.take(line));
    // The engine ends once nothing can ask it for more.
    script.requests = None;
    script.engine.wait().unwrap();
    script.seen
}

/// A request's members beside its name.
type With<'a> = Vec<(&'a str, Json)>;

impl Script {
    /// Does one action.
    fn take(&mut self, line: &str) {
        let (action, rest) = line.split_once(' ').unwrap_or((line, ""));
        writeln!(self.seen, "> {line}").unwrap();
        match action {
            "break" => {
                let lines = rest.split(' ').flat_map(str::parse::<i32>);
                for line in self.breakpoints(lines.collect()) {
                    let at = line.int().unwrap_or(0);
                    writeln!(self.seen, "breakpoint: {} {at}", line != Json::Null).unwrap();
                }
            }
            "functions" => {
                for named in self.functions(rest.split('|').collect()) {
                    let functions = names(&named, "functions");
                    let pos = shown(&named, "pos");
                    let similar = names(&named, "similar");
                    writeln!(
                        self.seen,
                        "function: {functions} at {pos}, similar {similar}"
                    )
                    .unwrap();
                }
            }
            "stops" => self.exceptions(|what| rest.split(' ').any(|kind| kind == what)),
            "skip" => {
                self.ask("skip", vec![("library", true.into())]).unwrap();
            }
            "go" => {
                let tests = Json::object([("label", "".into())]);
                let with = self.tests.then_some(("tests", tests));
                self.ask("start", with.into_iter().collect()).unwrap();
                self.next();
            }
            "continue" => self.go_on(vec![("how", "continue".into())]),
            "in" | "over" | "out" => {
                let thread = self.thread.into();
                self.go_on(vec![("how", action.into()), ("thread", thread)]);
            }
            "finish" => {
                self.breakpoints(Vec::new());
                self.functions(Vec::new());
                self.exceptions(|_| false);
                self.go_on(vec![("how", "continue".into())]);
            }
            "back" | "reverse" => {
                let thread = self.thread.into();
                match self.ask(action, vec![("thread", thread)]) {
                    Ok(_) => self.next(),
                    Err(why) => writeln!(self.seen, "refused: {why}").unwrap(),
                }
            }
            "restart" => {
                let frame = self.frame(rest);
                match self.ask("restart", vec![("frame", frame)]) {
                    Ok(restarted) => {
                        writeln!(self.seen, "restarted: {}", text(&restarted, "name")).unwrap();
                        self.next();
                    }
                    Err(why) => writeln!(self.seen, "refused: {why}").unwrap(),
                }
            }
            "targets" => {
                for target in self.of_frame("targets", "0", "targets") {
                    let (label, at) = (text(&target, "label"), shown(&target, "pos"));
                    writeln!(self.seen, "target: {label} at {at}").unwrap();
                }
            }
            "into" => {
                let targets = self.of_frame("targets", "0", "targets");
                let target = targets[rest.parse::<usize>().unwrap()].get("id").cloned();
                self.go_on(vec![("how", "into".into()), ("target", target.unwrap())]);
            }
            "pipeline" => {
                for stage in self.of_frame("pipeline", rest, "variables") {
                    self.variable(&stage);
                }
            }
            "captured" => {
                for captured in self.of_frame("captured", rest, "captured") {
                    let [label, output, errors, transcript] =
                        ["label", "output", "errors", "transcript"].map(|n| text(&captured, n));
                    writeln!(
                        self.seen,
                        "captured: {label} at {}: {output:?} {errors:?} {transcript:?}",
                        shown(&captured, "site"),
                    )
                    .unwrap();
                    let replay = captured.get("replay").unwrap();
                    if *replay != Json::Null {
                        let [read, unread] = ["read", "unread"].map(|name| names(replay, name));
                        let diverged = replay.get("diverged").and_then(Json::str);
                        let diverged = diverged.unwrap_or_default();
                        writeln!(self.seen, "  read {read}, to come {unread}, {diverged}").unwrap();
                    }
                }
            }
            "threads" => {
                let threads = self.ask("threads", Vec::new()).unwrap();
                for thread in list(&threads, "threads") {
                    writeln!(self.seen, "thread: {}", text(&thread, "name")).unwrap();
                }
            }
            _ => panic!("no action {line:?}"),
        }
    }

    fn message(&mut self) -> Json {
        let mut line = String::new();
        self.events.read_line(&mut line).unwrap();
        Json::parse(&line).unwrap_or_else(|why| panic!("{why}: {line:?}\n{}", self.seen))
    }

    /// Asks, and answers with what the engine did. Nothing that is asked while
    /// the program is stopped has an event before its answer.
    fn ask(&mut self, what: &str, with: With<'_>) -> Result<Json, String> {
        self.asked += 1;
        let request = [("id", self.asked.into()), ("do", what.into())];
        let members = request.into_iter().chain(with);
        let members = members.map(|(name, value)| (name.to_owned(), value));
        let request = Json::Object(members.collect());
        writeln!(self.requests.as_ref().unwrap(), "{request}").unwrap();
        let answer = self.message();
        assert_eq!(answer.get("id").and_then(Json::int), Some(self.asked));
        match answer.get("error") {
            Some(why) => Err(why.str().unwrap().to_owned()),
            None => Ok(answer.get("ok").unwrap().clone()),
        }
    }

    fn breakpoints(&mut self, lines: Vec<i32>) -> Vec<Json> {
        let lines = lines.into_iter();
        let at = lines.map(|line| Json::object([("line", line.into())]));
        let with = vec![("file", "dbg.nomi".into()), ("at", at.collect())];
        list(&self.ask("breakpoints", with).unwrap(), "lines")
    }

    fn functions(&mut self, names: Vec<&str>) -> Vec<Json> {
        let names = names.into_iter();
        let at = names.map(|name| Json::object([("name", name.into())]));
        let named = self.ask("functions", vec![("at", at.collect())]);
        list(&named.unwrap(), "functions")
    }

    fn exceptions(&mut self, on: impl Fn(&str) -> bool) {
        let with = vec![
            ("faults", on("faults").into()),
            ("assertions", on("assertions").into()),
            ("main_errors", on("main").into()),
            ("task_failures", on("tasks").into()),
        ];
        self.ask("exceptions", with).unwrap();
    }

    fn stack(&mut self) -> Vec<Json> {
        let thread = self.thread.into();
        let stack = self.ask("stack", vec![("thread", thread)]);
        list(&stack.unwrap(), "frames")
    }

    /// A frame of the thread that stopped last.
    fn frame(&mut self, at: &str) -> Json {
        let frame = &self.stack()[at.parse::<usize>().unwrap()];
        frame.get("id").unwrap().clone()
    }

    fn of_frame(&mut self, what: &str, frame: &str, answers: &str) -> Vec<Json> {
        let frame = self.frame(frame);
        let answer = self.ask(what, vec![("frame", frame)]);
        list(&answer.unwrap(), answers)
    }

    fn go_on(&mut self, with: With<'_>) {
        self.ask("resume", with).unwrap();
        self.next();
    }

    /// Takes the events to the next stop, or the end, and writes it.
    fn next(&mut self) {
        let ended = loop {
            let event = self.message();
            match text(&event, "event") {
                "stopped" => return self.show(&event),
                "ended" => break event,
                "wrote" if text(&event, "to") == "stdout" => {
                    let bytes = event.get("bytes").and_then(Json::int).unwrap();
                    self.wrote += usize::try_from(bytes).unwrap();
                }
                "wrote" | "reads" => {}
                _ => panic!("{event}"),
            }
        };
        let failed = ended.get("status").and_then(Json::int) != Some(0);
        assert_eq!(ended.get("error"), Some(&Json::Null));
        writeln!(self.seen, "ended: failed {failed}").unwrap();
        self.engine.wait().unwrap();
        let output = std::fs::read_to_string(&self.output).unwrap();
        assert_eq!(output.len(), self.wrote, "bytes that no event announced");
        if !self.tests {
            self.seen.push_str(&output);
        }
    }

    fn show(&mut self, stop: &Json) {
        self.thread = stop.get("thread").and_then(Json::int).unwrap();
        let functions = list(stop, "functions").into_iter();
        let functions: Vec<String> = functions.map(|at| at.to_string()).collect();
        writeln!(
            self.seen,
            "stopped: {} at {}, line {}, functions [{}]",
            text(stop, "reason"),
            shown(stop, "pos"),
            stop.get("at_line").unwrap(),
            functions.join(" ")
        )
        .unwrap();
        let why = text(stop, "text");
        if !why.is_empty() {
            writeln!(self.seen, "text: {why}").unwrap();
        }
        for frame in self.stack() {
            let is = |what| frame.get(what).and_then(Json::bool).unwrap();
            let kind = match (is("native"), is("replaced")) {
                (true, _) => " native",
                (_, true) => " tail",
                _ => "",
            };
            let (name, at) = (text(&frame, "name"), shown(&frame, "pos"));
            writeln!(self.seen, "frame: {name} {at}{kind}").unwrap();
            let id = frame.get("id").unwrap().clone();
            let variables = self.ask("variables", vec![("frame", id)]).unwrap();
            for v in list(&variables, "variables") {
                self.variable(&v);
            }
        }
    }

    fn variable(&mut self, v: &Json) {
        let value = v.get("value").unwrap();
        let own = v.get("text").and_then(Json::str);
        writeln!(
            self.seen,
            "  {}: {} = ({}) {}, bound at {}",
            text(v, "name"),
            text(v, "type"),
            text(value, "type"),
            own.unwrap_or_else(|| text(value, "text")),
            shown(v, "bound")
        )
        .unwrap();
        self.parts(value, 2);
    }

    /// Writes the first parts of a value, and theirs.
    fn parts(&mut self, value: &Json, depth: usize) {
        let named = value.get("ref").unwrap().clone();
        if named == Json::Null {
            return;
        }
        let with = vec![("ref", named), ("from", 0.into()), ("count", 4.into())];
        let parts = self.ask("children", with).unwrap();
        for part in list(&parts, "children") {
            let value = part.get("value").unwrap();
            writeln!(
                self.seen,
                "{}{} = ({}) {}, {} parts",
                "  ".repeat(depth),
                text(&part, "name"),
                text(value, "type"),
                text(value, "text"),
                value.get("parts").unwrap()
            )
            .unwrap();
            if depth < 5 {
                self.parts(value, depth + 1);
            }
        }
    }
}

fn text<'a>(of: &'a Json, name: &str) -> &'a str {
    of.get(name).and_then(Json::str).unwrap()
}

fn list(of: &Json, name: &str) -> Vec<Json> {
    of.get(name).and_then(Json::items).unwrap().to_vec()
}

/// Names in brackets, each in quotes.
fn names(of: &Json, name: &str) -> String {
    let names = list(of, name).into_iter();
    let quoted: Vec<String> = names
        .map(|name| format!("{:?}", name.str().unwrap()))
        .collect();
    format!("[{}]", quoted.join(" "))
}

fn shown(of: &Json, name: &str) -> String {
    let pos = of.get(name).unwrap();
    if *pos == Json::Null {
        return "none".to_owned();
    }
    let file = text(pos, "file").rsplit('/').next().unwrap();
    let [line, col] = ["line", "col"].map(|n| pos.get(n).and_then(Json::int).unwrap());
    format!("{file}:{line}:{col}")
}
