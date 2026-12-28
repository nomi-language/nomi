//! Runs the scripts that `TestDebug_Export` (internal/vm) ran on the Go
//! engine's debugger, over the same images, and compares what a client sees:
//! where the program stops and why, the stack, and the names of each frame
//! with their values.
//!
//! `NOMI_DEBUG_SCRIPTS` names the directory that test wrote.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use nomi_vm::{
    Clock, DebugSession, Debugged, Debuggee, Debugger, Exceptions, FrameId, Host, Inspected,
    Outcome, Position, Program, Pumped, Resume, Stop, Variable,
};

/// More steps than any script's program takes.
const STEPS: u64 = 50_000_000;

/// Every script's standard input (`exportedInput` in internal/vm).
const INPUT: &str = "alpha\nbeta\n";

/// The lines the two engines write differently, the Go engine's first. Each
/// must be met.
fn listed() -> Vec<(String, String)> {
    let mut all = Vec::new();
    // The Go engine has no name for the type of a value of its own that is no
    // Nomi value.
    for (line, ty) in [
        (
            "  scope: ConcurrentScope = (@) ConcurrentScope, bound at dbg.nomi:10:18",
            "ConcurrentScope",
        ),
        (
            "  t: Task<Int> = (@) <task>, bound at dbg.nomi:11:5",
            "Task",
        ),
        ("    inbox = (@) Inbox, 0 parts", "Inbox"),
        (
            "  held: Reader = (@) Reader, bound at dbg.nomi:18:5",
            "Reader",
        ),
        ("    slot = (@) Slot, 0 parts", "Slot"),
        (
            "  caller: Slot = (@) Slot, bound at actors.nomi:833:26",
            "Slot",
        ),
        (
            "  inbox: Inbox = (@) Inbox, bound at actors.nomi:827:12",
            "Inbox",
        ),
        (
            "  slot: Slot = (@) Slot, bound at actors.nomi:747:30",
            "Slot",
        ),
        (
            "  slot: Slot = (@) Slot, bound at actors.nomi:842:14",
            "Slot",
        ),
        (
            "  slot: Slot = (@) Slot, bound at actors.nomi:864:20",
            "Slot",
        ),
    ] {
        all.push((line.replace('@', "Value"), line.replace('@', ty)));
    }
    // An image has only the functions that the program can reach.
    all.push((
        r#"function: [] at none, similar ["Byte.to_string" "Bytes.to_string" "Card.to_string" "Currency.to_string" "Date.to_string_with"]"#.to_owned(),
        r#"function: [] at none, similar ["Card.to_string"]"#.to_owned(),
    ));
    // A Map of more than 100 entries is not kept past its last use.
    let entries: Vec<String> = (1..=150).map(|n| format!("{n} => {n}")).collect();
    let entries = entries.join(", ");
    for (name, bound) in [("items", "13:8"), ("many", "24:5")] {
        let mut go =
            format!("  {name}: Map<Int, Int> = (Map) {{{entries}}}, bound at dbg.nomi:{bound}");
        for n in 1..=4 {
            write!(go, "\n    {n} = (Int) {n}, 0 parts").unwrap();
        }
        let why = "not kept: it holds a large Map, which its last use changed or passed on";
        let rust = format!("  {name}: Map<Int, Int> = (Unit) {why}, bound at dbg.nomi:{bound}");
        all.push((go, rust));
    }
    all
}

#[test]
fn scripts() {
    let Some(root) = std::env::var_os("NOMI_DEBUG_SCRIPTS").map(PathBuf::from) else {
        println!("skipped: NOMI_DEBUG_SCRIPTS names no directory of debugger scripts");
        return;
    };
    // The scripts come from a Go test binary, which fixes this seed.
    if std::env::var_os("NOMI_HASH_SEED").is_none() {
        std::env::set_var("NOMI_HASH_SEED", "nomi-test");
    }
    let mut names: Vec<String> = std::fs::read_dir(&root)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert!(!names.is_empty(), "no script under {}", root.display());

    let (mut stops, mut different) = (0, Vec::new());
    let listed = listed();
    let mut met = BTreeSet::new();
    for name in &names {
        let dir = root.join(name);
        let want = std::fs::read_to_string(dir.join("seen")).unwrap();
        let seen = run(&dir);
        stops += want.lines().filter(|l| l.starts_with("stopped: ")).count();
        different.extend(first_difference(name, &want, &seen, &listed, &mut met));
        if let Some(out) = std::env::var_os("NOMI_DEBUG_SEEN") {
            std::fs::write(Path::new(&out).join(name), seen).unwrap();
        }
    }
    let same = names.len() - different.len();
    println!(
        "{} scripts, {stops} stops: {same} the same but for the listed lines, {} different",
        names.len(),
        different.len()
    );
    assert!(different.is_empty(), "{}", different.join("\n"));
    let unmet = (0..listed.len()).filter(|at| !met.contains(at));
    let unmet: Vec<_> = unmet.map(|at| &listed[at]).collect();
    assert!(unmet.is_empty(), "no script writes these lines: {unmet:#?}");
}

