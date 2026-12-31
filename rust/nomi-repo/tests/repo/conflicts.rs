//! No text has the marks that git writes around a conflict. Nothing else reads
//! a Markdown file, so one there would break nothing.

use crate::files::{none, read, tracked};

/// The lines of `text` that are a mark, from 1. A row of `=` is also what
/// underlines a heading in Markdown, so it is one only in a conflict.
fn marks(text: &str) -> Vec<usize> {
    let is = |line: &str, mark: &str| {
        let label = line.strip_prefix(mark);
        label.is_some_and(|x| x.is_empty() || x.starts_with(' '))
    };
    let mut out = Vec::new();
    let mut is_open = false;
    for (line, at) in text.lines().zip(1..) {
        let (opens, closes) = (is(line, "<<<<<<<"), is(line, ">>>>>>>"));
        if opens || closes || is(line, "|||||||") || is_open && line == "=======" {
            out.push(at);
        }
        is_open = opens || is_open && !closes;
    }
    out
}

#[test]
fn each_mark_is_found_and_no_heading() {
    let text = "Title\n=======\n\n<<<<<<< HEAD\nours\n||||||| base\nbase\n=======\ntheirs\n\
                >>>>>>> branch\n\nAnother title\n=======\n<<<<<<<\r\n>>>>>>>";
    assert_eq!(marks(text), [4, 6, 8, 10, 14, 15]);
}

#[test]
fn no_text_has_the_marks_of_a_conflict() {
    let files = tracked(&[
        "*.md", "*.mdx", "*.go", "*.rs", "*.nomi", "*.toml", "*.mjs", "*.js", "*.scm", "*.sh",
        "*.yml", "Makefile",
    ]);
    assert!(files.len() > 1000, "git lists {} files", files.len());
    let mut problems = Vec::new();
    for name in &files {
        let marks = marks(&read(name)).into_iter();
        problems.extend(marks.map(|x| format!("{name}:{x}: the mark of a conflict")));
    }
    println!("{} files", files.len());
    none(&problems);
}
