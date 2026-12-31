//! Where what a program prints goes, and `io.capture` and `io.replay`
//! (rt/capture.go and internal/vm/capture.go).
//!
//! Each test case collects what it prints, and so does each `io.capture` and
//! `io.replay` call in progress. A write goes to the innermost.
//!
//! A task writes to the captures of what started it. One may outlive them, and
//! then its writes go past each that is closed.

use std::sync::{Mutex, MutexGuard};

use nomi_host::{Buffer, Got, Standard};
use nomi_report::Looks;
use nomi_rt::{Halt, Shared, Step, Value};

use crate::function::ask;
use crate::native::{Answer, Cx, Native, Next};
use crate::world::locked;

/// What an input line of a transcript starts with, after its indentation.
const INPUT: &str = "> ";
const INDENT: &str = "    ";

/// The captures a run writes to, the innermost last.
#[derive(Clone, Default)]
pub(crate) struct Captures(Vec<Shared<Mutex<Capture>>>);

pub(crate) struct Capture {
    open: bool,
    /// The program's output has what is written here as well.
    shown: bool,
    input: Input,
    out: Vec<u8>,
    errors: Vec<u8>,
    /// The lines that are over, and the one being written.
    transcript: Vec<u8>,
    line: Vec<u8>,
}

/// What `io.read_line` reads.
enum Input {
    /// It is a test case's, which gives no input of its own.
    Case(Rows),
    /// The rest of a text.
    Text(Buffer),
    Script(Script),
}

/// A replay's script.
struct Script {
    /// As a replay compares it.
    text: String,
    /// The input lines still to read, the next one last, each with its
    /// indentation.
    left: Vec<(String, String)>,
}

/// What an `io.capture` or an `io.replay` in progress holds so far, as a
/// debugger shows it (`CaptureView` in rt/capture.go).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaptureView {
    pub output: String,
    pub errors: String,
    /// With the line of output that is not over yet.
    pub transcript: String,
    pub replay: Option<ReplayView>,
}

/// What a replay in progress has of its script.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplayView {
    /// The input lines that were read, and those still to come.
    pub read: Vec<String>,
    pub unread: Vec<String>,
    /// Where the transcript differs from the script already.
    pub diverged: Option<String>,
}

/// How many rows of `subtests` tables a test case has run to their end. The
/// rows of a table inside another's row are part of that row.
#[derive(Default)]
struct Rows {
    /// How many tables are in progress.
    tables: usize,
    ran: usize,
}

/// What a capture held when it closed.
pub(crate) struct Captured {
    pub(crate) out: Vec<u8>,
    errors: Vec<u8>,
    transcript: Vec<u8>,
    unread: usize,
    pub(crate) rows: usize,
}

impl Capture {
    fn write(&mut self, octets: &[u8]) {
        self.out.extend_from_slice(octets);
        for part in octets.split_inclusive(|&octet| octet == b'\n') {
            match part.strip_suffix(b"\n") {
                Some(end) => {
                    self.line.extend_from_slice(end);
                    self.end_line();
                }
                None => self.line.extend_from_slice(part),
            }
        }
    }

    /// The next line of its input, which the transcript has after the line it
    /// ends.
    fn read_line(&mut self) -> Result<Got, Halt> {
        let (indent, line) = match &mut self.input {
            Input::Case(_) => return Ok(Got::End),
            Input::Script(script) => match script.left.pop() {
                Some((indent, line)) => (indent, line.into_bytes()),
                None => return Ok(Got::End),
            },
            Input::Text(text) => match text.line()? {
                Got::Octets(line) => (INDENT.to_owned(), line),
                end => return Ok(end),
            },
        };
        // A line that is not text is an error of the read's.
        if std::str::from_utf8(&line).is_ok() {
            if !self.line.is_empty() {
                self.end_line();
            }
            for part in [indent.as_bytes(), INPUT.as_bytes(), &line, b"\n"] {
                self.transcript.extend_from_slice(part);
            }
        }
        Ok(Got::Octets(line))
    }