/// The first line that differs and is not listed. Adds the places of the
/// listed ones to `met`.
fn first_difference(
    name: &str,
    want: &str,
    seen: &str,
    listed: &[(String, String)],
    met: &mut BTreeSet<usize>,
) -> Option<String> {
    let want: Vec<&str> = want.lines().collect();
    let seen: Vec<&str> = seen.lines().collect();
    let (mut go, mut rust) = (&want[..], &seen[..]);
    while !(go.is_empty() && rust.is_empty()) {
        let after = |lines: &str, from: &[&str]| {
            let lines: Vec<&str> = lines.lines().collect();
            from.starts_with(&lines).then_some(lines.len())
        };
        let is_listed =
            |(at, (a, b)): (usize, &(String, String))| Some((at, after(a, go)?, after(b, rust)?));
        if go.first() == rust.first() {
            (go, rust) = (&go[1..], &rust[1..]);
        } else if let Some((at, a, b)) = listed.iter().enumerate().find_map(is_listed) {
            met.insert(at);
            (go, rust) = (&go[a..], &rust[b..]);
        } else {
            let line = want.len() - go.len() + 1;
            let [go, rust] = [go, rust].map(|rest| rest.first().copied().unwrap_or("nothing"));
            return Some(format!("{name}:{line}\n  go:   {go}\n  rust: {rust}"));
        }
    }
    None
}

struct Script {
    debugger: Debugger,
    tests: bool,
    session: Option<DebugSession>,
    seen: String,
    thread: u32,
}

fn run(dir: &Path) -> String {
    let image = std::fs::read(dir.join("image")).unwrap();
    let script = std::fs::read_to_string(dir.join("script")).unwrap();
    let mut actions = script.lines();
    let mut script = Script {
        debugger: Debugger::new(Program::load(&image).unwrap()),
        tests: actions.next() == Some("test"),
        session: None,
        seen: String::new(),
        thread: 0,
    };
    actions.for_each(|line| script.take(line));
    script.seen
}

impl Script {
    /// Does one action (`debugScript.do` in internal/vm).
    fn take(&mut self, line: &str) {
        let (action, rest) = line.split_once(' ').unwrap_or((line, ""));
        writeln!(self.seen, "> {line}").unwrap();
        match action {
            "break" => {
                let lines = rest.split(' ').flat_map(str::parse::<i32>);
                let asked = lines.map(Into::into).collect();
                let landed = self.debugger.set_breakpoints("dbg.nomi", asked);
                for line in landed {
                    let at = line.unwrap_or(0);
                    writeln!(self.seen, "breakpoint: {} {at}", line.is_some()).unwrap();
                }
            }
            "functions" => {
                let asked = rest.split('|').map(Into::into).collect();
                for named in self.debugger.set_function_breakpoints(asked) {
                    let functions = list(&named.functions);
                    let pos = named.pos.as_ref().map_or("none".into(), shown);
                    let similar = list(&named.similar);
                    writeln!(
                        self.seen,
                        "function: {functions} at {pos}, similar {similar}"
                    )
                    .unwrap();
                }
            }
            "stops" => {
                let on = |what| rest.split(' ').any(|kind| kind == what);
                self.debugger.set_exceptions(Exceptions {
                    faults: on("faults"),
                    assertions: on("assertions"),
                    main_errors: on("main"),
                    task_failures: on("tasks"),
                });
            }
            "skip" => self.debugger.skip_library(true),
            "go" => {
                let debuggee = match self.tests {
                    false => Debuggee::Main,
                    true => Debuggee::Tests {
                        main: false,
                        only: None,
                    },
                };
                let clock = Clock::Virtual;
                let host = Host {
                    input: Box::new(INPUT.as_bytes()),
                    ..Host::default()
                };
                let session = DebugSession::start(&self.debugger, debuggee, STEPS, clock, host);
                self.session = Some(session);
                self.next();
            }
            "continue" => self.go_on(Resume::Continue),
            "in" => self.go_on(Resume::In(self.thread)),
            "over" => self.go_on(Resume::Over(self.thread)),
            "out" => self.go_on(Resume::Out(self.thread)),
            "finish" => {
                self.debugger.set_breakpoints("dbg.nomi", Vec::new());
                self.debugger.set_function_breakpoints(Vec::new());
                self.debugger.set_exceptions(Exceptions {
                    faults: false,
                    assertions: false,
                    main_errors: false,
                    task_failures: false,
                });
                self.go_on(Resume::Continue);
            }
            "back" | "reverse" => {
                let thread = self.thread;
                let went = match action {
                    "back" => self.session().step_back(thread),
                    _ => self.session().reverse_continue(thread),
                };
                match went {
                    Ok(()) => self.next(),
                    Err(why) => writeln!(self.seen, "refused: {why}").unwrap(),
                }
            }
            "restart" => {
                let frame = self.frame(rest);
                match self.session().restart(frame) {
                    Ok(name) => {
                        writeln!(self.seen, "restarted: {name}").unwrap();
                        self.next();
                    }
                    Err(why) => writeln!(self.seen, "refused: {why}").unwrap(),
                }
            }
            "targets" => {
                let frame = self.frame("0");
                for target in self.session().targets(frame) {
                    let at = shown(&target.pos);
                    writeln!(self.seen, "target: {} at {at}", target.label).unwrap();
                }
            }
            "into" => {
                let frame = self.frame("0");
                let targets = self.session().targets(frame);
                self.go_on(Resume::Into(targets[rest.parse::<usize>().unwrap()].id));
            }
            "pipeline" => {
                let frame = self.frame(rest);
                for stage in self.session().pipeline(frame) {
                    self.variable(&stage);
                }
            }
            "captured" => {
                let frame = self.frame(rest);
                for captured in self.session().captured(frame) {
                    let site = captured.site.as_ref().map_or("none".into(), shown);
                    let view = captured.view;
                    writeln!(
                        self.seen,
                        "captured: {} at {site}: {:?} {:?} {:?}",
                        captured.label, view.output, view.errors, view.transcript
                    )
                    .unwrap();
                    if let Some(replay) = view.replay {
                        let [read, unread] = [replay.read, replay.unread].map(|l| list(&l));
                        let diverged = replay.diverged.unwrap_or_default();
                        writeln!(self.seen, "  read {read}, to come {unread}, {diverged}").unwrap();
                    }
                }
            }
            "threads" => {
                for thread in self.session().threads() {
                    writeln!(self.seen, "thread: {}", thread.name).unwrap();
                }
            }
            _ => panic!("no action {line:?}"),
        }
    }

