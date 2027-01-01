//! Two files that say one thing.

use nomi_docgen::markdown::fences;
use nomi_docgen::reference::module_doc;
use nomi_web::block::marker;

use crate::files::{firsts, read, regex, tracked};

/// The site's client cuts a block into its files by an expression of its own,
/// and the module that runs the block by `marker`. Were they two rules, a block
/// would show other files than it runs. Both read each line of the site's
/// blocks and of these.
#[test]
fn a_line_marks_a_file_for_the_client_and_for_the_module() {
    let client = read("tour/src/lib/highlight.mjs");
    let pattern = firsts(r"(?m)^const FILE_MARKER = /(.*)/;$", &client);
    assert_eq!(pattern.len(), 1, "highlight.mjs has no FILE_MARKER");
    let client = regex(&pattern[0].replace(r"\/", "/"));
    let own = "// FILE: main.nomi\n//FILE:a/b-c_d.e.toml\n  //  FILE:  x.txt  \n// FILE: x.b (base64)\n\
               // FILE: x.b(base64)\n// FILE: x.b (base64) y\n// FILE: x\n// FILE: x.\n// FILE: .x\n\
               // FILE: a b.c\n// FILE: a.b/c\n// FILE: a.b_c\n// FILE: ../a.b\n// file: a.b\n\
               FILE: a.b\n// a FILE: a.b\n/// FILE: a.b\n// FILE: \u{e9}.b\n// FILE: a.b (BASE64)";
    let mut lines: Vec<String> = own.lines().map(str::to_string).collect();
    for name in tracked(&["tour/src/content/docs/*.md", "tour/src/content/docs/*.mdx"]) {
        for fence in fences(&read(&name)) {
            let marks = fence.text.lines().filter(|x| x.contains("//"));
            lines.extend(marks.map(str::to_string));
        }
    }
    let mut count = 0;
    for line in &lines {
        let of_client = client.capture_groups(line);
        let of_client = of_client.map(|x| (x[0].unwrap_or_default(), x[1].is_some()));
        assert_eq!(of_client, marker(line), "{line:?}");
        count += usize::from(of_client.is_some());
    }
    println!("{count} of {} lines mark a file", lines.len());
    assert!(count > 100, "{count} lines mark a file");
}

/// The doc of `std::code_points` names the version of Unicode that its
/// functions answer by, which is that of the tables they read.
#[test]
fn std_names_the_version_of_unicode_that_it_has() {
    let tables = read("crates/nomi-text/src/tables.rs");
    let version = r"Unicode ([0-9]+\.[0-9]+\.[0-9]+)";
    let line = tables.lines().find(|x| x.contains("The categories are"));
    let own = firsts(version, line.unwrap_or_default());
    assert_eq!(own.len(), 1, "tables.rs does not name its version");
    let doc = module_doc(&read("std/code_points.nomi")).replace('\n', " ");
    let named = firsts(version, &doc);
    assert!(!named.is_empty(), "the doc names no version");
    assert!(named.iter().all(|x| *x == own[0]), "{named:?} and {own:?}");
}
