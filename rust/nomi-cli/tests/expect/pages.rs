//! The pages of the tour, each held to what its blocks do (`TestTourDoctests`
//! in vmhost).
//!
//! What a block shows before a reader runs it is written in the page, in a
//! comment right after the block:
//!
//! ````text
//! ```nomi-run
//! fn main()
//!     dbg 1
//! end
//! ```
//! <!-- expect
//! dbg line 2: 1 = 1
//! -->
//! ````
//!
//! So a page is its own golden file: its record is its text, with the comment
//! of each block as the block's run writes it. A block is compiled and run by
//! `nomi_web::run`, which is what the page's own module runs it with.
//!
//! | Module | What it has |
//! |---|---|
//! | [`rules`] | what a block's words ask of it, which needs no run |
//! | [`shown`] | what a block shows: what it prints, its tests' report, and what it draws and sounds |
//! | [`lessons`] | the tasks that a reader finishes |
//! | [`notes`] | what a lesson says of an error |
//!
//! The cheat sheet's page is made from `docs/cheatsheet.md`
//! (`rust/nomi-docgen`), so that is what is read and written in its place.

pub mod lessons;
mod notes;
mod rules;
pub mod shown;

use std::collections::BTreeMap;
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};

use nomi_docgen::markdown::{fences, Fence};

use crate::commands::{below, name_of};
use crate::records::{Golden, Record};
use crate::tour::{in_a_directory, RUNS};
use shown::Runner;

/// Where the pages are, from the root of the repository.
pub const DIR: &str = "tour/src/content/docs";

const CHEAT_SHEET: &str = "cheat-sheet.md";

/// The line that says where a step of a chapter changes its program.
const EDIT_HERE: &str = "<!-- edit here -->";

/// The language of the fence that has the program after that step.
const STEP: &str = "nomi-step";

/// The words that may follow the language of a block that runs.
pub const ERROR: &str = "error";
const NO_RUN: &str = "no-run";
const COMPILE_ONLY: &str = "compile-only";
pub const MANUAL: &str = "manual";
const LESSON: &str = "lesson";
const PREDICT: &str = "predict";
const BUILD: &str = "build";
const FRAME: &str = "frame";
const READ_ONLY: &str = "read-only:";
const TOOL: &str = "tool:";

/// A block of a page.
pub struct Block<'p> {
    pub fence: Fence<'p>,
    /// The lines of the page, from 0, that the comment after it is on. There is
    /// none of a block with no comment.
    at: Range<usize>,
}

impl Block<'_> {
    pub fn is(&self, language: &str) -> bool {
        self.fence.language() == language
    }

    /// The words after its language.
    fn words(&self) -> &[&str] {
        self.fence.info.get(1..).unwrap_or_default()
    }

    pub fn has(&self, word: &str) -> bool {
        self.words().contains(&word)
    }

    /// What follows `start` in each of its words that starts so.
    fn all_of<'b>(&'b self, start: &'b str) -> impl Iterator<Item = &'b str> {
        self.words()
            .iter()
            .filter_map(move |x| x.strip_prefix(start))
    }

    /// The packages and the names of its tools.
    pub fn tools(&self) -> impl Iterator<Item = (&str, &str)> {
        self.all_of(TOOL).filter_map(|x| x.split_once('/'))
    }

    pub fn is_lesson(&self) -> bool {
        self.is(RUNS) && self.has(LESSON)
    }

    /// Whether it is compiled and not run.
    pub fn only_compiles(&self) -> bool {
        self.has(NO_RUN) || self.has(COMPILE_ONLY)
    }
}

/// A line that says where a step is.
struct Marker {
    line: usize,
    /// The block before it, by its place among the page's.
    after: Option<usize>,
    /// The fence with the program after the step, when one follows.
    step: Option<usize>,
}

pub struct Page<'p> {
    lines: Vec<&'p str>,
    pub blocks: Vec<Block<'p>>,
    markers: Vec<Marker>,
}

impl<'p> Page<'p> {
    pub fn read(text: &'p str) -> Page<'p> {
        let lines: Vec<&str> = text.split('\n').collect();
        let is = |at: usize, what: &str| lines.get(at).is_some_and(|x| x.trim() == what);
        let block = |fence: Fence<'p>| {
            let from = fence.end.min(lines.len());
            let to = match is(from, "<!-- expect") {
                true => { from..lines.len() }.find(|x| is(*x, "-->")),
                false => None,
            };
            let at = from..to.map_or(from, |x| x + 1);
            Block { fence, at }
        };
        let blocks: Vec<Block> = fences(text).into_iter().map(block).collect();
        let is_code = |line| {
            let mut fences = blocks.iter().map(|x| &x.fence);
            fences.any(|x| (x.line..=x.end).contains(&line))
        };
        let marked = (0..lines.len()).filter(|x| is(*x, EDIT_HERE) && !is_code(x + 1));
        let markers = marked.map(|at| {
            let next = (at + 1..lines.len()).find(|x| !lines[*x].trim().is_empty());
            let is_next = |x: &Block| Some(x.fence.line) == next.map(|x| x + 1) && x.is(STEP);
            Marker {
                line: at + 1,
                after: blocks.iter().rposition(|x| x.fence.end <= at),
                step: blocks.iter().position(is_next),
            }
        });
        Page {
            markers: markers.collect(),
            lines: lines.clone(),
            blocks,
        }
    }

