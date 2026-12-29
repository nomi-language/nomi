//! The tools.

use nomi_format::format;
use serde_json::{json, Value};

use crate::arguments::{schema, Arguments};
use crate::command::{check, run_tests, tests_reaching};
use crate::explain::explain;
use crate::language::{definition, references, type_at};
use crate::search::search_std;
use crate::server::Server;

pub struct Tool {
    pub name: &'static str,
    /// What a model reads of it.
    pub description: &'static str,
    pub schema: fn() -> Value,
    pub run: fn(&Server, &Arguments) -> Result<Value, String>,
    /// The names that come before the others in the text of its answer, in
    /// this order.
    pub first: &'static [&'static str],
}

const NOMI_FILE: (&str, &str, &str) = ("file", "string", "The .nomi file.");
const PLACE: &[(&str, &str, &str)] = &[
    NOMI_FILE,
    ("line", "integer", "1-based line."),
    (
        "col",
        "integer",
        "1-based byte column, as `nomi check` prints it.",
    ),
];

fn place() -> Value {
    schema(&["file", "line", "col"], PLACE)
}

/// A span in a file.
const SPAN: &[&str] = &["file", "line", "col", "end_line", "end_col"];

pub const TOOLS: &[Tool] = &[
    Tool {
        name: "check",
        description: "Check a .nomi file or a directory as `nomi check` does, without running \
            anything. Answers each diagnostic with its span, message, hints and, where the \
            compiler knows one, a fix as text edits; each file's status; and a summary. Run it \
            after every edit.",
        schema: || {
            let path = "A .nomi file or a directory of them.";
            schema(&["path"], &[("path", "string", path)])
        },
        run: check,
        first: &[],
    },
    Tool {
        name: "type_at",
        description: "The type and documentation at a position, as an editor's hover shows them: \
            a binding's or expression's type, a function's signature and doc comment.",
        schema: place,
        run: type_at,
        first: &[],
    },
    Tool {
        name: "definition",
        description: "Where the name at a position is declared. A stdlib declaration answers a \
            file under the std cache.",
        schema: place,
        run: definition,
        first: SPAN,
    },
    Tool {
        name: "references",
        description: "Every use of the name at a position across the program, its declaration \
            included.",
        schema: place,
        run: references,
        first: SPAN,
    },
    Tool {
        name: "search_std",
        description: "Search the standard library's public functions. A query with `->` is a type \
            signature, such as `String, String -> List<String>` or `List<T>, (T) -> Bool -> \
            Option<T>`: parameters match in any order, and a single capital letter stands for any \
            type. Any other query matches names (`trim`, `Map.get`) and doc text. Each result is \
            the function as a program calls it (`String.split`, `io.print`), its signature and \
            its first doc paragraph.",
        schema: || {
            let query = "A name, a word from the docs, or a signature with `->`.";
            let limit = "At most this many results; 20 by default.";
            let properties = [("query", "string", query), ("limit", "integer", limit)];
            schema(&["query"], &properties)
        },
        run: |server, given| {
            let query = given.text("query")?.unwrap_or_default();
            search_std(server.index()?, &query, given.number("limit")?)
        },
        first: &["name", "module", "signature", "doc"],
    },
    Tool {
        name: "run_tests",
        description: "Run a file's or a directory's `test` blocks as `nomi test` does. A test \
            with no effects whose code has not changed since it passed is not run and is answered \
            `unchanged`; `all` runs every test, `changed` also skips unchanged tests with \
            effects. Answers each test that ran or failed with its outcome, any failure, how it \
            was decided (`decided`) and whether it is `pure`, the unchanged tests as a count \
            unless `unchanged` asks for them, and a summary with how many cases ran. `line` runs \
            only the test at that line.",
        schema: || {
            let line = "Run only the test whose block holds this line.";
            let changed = "Run only the tests whose code changed, skipping unchanged tests with \
                effects too.";
            let unchanged = "List each unchanged test, not only their count.";
            let properties = [
                ("path", "string", "A .nomi file or a directory."),
                ("line", "integer", line),
                ("all", "boolean", "Run every test, unchanged ones too."),
                ("changed", "boolean", changed),
                ("unchanged", "boolean", unchanged),
            ];
            schema(&["path"], &properties)
        },
        run: run_tests,
        first: &[],
    },
    Tool {
        name: "tests_reaching",
        description: "The tests whose code can run the function at a line, as `nomi test \
            --reaching` finds them: for each test file under `path`, the walk `nomi test` decides \
            a test by. They run as run_tests runs them, so an unchanged one is answered \
            `unchanged`. Answers each with its file, line, name, outcome and whether it is `pure` \
            (its result depends on its code alone), and a summary.",
        schema: || {
            let file = "The .nomi file the function is declared in.";
            let line = "A 1-based line of the function: its declaration's or one of its body's.";
            let path = "The test file or directory to search; the working directory by default.";
            let properties = [
                ("file", "string", file),
                ("line", "integer", line),
                ("path", "string", path),
                (
                    "all",
                    "boolean",
                    "Run every test found, unchanged ones too.",
                ),
                (
                    "changed",
                    "boolean",
                    "Skip unchanged tests with effects too.",
                ),
            ];
            schema(&["file", "line"], &properties)
        },
        run: tests_reaching,
        first: &[],
    },
    Tool {
        name: "format",
        description: "Format Nomi source as `nomi fmt` does. Give `source` to get the formatted \
            text back, or `file` to get the formatted text and whether it differs from the file. \
            Never writes the file.",
        schema: || {
            let source = ("source", "string", "Nomi source text.");
            schema(
                &[],
                &[source, ("file", "string", "A .nomi file to format.")],
            )
        },
        run: formatted,
        first: &[],
    },
    Tool {
        name: "explain",
        description: "Explain a diagnostic's `code`, as `check` reports it (`unused-import`, \
            `unreachable-code`, ...). With no code, lists them.",
        schema: || schema(&[], &[("code", "string", "A diagnostic code.")]),
        run: |_, given| explain(&given.text("code")?.unwrap_or_default()),
        first: &[],
    },
];

fn formatted(server: &Server, given: &Arguments) -> Result<Value, String> {
    let (source, file) = (given.text("source")?, given.text("file")?);
    let source = match (source, file.filter(|x| !x.is_empty())) {
        (Some(source), _) => source.into_bytes(),
        (None, Some(file)) => server.read(&file)?.1,
        (None, None) => return Err("format needs source or file".to_string()),
    };
    let formatted = format(&source).map_err(|why| why.to_string())?;
    let changed = formatted != source;
    Ok(json!({"formatted": String::from_utf8_lossy(&formatted), "changed": changed}))
}
