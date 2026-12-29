//! Sessions of the REPL that need no Go to know the answer of. The comparison
//! with Go's is rust/nomi-cli/tests/repl/main.rs.

use std::sync::{Arc, Mutex};

use nomi_compile::repl::{lines, run, Session};

/// What a session over `script` writes, with nothing of which stream it is on.
fn said(script: &str) -> String {
    let out: Arc<Mutex<Vec<u8>>> = Arc::default();
    let to = out.clone();
    let sink = move |_, octets: &[u8]| to.lock().expect("no writer panics").extend(octets);
    let nothing = Box::new(std::io::empty());
    let session = Session::new(std::env::temp_dir(), nothing, Box::new(sink));
    run(
        &mut session.expect("std is whole"),
        lines(script.as_bytes()),
    );
    let out = out.lock().expect("no writer panics");
    String::from_utf8_lossy(&out).into_owned()
}

#[test]
fn a_value_is_worked_out_once_and_kept() {
    let script =
        "import std::io\nfn f() -> Int\n  io.print(\"once\")\n  7\nend\nx = f()\nx + 1\nx + 2\n";
    assert_eq!(said(script), "once\n8\n9\n");
}

#[test]
fn a_function_goes_on_with_what_it_was_written_against() {
    let script = "k = 1\nfn f() -> Int\n  k\nend\nfn g() -> Int\n  f()\nend\nk = 10\nfn f() -> Int\n  k\nend\nf()\ng()\n";
    assert_eq!(said(script), "10\n1\n");
}

#[test]
fn an_impl_typed_again_is_the_one_for_everything() {
    let of = |text: &str| {
        format!("impl Display for P\n  fn to_string(_: P) -> String\n    \"{text}\"\n  end\nend\n")
    };
    let script = format!(
        "struct P\n  x: Int\nend\n{}fn f(p: P) -> String\n  \"${{p}}\"\nend\nf(P{{x: 1}})\n{}f(P{{x: 1}})\n",
        of("old"),
        of("new")
    );
    assert_eq!(said(&script), "\"old\"\n\"new\"\n");
}

#[test]
fn an_input_that_fails_leaves_the_session_as_it_was() {
    let script = "x = 1\nx = nope\nx\nx = must Iter.get([1], 5)\nx\n";
    let want = "line 1, col 5: undefined variable 'nope'\n1\nline 1: `Iter.get([1], 5)` found nothing\n1\n";
    assert_eq!(said(script), want);
}

/// A type's functions typed again, and a value of the type before it was.
#[test]
fn a_type_typed_again_is_another_type() {
    let script =
        "struct P\n  x: Int\nend\np = P{x: 1}\nstruct P\n  y: Int\nend\np\nP{y: 2}\np == P{y: 2}\n";
    let want =
        "P{x: 1}\nP{y: 2}\nline 1, col 3: equality type mismatch: P (input 1) vs P (input 3)\n";
    assert_eq!(said(script), want);
}
