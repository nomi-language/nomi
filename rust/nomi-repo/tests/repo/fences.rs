//! What the documents have between fences is what the site renders, and what is
//! not between them is not read as a block of another kind.

use std::collections::BTreeSet;

use nomi_docgen::markdown::{fences, lines};

use crate::files::{firsts, none, read, regex, tracked};

/// What gives the blocks of a language their form on the site.
const RENDERER: &str = "tour/src/lib/rehype-shiki.mjs";

/// Languages that the site does not render, each with the file that has it,
/// which only GitHub shows.
const ELSEWHERE: [(&str, &str); 2] = [
    // Neovim's configuration is Lua.
    ("editors/nvim/README.md", "lua"),
    // It shows the start of an exercise's NOTES.md.
    ("tests/exercism/README.md", "markdown"),
];

/// The words that a block that runs can have after its language
/// (`internal/doctest`). `read-only:<files>` and `tool:<package>/<name>` are
/// two more.
const WORDS: [&str; 8] = [
    "error",
    "no-run",
    "compile-only",
    "manual",
    "lesson",
    "predict",
    "build",
    "frame",
];

fn is_word(word: &str) -> bool {
    let tool = word.strip_prefix("tool:").and_then(|x| x.split_once('/'));
    let files = word.strip_prefix("read-only:");
    WORDS.contains(&word)
        || files.is_some_and(|x| !x.is_empty())
        || tool.is_some_and(|x| !x.0.is_empty() && !x.1.is_empty())
}

/// The languages that the site gives a form: those that the renderer colors,
/// and those that it looks for by name.
fn rendered() -> BTreeSet<String> {
    let source = read(RENDERER);
    let table = firsts(r"(?s)const SHIKI_LANGS = \{(.*?)\n\};", &source);
    assert_eq!(table.len(), 1, "{RENDERER} has no table SHIKI_LANGS");
    let mut out = BTreeSet::new();
    let keys = firsts(r"(?m)^\s*([a-z][a-z0-9-]*):", table[0]);
    let classes = firsts(r#"hasClass\(code, "language-([a-z][a-z0-9-]*)"\)"#, &source);
    out.extend(keys.into_iter().chain(classes).map(str::to_string));
    for language in ["nomi", "nomi-run", "console", "tree", "text", "toml", "sh"] {
        assert!(out.contains(language), "{RENDERER}: read only {out:?}");
    }
    out
}

/// Whether a document is written by a generator from a source that is checked
/// itself, or is a fixture of a test.
fn is_generated(name: &str) -> bool {
    name == "tour/src/content/docs/cheat-sheet.md"
        || name.starts_with("tour/src/content/docs/examples/")
        || name.starts_with("testdata/")
        || name.contains("/testdata/")
}

/// The doc comments of a Nomi file, each line at its own place.
fn docs(source: &str) -> String {
    let line = |line: &str| {
        let line = line.trim_start_matches([' ', '\t']);
        let text = line
            .strip_prefix("///")
            .or_else(|| line.strip_prefix("//#"));
        let text = text.unwrap_or_default();
        text.strip_prefix(' ').unwrap_or(text).to_string()
    };
    source.split('\n').map(line).collect::<Vec<_>>().join("\n")
}

/// A block in no language, or in one that the site does not know, is shown as
/// text without the form of its kind.
#[test]
fn each_block_is_in_a_language_that_the_site_renders() {
    let known = rendered();
    let mut problems = Vec::new();
    let mut count = 0;
    let mut elsewhere = BTreeSet::new();
    for name in tracked(&["*.md", "std/*.nomi"]) {
        if is_generated(&name) {
            continue;
        }
        let mut text = read(&name);
        if name.ends_with(".nomi") {
            text = docs(&text);
        }
        for fence in fences(&text) {
            count += 1;
            let language = fence.language();
            let own = (&name[..], language);
            let rest = fence.info.iter().skip(1).copied();
            let why = if language.is_empty() {
                "a block has no language".to_string()
            } else if ELSEWHERE.contains(&own) {
                elsewhere.insert(ELSEWHERE.iter().position(|x| *x == own));
                continue;
            } else if !known.contains(language) {
                format!("{RENDERER} gives the language {language} no form")
            } else {
                let is_known = |x: &&str| language == "nomi-run" && is_word(x);
                let words: Vec<&str> = rest.filter(|x| !is_known(x)).collect();
                match words.is_empty() {
                    true => continue,
                    false => format!("nothing reads {words:?} after {language}"),
                }
            };
            problems.push(format!("{name}:{}: {why}", fence.line));
        }
    }
    println!("{count} blocks");
    assert!(count > 1000, "{count} blocks");
    none(&problems);
    assert_eq!(elsewhere.len(), ELSEWHERE.len(), "an exception is not used");
}

/// Whether a line starts with three backticks that it closes itself.
fn is_span(line: &str) -> bool {
    let rest = line.trim().trim_start_matches('`');
    line.trim().starts_with("```") && rest.contains("```")
}

#[test]
fn a_span_at_the_start_of_a_line_is_found() {
    for text in ["``` `a` is b ```.", "  ``` `a` is b ``` with the help"] {
        assert!(is_span(text), "{text}");
    }
    for text in [
        "```",
        "```nomi-run error",
        "````",
        "is ``` `a` ```.",
        "`` a ``",
    ] {
        assert!(!is_span(text), "{text}");
    }
}

/// Markdown shows such a line as code in a sentence. What reads the blocks of a
/// document takes it for a fence, and reads each later block inside out.
#[test]
fn no_line_starts_with_a_span_of_three_backticks() {
    let mut problems = Vec::new();
    for name in tracked(&["*.md"]) {
        let text = read(&name);
        let spans = text.lines().zip(1..).filter(|x| is_span(x.0));
        problems.extend(spans.map(|(_, at)| {
            format!("{name}:{at}: starts with a span in three backticks; put it on the line before")
        }));
    }
    none(&problems);
}

/// A line that Markdown takes for the start of a block of HTML: a tag, by the
/// names that CommonMark lists. It ends its paragraph, and all up to the next
/// empty line is HTML, as when `<dir>` is the first word of a line.
const HTML: &str = r"^ {0,3}</?(address|article|aside|base|basefont|blockquote|body|caption|center|col|colgroup|dd|details|dialog|dir|div|dl|dt|fieldset|figcaption|figure|footer|form|frame|frameset|h[1-6]|head|header|hr|html|iframe|legend|li|link|main|menu|menuitem|nav|noframes|ol|optgroup|option|p|param|search|section|summary|table|tbody|td|tfoot|th|thead|title|tr|track|ul)([ \t>/]|$)";

/// The pages of the tour have HTML on purpose.
#[test]
fn no_line_of_prose_starts_a_block_of_html() {
    let html = regex(HTML);
    let mut files = tracked(&["*.md"]);
    let is_other = |x: &str| x.starts_with("tour/") || x.starts_with("tests/");
    files.retain(|x| !is_other(x) && !x.contains("/testdata/"));
    assert!(files.len() > 10, "git lists {} documents", files.len());
    let mut problems = Vec::new();
    for name in &files {
        for (line, at) in lines(&read(name)).iter().zip(1..) {
            if !line.is_code && html.contained_in(&line.text) {
                problems.push(format!(
                    "{name}:{at}: starts a block of HTML: {}",
                    line.text
                ));
            }
        }
    }
    none(&problems);
}
