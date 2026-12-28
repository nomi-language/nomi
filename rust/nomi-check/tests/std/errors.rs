//! The errors of these stages, with their texts, over programs too small to
//! need the export.

use crate::std_sources;

/// The errors in `text`, each as its line, its column and its message.
fn errors(text: &str) -> Vec<String> {
    let mut sources = std_sources();
    let added = sources.add("", "main", text);
    assert!(added.is_ok(), "{text} does not parse");
    sources.entry = added.ok();
    let program = nomi_check::check(&sources);
    let errors = program.diagnostics.iter().map(|x| {
        let message = x.problem.message(&program);
        format!("{}:{} {message}", x.pos.line, x.pos.col)
    });
    errors.collect()
}

#[test]
fn errors_say_what_go_says() {
    let cases: &[(&str, &[&str])] = &[
        (
            "fn a() end\n\nfn a() end\n",
            &["3:4 'a' is already defined in this scope as a function"],
        ),
        (
            "import std::nothing\nimport shapes\n",
            &[
                "1:8 no module `std::nothing`: the standard library has no nothing.nomi",
                "2:8 no module `shapes`: no file shapes.nomi in this file's directory",
            ],
        ),
        (
            "import std::option.nothing\n",
            &["1:20 file 'std::option' has no exported name 'nothing'"],
        ),
        (
            "enum Option\n    A\nend\n",
            &[
                "1:6 type name 'Option' is reserved by the language and cannot be redeclared as \
                 an enum; pick a different name (e.g. `enum MyOption`)",
            ],
        ),
        (
            "struct A\n    b: B\n    c: List<Int, Int>\nend\n",
            &[
                "2:8 unknown type \"B\"",
                "3:8 `List` expects 1 type argument, got 2",
            ],
        ),
        (
            "typealias A B\ntypealias B A\n",
            &[
                "1:11 typealias 'A' refers to itself (A → B → A)",
                "2:11 typealias 'B' refers to itself (B → A → B)",
            ],
        ),
        (
            "type A B end\ntype B A end\n",
            &["2:6 type 'B' is defined in terms of itself (B → A → B)"],
        ),
        (
            "struct Box<T = Box>\n    item: Option<T>\nend\n",
            &[
                "1:12 `Box`'s default for `T` names `Box` itself, which would never end; write \
                 the argument where `Box` is used",
            ],
        ),
        (
            "struct A\n    b: Int\nend\n\nimpl a for A\nend\n",
            &["5:1 impl block: undefined interface 'a'"],
        ),
    ];
    for (text, expected) in cases {
        assert_eq!(errors(text), *expected, "{text}");
    }
}
