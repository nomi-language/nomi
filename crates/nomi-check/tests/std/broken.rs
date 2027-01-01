//! Checks files with syntax errors, and texts that go deeper than a checker
//! that calls itself for each level has stack for.

use std::thread;

use nomi_check::arena::FileId;
use nomi_check::check_bodies_of;
use nomi_check::program::Program;
use nomi_check::source::Sources;

use crate::std_sources;

/// The stack of a program's first thread. A debug build's frames are larger.
pub const STACK: usize = if cfg!(debug_assertions) { 64 } else { 8 } << 20;

/// Checks `text` as a file that may have errors, beside std.
pub fn checked(text: &str) -> (Sources, Program, FileId) {
    let mut sources = std_sources();
    let file = sources.add_broken("", "main", text);
    sources.entry = Some(file);
    let program = check_bodies_of(&sources, |x| x == file);
    (sources, program, file)
}

/// What the parser says of `text`, and what the checker does.
fn said(text: &str) -> (Vec<String>, Vec<String>) {
    let (sources, program, file) = checked(text);
    let syntax = sources[file].errors.iter();
    let syntax = syntax.map(|x| format!("{}:{} {}", x.pos.line, x.pos.col, x.message));
    let found = program.diagnostics.iter().filter(|x| x.file == file);
    let found = found.map(|x| {
        let message = x.problem.message(&program);
        format!("{}:{} {message}", x.pos.line, x.pos.col)
    });
    (syntax.collect(), found.collect())
}

/// What is wrong in a declaration that is only partly read is not said. The
/// others are checked as in any file, and see what the broken one declares.
#[test]
fn a_broken_declaration_leaves_the_rest_checked() {
    let (syntax, found) = said(
        "\
fn half(n: Int) -> String
  x = n +
  y = missing
  n
end

fn whole() -> Int
  half(1)
end
",
    );
    assert_eq!(syntax.len(), 1, "{syntax:?}");
    assert!(syntax[0].starts_with("3:5 "), "{syntax:?}");
    let mismatch = "8:3 return type mismatch: expected Int, got String";
    assert_eq!(found, [mismatch]);
}

/// A text that is right reads the same either way.
#[test]
fn a_right_text_has_no_errors() {
    let (syntax, found) = said("fn main()\n  x: Int = \"a\"\nend\n");
    assert!(syntax.is_empty(), "{syntax:?}");
    assert_eq!(found.len(), 2, "{found:?}");
}

/// Each row nests, or leads from one declaration to the next, 20,000 times.
/// It ends with what is said first, where that is said for its length.
#[test]
fn no_depth_overflows_the_stack() {
    const N: usize = 20_000;
    let body = |x: String| format!("fn f(x: Int) -> Int\n  {x}\nend\n");
    let around =
        |open: &str, inside: &str, close: &str| body(open.repeat(N) + inside + &close.repeat(N));
    let each = |of: &dyn Fn(usize) -> String| (0..N).map(of).collect::<String>();
    let nesting = Some("nesting deeper than 256 levels");
    let deep = Some("code deeper than 1000 levels");
    let rows: Vec<(&str, String, Option<&str>)> = vec![
        ("operators", around("", "1", " + 1"), deep),
        ("stages", around("", "1", " |> f()"), deep),
        ("fields", around("", "x", ".a"), deep),
        ("calls of calls", around("", "f", "(1)"), deep),
        (
            "else if",
            around("if x == 1 then\n1\nelse ", "if x == 1 then\n1\nend", ""),
            deep,
        ),
        ("parentheses", around("(", "1", ")"), nesting),
        ("lists", around("[", "1", "]"), nesting),
        ("not", around("not ", "x", ""), nesting),
        ("interpolations", around("\"${", "1", "}\""), nesting),
        ("ifs", around("if x == 1 then\n", "1\n", "end\n"), nesting),
        ("cases", around("case x\n_ -> ", "1\n", "end\n"), nesting),
        (
            "types",
            body("x: ".to_string() + &"List<".repeat(N) + "Int"),
            nesting,
        ),
        (
            "function types",
            body("x: ".to_string() + &"() -> ".repeat(N) + "Int"),
            nesting,
        ),
        (
            "patterns",
            body("case x\n".to_string() + &"Some(".repeat(N) + "x"),
            nesting,
        ),
        (
            "alternatives",
            body("case x\n1".to_string() + &" or 1".repeat(N)),
            None,
        ),
        ("functions", around("fn g() -> Int\n", "1\n", "end\n"), deep),
        ("tests", "test \"a\"\n".repeat(N), None),
        ("groups", "group \"a\"\n".repeat(N), None),
        ("open braces", around("{", "", ""), None),
        (
            "onces",
            each(&|i| format!("once o{i} = o{}\n", i + 1)) + &format!("once o{N} = 1\n"),
            Some("follows from a chain of too many others"),
        ),
        (
            "annotated onces",
            each(&|i| format!("once o{i}: Int = o{}\n", i + 1)) + &format!("once o{N}: Int = 1\n"),
            None,
        ),
        (
            "aliases",
            each(&|i| format!("typealias A{i} List<A{}>\n", i + 1))
                + &format!("typealias A{N} Int\n"),
            Some("through a chain of too many others"),
        ),
        (
            "calls",
            each(&|i| format!("fn f{i}() -> Int\n  f{}()\nend\n", i + 1))
                + &format!("fn f{N}() -> Int\n  1\nend\n"),
            None,
        ),
        (
            "defaults",
            each(&|i| format!("fn f{i}(x = f{}()) -> Int\n  x\nend\n", i + 1))
                + &format!("fn f{N}() -> Int\n  1\nend\n"),
            None,
        ),
        (
            "structs",
            each(&|i| format!("struct S{i}\n  a: S{}\nend\n", i + 1))
                + &format!("struct S{N}\n  a: Int\nend\nfn same?(x: S0) -> Bool\n  x == x\nend\n"),
            None,
        ),
        (
            "distinct types",
            each(&|i| format!("type T{i} T{}\nend\n", i + 1))
                + &format!("type T{N} Int\nend\nfn same?(x: T0) -> Bool\n  x == x\nend\n"),
            None,
        ),
        ("a type over itself", "type E E\n".into(), None),
        (
            "a type over a list of itself",
            "type E List<E>\nend\n".into(),
            None,
        ),
    ];
    for (name, text, want) in rows {
        println!("{name}");
        let check = move || said(&text);
        let thread = thread::Builder::new().stack_size(STACK).spawn(check);
        let (syntax, found) = thread.expect("a thread").join().expect("no panic");
        if let Some(want) = want {
            let mut all = syntax.iter().chain(&found);
            assert!(all.any(|x| x.contains(want)), "{name}: {want} is not said");
        }
    }
}
