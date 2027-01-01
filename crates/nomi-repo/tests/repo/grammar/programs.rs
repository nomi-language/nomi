//! What the compiler's parser accepts, the grammar parses without an error: in
//! each tracked Nomi file of [`DIRS`], and in each block of Nomi of the site's
//! pages and of `docs/`. A text that the compiler's parser refuses is held to
//! nothing, since a grammar for an editor reads on past an error.
//!
//! `exceptions.txt` lists where the two disagree, one to a line, with the
//! reason. A line whose text the grammar parses now fails as well.

use std::collections::BTreeMap;

use nomi_docgen::markdown::fences;
use nomi_syntax::lexer::lex;
use nomi_syntax::parser::parse_file;
use tree_sitter::{Node, Parser};

use super::language::nomi;
use crate::files::{none, read, tracked};
use crate::layout::{files, Example};

const EXCEPTIONS: &str = "crates/nomi-repo/tests/repo/grammar/exceptions.txt";

const DIRS: [&str; 4] = ["std", "lib", "tests", "benchmarks"];

/// The documents, by pathspecs of git's, of which `*` matches a `/` too.
const DOCUMENTS: [&str; 2] = ["docs/*.md", "tour/src/content/docs/*.md"];

/// A file of Nomi, or a block of a document.
struct Source {
    /// The path of the file, and for a block ` block 3` after it, by its place
    /// among the document's blocks of Nomi.
    name: String,
    file: String,
    is_block: bool,
    /// Its text. A block that has several files has each that is Nomi.
    texts: Vec<Example>,
}

fn sources() -> Vec<Source> {
    let mut out = Vec::new();
    let dirs = DIRS.map(|x| format!("{x}/*.nomi"));
    for file in tracked(&dirs.each_ref().map(|x| &x[..])) {
        let text = read(&file);
        out.push(Source {
            name: file.clone(),
            file,
            is_block: false,
            texts: vec![Example { line: 0, text }],
        });
    }
    for file in tracked(&DOCUMENTS) {
        let text = read(&file);
        let blocks = fences(&text).into_iter();
        let blocks = blocks.filter(|x| ["nomi", "nomi-run"].contains(&x.language()));
        out.extend(blocks.zip(1..).map(|(block, number)| Source {
            name: format!("{file} block {number}"),
            file: file.clone(),
            is_block: true,
            texts: files(block.line, &block.text),
        }));
    }
    out
}

/// The first node that is an error, or that the grammar put in where the text
/// lacks one.
fn first_error(node: Node) -> Option<Node> {
    if !node.has_error() {
        return None;
    }
    if node.is_error() || node.is_missing() {
        return Some(node);
    }
    (0..node.child_count() as u32)
        .filter_map(|i| node.child(i))
        .find_map(first_error)
}

/// What the grammar says against a text of `file`, with the line that has it.
fn problem(parser: &mut Parser, file: &str, of: &Example) -> Option<String> {
    let tree = parser.parse(&of.text, None).unwrap();
    let root = tree.root_node();
    if !root.has_error() {
        return None;
    }
    let node = first_error(root).unwrap_or(root);
    let at = node.start_position();
    let kind = match node.is_missing() {
        true => format!("MISSING {}", node.kind()),
        false => "ERROR".to_string(),
    };
    let line = of.text.split('\n').nth(at.row).unwrap_or_default();
    let (row, column) = (of.line + at.row + 1, at.column + 1);
    Some(format!("{file}:{row}:{column}: {kind}\n    {line}"))
}

/// The exceptions, each with its reason.
fn exceptions() -> BTreeMap<String, String> {
    let text = read(EXCEPTIONS);
    let lines = text.lines().zip(1..);
    let lines = lines.filter(|(x, _)| !x.is_empty() && !x.starts_with('#'));
    let mut out = BTreeMap::new();
    for (line, at) in lines {
        let entry = line.split_once(": ").filter(|x| !x.1.trim().is_empty());
        let (name, why) =
            entry.unwrap_or_else(|| panic!("{EXCEPTIONS}:{at}: no reason after `: `"));
        let twice = out.insert(name.to_string(), why.to_string());
        assert!(twice.is_none(), "{EXCEPTIONS}:{at}: {name} is there twice");
    }
    out
}

fn parser() -> Parser {
    let mut parser = Parser::new();
    parser.set_language(&nomi()).unwrap();
    parser
}

#[test]
fn an_error_is_found_where_it_is() {
    let mut parser = parser();
    let mut of = |text: &str| {
        let text = text.to_string();
        problem(&mut parser, "a.md", &Example { line: 10, text })
    };
    assert_eq!(of("fn main()\n  x = 1\nend\n"), None);
    let error = of("x = 1\ny = )\n").unwrap();
    assert!(error.starts_with("a.md:12:"), "{error}");
    assert!(error.ends_with("ERROR\n    y = )"), "{error}");
    let missing = of("x = [1\n").unwrap();
    assert!(missing.contains("MISSING ]\n    x = [1"), "{missing}");
}

#[test]
fn the_grammar_parses_what_the_compiler_does() {
    let mut parser = parser();
    let mut exceptions = exceptions();
    let listed = exceptions.len();
    let mut problems = Vec::new();
    let (mut files, mut blocks, mut agree, mut refused) = (0, 0, 0, 0);
    for source in sources() {
        match source.is_block {
            true => blocks += 1,
            false => files += 1,
        }
        let accepted = source.texts.iter();
        let accepted = accepted.filter(|x| parse_file(&lex(x.text.as_bytes())).is_ok());
        let accepted: Vec<_> = accepted.collect();
        let mut wrong = accepted.iter();
        let wrong = wrong.find_map(|x| problem(&mut parser, &source.file, x));
        let name = &source.name;
        match (wrong, exceptions.remove(name)) {
            (Some(wrong), None) => problems.push(format!("{wrong}\n    ({name})")),
            (Some(_), Some(_)) => {}
            (None, Some(_)) => problems.push(format!(
                "{EXCEPTIONS}: the grammar and the compiler agree on {name}; delete its line"
            )),
            (None, None) if accepted.is_empty() => refused += 1,
            (None, None) => agree += 1,
        }
    }
    let gone = exceptions.keys();
    problems.extend(gone.map(|x| format!("{EXCEPTIONS}: there is no {x}; delete its line")));
    println!(
        "{files} files and {blocks} blocks: {agree} parse, {listed} are exceptions, \
         and {refused} have no text that the compiler accepts"
    );
    assert!(
        files > 900 && blocks > 1300,
        "{files} files, {blocks} blocks"
    );
    assert!(agree > 2000, "only {agree} parse");
    none(&problems);
}
