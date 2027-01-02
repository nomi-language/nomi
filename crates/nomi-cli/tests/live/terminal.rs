//! What the command does at a terminal: the modes that a program sets, color,
//! and the REPL's editing.

use crate::child::{directory, CTRL_C_STATUS};
use crate::pty::{Pty, Seen};

const NESTS: &str = r#"import
    std::io
    std::terminal.{self, RawMode}
end

fn main() -> Result<Unit, terminal.Error>
    try outer()
    io.print("restored")
    _ = io.read_line()
    Ok(Unit)
end

fn outer() -> Result<Unit, terminal.Error>
    raw = try terminal.raw_mode(keep_output_processing: True)
    defer RawMode.restore(raw)
    try inner()
    io.write("outer\r\n")
    _ = try terminal.read_key()
    Ok(Unit)
end

fn inner() -> Result<Unit, terminal.Error>
    raw = try terminal.raw_mode()
    defer RawMode.restore(raw)
    io.write("inner\r\n")
    _ = try terminal.read_key()
    Ok(Unit)
end
"#;

const TRAPS: &str = r#"import
    std::io
    std::tasks.{Outcome, Task}
    std::terminal.{self, RawMode}
end

fn enter() -> Result<Unit, terminal.Error>
    raw = try terminal.raw_mode()
    defer RawMode.restore(raw)
    io.write("raw\r\n")
    _ = try terminal.read_key()
    _ = must String.to_int("not a number")
    Ok(Unit)
end

fn main()
    outcome =
        concurrent scope
            task = Task.spawn(scope, fn -> enter())
            Task.outcome(task)
        end

    if outcome is Outcome.Failed(_) then io.print("trapped")
    _ = io.read_line()
end
"#;

const STOPPED: &str = r#"import
    std::duration.Duration
    std::io
    std::streams.{Emitter, Stream}
    std::terminal.{self, RawMode}
    std::timer
end

fn main()
    concurrent scope
        read = Stream.new(scope, fn emit ->
            raw = must terminal.raw_mode()
            defer RawMode.restore(raw)
            io.write("raw\r\n")
            _ = terminal.read_key()
            Emitter.emit(emit, Unit)
            timer.sleep(Duration.seconds(600))
        end)

        _ = Stream.next(read)
        Stream.stop(read)
    end

    io.print("canceled")
    _ = io.read_line()
end
"#;

const PASSWORD: &str = r#"import
    std::io
    std::secret.Secret
    std::terminal
end

fn main() -> Result<Unit, terminal.Error>
    password = try terminal.read_password(prompt: "password: ")
    io.print("read ${String.length(Secret.expose(password))} characters")
    _ = io.read_line()
    Ok(Unit)
end
"#;

const SIZE: &str = r#"import
    std::io
    std::terminal
end

fn main()
    io.print(Debug.inspect(terminal.size()))
    io.print("${io.terminal?(.Stdin)} ${io.terminal?(.Stdout)} ${io.terminal?(.Stderr)}")
    io.print("${io.capture("", fn -> io.terminal?(.Stdout)).value}")
end
"#;

const KEYS: &str = r#"import
    std::duration.Duration
    std::io
    std::terminal.{self, RawMode}
end

fn main() -> Result<Unit, terminal.Error>
    raw = try terminal.raw_mode()
    defer RawMode.restore(raw)
    io.write("none yet: ${Debug.inspect(try terminal.read_key_within(Duration.milliseconds(10)))}\r\n")
    Iter.each(1..=5, fn n ->
        key = must terminal.read_key()
        io.write("key ${n}: ${Debug.inspect(key)}\r\n")
    end)
    Ok(Unit)
end
"#;

const INTERRUPTED: &str = r#"import
    std::io
    std::terminal.{self, RawMode}
end

fn main() -> Result<Unit, terminal.Error>
    raw = try terminal.raw_mode(keep_signals: KEEP)
    defer RawMode.restore(raw)
    io.write("raw\r\n")
    _ = try terminal.read_key()
    io.write("not interrupted\r\n")
    Ok(Unit)
end
"#;

/// `run` of a program.
fn runs(name: &str, program: &str) -> Pty {
    let dir = directory(name, &[("main.nomi", program)]);
    Pty::start(&dir, &["run", "main.nomi"], &[])
}

#[track_caller]
fn is_raw(pty: &Pty) -> Seen {
    let seen = pty.mode();
    assert!(seen.is_raw(), "{seen:?}");
    seen
}

