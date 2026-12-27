//! Where what a program prints goes, and `io.capture` and `io.replay`
//! (rt/capture.go and internal/vm/capture.go).
//!
//! Each test case collects what it prints, and so does each `io.capture` and
//! `io.replay` call in progress. A write goes to the innermost.

use nomi_rt::{Fault, Halt, Step, Value};

use crate::function::ask;
use crate::native::{Answer, Cx, Native, Next};

/// What an input line of a transcript starts with, after its indentation.
const INPUT: &str = "> ";
const INDENT: &str = "    ";

pub(crate) struct Capture {
    id: u64,
    input: Input,
    out: String,
    errors: String,
    /// The lines that are over, and the one being written.
    transcript: String,
    line: String,
}

/// What `io.read_line` reads.
enum Input {
    /// It is a test case's, which gives no input of its own.
    Case,
    /// The rest of a text.
    Text(String),
    /// The lines of a replay's script still to read, the next one last, each
    /// with its indentation.
    Script(Vec<(String, String)>),
}

/// What a capture held when it closed.
pub(crate) struct Captured {
    pub(crate) out: String,
    errors: String,
    transcript: String,
    unread: usize,
}

impl Capture {
    fn write(&mut self, text: &str) {
        self.out.push_str(text);
        for part in text.split_inclusive('\n') {
            match part.strip_suffix('\n') {
                Some(end) => {
                    self.line.push_str(end);
                    self.end_line();
                }
                None => self.line.push_str(part),
            }
        }
    }

    fn end_line(&mut self) {
        self.transcript.push_str(&escaped(&self.line));
        self.transcript.push('\n');
        self.line.clear();
    }
}

impl Cx<'_> {
    fn open(&mut self, input: Input) -> u64 {
        self.opened += 1;
        self.captures.push(Capture {
            id: self.opened,
            input,
            out: String::new(),
            errors: String::new(),
            transcript: String::new(),
            line: String::new(),
        });
        self.opened
    }

    /// Collects what a test case prints, until it is closed.
    pub(crate) fn open_case(&mut self) -> u64 {
        self.open(Input::Case)
    }

    pub(crate) fn close(&mut self, id: u64) -> Result<Captured, Halt> {
        let at = self.captures.iter().position(|c| c.id == id);
        let at = at.ok_or_else(|| Halt::malformed("the end of no capture"))?;
        let mut capture = self.captures.remove(at);
        capture.transcript.push_str(&escaped(&capture.line));
        Ok(Captured {
            out: capture.out,
            errors: capture.errors,
            transcript: capture.transcript,
            unread: match capture.input {
                Input::Script(lines) => lines.len(),
                Input::Case | Input::Text(_) => 0,
            },
        })
    }

    /// Writes to standard output.
    pub(crate) fn print(&mut self, text: &str) {
        match self.captures.last_mut() {
            Some(capture) => capture.write(text),
            None => self.output.stdout.push_str(text),
        }
    }

    /// Writes to standard error. A test case shows it with its output.
    pub(crate) fn eprint(&mut self, text: &str) {
        match self.captures.last_mut() {
            Some(capture) if matches!(capture.input, Input::Case) => capture.write(text),
            Some(capture) => capture.errors.push_str(text),
            None => self.output.stderr.push_str(text),
        }
    }

    /// Writes what `dbg` says, which no `io.capture` takes.
    pub(crate) fn note(&mut self, text: &str) {
        let mut captures = self.captures.iter_mut().rev();
        match captures.find(|c| matches!(c.input, Input::Case)) {
            Some(case) => case.write(text),
            None => self.output.stdout.push_str(text),
        }
    }

    /// The next line of the innermost capture's input, or `None` at its end.
    /// Outside every capture there is no input to answer with.
    pub(crate) fn read_line(&mut self) -> Result<Option<String>, Halt> {
        let mut captures = self.captures.iter_mut().rev();
        let capture = captures.find(|c| !matches!(c.input, Input::Case));
        let capture = capture.ok_or_else(|| Halt::unsupported("host io.read_line"))?;
        let next = match &mut capture.input {
            Input::Case => None,
            Input::Script(lines) => lines.pop(),
            Input::Text(rest) if rest.is_empty() => None,
            Input::Text(rest) => {
                let (line, after) = match rest.split_once('\n') {
                    Some((line, after)) => (line, after.to_owned()),
                    None => (&**rest, String::new()),
                };
                let line = line.strip_suffix('\r').unwrap_or(line).to_owned();
                *rest = after;
                Some((INDENT.to_owned(), line))
            }
        };
        let Some((indent, line)) = next else {
            return Ok(None);
        };
        if !capture.line.is_empty() {
            capture.end_line();
        }
        for part in [&*indent, INPUT, &line, "\n"] {
            capture.transcript.push_str(part);
        }
        Ok(Some(line))
    }
}