    /// What it holds, unless it is a test case's.
    fn view(&self) -> Option<CaptureView> {
        let text = |octets: &[u8]| String::from_utf8_lossy(octets).into_owned();
        let (over, line) = (text(&self.transcript), text(&self.line));
        let transcript = over.clone() + &text(&escaped(&self.line));
        let mut view = CaptureView {
            output: text(&self.out),
            errors: text(&self.errors),
            transcript,
            replay: None,
        };
        match &self.input {
            Input::Case(_) => return None,
            Input::Text(_) => {}
            Input::Script(script) => {
                let unread = script.left.iter().rev().map(|(_, line)| line.clone());
                let mut read: Vec<String> = script
                    .text
                    .lines()
                    .filter_map(input_line)
                    .map(|(_, line)| line)
                    .collect();
                read.truncate(read.len() - script.left.len());
                view.transcript = replay_text(&view.transcript);
                view.replay = Some(ReplayView {
                    read,
                    unread: unread.collect(),
                    diverged: divergence(&script.text, &over, &line),
                });
            }
        }
        Some(view)
    }

    fn end_line(&mut self) {
        self.transcript.extend(escaped(&self.line));
        self.transcript.push(b'\n');
        self.line.clear();
    }
}

impl Captures {
    fn open(&mut self, input: Input) -> Shared<Mutex<Capture>> {
        let capture = Shared::new(Mutex::new(Capture {
            open: true,
            shown: false,
            input,
            out: Vec::new(),
            errors: Vec::new(),
            transcript: Vec::new(),
            line: Vec::new(),
        }));
        self.0.push(capture.clone());
        capture
    }

    /// Collects what a test case prints, until it is closed. The program's
    /// output has it too, as it is printed, when it is `shown`.
    pub(crate) fn open_case(&mut self, shown: bool) -> Shared<Mutex<Capture>> {
        let capture = self.open(Input::Case(Rows::default()));
        locked(&capture).shown = shown;
        capture
    }

    pub(crate) fn close(&mut self, capture: &Mutex<Capture>) -> Captured {
        self.0.retain(|c| !std::ptr::eq(&**c, capture));
        let mut capture = locked(capture);
        capture.open = false;
        let line = escaped(&std::mem::take(&mut capture.line));
        capture.transcript.extend(line);
        let (unread, rows) = match &capture.input {
            Input::Script(script) => (script.left.len(), 0),
            Input::Text(_) => (0, 0),
            Input::Case(rows) => (0, rows.ran),
        };
        Captured {
            out: std::mem::take(&mut capture.out),
            errors: std::mem::take(&mut capture.errors),
            transcript: std::mem::take(&mut capture.transcript),
            unread,
            rows,
        }
    }

    /// The innermost open capture that `wanted` takes.
    fn innermost(&self, wanted: impl Fn(&Input) -> bool) -> Option<MutexGuard<'_, Capture>> {
        let mut captures = self.0.iter().rev().map(|c| locked(c));
        captures.find(|c| c.open && wanted(&c.input))
    }

    /// The calls of `io.capture` and `io.replay` that are open, the outermost
    /// first.
    pub(crate) fn calls(&self) -> Vec<(&Shared<Mutex<Capture>>, CaptureView)> {
        let open = self.0.iter().filter_map(|capture| {
            let held = locked(capture);
            let view = held.view().filter(|_| held.open)?;
            Some((capture, view))
        });
        open.collect()
    }

    /// Whether one of them answers what reads standard input.
    pub(crate) fn answer_reads(&self) -> bool {
        self.innermost(|input| !matches!(input, Input::Case(_)))
            .is_some()
    }

    /// Whether something has the place of the standard streams.
    pub(crate) fn any(&self) -> bool {
        self.innermost(|_| true).is_some()
    }

    /// Goes to the row count of the test case in progress, when there is one.
    fn rows<T>(&self, then: impl FnOnce(&mut Rows) -> T) -> Option<T> {
        let mut case = self.innermost(|input| matches!(input, Input::Case(_)))?;
        match &mut case.input {
            Input::Case(rows) => Some(then(rows)),
            _ => None,
        }
    }

    /// Starts a table of `subtests`. Answers whether its rows count.
    pub(crate) fn open_table(&self) -> bool {
        let outermost = self.rows(|rows| {
            rows.tables += 1;
            rows.tables == 1
        });
        outermost.unwrap_or(false)
    }

    /// Ends one that ran `ran` rows which count.
    pub(crate) fn close_table(&self, ran: usize) {
        self.rows(|rows| {
            rows.tables = rows.tables.saturating_sub(1);
            rows.ran += ran;
        });
    }
}

