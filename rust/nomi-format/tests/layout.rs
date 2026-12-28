//! A few layouts of each part of the formatter, for a run without the cases
//! of `tests/differential.rs`. Each expected text is what the Go formatter
//! prints.

use nomi_format::format;

fn check(source: &[u8], want: &[u8]) {
    let got = format(source).expect("a text that parses");
    let text = String::from_utf8_lossy;
    assert_eq!(text(&got), text(want));
    assert_eq!(got, want);
    let again = format(want).expect("the output parses");
    assert_eq!(again, want, "a second format");
}

#[test]
fn imports_are_gathered_and_sorted() {
    check(
        b"import std::json.Json\nimport app.{b, a}\npub import x.Y\nimport std::io\n\nfn f() -> Int\n1\nend\n",
        b"import\n    std::io\n    std::json.Json\n    app.{a, b}\nend\npub import x.Y\n\nfn f() -> Int\n    1\nend\n",
    );
}

#[test]
fn a_tail_return_is_dropped() {
    check(
        b"fn f(x: Int) -> Int\n  if x > 1 then\n    return 1\n  else\n    return 2\n  end\nend\n",
        b"fn f(x: Int) -> Int\n    if x > 1 then 1 else 2\nend\n",
    );
}

#[test]
fn a_comment_keeps_its_list_on_lines() {
    check(
        b"fn f() -> Int\n  g(1, // one\n  2)\nend\n",
        b"fn f() -> Int\n    g(\n        1, // one\n        2,\n    )\nend\n",
    );
}

#[test]
fn arms_and_fields_are_aligned() {
    check(
        b"struct P\n  x: Int = 1\n  name: String = \"\"\nend\n\nfn f(p: P) -> Int\n  case p.x\n    1 -> 2\n    other when other > 9 -> 3\n    _ -> 4\n  end\nend\n",
        b"struct P\n    x:    Int = 1\n    name: String = \"\"\nend\n\nfn f(p: P) -> Int\n    case p.x\n        1                    -> 2\n        other when other > 9 -> 3\n        _                    -> 4\n    end\nend\n",
    );
}

#[test]
fn a_byte_that_is_not_utf8_stays_in_its_comment() {
    check(
        b"fn f() -> Int\n  1 // \xff\xc3\nend\n",
        b"fn f() -> Int\n    1 // \xff\xc3\nend\n",
    );
}

#[test]
fn a_shebang_stays_first() {
    check(
        b"#!/usr/bin/env nomi  \n\n\nfn main() -> Unit\n  g()\nend\n",
        b"#!/usr/bin/env nomi\n\nfn main() -> Unit\n    g()\nend\n",
    );
}

#[test]
fn a_text_that_does_not_parse_is_its_error() {
    let error = format(b"fn f(\n").expect_err("no text");
    assert!(!error.to_string().is_empty());
}
