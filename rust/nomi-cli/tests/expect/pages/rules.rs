//! What the words of a block, and the lines and the fences around it, ask of
//! the page. Nothing is compiled or run for it. That each word is one that the
//! page knows is held for every document at once (`rust/nomi-repo`).

use nomi_regex::Regex;
use nomi_syntax::ast::NodeKind;
use nomi_syntax::lexer::lex;
use nomi_syntax::parser::parse_all;
use nomi_web::block::{self, sections};

use super::lessons::{self, unlike};
use super::{Block, Page, BUILD, COMPILE_ONLY, EDIT_HERE, ERROR, FRAME, LESSON, MANUAL, NO_RUN};
use super::{PREDICT, READ_ONLY, STEP, TOOL};
use crate::tour::RUNS;

/// What is wrong with a page, each with its line.
pub fn broken(page: &Page) -> Vec<String> {
    let mut out = Vec::new();
    for block in page.blocks.iter().filter(|x| x.is(RUNS)) {
        let mut all = of_words(block);
        if block.is_lesson() {
            all.extend(lessons::refusal(page, block));
        }
        let line = block.fence.line;
        out.extend(all.into_iter().map(|x| format!("line {line}: {x}")));
    }
    out.extend(of_steps(page));
    out
}

fn of_words(block: &Block) -> Vec<String> {
    let mut out = Vec::new();
    let clashes = [
        // The page shows the record of a predict block when a reader asks for it.
        (PREDICT, &[LESSON, ERROR, NO_RUN, COMPILE_ONLY, MANUAL][..]),
        // The page takes the editor of a build block to each step.
        (BUILD, &[LESSON, PREDICT, COMPILE_ONLY, ERROR]),
        // A tool runs before the block does.
        (TOOL, &[LESSON, NO_RUN, COMPILE_ONLY]),
    ];
    for (word, others) in clashes {
        let is_there = block.words().iter().any(|x| match word {
            TOOL => x.starts_with(TOOL),
            _ => *x == word,
        });
        for other in others.iter().filter(|x| is_there && block.has(x)) {
            out.push(format!("a block is not both {word} and {other}"));
        }
    }
    if block.has(FRAME) && !has_main(&block.fence.text) {
        out.push("a frame block has no `fn main`, whose first and last lines it mutes".to_string());
    }
    let named: Vec<&str> = files_of(&block.fence.text);
    for glob in block.all_of(READ_ONLY) {
        let matched: Vec<&&str> = named.iter().filter(|x| matches(glob, x)).collect();
        if matched.is_empty() {
            out.push(format!(
                "{READ_ONLY}{glob} is the glob of no file of the block"
            ));
        }
        for name in matched.iter().filter(|x| x.ends_with(".nomi")) {
            out.push(format!(
                "{READ_ONLY}{glob} is the glob of {name}, which is code"
            ));
        }
    }
    out
}

/// The names of the files of a source, in order.
pub fn files_of(source: &str) -> Vec<&str> {
    sections(source).iter().map(|x| x.name).collect()
}

/// Whether the program of a block has a `main`.
fn has_main(source: &str) -> bool {
    let is_main = |x: &NodeKind| matches!(x, NodeKind::FuncDef(x) if &*x.name == "main");
    block::Block::read(source).is_ok_and(|block| {
        let nodes = parse_all(&lex(&block.files[&block.entry]));
        nodes.is_ok_and(|x| x.iter().any(|x| is_main(&x.kind)))
    })
}

/// Whether `glob`, in which `*` and `?` stand for what has no `/`, is one of
/// `name` (Go's `path.Match`, but for its classes, which no page has).
pub fn matches(glob: &str, name: &str) -> bool {
    let part = |c: char| match c {
        '*' => "[^/]*".to_string(),
        '?' => "[^/]".to_string(),
        c if c.is_ascii_alphanumeric() || c == '/' || !c.is_ascii() => c.to_string(),
        c => format!("\\{c}"),
    };
    let pattern: String = glob.chars().map(part).collect();
    Regex::compile(&format!("^{pattern}$")).is_ok_and(|x| x.contained_in(name))
}