impl Cx<'_> {
    fn capture(&self, capture: &mut Capture, octets: &[u8]) {
        capture.write(octets);
        if capture.shown {
            self.world.write(Standard::Output, octets);
        }
    }

    /// Writes to standard output.
    pub(crate) fn print(&mut self, octets: &[u8]) {
        match self.own.captures.innermost(|_| true) {
            Some(mut capture) => self.capture(&mut capture, octets),
            None => self.world.write(Standard::Output, octets),
        }
    }

    /// Writes to standard error. A test case shows it with its output.
    pub(crate) fn eprint(&mut self, octets: &[u8]) {
        match self.own.captures.innermost(|_| true) {
            Some(mut capture) if matches!(capture.input, Input::Case(_)) => {
                self.capture(&mut capture, octets);
            }
            Some(mut capture) => capture.errors.extend_from_slice(octets),
            None => self.world.write(Standard::Error, octets),
        }
    }

    /// Writes what `dbg` says, which no `io.capture` takes.
    pub(crate) fn note(&mut self, text: impl Fn(&Looks) -> String) {
        let captures = &self.own.captures;
        match captures.innermost(|input| matches!(input, Input::Case(_))) {
            Some(mut case) => self.capture(&mut case, text(&Looks::PLAIN).as_bytes()),
            None => {
                let text = text(&self.world.looks(Standard::Output));
                self.world.write(Standard::Output, text.as_bytes());
            }
        }
    }

    /// Goes to the input that a read of standard input reads: the innermost
    /// capture's, or the program's, which no capture notes.
    fn input<T>(&self, then: impl FnOnce(Result<&mut Capture, &mut Buffer>) -> T) -> T {
        let captures = &self.own.captures;
        match captures.innermost(|input| !matches!(input, Input::Case(_))) {
            Some(mut capture) => then(Ok(&mut capture)),
            None => self.world.away(|| then(Err(&mut self.world.input()))),
        }
    }

    /// The next line of standard input.
    pub(crate) fn input_line(&self) -> Result<Got, Halt> {
        self.input(|input| match input {
            Ok(capture) => capture.read_line(),
            Err(program) => program.line(),
        })
    }

    /// Up to `max` bytes of it. A replay answers its script's next line, and
    /// a transcript says nothing of the bytes read of a text.
    pub(crate) fn input_chunk(&self, max: usize) -> Result<Got, Halt> {
        self.input(|input| {
            let capture = match input {
                Ok(capture) => capture,
                Err(program) => return program.chunk(max),
            };
            if let Input::Text(text) = &mut capture.input {
                return text.chunk(max);
            }
            Ok(match capture.read_line()? {
                Got::Octets(mut line) => {
                    line.push(b'\n');
                    Got::Octets(line)
                }
                end => end,
            })
        })
    }
}

fn blank(c: char) -> bool {
    matches!(c, ' ' | '\t')
}

fn trim_end(line: &str) -> &str {
    line.trim_end_matches([' ', '\t', '\r'])
}

/// Whether what is after a line's indentation starts as input does.
fn marked(rest: &[u8]) -> bool {
    let ends = |rest: &[u8]| rest.iter().all(|octet| b" \t\r".contains(octet));
    rest.starts_with(INPUT.as_bytes()) || rest.strip_prefix(b">").is_some_and(ends)
}

/// The indentation and the text of a script line that is input.
fn input_line(line: &str) -> Option<(String, String)> {
    let rest = line.trim_start_matches(blank);
    if rest.len() == line.len() || !marked(rest.as_bytes()) {
        return None;
    }
    let text = rest.strip_prefix('>').unwrap_or(rest);
    let text = text.strip_prefix(' ').unwrap_or(text);
    Some((line[..line.len() - rest.len()].to_owned(), text.to_owned()))
}

/// An output line as a transcript writes it: one that would read as input
/// has a backslash before its `>`.
fn escaped(line: &[u8]) -> Vec<u8> {
    let after = |rest: &[u8], skipped: &[u8]| {
        let kept = rest.iter().position(|octet| !skipped.contains(octet));
        kept.unwrap_or(rest.len())
    };
    let (indent, rest) = line.split_at(after(line, b" \t"));
    if indent.is_empty() || !marked(&rest[after(rest, b"\\")..]) {
        return line.to_owned();
    }
    [indent, b"\\", rest].concat()
}

/// What was printed, as a String of the program.
fn printed(octets: Vec<u8>) -> Result<String, Halt> {
    String::from_utf8(octets).map_err(|_| Halt::unsupported("a String that is not UTF-8"))
}

