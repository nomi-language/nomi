//! Where a statement ends: each stands on its own line, in every place that
//! holds statements.

use nomi_syntax::lexer::lex;
use nomi_syntax::parser::{parse_all, parse_file};

/// Every place that holds statements, with `@` where they stand.
const PLACES: [&str; 14] = [
    "fn f()\n    @\nend\n",
    "fn f()\n    if c then\n        @\n    else\n        g()\n    end\nend\n",
    "fn f()\n    if c then\n        g()\n    else\n        @\n    end\nend\n",
    "fn f()\n    case c\n        1 ->\n            @\n        _ -> g()\n    end\nend\n",
    "fn f()\n    h = fn a ->\n        @\n    end\n    h(1)\nend\n",
    "fn f()\n    defer fn ->\n        @\n    end\nend\n",
    "fn f()\n    begin\n        @\n    end\nend\n",
    "fn f()\n    concurrent scope\n        @\n    end\nend\n",
    "fn f()\n    x = g() else\n        @\n    end\nend\n",
    "fn f()\n    with App.a = 1\n    @\nend\n",
    "test \"t\"\n    assert g()\n    @\nend\n",
    "test \"t\"\n    subtests rows, row\n        assert g()\n        @\n    end\nend\n",
    "interface I\n    fn f(x: self)\n        @\n    end\nend\n",
    "//! assert g()\n//! @\nfn f() end\n",
];

/// Two statements on one line, as what is before the second and the second.
const PAIRS: [(&str, &str); 21] = [
    ("g(1) ", "g(2)"),
    ("x = 1 ", "dbg x"),
    ("x = 1 ", "y = 2"),
    ("x = 1 ", "{a:} = y"),
    ("x = 1 ", "_ = y"),
    ("x = 1 ", "return x"),
    ("x = 1 ", "if x then g() else h()"),
    ("x = 1 ", "case x end"),
    ("x = 1 ", "try g()"),
    ("x = 1 ", "must g()"),
    ("x = 1 ", "not x"),
    ("x = 1 ", "begin end"),
    ("x = 1 ", "defer g()"),
    ("x = 1 ", "with App.a = 2"),
    ("x = 1 ", "assert x"),
    ("x = 1 ", "refute x"),
    ("x = 1 ", "unreachable \"no\""),
    ("x = 1 ", "Sql\"select\""),
    ("x = \"a\"", "[1]"),
    ("x = \"a\" ", "[1]"),
    ("x = 2", "days"),
];

/// Two declarations on one line.
const DECLARATIONS: [(&str, &str); 10] = [
    ("once a = 1 ", "once b = 2\n"),
    ("import std::io ", "import std::fs\n"),
    ("fn f() end ", "fn g() end\n"),
    ("struct A end ", "pub struct B end\n"),
    ("struct A\n    fn f() end ", "fn g() end\nend\n"),
    ("struct A\n    once a = 1 ", "once b = 1\nend\n"),
    ("impl I for A\n    fn f() end ", "fn g() end\nend\n"),
    (
        "group \"g\"\n    clock Clock.Virtual ",
        "test \"b\"\n        assert x\n    end\nend\n",
    ),
    (
        "group \"g\"\n    test \"a\"\n        assert x\n    end ",
        "test \"b\"\n        assert x\n    end\nend\n",
    ),
    ("derive Display for A ", "derive Hashable for A\n"),
];

fn accepted(source: &str) -> Result<(), String> {
    match parse_file(&lex(source.as_bytes())) {
        Ok(_) => Ok(()),
        Err(e) => Err(format!("{source}\n{e}")),
    }
}

/// The errors of `source`, each as its line, column and message.
fn errors(source: &str) -> Vec<(usize, usize, String)> {
    let tokens = lex(source.as_bytes());
    assert!(parse_file(&tokens).is_err(), "accepted:\n{source}");
    let errors = parse_all(&tokens).expect_err(source).into_iter();
    errors
        .map(|e| (e.pos.line as usize, e.pos.col as usize, e.message))
        .collect()
}

/// Where the text after `before` stands.
fn place(before: &str) -> (usize, usize) {
    let line = before.rsplit('\n').next().unwrap_or("");
    (before.matches('\n').count() + 1, line.len() + 1)
}