/// What is wrong with the lines that say where the steps of a chapter are, and
/// with the programs after them.
fn of_steps(page: &Page) -> Vec<String> {
    let mut out = Vec::new();
    let mut placed = Vec::new();
    for marker in &page.markers {
        let line = marker.line;
        let Some(build) = page.build_of(marker) else {
            out.push(format!(
                "line {line}: no build block is above {EDIT_HERE}, which brings its editor there"
            ));
            continue;
        };
        if let Some(step) = marker.step {
            placed.push(step);
            let step = &page.blocks[step].fence;
            if let Some(why) = unlike(&build.fence.text, &step.text) {
                out.push(format!(
                    "line {}: the program after a step is not the build block's: {why}",
                    step.line
                ));
            }
        }
    }
    for (i, block) in page.blocks.iter().enumerate() {
        if block.is(STEP) && !placed.contains(&i) {
            out.push(format!(
                "line {}: a {STEP} fence is not right below the {EDIT_HERE} of a build block",
                block.fence.line
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: &str = "fn main()\n    dbg 1\nend";

    fn block(words: &str, code: &str) -> String {
        format!("```nomi-run {words}\n{code}\n```\n\n")
    }

    /// Whether `page` is refused with exactly `expect`, each a part of a
    /// message.
    #[track_caller]
    fn check(page: &str, expect: &[&str]) {
        let all = broken(&Page::read(page));
        let is_it = all.len() == expect.len() && all.iter().zip(expect).all(|(x, y)| x.contains(y));
        assert!(is_it, "{all:#?}\nnot {expect:#?}\n{page}");
    }

    #[test]
    fn a_word_that_shows_a_block_another_way_is_alone() {
        check(
            &block("predict frame build", MAIN),
            &["both build and predict"],
        );
        check(
            &block("predict error manual", MAIN),
            &["predict and error", "predict and manual"],
        );
        check(&block("predict no-run", MAIN), &["both predict and no-run"]);
        check(
            &block("predict compile-only", MAIN),
            &["both predict and compile-only"],
        );
        let all = "build manual no-run frame";
        check(&block(all, MAIN), &[]);
        let expect = ["build and compile-only", "build and error"];
        check(&block("build error compile-only", MAIN), &expect);
        check(&block("tool:a/b no-run", MAIN), &["both tool: and no-run"]);
    }

    #[test]
    fn a_frame_block_has_a_main() {
        let test = "fn two() -> Int\n    2\nend\n\ntest \"two\"\n    assert two() == 2\nend";
        let two = format!(
            "// FILE: a.nomi\npub fn two() -> Int\n    2\nend\n\n// FILE: main.nomi\n{MAIN}"
        );
        check(&block("frame", &two), &[]);
        check(&block("frame", test), &["has no `fn main`"]);
    }

    #[test]
    fn a_read_only_glob_is_one_of_data() {
        let code = format!("// FILE: main.nomi\n{MAIN}\n\n// FILE: a/b.txt\nx");
        check(&block("read-only:a/*", &code), &[]);
        check(
            &block("read-only:*", &code),
            &["the glob of main.nomi, which is code"],
        );
        check(&block("read-only:*.txt", &code), &["the glob of no file"]);
        assert!(matches("a/?.t*", "a/b.txt"));
        assert!(!matches("a.txt", "abtxt"));
    }

    const HERE: &str = "<!-- edit here -->\n";

    #[test]
    fn a_step_is_below_a_build_block() {
        let build = block("build", MAIN);
        check(
            &format!("{build}Add a line.\n\n{HERE}\nAnother.\n\n{HERE}"),
            &[],
        );
        let plain = block("", MAIN);
        let page = format!("{HERE}\n{plain}{HERE}\n{build}{HERE}");
        check(&page, &["line 1: no build block", "line 9: no build block"]);
        // It is no line of the page where it is in a block.
        check(&block("", &format!("{MAIN}\n{HERE}")), &[]);
    }

    #[test]
    fn a_program_after_a_step_is_the_build_blocks() {
        let step = |code: &str| format!("```nomi-step\n{code}\n```\n");
        let two = |name: &str| {
            format!(
                "// FILE: main.nomi\n{MAIN}\n\n// FILE: nomi.toml\n[package]\nname = \"{name}\""
            )
        };
        let build = block("build", MAIN);
        let stray = "is not right below the <!-- edit here -->";
        check(&format!("{build}{HERE}\n{}", step("fn main()\nend")), &[]);
        check(&format!("{build}{}{HERE}", step(MAIN)), &[stray]);
        check(&format!("{build}{HERE}Then:\n{}", step(MAIN)), &[stray]);
        check(
            &format!("{HERE}{}{build}", step(MAIN)),
            &["no build block", stray],
        );
        let of = |name: &str| format!("{}{HERE}{}", block("build", &two("a")), step(&two(name)));
        check(&of("a"), &[]);
        check(&of("b"), &["its nomi.toml is another"]);
        let one = format!("{}{HERE}{}", block("build", &two("a")), step(MAIN));
        check(&one, &["main.nomi, nomi.toml"]);
    }

    /// Whether the pages are what their words ask, whatever `NOMI_EXPECT` says.
    #[test]
    fn the_blocks_of_the_pages_are_what_their_words_ask() -> Result<(), String> {
        let repository = crate::repository()?;
        let golden = super::super::read(&repository, &repository.join(super::super::DIR))?;
        let mut count = 0;
        let mut wrong = Vec::new();
        for (name, record) in &golden.records {
            count += record.cases;
            let all = broken(&Page::read(&record.transcript));
            wrong.extend(all.into_iter().map(|x| format!("{name}: {x}")));
        }
        println!("{count} blocks of {} pages", golden.records.len());
        assert!(count > 600, "{count} blocks");
        assert_eq!(wrong, [""; 0]);
        Ok(())
    }
}
