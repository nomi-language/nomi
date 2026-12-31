//! What a session of the REPL says for the lines that someone types.
//!
//! `cases/repl.txt` has the scripts, each with what a session `says`: the text
//! of a line of a transcript after a 1 when it went to standard output and a 2
//! when it went to standard error, in their order, and a `\` after a text
//! without its last line break.
//!
//! `NOMI_REPL_ONLY=<text>` runs only the scripts whose names hold the text.

use std::path::Path;
use std::sync::{Arc, Mutex};

use nomi_compile::repl::{lines, run, Session};
use nomi_vm::Standard;

#[allow(dead_code)]
#[path = "../../../nomi-text/tests/json/mod.rs"]
mod json;
#[allow(dead_code)]
#[path = "../../../nomi-syntax/tests/sources/mod.rs"]
mod sources;

/// What went to each stream, in order.
type Written = Vec<(Standard, Vec<u8>)>;

/// What a session over `script` in the directory `at` says, as a case
/// has it.
fn transcript(script: &[u8], at: &Path) -> String {
    let said: Arc<Mutex<Written>> = Arc::default();
    let to = said.clone();
    let sink = move |on: Standard, octets: &[u8]| {
        let mut said = to.lock().expect("no writer panics");
        match said.last_mut() {
            Some((last, text)) if *last == on => text.extend(octets),
            _ => said.push((on, octets.to_vec())),
        }
    };
    let nothing = Box::new(std::io::empty());
    let session = Session::new(at.into(), nothing, Box::new(sink));
    let mut session = session.expect("std is whole");
    run(&mut session, lines(script));
    let said = said.lock().expect("no writer panics");
    let mut out = String::new();
    for (on, text) in &*said {
        let mark = if *on == Standard::Output { 1 } else { 2 };
        let text = String::from_utf8_lossy(text);
        for line in text.strip_suffix('\n').unwrap_or(&text).split('\n') {
            out += &format!("{mark} {line}\n");
        }
        if !text.ends_with('\n') {
            out += "\\\n";
        }
    }
    out
}

/// An empty directory that holds notes/a.txt. Programs name files from it.
fn directory(name: &str) -> std::path::PathBuf {
    let at = std::env::temp_dir().join(format!("nomi-repl-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&at);
    std::fs::create_dir_all(at.join("notes")).expect("a directory of its own");
    std::fs::write(at.join("notes/a.txt"), "alpha\n").expect("a file in it");
    std::env::set_current_dir(&at).expect("it is there");
    at
}

#[test]
fn a_session_says_what_its_case_has() {
    let only = std::env::var("NOMI_REPL_ONLY").unwrap_or_default();
    let cases = sources::cases("repl.txt");
    let (mut same, mut differ) = (0, 0);
    let mut wrong = sources::Corrections::new();
    for (i, case) in cases.iter().enumerate() {
        if !case.name.contains(&only) {
            continue;
        }
        let want = &case.answers["says"];
        let at = directory(&i.to_string());
        let own = transcript(&case.source, &at);
        let _ = std::fs::remove_dir_all(&at);
        if want.is(own.as_bytes()) {
            same += 1;
            continue;
        }
        want.show(case, "says", own.as_bytes());
        println!("--- it says\n{own}---");
        differ += 1;
        let says = ("says".to_string(), Some(own.into_bytes()));
        wrong.insert(case.number, [says].into());
    }
    println!("{same} transcripts are the same, and {differ} differ");
    if sources::correct("repl.txt", wrong) {
        return;
    }
    assert_eq!(differ, 0, "transcripts that differ");
}