/// A transcript or a script as a replay compares it: no line ends in
/// whitespace, and each ends in a newline.
fn replay_text(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    let mut lines: Vec<&str> = text.split('\n').map(trim_end).collect();
    if lines.len() > 1 && lines.last() == Some(&"") {
        lines.pop();
    }
    lines.join("\n") + "\n"
}

/// The output that a script's line stands for: [`escaped`] undone.
fn unescaped(line: &str) -> String {
    let rest = line.trim_start_matches(blank);
    let (indent, slashed) = (&line[..line.len() - rest.len()], rest.strip_prefix('\\'));
    match slashed {
        Some(kept) if !indent.is_empty() && marked(kept.trim_start_matches('\\').as_bytes()) => {
            format!("{indent}{kept}")
        }
        _ => line.to_owned(),
    }
}

/// Where a transcript differs from its script already: the lines that are
/// over, or the line of output that is not (`Divergence` in rt/capture.go).
fn divergence(script: &str, over: &str, line: &str) -> Option<String> {
    let want: Vec<&str> = script.lines().collect();
    let says = |at: usize, line: &str, what: &str| {
        Some(match want.get(at) {
            Some(want) => format!(
                "line {} of the script is {want:?}, and the transcript {what} {line:?}",
                at + 1
            ),
            None => format!(
                "the script ends after line {}, and the transcript {what} {line:?}",
                want.len()
            ),
        })
    };
    let mut lines = 0;
    for (at, line) in over.lines().map(trim_end).enumerate() {
        if want.get(at) != Some(&line) {
            return says(at, line, "has");
        }
        lines += 1;
    }
    if line.is_empty() {
        return None;
    }
    let line = trim_end(line);
    let goes_on = want
        .get(lines)
        .is_some_and(|want| input_line(want).is_none() && unescaped(want).starts_with(line));
    match goes_on {
        true => None,
        false => says(lines, line, "has begun"),
    }
}

/// `run_captured(input, run, finish)` or `run_replayed(script, run, finish)`
/// in progress: `run` runs in a capture, and `finish` makes the answer of
/// what it answered and printed, outside it.
struct Capturing {
    run: Value,
    finish: Value,
    /// The script as a replay compares it, or `None` for a capture.
    script: Option<String>,
    phase: Phase,
}

enum Phase {
    Opening(Input),
    /// In this capture.
    Running(Shared<Mutex<Capture>>),
    Finishing,
}

pub(crate) fn run_captured(
    cx: &mut Cx<'_>,
    input: &str,
    run: Value,
    finish: Value,
) -> Result<Answer, Halt> {
    cx.start(Capturing {
        run,
        finish,
        script: None,
        phase: Phase::Opening(Input::Text(Buffer::standard_text(input))),
    })
}

pub(crate) fn run_replayed(
    cx: &mut Cx<'_>,
    script: &str,
    run: Value,
    finish: Value,
) -> Result<Answer, Halt> {
    let script = replay_text(script);
    let input = Script {
        left: script.lines().rev().filter_map(input_line).collect(),
        text: script.clone(),
    };
    cx.start(Capturing {
        run,
        finish,
        script: Some(script),
        phase: Phase::Opening(Input::Script(input)),
    })
}

impl Native for Capturing {
    fn resume(&mut self, cx: &mut Cx<'_>, answer: Option<Value>) -> Result<Next, Halt> {
        let answer = answer.unwrap_or_default();
        match std::mem::replace(&mut self.phase, Phase::Finishing) {
            Phase::Opening(input) => {
                self.phase = Phase::Running(cx.own.captures.open(input));
                ask(&self.run, Vec::new())
            }
            Phase::Running(capture) => {
                let captured = cx.own.captures.close(&capture);
                let out = Value::string(printed(captured.out)?);
                let transcript = printed(captured.transcript)?;
                let args = match self.script.take() {
                    None => {
                        let errors = Value::string(printed(captured.errors)?);
                        vec![answer, out, errors, Value::string(transcript)]
                    }
                    Some(script) => {
                        let transcript = Value::string(replay_text(&transcript));
                        let unread = Value::Int((captured.unread as i64).into());
                        vec![answer, out, transcript, Value::string(script), unread]
                    }
                };
                ask(&self.finish, args)
            }
            Phase::Finishing => Ok(Step::Done(answer)),
        }
    }

    fn capture(&self) -> Option<&Shared<Mutex<Capture>>> {
        match &self.phase {
            Phase::Running(capture) => Some(capture),
            _ => None,
        }
    }

