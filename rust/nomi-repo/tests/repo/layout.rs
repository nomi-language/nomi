//! Every example that a reader sees is laid out as `nomi fmt` lays it out. An
//! editor of the site formats an example once its reader changes it, and then
//! only what the reader changed is to look different.
//!
//! In a part of a program, `...` is what it leaves out, which Nomi does not
//! have, so the part is formatted with a name of the same width in its place.
//! One that does not parse even so is passed over: a table of signatures, the
//! variants of an enum, an example of an error.
//!
//! `NOMI_FORMAT_DOC_EXAMPLES=1` writes the examples as they are to be.

use nomi_docgen::markdown::fences;
use nomi_format::{format, render_attached};
use nomi_syntax::ast::AttachedTest;
use nomi_syntax::lexer::lex;
use nomi_syntax::parser::parse_file;
use nomi_syntax::shape::{cast, walk, Field};
use nomi_web::block::{is_nomi, marker};

use crate::fences::docs;
use crate::files::{none, read, root, tracked};

/// The languages of the blocks that a page's reader edits, or reads as code.
const LANGUAGES: [&str; 4] = ["nomi", "nomi-run", "nomi-solution", "nomi-step"];

/// An example, or a file of one.
pub struct Example {
    /// Where its first line is in the document, from 0.
    pub line: usize,
    pub text: String,
}

/// The files of Nomi in a block whose first line is at `line`. One that names no
/// files is one.
pub fn files(line: usize, block: &str) -> Vec<Example> {
    let lines = || block.split('\n').zip(line..);
    let mut out = Vec::new();
    let mut is_code = !lines().any(|x| marker(x.0).is_some());
    let mut text = String::new();
    let mut from = line;
    let mut end = |from, is_code, text: &mut String| {
        let text = std::mem::take(text);
        if is_code && !text.trim().is_empty() {
            out.push(Example { line: from, text });
        }
    };
    for (own, at) in lines() {
        let Some((name, _)) = marker(own) else {
            text = text + own + "\n";
            continue;
        };
        end(from, is_code, &mut text);
        (from, is_code) = (at + 1, is_nomi(name));
    }
    end(from, is_code, &mut text);
    out
}

/// `text` without the indent that all its lines have, as a block below an item
/// of a list has one.
fn unindented(text: &str) -> String {
    let width = |x: &str| x.len() - x.trim_start_matches(' ').len();
    let written = text.split('\n').filter(|x| !x.trim().is_empty());
    let indent = written.map(width).min().unwrap_or(0);
    let lines = text
        .split('\n')
        .map(|x| x.get(indent..).unwrap_or_default());
    lines.collect::<Vec<_>>().join("\n")
}

/// `text` as the formatter writes it, without the blank lines at its end, or
/// none when it does not parse.
fn formatted(text: &str) -> Option<String> {
    let of = |text: &str| {
        let out = format(text.as_bytes()).ok()?;
        String::from_utf8(out).ok()
    };
    let out = of(text).or_else(|| {
        let names = ["zzq", "qzz", "zqz", "qqz", "zqq"];
        let name = names.into_iter().find(|x| !text.contains(x))?;
        Some(of(&text.replace("...", name))?.replace(name, "..."))
    });
    out.map(|x| x.trim_end_matches('\n').to_string())
}

/// The first line of `text` that `other` does not have there, with its place.
fn differs(text: &str, other: &str) -> (usize, String) {
    let (mut own, mut others) = (text.split('\n'), other.split('\n'));
    let mut at = 0;
    loop {
        let (own, other) = (own.next(), others.next());
        if own != other || own.is_none() {
            let [own, other] = [own, other].map(|x| x.unwrap_or("nothing"));
            return (
                at,
                format!("`nomi fmt` writes\n  {other}\nand not\n  {own}"),
            );
        }
        at += 1;
    }
}

#[test]
fn a_block_is_read_for_its_files() {
    let texts = |block: &str| {
        let all = files(3, block).into_iter();
        all.map(|x| (x.line, x.text)).collect::<Vec<_>>()
    };
    assert_eq!(texts("a\nb"), [(3, "a\nb\n".to_string())]);
    let block = "// FILE: a.nomi\na\n\n// FILE: nomi.toml\nb\n// FILE: c.nomi\nc";
    let expect = [(4, "a\n\n".to_string()), (9, "c\n".to_string())];
    assert_eq!(texts(block), expect);
    assert_eq!(unindented("  a\n\n    b"), "a\n\n  b");
    assert_eq!(formatted("f( ... )").as_deref(), Some("f(...)"));
    assert_eq!(formatted("a =  1\n").as_deref(), Some("a = 1"));
    assert_eq!(formatted("fn fn"), None);
    assert_eq!(differs("a\nb", "a").0, 1);
}

#[test]
fn each_example_is_laid_out_as_the_formatter_does() {
    let is_written = std::env::var("NOMI_FORMAT_DOC_EXAMPLES").is_ok_and(|x| x == "1");
    let mut problems = Vec::new();
    let (mut count, mut passed_over) = (0, 0);
    let of = [
        "README.md",
        "CONTRIBUTING.md",
        "tests/README.md",
        ":(glob)docs/*.md",
        "tour/src/content/docs/*.md",
        "std/*.nomi",
    ];
    for name in tracked(&of) {
        let source = read(&name);
        let text = match is_nomi(&name) {
            true => docs(&source),
            false => source.clone(),
        };
        let mut lines: Vec<String> = source.split('\n').map(str::to_string).collect();
        let blocks = fences(&text);
        let blocks = blocks.iter().filter(|x| LANGUAGES.contains(&x.language()));
        // From the last, so that what is written moves no line of the others.
        let examples = blocks.flat_map(|x| files(x.line, &unindented(&x.text)));
        for example in examples.collect::<Vec<_>>().into_iter().rev() {
            let own = example.text.trim_end_matches('\n');
            let Some(out) = formatted(own) else {
                passed_over += 1;
                continue;
            };
            count += 1;
            if out == own {
                continue;
            }
            let (at, why) = differs(own, &out);
            problems.push(format!("{name}:{}: {why}", example.line + at + 1));
            // What is before each line: an indent, and in a source `///`.
            let written = own.split('\n').zip(example.line..);
            let before = written.clone().find(|x| !x.0.is_empty());
            let before = before.map_or("", |(x, at)| lines[at].strip_suffix(x).unwrap_or(""));
            let before = before.to_string();
            let new = out.split('\n').map(|x| format!("{before}{x}"));
            let new: Vec<String> = new.map(|x| x.trim_end().to_string()).collect();
            lines.splice(example.line..example.line + written.count(), new);
        }
        let text = lines.join("\n");
        if is_written && text != source {
            std::fs::write(root().join(&name), text).unwrap();
        }
        if !is_nomi(&name) {
            continue;
        }
        // The tests in the comments, which the reference has editors of.
        let file = parse_file(&lex(source.as_bytes()));
        let file = file.unwrap_or_else(|_| panic!("{name} does not parse"));
        for node in &file.nodes {
            walk(node.view(), &mut |_, shape| {
                if let Some(test) = cast::<AttachedTest>(shape) {
                    let shown = render_attached(test);
                    count += 1;
                    let out = nomi_web::format::body(&shown);
                    let out = out.unwrap_or_else(|_| "a text that parses".to_string());
                    if out != shown {
                        let why = differs(&shown, &out).1;
                        problems.push(format!("{name}: a `//!` example: {why}"));
                    }
                }
                true
            });
        }
    }
    println!("{count} examples, and {passed_over} that do not parse");
    assert!(count > 3000, "{count} examples");
    none(&problems);
}
