//! Standard input that comes a piece at a time, ends, or is closed.

use std::process::Stdio;

use crate::child::{directory, nomi, Child};

/// A line is the program's as it comes, and one that nothing ends is the last.
#[test]
fn a_program_reads_each_line_as_it_comes() {
    let program = r#"import std::io

fn main()
    io.print("ready")
    io.lines() |> Iter.each(fn line -> io.print("got ${must line}"))
    io.print("over ${io.read_line()}")
end
"#;
    let dir = directory("lines", &[("main.nomi", program)]);
    let mut child = Child::start(nomi(&dir, &["run", "main.nomi"]));
    child.says("ready");
    child.types("one\n");
    child.says("got one");
    child.types("tw");
    child.types("o\nthree");
    child.says("got two");
    child.closes_input();
    child.says("got three");
    child.says("over Ok(None)");
    child.exits(0);
}

#[test]
fn a_program_with_no_input_is_at_its_end() {
    let program = r#"import std::io

fn main()
    io.print("${io.read_line()} ${io.terminal?(.Stdin)}")
end
"#;
    let dir = directory("no-input", &[("main.nomi", program)]);
    let ran = nomi(&dir, &["run", "main.nomi"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&ran.stdout), "Ok(None) False\n");
    assert_eq!(ran.status.code(), Some(0));
}

/// It has no descriptor for one at all, which a shell of Unix can start it with.
#[cfg(unix)]
#[test]
fn a_program_whose_input_is_closed_is_at_its_end() {
    let program = "import std::io\n\nfn main()\n    io.print(\"${io.read_line()}\")\nend\n";
    let dir = directory("closed-input", &[("main.nomi", program)]);
    let mut shell = std::process::Command::new("/bin/sh");
    let line = r#"exec "$0" run main.nomi <&-"#;
    shell.args(["-c", line, env!("CARGO_BIN_EXE_nomi-rs")]);
    let mut child = Child::start(crate::child::settled(shell, &dir));
    child.says("Ok(None)");
    child.exits(0);
}

/// A session on a pipe has no prompt, answers each input as it comes, and ends
/// with the input.
#[test]
fn a_session_on_a_pipe_answers_each_line() {
    let dir = directory("session", &[]);
    let mut child = Child::start(nomi(&dir, &[]));
    let mut first = String::new();
    // The version's line is of this build.
    while !first.starts_with("REPL on the VM") {
        first = child.line();
    }
    child.types("x = 2\n");
    child.types("x * 3\n");
    child.says("6");
    child.types("fn double(n: Int) -> Int\n    n * 2\n");
    child.types("end\ndouble(x)\n");
    child.says("4");
    child.closes_input();
    child.exits(0);
}

/// It writes nothing before it has the whole of it.
#[test]
fn fmt_formats_what_it_reads_to_its_end() {
    let dir = directory("fmt", &[]);
    let mut child = Child::start(nomi(&dir, &["fmt"]));
    child.types("fn  main( )\n");
    child.types("  x=1\nend\n");
    child.closes_input();
    child.says("fn main()");
    child.says("    x = 1");
    child.says("end");
    child.exits(0);
}
