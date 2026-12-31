//! What a session of the REPL says for the lines that someone types.
//!
//! `cases/repl.txt` has the scripts, each with what a session `says`: the text
//! of a line of a transcript after a 1 when it went to standard output and a 2
//! when it went to standard error, in their order, and a `\` after a text
//! without its last line break.
//!
//! `TestReplExport` (cmd/nomi) writes what Go's REPL says for the same scripts to
//! the directory that `NOMI_REPL_EXPORT` names, and the test then requires that:
//!
//! ```sh
//! NOMI_REPL_EXPORT=<an empty directory> go test ./cmd/nomi -run '^TestReplExport$' -count=1
//! NOMI_REPL_EXPORT=<it> cargo test --release --manifest-path rust/Cargo.toml -p nomi-cli --test repl -- --nocapture
//! ```
//!
//! `differ.txt` lists the scripts whose transcripts differ from Go's, each with
//! its reason. `NOMI_REPL_ONLY=<text>` runs only the scripts whose names hold the
//! text, and prints what each that differs says.

use std::collections::BTreeSet;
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
use sources::Answer;

const DIFFER: &str = include_str!("differ.txt");

/// What went to each stream, in order.
type Written = Vec<(Standard, Vec<u8>)>;

/// What a session over `script` in the directory `at` says, as `TestReplExport`
/// writes it.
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
    let of_go = std::env::var_os("NOMI_REPL_EXPORT");
    let only = std::env::var("NOMI_REPL_ONLY").unwrap_or_default();
    let mut listed = BTreeSet::new();
    if of_go.is_some() {
        let list = DIFFER.lines();
        let list = list.filter(|x| !x.is_empty() && !x.starts_with('#'));
        let name = |x: &'static str| x.split_once(": ").expect("a name and a reason").0;
        listed.extend(list.map(name).filter(|x| x.contains(&only)));
    }
    let cases = sources::cases("repl.txt");
    let (mut same, mut differs) = (0, BTreeSet::new());
    let mut wrong = sources::Corrections::new();
    for (i, case) in cases.iter().enumerate() {
        if !case.name.contains(&only) {
            continue;
        }
        let export = of_go.as_ref().map(|dir| {
            let path = Path::new(dir).join(format!("{i}.txt"));
            Answer::Text(std::fs::read(path).expect("a transcript of each script"))
        });
        let want = export.as_ref().unwrap_or(&case.answers["says"]);
        let at = directory(&i.to_string());
        let own = transcript(&case.source, &at);
        let _ = std::fs::remove_dir_all(&at);
        if want.is(own.as_bytes()) {
            same += 1;
            continue;
        }
        if !only.is_empty() || !listed.contains(&*case.name) {
            want.show(case, "says", own.as_bytes());
            println!("--- it says\n{own}---");
        }
        differs.insert(&*case.name);
        let says = ("says".to_string(), Some(own.into_bytes()));
        wrong.insert(case.number, [says].into());
    }
    println!(
        "{same} transcripts are the same, and {} differ",
        differs.len()
    );
    if sources::correct("NOMI_REPL_EXPORT", "repl.txt", wrong) {
        return;
    }
    assert_eq!(
        differs, listed,
        "the transcripts that differ, and those listed"
    );
}
