//! The records of the tour's blocks, each run as the site runs it: the program
//! and then its tests, over files in memory and a display with no window
//! (`internal/doctest` and `vmhost/marked.go`). `nomi_web::block` has the files
//! of a block, with the packages of the site's that it names.

use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use nomi_compile::cases::declares;
use nomi_compile::command::on_its_own_stack;
use nomi_compile::command::program::{checked, read, For, Unmade};
use nomi_host::{Display, FileSystem};
use nomi_report::Reporter;
use nomi_vm::{run_on, run_unit, Clock, Host, Outcome, Program, Unit};
use nomi_web::block::Block;

use crate::commands::{below, name_of};
use crate::records::Record;
use crate::{Source, Sources};

/// The language of a block that the page runs.
const RUNS: &str = "nomi-run";

/// The words after it of a block with no record: one that fails on purpose,
/// one whose output is another each time, and one that the site cannot run.
const NOT_RECORDED: [&str; 3] = ["error", "no-run", "compile-only"];

/// How many ticks a program that draws sees before its display closes
/// (`TourTicks` in internal/stdcanvas).
const TICKS: u64 = 30;

/// Where a program finds the block's files (`BlockRoot` in internal/stdio).
const WORK: &str = "/work";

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
    let mut out = Vec::new();
    let mut lines = page.split('\n').zip(1..);
    while let Some((line, at)) = lines.next() {
        let Some(info) = line.trim().strip_prefix("```") else {
            continue;
        };
        let body = lines.by_ref().map(|x| x.0);
        let body: Vec<&str> = body.take_while(|x| x.trim() != "```").collect();
        let mut words = info.split_whitespace();
        if words.next() == Some(RUNS) && !words.any(|x| NOT_RECORDED.contains(&x)) {
            out.push((at, body.join("\n")));
        }
    }
    out
}

static BLOCKS: AtomicUsize = AtomicUsize::new(0);

/// The record of the block `source`.
pub fn run(source: &str) -> Result<Record, String> {
    let i = BLOCKS.fetch_add(1, Ordering::Relaxed);
    let name = format!("nomi-expect-{}-block-{i}", std::process::id());
    let root = std::env::temp_dir().join(name);
    let made = fs::create_dir_all(&root).and_then(|()| root.canonicalize());
    let root = made.map_err(|why| why.to_string())?;
    let record = on_its_own_stack(|| run_below(source, &root));
    let _ = fs::remove_dir_all(&root);
    record.unwrap_or_else(|why| Err(why.to_string()))
}

fn run_below(source: &str, root: &Path) -> Result<Record, String> {
    let block = Block::read(source)?;
    if let Some(why) = block.refused {
        return Err(why);
    }
    let failed = |why: std::io::Error| format!("its files are not written: {why}");
    block.write(root).map_err(failed)?;
    let load = |x: &String| Loaded::of(&root.join(x), root).map_err(|why| why.lines());
    let entry = load(&block.entry)?;
    let tests: Vec<Loaded> = block.tests.iter().map(load).collect::<Result<_, _>>()?;

    let is_tested = entry.has_tests || !tests.is_empty();
    let cases = usize::from(is_tested);
    let (display, files) = (Display::idle(TICKS), files_of(&block));
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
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
    for (i, loaded) in std::iter::once(&entry).chain(&tests).enumerate() {
        if !loaded.has_tests {
            continue;
        }
        let unit = Unit {
            program: loaded.program.clone(),
            main: false,
            label: String::new(),
            // The program's own tests find what it wrote.
            files: if i == 0 {
                files.clone()
            } else {
                files_of(&block)
            },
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

/// The file system that a run of the block starts from.
fn files_of(block: &Block) -> Arc<FileSystem> {
    let files = block.data().into_iter();
    let files: Vec<_> = files
        .map(|(path, held)| (format!("{WORK}/{path}"), held))
        .collect();
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let now = now.map_or(0, |x| x.as_nanos() as i64);
    let cwd = format!("{WORK}/{}", block.dir);
    FileSystem::memory(cwd.trim_end_matches('/'), now, &files)
}

/// Why a run did not get to its end.
fn ended(outcome: &Outcome) -> String {
    outcome.end().1.unwrap_or_else(|| "it ended".to_string())
}

/// A program of a block's: the one it runs, or a test file's.
struct Loaded {
    program: Arc<Program>,
    has_main: bool,
    has_tests: bool,
}

impl Loaded {
    /// The one that starts in the file at `path`, which it names from `root`.
    fn of(path: &Path, root: &Path) -> Result<Loaded, Unmade> {
        let checked = read(path).and_then(checked)?;
        let sources = &checked.loaded.sources;
        let has_tests = sources.entry.is_some_and(|x| declares(&sources[x].tree));
        let has_main = checked.loaded.require_main("run").is_ok();
        let named = |x: &Path| x.strip_prefix(root).map_or(x, |x| x).display().to_string();
        let (image, missing) = checked.image(&named, For::Check)?;
        if !missing.is_empty() {
            let all = missing.into_iter().map(|x| x.error).collect();
            return Err(Unmade::Errors(all));
        }
        let region = image.region()?;
        let program = Program::of(image.image, &region);
        let program = program.map_err(|halt| ended(&halt.into()))?;
        Ok(Loaded {
            program: Arc::new(program),
            has_main,
            has_tests,
        })
    }
}
