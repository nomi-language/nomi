//! The Examples section: a page for each exercise of `tests/exercism`, with
//! what running it prints, an index with a table of them, and a sidebar that
//! groups them by subject.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use nomi_compile::command::files::refusal;
use nomi_compile::command::test::report;
use nomi_syntax::lexer::lex;
use nomi_syntax::token::{Token, TokenKind};
use nomi_text::quote::quote;

use crate::markdown::{escaped, quoted_with_marks};
use crate::site::{read, SIDEBAR};
use crate::Files;

const SPECIFICATIONS: &str = "https://github.com/exercism/problem-specifications";

/// The subjects, each with its name in a link, in the order of the sidebar.
const SUBJECTS: [(&str, &str); 8] = [
    ("Strings & Text", "strings-and-text"),
    ("Numbers & Math", "numbers-and-math"),
    ("Collections & Algorithms", "collections-and-algorithms"),
    ("Parsing & Validation", "parsing-and-validation"),
    ("Encoding & Ciphers", "encoding-and-ciphers"),
    ("Grids & Matrices", "grids-and-matrices"),
    ("Games & Simulation", "games-and-simulation"),
    ("Dates & Time", "dates-and-time"),
];

/// The tags of what the notes of an exercise found hard.
const FRICTION: [&str; 6] = [
    "stdlib",
    "verbose",
    "feature",
    "error-message",
    "idiom",
    "bug",
];

/// A chapter of the tour that a solution can lean on, in the tour's order.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Chapter {
    Bindings,
    Functions,
    Pipes,
    Scalars,
    Collections,
    Iteration,
    Types,
    Patterns,
    Generics,
    Interfaces,
}

impl Chapter {
    const ALL: [Chapter; 10] = [
        Chapter::Bindings,
        Chapter::Functions,
        Chapter::Pipes,
        Chapter::Scalars,
        Chapter::Collections,
        Chapter::Iteration,
        Chapter::Types,
        Chapter::Patterns,
        Chapter::Generics,
        Chapter::Interfaces,
    ];

    /// Its title and the name of its page.
    fn names(self) -> (&'static str, &'static str) {
        match self {
            Chapter::Bindings => ("Bindings & Expressions", "bindings-and-expressions"),
            Chapter::Functions => ("Functions & Lambdas", "functions-and-lambdas"),
            Chapter::Pipes => ("Pipes", "pipes"),
            Chapter::Scalars => ("Scalars & Strings", "scalars-and-strings"),
            Chapter::Collections => ("Collections", "collections"),
            Chapter::Iteration => ("Iteration & Loops", "iteration-and-loops"),
            Chapter::Types => ("Structs, Enums, Distinct Types", "structs-enums-distinct"),
            Chapter::Patterns => ("Pattern Matching", "pattern-matching"),
            Chapter::Generics => ("Generics", "generics"),
            Chapter::Interfaces => ("Interfaces & Dispatch", "interfaces-and-dispatch"),
        }
    }
}

struct Exercise {
    slug: String,
    notes: Notes,
    /// The page's program: each file after its `// FILE:` line.
    source: String,
    chapters: BTreeSet<Chapter>,
    /// The report of its tests.
    shows: String,
}

/// What the `NOTES.md` of an exercise says.
#[derive(Default)]
struct Notes {
    title: String,
    /// Which of [`SUBJECTS`] it is of.
    subject: usize,
    /// Its page runs it only when a reader asks.
    is_manual: bool,
    description: String,
    /// `exercises/leap`, in the specifications.
    specification: String,
    choices: String,
}

/// The files of the section, from the exercises below `dir`.
pub fn files(dir: &Path) -> Result<Files, String> {
    let all = listed(dir)?.into_iter().filter(|x| x.is_dir());
    let all: Vec<Exercise> = all.map(|x| exercise(&x)).collect::<Result<_, _>>()?;
    if all.is_empty() {
        return Err(format!("{} holds no exercises", dir.display()));
    }
    let mut out: Files = all
        .iter()
        .map(|x| (format!("{}.md", x.slug), page(x)))
        .collect();
    out.insert("index.md".to_string(), index(&all));
    out.insert(SIDEBAR.to_string(), sidebar(&all));
    Ok(out)
}

/// What is in the directory `dir`, by name.
fn listed(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = fs::read_dir(dir).and_then(|x| x.map(|x| Ok(x?.path())).collect());
    let mut all: Vec<PathBuf> = entries.map_err(|x| refusal("open", dir, &x))?;
    all.sort();
    Ok(all)
}