#[test]
fn a_raw_mode_in_another_puts_that_one_back() {
    let mut pty = runs("nests", NESTS);
    pty.shows("inner");
    let inner = is_raw(&pty);
    assert!(!inner.signals, "{inner:?}");
    // A console of Windows makes lines of what is written in every mode.
    assert_eq!(inner.output, cfg!(windows), "{inner:?}");
    pty.types("x");
    pty.shows("outer");
    assert!(is_raw(&pty).output);
    pty.types("x");
    pty.shows("restored");
    pty.is_as_it_was();
    pty.types("\r");
    pty.exits(0);
}

#[test]
fn a_trap_puts_the_mode_back() {
    let mut pty = runs("traps", TRAPS);
    pty.shows("raw");
    is_raw(&pty);
    pty.types("x");
    pty.shows("trapped");
    pty.is_as_it_was();
    pty.types("\r");
    pty.exits(0);
}

#[test]
fn a_task_that_is_stopped_puts_the_mode_back() {
    let mut pty = runs("stopped", STOPPED);
    pty.shows("raw");
    is_raw(&pty);
    pty.types("x");
    pty.shows("canceled");
    pty.is_as_it_was();
    pty.types("\r");
    pty.exits(0);
}

/// A console of Windows has no signal to send but that of the key in the next
/// test.
#[cfg(unix)]
#[test]
fn a_signal_puts_the_mode_back() {
    let mut pty = runs("signalled", &INTERRUPTED.replace("KEEP", "False"));
    pty.shows("raw");
    is_raw(&pty);
    // The shell that leads the group ignores it.
    rustix::process::kill_process_group(pty.group(), rustix::process::Signal::INT).unwrap();
    pty.exits(130);
}

#[test]
fn ctrl_c_in_a_raw_mode_that_keeps_signals_puts_the_mode_back() {
    let mut pty = runs("ctrl-c", &INTERRUPTED.replace("KEEP", "True"));
    pty.shows("raw");
    assert!(is_raw(&pty).signals);
    pty.interrupts();
    pty.exits(130);
}

#[test]
fn a_password_is_not_shown() {
    let mut pty = runs("password", PASSWORD);
    pty.shows("password:");
    let seen = pty.mode();
    assert!(!seen.echo && seen.lines, "{seen:?}");
    pty.types("hunter2\r");
    let before = pty.shows("read 7 characters");
    assert!(!before.contains("hunter2"), "{before:?}");
    pty.is_as_it_was();
    pty.types("\r");
    pty.exits(0);
}

#[test]
fn the_size_and_the_streams_are_the_terminals() {
    let mut pty = runs("size", SIZE);
    pty.shows("Some(Size{columns: 100, rows: 40})");
    pty.shows("True True True");
    pty.shows("False");
    pty.exits(0);
}

#[test]
fn keys_are_read_from_what_the_terminal_sends() {
    let mut pty = runs("keys", KEYS);
    pty.shows("none yet: None");
    pty.types("\x1b[Aa");
    pty.shows("key 1: Up");
    pty.shows("key 2: Char(Codepoint(97))");
    pty.types("\x1b");
    pty.shows("key 3: Escape");
    pty.types("\x1b[15~");
    pty.shows("key 4: F(5)");
    pty.types("é");
    pty.shows("key 5: Char(Codepoint(233))");
    pty.exits(0);
}

#[cfg(unix)]
const FAILS: &str = "test \"bad\"\n    x = 2\n    assert x == 3\nend\n";

/// The start of a colored text, which nothing without color has.
#[cfg(unix)]
const ESCAPE: &str = "\x1b[";

/// A terminal has color, and one that `NO_COLOR` is set at has none. What a
/// console of Windows shows has the sequences that it makes and not the
/// command's.
#[cfg(unix)]
#[test]
fn a_report_at_a_terminal_is_in_color() {
    let dir = directory(
        "color",
        &[("a_test.nomi", FAILS), ("bad.nomi", "fn main(\n")],
    );
    let mut pty = Pty::start(&dir, &["test", "a_test.nomi"], &[]);
    pty.shows("\x1b[1m\x1b[31mFAIL\x1b[0m a_test.nomi :: bad\r\n");
    pty.shows("\x1b[35massert\x1b[0m \x1b[34mx\x1b[0m == \x1b[33m3\x1b[0m\r\n");
    pty.exits(1);
    let mut pty = Pty::start(&dir, &["check", "bad.nomi"], &[]);
    pty.shows("\x1b[1m\x1b[31merror:\x1b[0m ");
    pty.exits(1);
    let plain = [("NO_COLOR", "1")];
    for words in [["test", "a_test.nomi"], ["check", "bad.nomi"]] {
        let mut pty = Pty::start(&dir, &words, &plain);
        let shown = pty.exits(1);
        assert!(!shown.contains(ESCAPE), "{shown:?}");
        assert!(
            shown.contains("FAIL a_test") || shown.contains("error: "),
            "{shown:?}"
        );
    }
}

