//! What the check of an edited file alone says, against what the check of its
//! whole program says of it.
//!
//! The first is published before the second (`nomi_lsp::checker`), so it may
//! leave out a problem and may not make one up. The programs are those of the
//! repository with more than one file. Each file loses a line, one of three
//! ways, and is checked both ways. The first check takes the trees of the
//! program before the edit, as the server's does. A plain run takes a few of these edits, and
//! `NOMI_LSP_EARLY=1` all of them, which prints what is left out, by code.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use nomi_check::source::Stop;
use nomi_compile::load::Reading;
use nomi_compile::std::locale_data;
use nomi_lsp::diagnostics::Shown;
use nomi_lsp::index;
use nomi_lsp::library::Library;
use nomi_lsp::view::{Unchecked, View};
use nomi_project::Settings;
use serde_json::Value;

/// About how many edits a plain run takes.
const SOME: usize = 24;

/// Does `work` in the room that the server's own threads have.
fn roomy(work: impl FnOnce() + Send + 'static) {
    let thread = std::thread::Builder::new().stack_size(256 << 20);
    if let Err(why) = thread.spawn(work).expect("a thread").join() {
        std::panic::resume_unwind(why);
    }
}

fn no_edit() -> (&'static Path, &'static str) {
    (Path::new(""), "")
}

/// The program that starts in `entry`, with `text` in the file at `edited`.
fn checked(
    library: &Arc<Library>,
    entry: &Path,
    (edited, text): (&Path, &str),
    only: Option<&Path>,
    kept: Option<&View>,
) -> Option<View> {
    let reading = Reading {
        settings: Settings::of_command(locale_data),
        bound: None,
        text: &|path| match path == edited {
            true => Ok(text.to_string()),
            false => fs::read_to_string(path),
        },
        takes_broken: true,
        kept: kept.map(|x| &x.sources),
    };
    let entries = [entry.to_path_buf()];
    let never: Stop = Arc::new(|| false);
    View::check(library, &entries, &reading, only, &never).ok()
}

fn said(view: &View, path: &Path, said: Option<&[Value]>) -> Vec<Value> {
    let shown = Shown {
        view,
        takes_related: true,
        said,
    };
    view.file(path).map_or(Vec::new(), |x| shown.of(x, None))
}

/// Each edit: where the program starts, the file, and its text then.
fn edits(library: &Arc<Library>) -> Vec<(PathBuf, PathBuf, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let root = root.canonicalize().expect("the repository is there");
    let dirs = ["lib", "tests", "benchmarks"].map(|x| root.join(x));
    let mut out = Vec::new();
    for entry in dirs.iter().flat_map(|x| index::files(x)) {
        let Some(whole) = checked(library, &entry, no_edit(), None, None) else {
            continue;
        };
        if whole.paths.len() == 1 {
            continue;
        }
        // Every other file starts a program of its own.
        let is_main = entry.ends_with("main.nomi");
        for path in whole.paths.values().filter(|x| is_main || **x == entry) {
            let text = fs::read_to_string(path).expect("a file of the program");
            let lines: Vec<&str> = text.split_inclusive('\n').collect();
            for at in [lines.len() / 3, lines.len() / 2, lines.len() * 2 / 3] {
                let kept = lines.iter().enumerate().filter(|x| x.0 != at);
                let edited = kept.map(|x| *x.1).collect();
                out.push((entry.clone(), path.clone(), edited));
            }
        }
    }
    out
}

#[test]
fn an_early_check_makes_nothing_up() {
    let work = || {
        let library = Library::load().map_err(|x| x.to_string());
        let library = Arc::new(library.expect("std is read"));
        let all = edits(&library);
        let is_all = std::env::var_os("NOMI_LSP_EARLY").is_some();
        let step = if is_all { 1 } else { all.len() / SOME };
        let (mut count, mut same) = (0, 0);
        let mut left_out = BTreeMap::<String, usize>::new();
        let mut made_up = Vec::new();
        let mut before: Option<(&PathBuf, View)> = None;
        for (entry, path, text) in all.iter().step_by(step.max(1)) {
            if before.as_ref().is_none_or(|x| x.0 != entry) {
                let view = checked(&library, entry, no_edit(), None, None);
                before = view.map(|x| (entry, x));
            }
            let kept = before.as_ref().map(|x| &x.1);
            let check = |only, kept| checked(&library, entry, (path, text), only, kept);
            let (Some(whole), Some(early)) = (check(None, None), check(Some(path), kept)) else {
                panic!("{} is read", entry.display());
            };
            let whole = said(&whole, path, None);
            let early = said(&early, path, Some(&[]));
            count += 1;
            same += usize::from(whole == early);
            for x in whole.iter().filter(|x| !early.contains(x)) {
                let code = x["code"].as_str().unwrap_or("no code");
                *left_out.entry(code.into()).or_default() += 1;
            }
            for x in early.iter().filter(|x| !whole.contains(x)) {
                made_up.push(format!("{}: {x}", path.display()));
            }
        }
        println!("{count} edits, {same} the same; left out: {left_out:?}");
        assert!(count >= SOME, "{count} edits");
        assert!(made_up.is_empty(), "{}", made_up.join("\n"));
    };
    roomy(work);
}

/// A check asks between its files whether anything wants it still, and gives
/// no program once nothing does.
#[test]
fn a_check_that_nothing_wants_ends() {
    let work = || {
        let library = Library::load().map_err(|x| x.to_string());
        let library = Arc::new(library.expect("std is read"));
        let entry =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../lib/sql/examples/shop/main.nomi");
        let reading = Reading {
            settings: Settings::of_command(locale_data),
            bound: None,
            text: &|path| fs::read_to_string(path),
            takes_broken: true,
            kept: None,
        };
        let entries = std::slice::from_ref(&entry);
        // How often a check asks when nothing wants it after `most` times, and
        // whether it gives a program.
        let check = |most: usize| {
            let asked = Arc::new(AtomicUsize::new(0));
            let of_stop = asked.clone();
            let stop: Stop = Arc::new(move || of_stop.fetch_add(1, Ordering::Relaxed) >= most);
            let view = View::check(&library, entries, &reading, None, &stop);
            let is_stopped = matches!(view, Err(Unchecked::Stopped));
            (asked.load(Ordering::Relaxed), is_stopped)
        };
        let (all, is_stopped) = check(usize::MAX);
        assert!(!is_stopped);
        assert!(all > 5, "it asks {all} times");
        for most in 0..all {
            let (asked, is_stopped) = check(most);
            assert!(is_stopped, "after {most} of {all}");
            // The loop over the files, what follows it, and the check itself.
            assert!(asked <= most + 3, "{asked} after {most} of {all}");
        }
    };
    roomy(work);
}