    /// What `run` printed before it failed goes with the capture.
    fn fail(&mut self, cx: &mut Cx<'_>, halt: Halt) -> Result<Next, Halt> {
        if let Phase::Running(capture) = &self.phase {
            cx.own.captures.close(capture);
        }
        Err(halt)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Body, Build};
    use nomi_image::{SymbolId, Temp};

    /// `chat()`: prints to each stream, reads two lines and leaves a line
    /// unended. `join` answers what it is given, a part a line.
    fn chat(b: &mut Build) -> [SymbolId; 3] {
        let [chat, joined, replayed] = ["chat", "joined", "replayed"].map(|n| b.symbol(n));
        b.func(chat, 0, false, |f| {
            let texts = ["name?", "seen", "> quoted", "    > shown\n", "end"];
            let [ask, seen, quoted, shown, end] = texts.map(|t| f.text(t));
            f.intrinsic("io.write", &[ask]);
            f.intrinsic("io.eprint", &[seen]);
            for _ in 0..2 {
                let line = f.intrinsic("io.read_line", &[]);
                f.show(line);
            }
            f.intrinsic("io.print", &[quoted]);
            f.intrinsic("io.write", &[shown]);
            f.intrinsic("dbg", &[seen, ask]);
            f.intrinsic("io.write", &[end]);
            f.ret(end);
        });
        for (sym, parts) in [(joined, 4), (replayed, 5)] {
            b.func(sym, parts, false, |f| {
                let bar = f.text("|");
                let mut all = Vec::new();
                for part in 1..=parts {
                    let text = f.display(Temp(part), &[]);
                    all.extend([text, bar]);
                }
                let text = f.concat(&all);
                f.ret(text);
            });
        }
        [chat, joined, replayed]
    }

    fn captured(name: &str, input: &str) -> String {
        let mut b = Build::new();
        let [chat, joined, replayed] = chat(&mut b);
        b.printed(|f: &mut Body<'_>| {
            let input = f.text(input);
            let run = f.function(chat, false, &[]);
            let finish = if name == "io.run_captured" {
                joined
            } else {
                replayed
            };
            let finish = f.function(finish, false, &[]);
            let text = f.intrinsic(name, &[input, run, finish]);
            f.show(text);
        })
    }

    #[test]
    fn a_capture_holds_what_was_printed_and_a_transcript_with_the_input() {
        let transcript = "name?\n    > Ada\nOk(Some(Ada))\nOk(None)\n> quoted\n    \\> shown\nend";
        assert_eq!(
            captured("io.run_captured", "Ada\r\n"),
            // `dbg` is not captured.
            format!(
                "dbg line 1: seen = name?\nend|name?Ok(Some(Ada))\nOk(None)\n> quoted\n    \
                 > shown\nend|seen\n|{transcript}|\n"
            )
        );
    }

    #[test]
    fn a_replay_reads_the_input_lines_of_its_script() {
        let out = captured("io.run_replayed", "name?  \n  > Ada\n\t>\n    > more\n");
        let transcript =
            "name?\n  > Ada\nOk(Some(Ada))\n\t>\nOk(Some())\n> quoted\n    \\> shown\nend\n";
        // The script as it is compared, and one line that was not read.
        assert!(out.contains(&format!("|{transcript}|")), "{out}");
        assert!(
            out.ends_with("|name?\n  > Ada\n\t>\n    > more\n|1|\n"),
            "{out}"
        );
    }

    #[test]
    fn a_line_is_escaped_when_it_would_read_as_input() {
        for (line, want) in [
            ("> a", "> a"),
            ("  > a", "  \\> a"),
            ("  >", "  \\>"),
            ("  >a", "  >a"),
            ("  \\> a", "  \\\\> a"),
        ] {
            assert_eq!(escaped(line.as_bytes()), want.as_bytes());
        }
    }

    #[test]
    fn a_trap_closes_the_capture_it_leaves() {
        let mut b = Build::new();
        let run = b.symbol("run");
        b.func(run, 0, false, |f| {
            let text = f.text("inside");
            f.intrinsic("io.print", &[text]);
            f.unreachable("no");
            f.unit();
        });
        let out = b.printed(|f| {
            let text = f.text("");
            let run = f.function(run, false, &[]);
            f.intrinsic("io.run_captured", &[text, run, run]);
        });
        assert_eq!(out, "line 1: unreachable: no");
    }
}