/// Requires `before` and `second` together to have one error, at `second`,
/// and the two to be read when `second` is on the next line.
fn is_second(before: &str, second: &str) {
    let (line, col) = place(before);
    let found = errors(&format!("{before}{second}"));
    let [(at, column, message)] = &found[..] else {
        panic!("{before}{second}\n{found:?}");
    };
    assert_eq!((*at, *column), (line, col), "{before}{second}\n{message}");
    assert!(
        message.starts_with("unexpected ")
            && message.ends_with(" after a statement: each statement stands on its own line"),
        "{before}{second}\n{message}"
    );
}

#[test]
fn a_second_statement_on_a_line_is_an_error() {
    for place in PLACES {
        let (before, after) = place.split_once('@').expect("a place");
        for (first, second) in PAIRS {
            is_second(&format!("{before}{first}"), &format!("{second}{after}"));
            let margin = before.rsplit('\n').next().unwrap_or("");
            let apart = format!("{before}{first}\n{margin}{second}{after}");
            accepted(&apart).unwrap();
        }
    }
}

#[test]
fn a_second_declaration_on_a_line_is_an_error() {
    for (first, second) in DECLARATIONS {
        is_second(first, second);
        let indent = if first.contains('\n') { "    " } else { "" };
        accepted(&format!("{first}\n{indent}{second}")).unwrap();
    }
}

/// What a statement is not ended by: its own parts on a line, and a line that
/// goes on with the one above it.
#[test]
fn one_statement_is_read_whole() {
    for statement in [
        "if c then g() else h()",
        "x = if c then 1 else 2",
        "case c\n        1 -> g()\n        _ -> h()\n    end",
        "x = fn a -> a",
        "x = g() else return",
        "x = 1 // a comment",
        "if c then\n        g() end",
        "if c then\n        g() else\n        h()\n    end",
        "begin end",
        "x = a\n        and b\n        or c",
        "x = a\n        == b",
        "x = a // a comment\n        // another\n        |> g()",
        "x = g(\n        1,\n        2\n    )",
        "x =\n        1",
        "x = 1 +\n        2",
    ] {
        accepted(&format!("fn f()\n    {statement}\nend\n")).unwrap();
    }
}

/// A token that no statement starts with keeps the error that says more, and
/// none of them makes a second statement of what follows it.
#[test]
fn a_token_that_starts_no_statement_is_an_error() {
    for (text, want) in [
        ("x = 1 )", "unexpected `)`"),
        ("x = 1 ]", "unexpected `]`"),
        ("x = 1 }", "unexpected `}`"),
        ("x = 1, y", "unexpected `,`"),
        ("x = 1 : y", "unexpected `:`"),
        ("x = 1 = y", "unexpected `=`"),
        ("x = 1 -> y", "unexpected `->`"),
        ("x = 1 => y", "unexpected `=>`"),
        ("x = 1 | y", "unexpected `|`"),
        ("x = 1 ^ y", "unexpected `^`"),
        ("x = 1 then y", "`then` is a pipe stage: write `value |> then fn v -> ...`"),
        ("x = 1 .. = y", "unexpected `=`"),
        ("x = a :: y", "unexpected `::`"),
        ("x = 1 when y", "unexpected `when`"),
        ("x = 1 where y", "unexpected `where`"),
        ("x = 1 for y", "unexpected `for`"),
        ("x = 1 tap y", "`tap` is a pipe stage: write `value |> tap fn v -> ...`"),
        ("x = 1 @ 2", "unexpected '@': Nomi has no decorators"),
        ("x = 1 @y", "`@y` is not supported: Nomi has no decorators"),
        ("x = 1 # y", "a Nomi comment starts with `//`, not `#`"),
        ("x = 1 % y", "`%` is not an operator: write `Int.remainder(a, b)`, or `Int.modulo(a, b)` for a result that takes the divisor's sign"),
        ("x = 1 /// y", "a `///` doc comment documents the declaration after it, so it can't go inside a body; use `//` for a comment here"),
        ("x = 1 $ y", "unexpected `$`"),
    ] {
        let found = errors(&format!("fn f()\n    {text}\nend\n"));
        assert_eq!(found[0].2, want, "{text}");
    }
}

