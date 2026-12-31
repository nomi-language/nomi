//! The records of the tour's blocks, each run as the site runs it: the program
//! and then its tests, over files in memory and a display with no window
//! (`internal/doctest` and `vmhost/marked.go`). `nomi_web::run` compiles a
//! block, with the packages of the site's that it names.
//!
//! What a block draws is no part of its record, which has what goes to the
//! standard error apart. The page's own text has the rest
//! ([`crate::pages`]).

use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use nomi_compile::command::on_its_own_stack;
use nomi_compile::command::program::Unmade;
use nomi_docgen::markdown::{fences, Fence};
use nomi_host::Display;
use nomi_report::Reporter;
use nomi_vm::{run_on, run_unit, Clock, Host, Outcome, Unit};
use nomi_web::run::{Made, Ready};
use nomi_web::screen::TICKS;

use crate::commands::{below, name_of};
use crate::records::Record;
use crate::{Source, Sources};

/// The language of a block that the page runs.
pub const RUNS: &str = "nomi-run";

/// The words after it of a block with no record: one that fails on purpose,
/// one whose output is another each time, and one that the site cannot run.
const NOT_RECORDED: [&str; 3] = ["error", "no-run", "compile-only"];

/// Each block of the pages below `root` that has a record.
pub fn blocks(root: &Path) -> Result<Sources, String> {
    let mut out = Sources::new();
    for path in below(root)? {
        let page = name_of(root, &path).filter(|x| x.ends_with(".md") || x.ends_with(".mdx"));
        let Some(page) = page else { continue };
        let text = fs::read_to_string(&path).map_err(|why| format!("{page}: {why}"))?;
        for (line, block) in recorded(&text) {
            out.insert(format!("{page}:L{line}"), Source::Block(block));
        }
    }
    Ok(out)
}

/// The text of each block of a page that has a record, with the line that its
/// fence is on.
fn recorded(page: &str) -> Vec<(usize, String)> {
    let is_recorded =
        |x: &Fence| x.language() == RUNS && !x.info.iter().any(|word| NOT_RECORDED.contains(word));
    let all = fences(page).into_iter().filter(is_recorded);
    all.map(|x| (x.line, x.text)).collect()
}

static DIRECTORIES: AtomicUsize = AtomicUsize::new(0);

/// What `of` answers, given a directory of its own that is there until then, on
/// a thread with room for the compiler.
pub fn in_a_directory<T: Send>(
    of: impl FnOnce(&Path) -> Result<T, String> + Send,
) -> Result<T, String> {
    let i = DIRECTORIES.fetch_add(1, Ordering::Relaxed);
    let name = format!("nomi-expect-{}-block-{i}", std::process::id());
    let root = std::env::temp_dir().join(name);
    let made = fs::create_dir_all(&root).and_then(|()| root.canonicalize());
    let root = made.map_err(|why| why.to_string())?;
    let answer = on_its_own_stack(|| of(&root));
    let _ = fs::remove_dir_all(&root);
    answer.unwrap_or_else(|why| Err(why.to_string()))
}

/// The record of the block `source`.
pub fn run(source: &str) -> Result<Record, String> {
    in_a_directory(|root| run_below(source, root))
}

fn run_below(source: &str, root: &Path) -> Result<Record, String> {
    let ready = Ready::of(root, source)?;
    let entry = ready.main();
    let is_tested = ready.has_tests();
    let cases = usize::from(is_tested);
    let (display, files) = (Display::idle(TICKS), ready.files());
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    for made in ready.programs() {
        lowered(made)?;
    }
    if entry.has_main {
        let host = Host {
            files: files.clone(),
            display: Some(display.clone()),
            ..Host::default()
        };
        let ran = run_on(&entry.program, u64::MAX, Clock::Real, host);
        stdout.extend(ran.output.stdout);
        stderr.extend(ran.output.stderr);
        let (exit, why) = ran.outcome.end();
        if let Some(why) = why {
            stderr.extend(format!("{why}\n").bytes());
        }
        if exit != 0 {
            return Record::new(1, cases, &stdout, &stderr);
        }
    }
    let mut ran = Vec::new();
    for (i, made) in ready.programs().iter().enumerate() {
        if !made.has_tests {
            continue;
        }
        let unit = Unit {
            program: made.program.clone(),
            main: false,
            label: String::new(),
            // The program's own tests find what it wrote.
            files: if i == 0 { files.clone() } else { ready.files() },
            display: Some(display.clone()),
            stopper: Default::default(),
        };
        let all = run_unit(&unit, None, None, u64::MAX, Clock::Real);
        let all = all.map_err(|x| ended(&x.outcome))?;
        stdout.extend(all.output.stdout);
        stderr.extend(all.output.stderr);
        ran.extend(all.cases);
    }
    let mut is_failure = false;
    if is_tested {
        let mut reporter = Reporter::new(&mut stdout, false);
        reporter.cases("", &ran);
        is_failure = reporter.summary();
    }
    Record::new(is_failure.into(), cases, &stdout, &stderr)
}

/// Whether the compiler lowers all of a program.
pub fn lowered(made: &Made) -> Result<(), String> {
    match made.missing.is_empty() {
        true => Ok(()),
        false => Err(Unmade::Errors(made.missing.clone()).lines()),
    }
}

/// Why a run did not get to its end.
pub fn ended(outcome: &Outcome) -> String {
    outcome.end().1.unwrap_or_else(|| "it ended".to_string())
}
