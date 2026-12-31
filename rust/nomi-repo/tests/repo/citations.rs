//! A reference to a section of the specification, `spec §7` or `§7 *Calls*`,
//! names a chapter, and a heading or bold words that start a paragraph of it.
//! So a chapter that is numbered or called anew fails here until what refers to
//! it follows.
//!
//! What a reference is and what it names are as on the site
//! (`nomi_docgen::spec`), which has the links of the documents that it shows.

use std::fs;
use std::path::Path;

use nomi_docgen::markdown::code_span;
use nomi_docgen::spec::{Found, Spec};
use nomi_docgen::{guide, spec};

use crate::files::{none, read, root, tracked};

/// The references of `text`, a line of a document or of a comment, that name
/// nothing. A `§` after `style`, or in a link to the style guide, names a rule
/// there. In the style guide itself, `is_style`, one of the specification's is
/// `spec §7`. `follows_spec` is of a line after one that ends in `spec`.
fn unresolved(spec: &Spec, text: &str, is_style: bool, follows_spec: bool) -> Vec<String> {
    let mut found = Found::default();
    let mut at = 0;
    while let Some(c) = text[at..].chars().next() {
        let (before, rest) = text.split_at(at);
        at += match c {
            '`' => code_span(rest).1,
            c => c.len_utf8(),
        };
        let of_spec = before.ends_with("spec ") || before.trim().is_empty() && follows_spec;
        let names_rule = ["style ", "style guide ", "style.md "];
        let of_style = names_rule.iter().any(|x| before.ends_with(x))
            || before.ends_with('[') && rest.contains("](style.md");
        if c != '§' || of_style || is_style && !of_spec {
            continue;
        }
        if let Some((len, _)) = spec.reference(&text[at..], None, &mut found) {
            at += len;
        }
    }
    found.unresolved
}

/// What the `//` comment of a line of source says, or "" for a line with none.
/// Two slashes in a string start none, and a line that opens a raw string of
/// Go's has none.
fn comment(line: &str) -> &str {
    let mut quotes = 0;
    let mut before = ' ';
    for (at, c) in line.char_indices() {
        match c {
            '"' if before != '\\' => quotes += 1,
            '`' if quotes % 2 == 0 => return "",
            '/' if quotes % 2 == 0 && line[at + 1..].starts_with('/') => {
                return line[at..].trim_start_matches(['/', '!', '#']);
            }
            _ => {}
        }
        before = c;
    }
    ""
}

#[test]
fn each_form_of_a_reference_is_read() {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("references.md");
    let text = "# Spec\n\n## 1. Intro\n\n## 2. Functions\n\n### Calls: named arguments\n\n\
                **Trailing lambdas.** Text.\n\n```nomi\n### Not a heading\n```\n";
    fs::write(&path, text).unwrap();
    let spec = Spec::read(&path).unwrap();
    for (text, is_style, count) in [
        ("see spec §2.", false, 0),
        ("see §2 *Calls*", false, 0),
        ("see §2, *Trailing lambdas*", false, 0),
        (r#"see §2's "Calls: named arguments""#, false, 0),
        ("see §2 *Not a heading*", false, 1),
        ("see §3", false, 1),
        ("see §2.4", false, 1),
        ("[see §3](#there)", false, 1),
        ("see style §30, style guide §9, style.md §1", false, 0),
        ("[§30](style.md#thirty)", false, 0),
        ("a bare §30 is a rule, and spec §2 *Calls* not", true, 0),
        ("spec §9 *Calls*", true, 1),
        ("`§99` in code", false, 0),
    ] {
        let found = unresolved(&spec, text, is_style, false);
        assert_eq!(found.len(), count, "{text}: {found:?}");
    }
    assert_eq!(unresolved(&spec, "§9 opens it", true, true).len(), 1);
    assert_eq!(comment(r#"x := "http://a" // spec §2"#), " spec §2");
    assert_eq!(comment("    //! §2"), " §2");
}

/// The chapters are numbered, and no heading below them, so a `§7.2` names
/// nothing.
#[test]
fn each_reference_to_the_specification_names_a_chapter_and_a_heading() {
    let spec = Spec::read(&root().join("docs/spec.md")).unwrap();
    let mut problems = Vec::new();
    let mut count = 0;
    for name in tracked(&["docs/*.md", "*.go", "*.rs", "*.nomi"]) {
        let text = read(&name);
        if name == "docs/spec.md" || !text.contains('§') {
            continue;
        }
        let mut follows_spec = false;
        for (line, at) in text.lines().zip(1..) {
            let said = match name.ends_with(".md") {
                true => line,
                false => comment(line),
            };
            if said.contains('§') {
                count += 1;
                let all = unresolved(&spec, said, name == "docs/style.md", follows_spec);
                problems.extend(all.iter().map(|x| {
                    format!("{name}:{at}: {x} names no chapter, or no heading of its chapter")
                }));
            }
            follows_spec = said.trim_end().ends_with("spec");
        }
    }
    println!("{count} lines refer to a section");
    assert!(count > 100, "{count} lines have a §");
    none(&problems);
}

/// Each reference and each link between the documents that the site shows as
/// sections.
#[test]
fn the_documents_refer_to_what_there_is() {
    let docs = root().join("docs");
    let mut problems = Vec::new();
    for (name, made) in [
        ("spec.md", spec::pages(&docs.join("spec.md"))),
        ("style.md", guide::writing(&docs.join("style.md"))),
        ("tooling.md", guide::tooling(&docs.join("tooling.md"))),
    ] {
        let unresolved = made.unwrap().1.into_iter();
        problems.extend(unresolved.map(|x| format!("docs/{name}: {x} names nothing")));
    }
    none(&problems);
}