    /// The first block below `block` that `is` accepts.
    fn below(&self, block: &Block, is: impl Fn(&Block) -> bool) -> Option<&Block<'p>> {
        let mut below = self
            .blocks
            .iter()
            .filter(|x| x.fence.line > block.fence.line);
        below.find(|x| is(x))
    }

    /// The lines of the comment after a block.
    pub fn recorded(&self, block: &Block) -> &[&'p str] {
        let at = block.at.start + 1..block.at.end.saturating_sub(1);
        self.lines.get(at).unwrap_or_default()
    }

    /// The build block that a marker belongs to: the nearest above it.
    fn build_of(&self, marker: &Marker) -> Option<&Block<'p>> {
        let above = &self.blocks[..=marker.after?];
        above.iter().rfind(|x| x.is(RUNS) && x.has(BUILD))
    }

    /// Its text with, for each block of `shown`, by its place, a comment that
    /// holds that text, or none where it is empty.
    fn with(&self, shown: &BTreeMap<usize, String>) -> String {
        let mut out: Vec<&str> = Vec::new();
        let mut at = 0;
        for (i, text) in shown {
            let of = &self.blocks[*i].at;
            out.extend(&self.lines[at..of.start]);
            at = of.end;
            let text = text.trim_end_matches('\n');
            if !text.is_empty() {
                out.push("<!-- expect");
                out.extend(text.split('\n'));
                out.push("-->");
            }
        }
        out.extend(&self.lines[at..]);
        out.join("\n")
    }
}

/// The file that the page `name` is written in.
fn file_of(repository: &Path, dir: &Path, name: &str) -> PathBuf {
    match name {
        CHEAT_SHEET => repository.join("docs/cheatsheet.md"),
        _ => dir.join(name),
    }
}

fn record(text: String) -> Record {
    let cases = fences(&text).into_iter().filter(|x| x.language() == RUNS);
    Record {
        program: None,
        exit: 0,
        cases: cases.count(),
        transcript: text,
    }
}

/// The pages below `dir` that have a block that runs, as they are written.
pub fn read(repository: &Path, dir: &Path) -> Result<Golden, String> {
    let mut records = BTreeMap::new();
    for path in below(dir)? {
        let name = name_of(dir, &path).filter(|x| x.ends_with(".md") || x.ends_with(".mdx"));
        let Some(name) = name else { continue };
        let text = fs::read_to_string(file_of(repository, dir, &name));
        let record = record(text.map_err(|why| format!("{name}: {why}"))?);
        if record.cases > 0 {
            records.insert(name, record);
        }
    }
    let head = String::new();
    Ok(Golden { head, records })
}

/// Writes the pages below `dir` that are not as `golden` has them.
pub fn write(repository: &Path, dir: &Path, golden: Golden) -> Result<(), String> {
    for (name, record) in golden.records {
        let path = file_of(repository, dir, &name);
        let failed = |why| format!("{name}: {why}");
        if fs::read_to_string(&path).map_err(failed)? != record.transcript {
            fs::write(&path, record.transcript).map_err(failed)?;
        }
    }
    Ok(())
}

/// The page of `text` as the runs of its blocks write it, or what is wrong with
/// each block that is not what its words say.
pub fn run(text: &str) -> Result<Record, String> {
    let page = Page::read(text);
    nomi_compile::compiler::register();
    let (shown, wrong) = in_a_directory(|root| Ok(hold(&page, &Runner { root })))?;
    match wrong.is_empty() {
        true => Ok(record(page.with(&shown))),
        false => Err(wrong.join("\n")),
    }
}

/// What each block of a page shows, by its place, and what is wrong.
fn hold(page: &Page, runner: &Runner) -> (BTreeMap<usize, String>, Vec<String>) {
    let mut wrong = rules::broken(page);
    let mut all = BTreeMap::new();
    for (i, block) in page.blocks.iter().enumerate() {
        let shown = match block.fence.language() {
            RUNS if block.has(LESSON) => lessons::shown(page, block, runner),
            RUNS => runner.shown(block),
            STEP => runner.compiles(&block.fence.text).map(|()| String::new()),
            lessons::SOLUTION => lessons::goal(page, block, runner),
            _ => continue,
        };
        // The comment ends at the first line that says so.
        let is_whole = |x: &String| !x.contains("-->");
        match shown {
            Ok(shown) if is_whole(&shown) => drop(all.insert(i, shown)),
            Ok(_) => wrong.push(format!(
                "line {}: what it shows has `-->`, which ends the comment that holds it",
                block.fence.line
            )),
            Err(why) => wrong.push(format!("line {}: {why}", block.fence.line)),
        }
    }
    (all, wrong)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_is_written_with_what_its_blocks_show() {
        let text = "a\n```nomi-run\nx\n```\n<!-- expect\n1\n-->\nb\n```nomi-run\ny\n```\nc\n";
        let page = Page::read(text);
        let shown =
            |all: [&str; 2]| page.with(&all.map(str::to_string).into_iter().enumerate().collect());
        assert_eq!(shown(["1\n", ""]), text);
        assert_eq!(
            shown(["", "2\n3\n"]),
            "a\n```nomi-run\nx\n```\nb\n```nomi-run\ny\n```\n<!-- expect\n2\n3\n-->\nc\n"
        );
    }
}