fn name(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

fn exercise(dir: &Path) -> Result<Exercise, String> {
    let of = dir.display();
    let notes = notes(&read(&dir.join("NOTES.md"))?);
    let notes = notes.map_err(|x| format!("{of}/NOTES.md: {x}"))?;
    // The solutions, then the tests, then what is no Nomi.
    let mut files: [Vec<(String, String)>; 3] = Default::default();
    for path in listed(dir)? {
        let name = name(&path);
        if path.is_dir() {
            let why = "the generator does not take folders";
            return Err(format!("{of}: {why} ({name})"));
        }
        let kind = match &name[..] {
            "NOTES.md" => continue,
            x if x.ends_with("_test.nomi") => 1,
            x if x.ends_with(".nomi") => 0,
            _ => 2,
        };
        files[kind].push((name, read(&path)?));
    }
    if files[0].is_empty() || files[1].is_empty() {
        return Err(format!("{of}: want a solution and a _test.nomi file"));
    }
    let run = files[..2].iter().flatten();
    let run: Vec<PathBuf> = run.map(|x| dir.join(&x.0)).collect();
    let shows = shown(&files[0], &run).map_err(|x| format!("{of}: {x}"))?;
    let chapters = files[0].iter().flat_map(|x| chapters(&x.1)).collect();
    let files = files.iter().flatten();
    let sources = files.map(|(name, text)| {
        let text = text.trim_end_matches('\n');
        format!("// FILE: {name}\n{text}\n")
    });
    Ok(Exercise {
        slug: name(dir),
        notes,
        source: sources.collect::<Vec<_>>().join("\n"),
        chapters,
        shows,
    })
}

/// What a page shows of a run of `files`, whose tests all have to pass.
fn shown(solutions: &[(String, String)], files: &[PathBuf]) -> Result<String, String> {
    let has_main = |x: &(String, String)| x.1.lines().any(|x| x.starts_with("fn main("));
    if let Some((name, _)) = solutions.iter().find(|x| has_main(x)) {
        return Err(format!(
            "{name} has a `fn main`; what an example prints is the report of its tests"
        ));
    }
    let (text, counts) = report(files)?;
    if counts.is_failure() || counts.passed == 0 {
        return Err(format!("the example's tests do not pass:\n{text}"));
    }
    if text.contains("-->") {
        return Err(
            "the example's output holds `-->`, which would end its page's <!-- expect ... --> \
             comment"
                .to_string(),
        );
    }
    Ok(text.trim_end_matches('\n').to_string())
}

/// Reads a `NOTES.md`: its title, `Subject:`, `Run: manual` for some, its
/// first paragraph, what it is adapted from, and its `## Choices`. The items
/// of its `## Friction` are checked and are on no page.
fn notes(text: &str) -> Result<Notes, String> {
    let text = text.replace("\r\n", "\n");
    let mut lines = text.split('\n').peekable();
    let title = lines.next().and_then(|x| x.strip_prefix("# "));
    let title = title.ok_or("the first line is not a `# ` title")?;
    while lines.next_if(|x| x.trim().is_empty()).is_some() {}
    let subjects = || SUBJECTS.map(|x| x.0).join(", ");
    let subject = lines
        .next()
        .and_then(|x| x.trim().strip_prefix("Subject: "));
    let subject = subject.ok_or_else(|| {
        let all = subjects();
        format!("no `Subject: <subject>` line under the title; the subjects are {all}")
    })?;
    let at = SUBJECTS.iter().position(|x| x.0 == subject);
    let mut out = Notes {
        title: title.trim().to_string(),
        subject: at.ok_or_else(|| {
            let subject = quote(subject.as_bytes());
            format!("unknown subject {subject}; the subjects are {}", subjects())
        })?,
        ..Notes::default()
    };
    if let Some(line) = lines.next_if(|x| x.trim().starts_with("Run: ")) {
        if line.trim() != "Run: manual" {
            let line = line.trim();
            return Err(format!(
                "unknown `{line}`; the one run word is `Run: manual`"
            ));
        }
        out.is_manual = true;
    }
    while lines.next_if(|x| x.trim().is_empty()).is_some() {}
    let mut first = Vec::new();
    while let Some(line) = lines.next_if(|x| !x.trim().is_empty()) {
        first.push(line.trim());
    }
    out.description = first.join(" ");
    if first.is_empty() {
        return Err("no first paragraph".to_string());
    }
    let (mut choices, mut friction) = (Vec::new(), Vec::new());
    let mut section = "";
    for line in lines {
        let from = line.strip_prefix("Adapted from Exercism problem-specifications (MIT), ");
        if let Some(from) = from.and_then(|x| x.strip_suffix('.')) {
            out.specification = from.to_string();
        }
        if line.starts_with("## ") {
            section = line.trim();
            continue;
        }
        match section {
            "## Choices" => choices.push(line),
            "## Friction" => friction.push(line),
            _ => {}
        }
    }
    check_friction(&friction)?;
    if choices.iter().any(|x| x.contains("(see Friction)")) {
        let why = "a Choices line says \"(see Friction)\", which the page does not show; say it \
                   in the line";
        return Err(why.to_string());
    }
    if !out.specification.starts_with("exercises/") {
        let why = "no `Adapted from Exercism problem-specifications (MIT), exercises/<slug>.` line";
        return Err(why.to_string());
    }
    out.choices = choices.join("\n").trim().to_string();
    match out.choices.is_empty() {
        true => Err("no `## Choices` section".to_string()),
        false => Ok(out),
    }
}

/// Each item is `- [tag] text`, with the lines that go on with it below. The
/// section lists what is still so, so none says that it is fixed.
fn check_friction(lines: &[&str]) -> Result<(), String> {
    let mut first = None;
    for line in lines {
        let shown = quote(line.as_bytes());
        if let Some(item) = line.strip_prefix("- ") {
            let tag = item.strip_prefix('[').and_then(|x| x.split_once("] "));
            let Some((tag, _)) = tag else {
                return Err(format!(
                    "a `## Friction` item does not start with `- [tag] `: {shown}"
                ));
            };
            if !FRICTION.contains(&tag) {
                return Err(format!("unknown `## Friction` tag [{tag}]"));
            }
            first = Some(shown);
        } else if first.is_none() && !matches!(line.trim(), "" | "None.") {
            return Err(format!(
                "`## Friction` text outside a `- [tag]` item: {shown}"
            ));
        }
        if let Some(item) = first.as_ref().filter(|_| line.contains("Fixed:")) {
            return Err(format!(
                "a `## Friction` item says `Fixed:`; delete a fixed item instead: {item}"
            ));
        }
    }
    Ok(())
}

/// The chapters that the solution `text` leans on, from its tokens. Every
/// exercise has tests and an import, so those chapters are none of them.
fn chapters(text: &str) -> BTreeSet<Chapter> {
    use TokenKind as T;
    let is_code = |x: &Token| {
        !matches!(
            x.kind,
            T::Comment | T::DocComment | T::TestPrompt | T::Newline | T::BlankLine
        )
    };
    let tokens = lex(text.as_bytes()).into_iter();
    let tokens: Vec<Token> = tokens.filter(is_code).collect();
    let mut out = BTreeSet::new();
    for (at, token) in tokens.iter().enumerate() {
        let kind = |x: usize| tokens.get(at + x).map_or(T::Eof, |x| x.kind);
        let chapter = match token.kind {
            // A declaration is `fn name(` or `fn name<`.
            T::Fn => match (kind(1), kind(2)) {
                (T::Ident, T::Lt) => Chapter::Generics,
                (T::Ident, T::LParen) if !has_default(&tokens[at + 2..]) => continue,
                _ => Chapter::Functions,
            },
            T::Pipe | T::Then | T::Tap => Chapter::Pipes,
            T::StringStart | T::TripleStringStart | T::CodepointLit => Chapter::Scalars,
            T::If | T::Once => Chapter::Bindings,
            T::And | T::Or | T::Not => Chapter::Scalars,
            T::BitAnd | T::BitOr | T::BitXor | T::BitNot | T::Shl => Chapter::Scalars,
            // The entry of a map.
            T::FatArrow | T::In => Chapter::Collections,
            // The end of a struct's pattern, `User{name:, ..}`, is no range.
            T::DotDot | T::DotDotEq if kind(1) != T::RBrace => Chapter::Collections,
            T::Struct | T::Enum | T::Type => {
                if (kind(1), kind(2)) == (T::TypeIdent, T::Lt) {
                    out.insert(Chapter::Generics);
                }
                Chapter::Types
            }
            T::Case | T::Is => Chapter::Patterns,
            T::Interface => Chapter::Interfaces,
            T::Impl => {
                let rest = tokens[at + 1..].iter().map(|x| x.kind);
                let mut rest = rest.take_while(|&x| x != T::LBrace);
                match rest.any(|x| x == T::For) {
                    true => Chapter::Interfaces,
                    false => continue,
                }
            }
            T::Ident if token.text == "derive" && token.pos.col == 1 => Chapter::Interfaces,
            T::TypeIdent => {
                let next = tokens.get(at + 1);
                let is_literal = |x: &&Token| x.kind == T::LBracket && token.finish() == x.pos;
                let name = &*token.text;
                match name {
                    "List" | "Set" | "Vector" if next.filter(is_literal).is_some() => {
                        Chapter::Collections
                    }
                    // `Path[1]`, of a type that is made of a collection.
                    _ if next.filter(is_literal).is_some() => Chapter::Types,
                    _ if kind(1) != T::Dot => continue,
                    "String" | "Int" | "Float" | "Decimal" | "Bool" => Chapter::Scalars,
                    "List" | "Map" | "Set" | "Vector" => Chapter::Collections,
                    "Iter" => Chapter::Iteration,
                    "Option" | "Result" => Chapter::Patterns,
                    _ => continue,
                }
            }
            _ => continue,
        };
        out.insert(chapter);
    }
    out
}

/// Whether the parameters that `tokens` starts with have a default.
fn has_default(tokens: &[Token]) -> bool {
    let mut depth = 0;
    for token in tokens {
        match token.kind {
            TokenKind::LParen => depth += 1,
            TokenKind::RParen if depth == 1 => return false,
            TokenKind::RParen => depth -= 1,
            TokenKind::Eq if depth == 1 => return true,
            _ => {}
        }
    }
    false
}

fn page(of: &Exercise) -> String {
    let notes = &of.notes;
    let (title, description) = (&notes.title, &notes.description);
    let (subject, filter) = SUBJECTS[notes.subject];
    format!(
        "---\ntitle: {}\ndescription: {}\n---\n\n\
         <!-- Generated by nomi-docgen from tests/exercism/{}. Edit the exercise, not this \
         page. -->\n\n{description}\n\n\
         Adapted from Exercism's [problem specification]({SPECIFICATIONS}/tree/main/{}) (MIT). \
         Listed under [{subject}](/examples/?subject={filter}).\n\n\
         ```nomi-run{}\n{}```\n<!-- expect\n{}\n-->\n\n## How it's written\n\n{}\n",
        quote(title.as_bytes()),
        quote(description.as_bytes()),
        of.slug,
        notes.specification,
        if notes.is_manual { " manual" } else { "" },
        of.source,
        of.shows,
        notes.choices
    )
}

const INDEX: &str = "---
title: Examples
description: Exercism exercises solved in Nomi, each with its tests, runnable in the page.
---

<!-- Generated by nomi-docgen from tests/exercism. Edit the exercises, not this page. -->

Each example is a small exercise solved in Nomi, with a test file that holds
every case the exercise defines. The editor opens on the solution, and the
test file is the next tab. Running the example runs the tests and shows the
report. Edit either file and the tests run again, so you can break a case and
see how the failure reads, or try another way to write the solution.

Every example leans on [Testing](/tour/testing/) and
[Modules & Imports](/tour/modules-and-imports/). The table lists the other
chapters each solution uses, and the sidebar groups the examples by subject.

The exercises come from
[exercism/problem-specifications](https://github.com/exercism/problem-specifications),
MIT license, Copyright (c) 2014, 2019, 2021 Exercism.

";

/// The index, whose filter is hidden until the site's own code shows it. No
/// line of its HTML is blank, which would end it.
fn index(all: &[Exercise]) -> String {
    let filter = |kind: &str, label: &str, whole: &str, options: Vec<(&str, &str)>| {
        let option = |(title, name)| {
            let title = escaped(title);
            format!("<option value=\"{name}\">{title}</option>\n")
        };
        let options: String = options.into_iter().map(option).collect();
        format!(
            "<label>{label} <select data-filter=\"{kind}\">\n<option value=\"\">{whole}\
             </option>\n{options}</select></label>\n"
        )
    };
    let subjects = SUBJECTS.into_iter().enumerate();
    let subjects = subjects.filter(|x| all.iter().any(|of| of.notes.subject == x.0));
    let chapters = Chapter::ALL.into_iter();
    let chapters = chapters.filter(|x| all.iter().any(|of| of.chapters.contains(x)));
    let subjects = subjects.map(|x| x.1).collect();
    let chapters = chapters.map(Chapter::names).collect();
    let mut out = format!(
        "{INDEX}<div class=\"nomi-examples-filter\" data-examples-filter hidden>\n{}{}\
         <p class=\"nomi-examples-count\" role=\"status\" data-examples-count></p>\n</div>\n\n\
         <table class=\"nomi-examples\" data-examples>\n<thead>\n\
         <tr><th scope=\"col\">Example</th><th scope=\"col\">Subject</th><th scope=\"col\">What \
         it does</th><th scope=\"col\">Chapters</th></tr>\n</thead>\n<tbody>\n",
        filter("subject", "Subject", "All subjects", subjects),
        filter("chapter", "Chapter", "All chapters", chapters),
    );
    for of in all {
        let chapters: Vec<_> = of.chapters.iter().map(|x| x.names()).collect();
        let link = |(title, name): &(&str, &str)| {
            let title = escaped(title);
            format!("<a href=\"/tour/{name}/\">{title}</a>")
        };
        let links: Vec<String> = chapters.iter().map(link).collect();
        let names: Vec<&str> = chapters.iter().map(|x| x.1).collect();
        let (subject, filter) = SUBJECTS[of.notes.subject];
        out += &format!(
            "<tr data-subject=\"{filter}\" data-chapters=\"{}\">\n\
             <td><a href=\"/examples/{}/\">{}</a></td>\n<td>{}</td>\n<td>{}</td>\n<td>{}</td>\n\
             </tr>\n",
            names.join(" "),
            of.slug,
            escaped(&of.notes.title),
            escaped(subject),
            escaped(&of.notes.description),
            links.join(", ")
        );
    }
    out + "</tbody>\n</table>\n"
}

/// The sidebar: the index, and a group for each subject that has an exercise.
fn sidebar(all: &[Exercise]) -> String {
    let item = |label: &str, link: &str, indent: &str| {
        let (label, link) = (quoted_with_marks(label), quoted_with_marks(link));
        format!("{indent}{{\n{indent}\t\"label\": {label},\n{indent}\t\"link\": {link}\n{indent}}}")
    };
    let mut out = vec![item("About the examples", "/examples/", "\t")];
    for (at, (subject, _)) in SUBJECTS.into_iter().enumerate() {
        let of = all.iter().filter(|x| x.notes.subject == at);
        let of = of.map(|x| item(&x.notes.title, &format!("/examples/{}/", x.slug), "\t\t\t"));
        let of: Vec<String> = of.collect();
        if !of.is_empty() {
            let (label, items) = (quoted_with_marks(subject), of.join(",\n"));
            out.push(format!(
                "\t{{\n\t\t\"label\": {label},\n\t\t\"collapsed\": true,\n\t\t\"items\": [\n\
                 {items}\n\t\t]\n\t}}"
            ));
        }
    }
    format!("[\n{}\n]\n", out.join(",\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTES: &str = "# Leap\n\nSubject: Dates & Time\nRun: manual\n\nWhether a\nyear is.\n\n\
                         Adapted from Exercism problem-specifications (MIT), exercises/leap.\n\n\
                         ## Choices\n\n- One.\n\n## Friction\n\nNone.\n";

    #[test]
    fn the_notes_of_an_exercise() {
        let of = notes(NOTES).unwrap_or_default();
        assert_eq!((&of.title[..], of.subject, of.is_manual), ("Leap", 7, true));
        assert_eq!(of.description, "Whether a year is.");
        assert_eq!(
            (&of.specification[..], &of.choices[..]),
            ("exercises/leap", "- One.")
        );
    }

    #[test]
    fn what_is_wrong_with_notes() {
        let cases = [
            ("# Leap", "Leap", "the first line is not a `# ` title"),
            ("Dates", "Days", "unknown subject \"Days & Time\""),
            ("Run: manual", "Run: twice", "unknown `Run: twice`"),
            ("## Choices", "## Reasons", "no `## Choices` section"),
            ("None.", "- x", "a `## Friction` item does not start"),
            ("None.", "- [x] y", "unknown `## Friction` tag [x]"),
            (
                "None.",
                "- [bug] y\n  Fixed: z",
                "a `## Friction` item says `Fixed:`",
            ),
        ];
        for (from, to, expect) in cases {
            let why = notes(&NOTES.replace(from, to)).err().unwrap_or_default();
            assert!(why.starts_with(expect), "{why}");
        }
    }

    #[test]
    fn the_chapters_of_a_solution() {
        let of = |x: &str| {
            let all = chapters(x).into_iter().map(|x| x.names().0);
            all.collect::<Vec<_>>().join("; ")
        };
        assert_eq!(of("fn f(x: Int): Int\n    x\nend\n"), "");
        assert_eq!(
            of("fn f(x: Int = 1): Int\n    x\nend\n"),
            "Functions & Lambdas"
        );
        assert_eq!(of("fn f<T>(x: T): T\n    x\nend\n"), "Generics");
        assert_eq!(of("once A = Set[1]"), "Bindings & Expressions; Collections");
        assert_eq!(of("once A = Path[1]").split("; ").count(), 2);
    }
}