/// An arrow brings the last line back, and what is typed goes in at the cursor.
#[test]
fn a_session_edits_its_lines() {
    let dir = directory("editing", &[]);
    let mut pty = Pty::start(&dir, &[], &[]);
    pty.shows(">>");
    pty.types("40 + 2\r");
    pty.shows("42");
    pty.shows(">>");
    // The last line again, with a 1 before it.
    pty.types("\x1b[A\x011\r");
    pty.shows("142");
    pty.shows(">>");
    // Ctrl-D at an empty line ends it.
    pty.types("\x04");
    pty.exits(0);
}

/// The program of an input reads the terminal, which gives the next prompt what
/// is typed after it. A read that the program gave up takes nothing, but for a
/// console of Windows, where one that has begun goes on until Enter.
#[test]
fn an_input_of_a_session_reads_what_is_typed() {
    let dir = directory("typed", &[]);
    let mut pty = Pty::start(&dir, &[], &[]);
    for (prompt, line) in [
        (">>", "import std::io"),
        (">>", "import std::duration.Duration"),
        (">>", "import std::tasks.{Task, TimedOut}"),
        (
            ">>",
            "fn ask(limit: Duration) -> Result<Result<Option<String>, io.Error>, TimedOut>",
        ),
        ("..", "io.print(\"asks\")"),
        ("..", "Task.with_timeout(limit, fn -> io.read_line())"),
        ("..", "end"),
        (">>", "name = ask(Duration.seconds(60))"),
    ] {
        pty.shows(prompt);
        pty.types(&format!("{line}\r"));
    }
    // The line that says so is echoed first.
    pty.shows("ask(Duration");
    pty.shows("asks");
    pty.is_as_it_was();
    pty.types("Ada\r");
    pty.shows(">>");
    pty.types("name\r");
    pty.shows("Ok(Ok(Some(");
    pty.shows(">>");
    pty.types("ask(Duration.milliseconds(1))\r");
    if cfg!(windows) {
        pty.shows("asks");
        pty.types("Bob\r");
        pty.shows("Ok(Ok(Some(");
    } else {
        pty.shows("Err(TimedOut");
    }
    pty.shows(">>");
    pty.types("40 + 2\r");
    pty.shows("42");
    pty.shows(">>");
    pty.types("\x04");
    pty.exits(0);
}

/// Ctrl-D, or Ctrl-Z on Windows, ends the input of the program that reads it and
/// of no other, and each line that is typed ahead goes to what reads next.
#[test]
fn each_input_of_a_session_reads_from_an_open_terminal() {
    let dir = directory("open", &[]);
    let mut pty = Pty::start(&dir, &[], &[]);
    for (prompt, line) in [
        (">>", "import std::io"),
        (">>", "fn twice() -> List<Result<Option<String>, io.Error>>"),
        ("..", "io.print(\"asks\")"),
        ("..", "[io.read_line(), io.read_line()]"),
        ("..", "end"),
        (">>", "twice()"),
    ] {
        pty.shows(prompt);
        pty.types(&format!("{line}\r"));
    }
    pty.shows("asks");
    pty.is_as_it_was();
    pty.ends_input();
    pty.shows("[Ok(None), Ok(None)]");
    pty.shows(">>");
    // All of it is there before the first line runs.
    pty.types("twice()\rAda\rBob\r20 + 3\rtwice()\rCyd\rDan\r40 + 2\r");
    for text in [
        r#"[Ok(Some("Ada")), Ok(Some("Bob"))]"#,
        "23",
        r#"[Ok(Some("Cyd")), Ok(Some("Dan"))]"#,
        "42",
        ">>",
    ] {
        pty.shows(text);
    }
    pty.types("\x04");
    pty.exits(0);
}

#[test]
fn ctrl_c_at_a_prompt_ends_a_session() {
    let dir = directory("prompt", &[]);
    let mut pty = Pty::start(&dir, &[], &[]);
    pty.shows(">>");
    pty.types("1 +\x03");
    pty.exits(0);
}

/// The terminal has its own mode while the session runs an input, so that a
/// signal ends it.
#[test]
fn ctrl_c_ends_a_session_that_computes() {
    let dir = directory("computing", &[]);
    let mut pty = Pty::start(&dir, &[], &[]);
    for (prompt, line) in [
        (">>", "import std::io"),
        (">>", "fn spin(n: Int) -> Int"),
        ("..", "if n == 1 then io.print(\"spinning\")"),
        ("..", "spin(n + 1)"),
        ("..", "end"),
    ] {
        pty.shows(prompt);
        pty.types(&format!("{line}\r"));
    }
    pty.shows(">>");
    pty.types("spin(0)\r");
    pty.shows("spinning");
    pty.is_as_it_was();
    pty.interrupts();
    pty.exits(CTRL_C_STATUS);
}