fn blank(c: char) -> bool {
    matches!(c, ' ' | '\t')
}

fn trim_end(line: &str) -> &str {
    line.trim_end_matches([' ', '\t', '\r'])
}

/// Whether the text after a line's indentation starts as input does.
fn marked(rest: &str) -> bool {
    rest.starts_with(INPUT) || trim_end(rest) == ">"
}

/// The indentation and the text of a script line that is input.
fn input_line(line: &str) -> Option<(String, String)> {
    let rest = line.trim_start_matches(blank);
    if rest.len() == line.len() || !marked(rest) {
        return None;
    }
    let text = rest.strip_prefix('>').unwrap_or(rest);
    let text = text.strip_prefix(' ').unwrap_or(text);
    Some((line[..line.len() - rest.len()].to_owned(), text.to_owned()))
}

/// An output line as a transcript writes it: one that would read as input
/// has a backslash before its `>`.
fn escaped(line: &str) -> String {
    let rest = line.trim_start_matches(blank);
    if rest.len() == line.len() || !marked(rest.trim_start_matches('\\')) {
        return line.to_owned();
    }
    format!("{}\\{rest}", &line[..line.len() - rest.len()])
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
    /// In the capture of this name.
    Running(u64),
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
        phase: Phase::Opening(Input::Text(input.to_owned())),
    })
}

pub(crate) fn run_replayed(
    cx: &mut Cx<'_>,
    script: &str,
    run: Value,
    finish: Value,
) -> Result<Answer, Halt> {
    let script = replay_text(script);
    let lines = script.lines().rev().filter_map(input_line).collect();
    cx.start(Capturing {
        run,
        finish,
        script: Some(script),
        phase: Phase::Opening(Input::Script(lines)),
    })
}

impl Native for Capturing {
    fn resume(&mut self, cx: &mut Cx<'_>, answer: Option<Value>) -> Result<Next, Halt> {
        let answer = answer.unwrap_or_default();
        match std::mem::replace(&mut self.phase, Phase::Finishing) {
            Phase::Opening(input) => {
                self.phase = Phase::Running(cx.open(input));
                ask(&self.run, Vec::new())
            }
            Phase::Running(id) => {
                let captured = cx.close(id)?;
                let out = Value::string(captured.out);
                let args = match self.script.take() {
                    None => {
                        let texts = [captured.errors, captured.transcript].map(Value::string);
                        let [errors, transcript] = texts;
                        vec![answer, out, errors, transcript]
                    }
                    Some(script) => {
                        let transcript = Value::string(replay_text(&captured.transcript));
                        let unread = Value::Int((captured.unread as i64).into());
                        vec![answer, out, transcript, Value::string(script), unread]
                    }
                };
                ask(&self.finish, args)
            }
            Phase::Finishing => Ok(Step::Done(answer)),
        }
    }

    /// What `run` printed before it failed goes with the capture.
    fn fail(&mut self, cx: &mut Cx<'_>, fault: Fault) -> Result<Next, Halt> {
        if let Phase::Running(id) = self.phase {
            cx.close(id)?;
        }
        Err(Halt::Fault(fault))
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
            assert_eq!(escaped(line), want);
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