    /// A frame of the thread that stopped last.
    fn frame(&mut self, at: &str) -> FrameId {
        let thread = self.thread;
        self.session().stack(thread)[at.parse::<usize>().unwrap()].id
    }

    fn session(&mut self) -> &mut DebugSession {
        self.session.as_mut().unwrap()
    }

    fn go_on(&mut self, how: Resume) {
        assert!(self.session().go_on(how));
        self.next();
    }

    /// Runs to the next stop, or the end, and writes it.
    fn next(&mut self) {
        loop {
            match self.session().pump(10_000) {
                Debugged::Stopped(stop) => {
                    self.thread = stop.thread;
                    self.show(&stop);
                    return;
                }
                Debugged::Ran(Pumped::Over) => break,
                Debugged::Ran(Pumped::Quota) => {}
                Debugged::Ran(Pumped::Idle(rest)) => {
                    std::thread::sleep(rest.unwrap_or(Duration::from_millis(1)));
                }
            }
        }
        let ran = self.session().ran().unwrap();
        let failed = ran.outcome != Outcome::Exited(0);
        writeln!(self.seen, "ended: failed {failed}").unwrap();
        if !self.tests {
            self.seen
                .push_str(std::str::from_utf8(&ran.output.stdout).unwrap());
        }
    }

    fn show(&mut self, stop: &Stop) {
        let functions: Vec<String> = stop.functions.iter().map(usize::to_string).collect();
        writeln!(
            self.seen,
            "stopped: {} at {}, line {}, functions [{}]",
            stop.reason,
            shown(&stop.pos),
            stop.at_line,
            functions.join(" ")
        )
        .unwrap();
        if !stop.text.is_empty() {
            writeln!(self.seen, "text: {}", stop.text).unwrap();
        }
        for frame in self.session().stack(stop.thread) {
            let kind = match (frame.native, frame.replaced) {
                (true, _) => " native",
                (_, true) => " tail",
                _ => "",
            };
            writeln!(
                self.seen,
                "frame: {} {}{kind}",
                frame.name,
                shown(&frame.pos)
            )
            .unwrap();
            for v in self.session().variables(frame.id) {
                self.variable(&v);
            }
        }
    }

    fn variable(&mut self, v: &Variable) {
        let bound = v.bound.as_ref().map_or("none".into(), shown);
        let value = v.value.type_name();
        let text = v.text.clone().unwrap_or_else(|| v.value.text());
        writeln!(
            self.seen,
            "  {}: {} = ({value}) {text}, bound at {bound}",
            v.name, v.ty
        )
        .unwrap();
        parts(&mut self.seen, &v.value, 2);
    }
}

/// Writes the first parts of a value, and theirs.
fn parts(seen: &mut String, value: &Inspected, depth: usize) {
    for part in value.children(0, 4) {
        writeln!(
            seen,
            "{}{} = ({}) {}, {} parts",
            "  ".repeat(depth),
            part.name,
            part.value.type_name(),
            part.value.text(),
            part.value.len()
        )
        .unwrap();
        if depth < 5 {
            parts(seen, &part.value, depth + 1);
        }
    }
}

/// Names as Go's `%q` writes a slice of them.
fn list(names: &[String]) -> String {
    let quoted: Vec<String> = names.iter().map(|name| format!("{name:?}")).collect();
    format!("[{}]", quoted.join(" "))
}

fn shown(pos: &Position) -> String {
    format!("{}:{}:{}", pos.file_name(), pos.line, pos.col)
}
