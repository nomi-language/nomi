//! Looks for a text that ends the checker, or an editor's questions about it,
//! with a panic or without stack.
//!
//! Each text is a tracked Nomi file cut before a token, as a file is while it
//! is typed. The files and the tokens are a fixed sample at equal steps, so
//! every run checks the same texts. Nothing is said of the answers.
//!
//! A panic fails the test and names each text that has one, as
//! `<file>:<bytes>`. A thread that runs out of stack ends the process, whose
//! last words name the thread, which has the same name.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::thread;

use nomi_check::program::Label;
use nomi_query::{
    definition, frames_at, label_at, meaning_at, name_at, names_at, nodes_at, spell_type, uses_of,
};
use nomi_syntax::lexer::lex;
use nomi_syntax::token::Pos;

use crate::broken::{checked, STACK};

/// One file in this many is cut.
const FILES: usize = 5;

/// The most places at which one file is cut.
const CUTS: usize = 40;

/// The tracked Nomi files that the hunt cuts.
fn sample() -> Vec<String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut list = Command::new("git");
    list.arg("-C").arg(&root).args(["ls-files", "*.nomi"]);
    let out = list.output().expect("git lists the files").stdout;
    let out = String::from_utf8(out).expect("the paths are text");
    out.lines().step_by(FILES).map(str::to_string).collect()
}

/// Where each token of `text` starts, in bytes, but for the first.
fn starts(text: &str) -> BTreeSet<usize> {
    let lines: Vec<usize> = std::iter::once(0)
        .chain(text.match_indices('\n').map(|x| x.0 + 1))
        .collect();
    let tokens = lex(text.as_bytes());
    let known = tokens.iter().filter(|x| x.pos.is_known());
    let starts = known.filter_map(|x| {
        let line = lines.get(x.pos.line as usize - 1)?;
        Some(line + x.pos.col as usize - 1)
    });
    starts
        .filter(|&x| x > 0 && x <= text.len() && text.is_char_boundary(x))
        .collect()
}

/// Checks `text` and asks everything there is to ask where it ends.
fn ask(text: &str) {
    let (sources, program, file) = checked(text);
    let source = &sources[file];
    let last = text.rfind('\n').map_or(0, |x| x + 1);
    let line = text.matches('\n').count() + 1;
    let end = Pos::new(line as u32, (text.len() - last) as u32 + 1);
    // The place after the last name is that name's too.
    let before = text.trim_end();
    let of = before.rfind('\n').map_or(0, |x| x + 1);
    let line = before.matches('\n').count() + 1;
    let name = Pos::new(line as u32, (before.len() - of) as u32);
    for pos in [end, name] {
        name_at(source, pos);
        nodes_at(source, pos);
        frames_at(&program, file, pos);
        names_at(&program, file, pos);
        if let Some(named) = meaning_at(&program, &sources, file, pos) {
            definition(&program, named.means);
            uses_of(&program, named.means);
        }
        if let Some(Label::Field(x)) = label_at(&program, &sources, file, pos) {
            uses_of(&program, x.means);
        }
    }
    let locals = program.locals.iter().map(|x| x.1);
    for local in locals.filter(|x| x.file == file) {
        if let Some(ty) = local.ty {
            spell_type(&program, &sources, file, ty);
        }
    }
    for found in &program.diagnostics {
        found.problem.message(&program);
    }
}

/// Runs `check` on each of `names`, several at a time.
fn each(names: &[String], check: impl Fn(&str) + Sync) {
    let next = AtomicUsize::new(0);
    thread::scope(|scope| {
        for _ in 0..thread::available_parallelism().map_or(1, usize::from) {
            scope.spawn(|| {
                while let Some(name) = names.get(next.fetch_add(1, Ordering::Relaxed)) {
                    check(name);
                }
            });
        }
    });
}

#[test]
fn no_cut_text_panics() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let files = sample();
    let failed = Mutex::new(BTreeSet::new());
    let cuts = Mutex::new(0);
    each(&files, |name| {
        let text = fs::read_to_string(root.join(name)).expect("a tracked file");
        let starts = starts(&text);
        let step = starts.len().div_ceil(CUTS).max(1);
        for &at in starts.iter().step_by(step) {
            let cut = text[..at].to_string();
            let thread = thread::Builder::new()
                .name(format!("{name}:{at}"))
                .stack_size(STACK);
            let thread = thread.spawn(move || ask(&cut));
            if thread.expect("a thread").join().is_err() {
                let mut failed = failed.lock().expect("no other panic");
                failed.insert(format!("{name}:{at}"));
            }
            *cuts.lock().expect("no other panic") += 1;
        }
    });
    let (failed, cuts) = (failed.into_inner(), cuts.into_inner());
    println!("{} files, {cuts:?} cuts", files.len());
    let failed = failed.expect("no other panic");
    assert!(failed.is_empty(), "{} panics: {failed:#?}", failed.len());
}