#[test]
fn a_semicolon_is_an_error() {
    let problem = "Nomi has no `;`: a newline ends a statement";
    for source in [
        "fn f()\n    g(1)@ g(2)\nend\n",
        "fn f()\n    x = 1@\n    g(x)\nend\n",
        "fn f()\n    x = 1@ // a comment\n    g(x)\nend\n",
        "fn f()\n    return@\nend\n",
        "fn f()\n    @\nend\n",
        "fn f()@\n    g()\nend\n",
        "fn f()\n    g()\nend@\n",
        "import std::io@\n",
        "import std::io@ import std::fs\n",
        "struct A\n    x: Int@\nend\n",
        "struct A\n    x: Int@ y: Int\nend\n",
        "struct A\n    x: Int = 1@ y: Int\nend\n",
        "enum A\n    B@ C\nend\n",
        "enum A\n    B Int@ C\nend\n",
        "interface I\n    fn f(x: self)@ fn g(x: self)\nend\n",
        "type A Int@ end\n",
        "fn f(a: {x: Int@ y: Int}) end\n",
        "//! assert g(1)@ assert g(2)\nfn f() end\n",
        "//! assert g(1)@\n//! assert g(2)\nfn f() end\n",
    ] {
        let (before, after) = source.split_once('@').expect("a place");
        let (line, col) = place(before);
        let found = errors(&format!("{before};{after}"));
        assert_eq!(found, [(line, col, problem.to_string())], "{source}");
    }
}

/// Each line that ends with one is its own error, so that all of them show at
/// once.
#[test]
fn each_semicolon_is_reported() {
    let found = errors("fn f()\n    x = 1;\n    y = g(x);\n\n    h(y);\nend\n");
    let places: Vec<_> = found.iter().map(|x| (x.0, x.1)).collect();
    assert_eq!(places, [(2, 10), (3, 13), (5, 9)]);
}

#[test]
fn members_of_a_declaration_stand_on_lines_of_their_own() {
    for (before, second, want) in [
        (
            "struct A\n    x: Int ",
            "y: Int\nend\n",
            "struct fields are newline-separated",
        ),
        (
            "enum A\n    B Int ",
            "C\nend\n",
            "enum variants are newline-separated",
        ),
        (
            "interface I\n    fn f(x: self) ",
            "fn g(x: self)\nend\n",
            "interface functions are newline-separated",
        ),
    ] {
        let (line, col) = place(before);
        let found = errors(&format!("{before}{second}"));
        assert_eq!(found[0], (line, col, want.to_string()));
        accepted(&format!("{before}\n{second}")).unwrap();
    }
}

/// The specification's limit: a chain counts as it is parsed, a level for each
/// operator.
#[test]
fn a_chain_has_a_thousand_terms() {
    let once = |terms: usize| format!("once total: Int = {}1\n", "1 + ".repeat(terms - 1));
    assert!(parse_all(&lex(once(1000).as_bytes())).is_ok());
    let errors = parse_all(&lex(once(1001).as_bytes())).expect_err("too deep");
    let said: Vec<_> = errors.iter().map(|x| &*x.message).collect();
    let want = "code deeper than 1000 levels; move a part of it into a binding or a function";
    assert_eq!(said, [want]);
}

/// A body that is too deep says so once, where it is, and not at each
/// statement below.
#[test]
fn a_body_is_too_deep_once() {
    let row = " + 1".repeat(2000);
    let text = format!("fn f() -> Int\n    _x = 1{row}\n    y = f()\n    f()\nend\n");
    let errors = parse_all(&lex(text.as_bytes())).expect_err("too deep");
    let said: Vec<_> = errors.iter().map(|x| (x.pos.line, &*x.message)).collect();
    let want = "code deeper than 1000 levels; move a part of it into a binding or a function";
    assert_eq!(said, [(2, want)]);
}

#[test]
fn what_nests_too_deep_is_said_at_its_outermost_level() {
    let (open, close) = ("(".repeat(300), ")".repeat(300));
    let text = format!("fn f() -> Int\n    {open}1{close}\nend\n");
    let errors = parse_all(&lex(text.as_bytes())).expect_err("too deep");
    let said: Vec<_> = errors.iter().map(|x| (x.pos.col, &*x.message)).collect();
    let want = "nesting deeper than 256 levels; move the inner part into a binding or a function";
    assert_eq!(said, [(5, want)]);
}
