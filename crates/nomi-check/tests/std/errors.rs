//! The errors of these stages, with their texts, over programs too small to
//! need the export.

use nomi_check::program::{Means, Program};

use crate::std_sources;

/// The errors in `text`, each as its line, its column and its message.
fn errors(text: &str) -> Vec<String> {
    errors_beside(&[], text)
}

/// The program of `text`, which may import `others`, each a name and a text.
pub(crate) fn checked(others: &[(&str, &str)], text: &str) -> Program {
    let mut sources = std_sources();
    for (name, other) in others {
        assert!(
            sources.add("", name, other).is_ok(),
            "{other} does not parse"
        );
    }
    let added = sources.add("", "main", text);
    assert!(added.is_ok(), "{text} does not parse");
    sources.entry = added.ok();
    nomi_check::check(&sources)
}

/// The errors in `text`, which may import `others`.
pub(crate) fn errors_beside(others: &[(&str, &str)], text: &str) -> Vec<String> {
    let program = checked(others, text);
    let errors = program.diagnostics.iter().map(|x| {
        let message = x.problem.message(&program);
        format!("{}:{} {message}", x.pos.line, x.pos.col)
    });
    errors.collect()
}

/// The errors in `text`, which may import `others`, each with its helps after
/// it.
pub(crate) fn helped_beside(others: &[(&str, &str)], text: &str) -> Vec<String> {
    let program = checked(others, text);
    let errors = program.diagnostics.iter().map(|x| {
        let message = x.problem.message(&program);
        let mut parts = vec![format!("{}:{} {message}", x.pos.line, x.pos.col)];
        parts.extend(x.hints(&program).iter().map(|x| x.to_string()));
        parts.join("; ")
    });
    errors.collect()
}

#[test]
fn errors_have_a_place_and_these_words() {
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

#[test]
fn an_opaque_struct_is_updated_in_its_own_file_alone() {
    let counter = "pub opaque struct Counter\n    value: Int\nend\n\n\
                   pub fn new() -> Counter\n    Counter{value: 0}\nend\n\n\
                   pub fn next(c: Counter) -> Counter\n    {..c, value: old + 1}\nend\n";
    let refused = |field: &str| {
        format!(
            "cannot update field '{field}' of opaque type 'Counter' outside `counter.nomi` — use \
             an exported constructor function"
        )
    };
    let updates = [
        ("{..b, inner: {.., value: 9}}", 23, "value"),
        ("Struct.update(b, {inner: {.., value: 9}})", 35, "value"),
        ("{..b.inner, value: 9}", 17, "value"),
        ("{..b.inner, other: 9}", 17, "other"),
    ];
    for (update, col, field) in updates {
        let text = format!(
            "import counter.{{self, Counter}}\n\nstruct Box\n    inner: Counter\nend\n\n\
             fn main()\n    b = Box{{inner: counter.next(counter.new())}}\n    _ = {update}\nend\n"
        );
        let expected = [format!("9:{} {}", col + 4, refused(field))];
        assert_eq!(
            errors_beside(&[("counter", counter)], &text),
            expected,
            "{update}"
        );
    }
}

#[test]
fn a_bare_spread_of_another_kind_is_refused_at_the_spread() {
    let cases = [
        (
            "tags: Set[.., 1]",
            "26 set spread `..` requires a set, got List<Int>",
        ),
        (
            "tags: Vector[.., 1]",
            "29 vector spread `..` requires a vector, got List<Int>",
        ),
        ("n: [.., 1]", "20 list spread `..` requires a list, got Int"),
        (
            "tags: {.., 1 => 1}",
            "23 map spread `..` requires a map, got List<Int>",
        ),
    ];
    for (field, error) in cases {
        let text = format!(
            "struct A\n    tags: List<Int>\n    n: Int\nend\n\nfn main()\n    \
             a = A{{tags: [1], n: 1}}\n    _a = {{..a, {field}}}\nend\n"
        );
        assert_eq!(errors(&text), [format!("8:{error}")], "{field}");
    }
}

#[test]
fn a_default_that_does_not_fit_every_use_of_its_type_is_refused() {
    let text = "interface Zeroed\n    fn zero() -> self\nend\n\n\
                struct A<T> where T: Zeroed\n    ok: List<T> = []\n    made: T = T.zero()\n    \
                bad: List<T> = [1]\nend\n";
    let expected = ["8:20 field 'bad' of A: expected List<T>, got List<Int>"];
    assert_eq!(errors(text), expected);
}

#[test]
fn a_map_keyed_by_an_interface_has_no_json() {
    let text = "import std::json.ToJson\n\nstruct A\n    m: List<Map<Hashable, Int>>\n    \
                n: Map<String, Int>\nend\n\nderive ToJson for A\n";
    let expected = [
        "4:5 no impl of `ToJson` for `Map<Hashable, Int>` (required via `derive ToJson for A`, \
         field `m`)",
    ];
    assert_eq!(errors(text), expected);
}

#[test]
fn a_function_that_takes_too_much_has_one_error() {
    let text = "fn use(f: (Int) -> Int) -> Int\n    f(1)\nend\n\nfn main()\n    \
                _ = use(fn _, 1 -> 2)\nend\n";
    let expected = ["6:13 argument 1: expected (Int) -> Int, got (Int, _) -> Int"];
    assert_eq!(errors(text), expected);
}

#[test]
fn a_misspelled_import_is_near_any_name_in_scope_there() {
    let shapes = "pub struct Circle\nend\n";
    let home = "import\n    shapes.Circle\n    std::json as jay\nend\n\n\
                private struct Hidden\nend\n\npub fn one() -> Int\n    1\nend\n";
    let cases = [
        ("std::duration", "Nope", Some("None")),
        ("std::duration", "Durration", Some("Duration")),
        ("std::duration", "Orderign", None),
        ("std::io", "prnt", Some("print")),
        ("home", "Nope", Some("None")),
        ("home", "Lisst", Some("List")),
        ("home", "Circel", Some("Circle")),
        ("home", "jey", Some("jay")),
        ("home", "hoome", Some("home")),
        ("home", "onne", Some("one")),
        ("home", "Hiden", None),
    ];
    for (module, name, near) in cases {
        let text = format!("import {module}.{{{name}}}\n");
        // The file whose imports are bound last comes first.
        let program = checked(&[("home", home), ("shapes", shapes)], &text);
        let near = near.map(|x| format!("did you mean '{x}'?"));
        let help = program.diagnostics.first().map(|x| x.help.clone());
        let near = Some(Vec::from_iter(near));
        assert_eq!(help, near, "{module}.{name}");
    }
}

#[test]
fn a_key_needs_equality_and_a_hash_that_agrees() {
    let text = "derive Hashable for R

struct R
    x: Int
end

impl Equatable for R
    fn equal?(a: R, b: R) -> Bool
        a.x == b.x
    end
end

type Rs Set<R> end

fn main()
    r = R{x: 1}
    it: Iter<Int> = [1]
    a = [Some(r)] |> Iter.to_set()
    b = Set[r]
    c = Rs[r]
    d = {it => 1}
    e = Set[[1]]
    _ = (a, b, c, d, e)
end
";
    let own = "its own `Equatable` and only a derived `Hashable`, so equal elements could not be \
               found by hash";
    let expected = [
        "1:8 `R` has its own `Equatable`, so it cannot derive `Hashable`".to_string(),
        format!("18:19 `Option<R>` cannot be a Set element: it holds `R`, which has {own}"),
        format!("19:9 `R` cannot be a Set element: it has {own}"),
        "21:9 `Iter<Int>` cannot be a Map key: an Iter has no equality or hashing; collect it \
         into a list with `Iter.to_list` first"
            .to_string(),
    ];
    assert_eq!(errors(text), expected);
}

#[test]
fn a_module_path_names_the_module_and_not_a_function_called_the_same() {
    let made = "pub struct Made\nend\n\npub fn made() -> Made\n    Made{}\nend\n";
    let text = "import box\n\nfn main()\n    _ = box::made.Made{}\nend\n";
    let program = checked(&[("box/made", made)], text);
    assert!(program.diagnostics.is_empty());
    let mut used = program.uses.iter().filter(|x| {
        let ((_, pos), _) = x;
        (pos.line, pos.col) == (4, 14)
    });
    let means = used.next().map(|x| x.1.means);
    assert!(matches!(means, Some(Means::Module(_))), "{means:?}");
}

/// A list says once that its bare variants have no enum, and still says that
/// one stands where another type is asked for.
#[test]
fn a_variant_where_a_number_is_asked_for_is_refused() {
    let size = "enum Size\n    Small\n    Large\nend\n\n";
    let list = "    _ = [(.Small, 1), (.Large, Int.abs(.Red))]\n";
    let found = errors(&format!("{size}fn main()\n{list}end\n"));
    assert_eq!(
        found,
        [
            "7:11 .Small requires a determinable enum type at this position; annotate the \
             binding or qualify the variant",
            "7:40 .Red resolves only to enum variants, but the expected type at this position \
             is Int",
        ]
    );
}

/// An import of a subtype is used where a call of its rule proves it, unless
/// the rule's own file names the subtype.
#[test]
fn an_import_that_a_call_of_a_rule_needs() {
    let checks = "pub fn email?(s: String) -> Bool\n    s != \"\"\nend\n\n\
                  pub fn checked?(s: String) -> Bool\n    s != \"\"\nend\n\n\
                  pub subtype Checked String\n    when checked?\nend\n";
    let mail = "import checks\n\npub subtype Email String\n    when checks.email?\nend\n\n\
                pub fn send(to: Email) -> String\n    to\nend\n";
    let main = |import: &str, call: &str| {
        let text = format!(
            "import checks\nimport mail\nimport {import}\n\nfn main()\n    s = \"a\"\n    \
             if checks.{call}(s) then\n        _ = mail.send(s)\n    end\nend\n"
        );
        errors_beside(&[("checks", checks), ("mail", mail)], &text)
    };
    assert_eq!(main("mail.{Email}", "email?"), [""; 0]);
    let unused = main("checks.{Checked}", "checked?");
    assert!(
        unused
            .iter()
            .any(|x| x.starts_with("3:") && x.contains("'Checked' is unused")),
        "{unused:?}"
    );
}

/// The groups of a `Regex` are a struct when each has a name that a field can
/// have, and those of a pattern that is none are not known.
#[test]
fn a_regex_has_the_type_of_its_groups() {
    for (pattern, want) in [
        (
            r"(?P<key>\w+)=(?<n>\d+)?",
            "{key: String, n: Option<String>}",
        ),
        (r"(?P<Key>\w+)=(?P<value>\w+)", "(String, String)"),
        (r"(?P<fn>\w+)=(?P<value>\w+)", "(String, String)"),
        (r"(?P<1st>\w+)=(?P<value>\w+)", "(String, String)"),
        ("(?P<a>x)(?P<a>y)", "(String, String)"),
        ("(?P<a>x)(y)|z", "(Option<String>, Option<String>)"),
        ("(", "List<Option<String>>"),
    ] {
        let text =
            format!("import std::regex.Regex\n\nfn main()\n    _: Int = Regex`{pattern}`\nend\n");
        let want = format!("4:19 type mismatch: expected Int, got Regex<{want}>");
        assert_eq!(errors(&text), [want]);
    }
}

/// The errors of a function whose body is `body`, below some declarations.
fn errors_in(body: &str) -> Vec<String> {
    let above = "struct Home\n    city: String\nend\n\nstruct Person\n    name: String\n    \
                 visits: Int\n    home: Home\nend\n\n\
                 fn ada() -> Person\n    Person{name: \"Ada\", visits: 1, home: Home{city: \"x\"}}\n\
                 end\n\nfn main()\n";
    let lines = above.lines().count();
    let errors = errors(&format!("{above}{body}end\n")).into_iter().map(|x| {
        let (line, rest) = x.split_once(':').expect("a line");
        let line: usize = line.parse().expect("a number");
        format!("{}:{rest}", line - lines)
    });
    errors.collect()
}

#[test]
fn an_old_that_a_binding_is_named_too_is_refused_in_an_update_alone() {
    let two = "`old` here could be the binding `old` or the value this field holds; rename the \
               binding";
    let refused = [
        ("{..ada(), name: old + \"!\"}", 25),
        ("Struct.update(ada(), {name: old + \"!\"})", 37),
        ("{..ada(), home: {.., city: old + \"!\"}}", 36),
        ("{..ada(), home: {..old, city: \"y\"}}", 28),
        ("{..{\"a\" => \"b\"}, \"a\" => old + \"!\"}", 33),
    ];
    for (update, col) in refused {
        let body = format!("    old = \"x\"\n    _ = {update}\n");
        assert_eq!(errors_in(&body), [format!("2:{col} {two}")], "{update}");
        let body = format!("    _ = {update}\n");
        let own = match update.contains("..old") {
            true => vec![format!(
                "1:{col} `..old` is the value this field holds: write `..`"
            )],
            false if update.contains("=>") => {
                vec![format!(
                    "1:{col} a missing key leaves `old` no String to read"
                )]
            }
            false => Vec::new(),
        };
        assert_eq!(errors_in(&body), own, "{update} with no binding");
    }
    let read = [
        "Home{city: old}",
        "{..ada(), name: \"y\"}",
        "{\"b\" => old, ..{\"a\" => \"b\"}}",
    ];
    for value in read {
        let body = format!("    old = \"x\"\n    _ = {value}\n    _ = old\n");
        assert!(errors_in(&body).is_empty(), "{value}");
    }
}

#[test]
fn a_type_in_a_body_has_no_functions() {
    let body = "    struct Row\n        n: Int\n\n        fn read(r: Row) -> Int\n            \
                missing\n        end\n    end\n\n    _ = Row{n: 1}.n\n    _ = Row.read(Row{n: 1})\n";
    let expected = [
        "4:9 `Row` is declared in a function body, and a type declared in a body has no \
         functions: declare `Row` at file level to give it `read`",
        "10:13 type 'Row' has no member 'read'",
    ];
    assert_eq!(errors_in(body), expected);
}

#[test]
fn a_pub_import_lists_public_items_alone() {
    let engine = "pub fn fast() -> Int\n    slow()\nend\n\nfn slow() -> Int\n    1\nend\n";
    let cases: [(&str, &[&str]); 3] = [
        (
            "pub import engine.{fast, slow as late}\n",
            &["1:26 `slow` is internal, and `pub import` re-exports public items only"],
        ),
        ("pub import engine.{fast}\n", &[]),
        (
            "import engine.{slow}\n\nfn main()\n    _ = slow()\nend\n",
            &[],
        ),
    ];
    for (text, expected) in cases {
        let errors = errors_beside(&[("engine", engine)], text);
        assert_eq!(errors, expected, "{text}");
    }
}

#[test]
fn a_walk_of_tasks_that_nothing_reads_is_refused() {
    let unread = "`Task.map` starts its tasks as its results are read, and `_ =` reads none; end \
                  the pipe with `Iter.run()`";
    let walk = "[1] |> Task.map(fn n -> n, max_running: 1)";
    let cases = [
        (format!("_ = {walk}"), Some(16)),
        (format!("_unread = {walk}"), Some(22)),
        (format!("_ = {walk} |> Iter.to_list()"), None),
        (format!("{walk} |> Iter.run()"), None),
    ];
    for (body, col) in cases {
        let text = format!("import std::tasks.Task\n\nfn main()\n    {body}\nend\n");
        let expected = Vec::from_iter(col.map(|x| format!("4:{x} {unread}")));
        assert_eq!(errors(&text), expected, "{body}");
    }
}

/// A file's scope names the files it imports, and itself, and neither is a
/// member that another file reaches through it.
#[test]
fn a_file_is_no_member_of_a_file() {
    let text = "import std::io\n\nfn main()\n  io.\n  io.print(1)\nend\n";
    assert_eq!(errors(text), ["5:3 file 'io' has no member 'io'"]);
}

#[test]
fn an_assertion_asserts_something() {
    let text = "test \"t\"\n  refute\n  assert\nend\n";
    let want = [
        "2:3 `refute` requires an expression",
        "3:3 `assert` requires an expression",
    ];
    assert_eq!(errors(text), want);
}

/// An assertion is no stage of a pipe, with or without an expression.
#[test]
fn an_assertion_is_no_stage() {
    let text = "test \"t\"\n  x = 1 == 2\n  x |> assert\n  x |> refute\nend\n";
    let want = [
        "3:8 `assert` must be placed at the head of the pipeline",
        "4:8 `refute` must be placed at the head of the pipeline",
    ];
    assert_eq!(errors(text), want);
}

/// The text alone shows a name that is written twice, so that is said before
/// what the bodies do wrong.
#[test]
fn a_name_written_twice_comes_before_the_bodies() {
    let text = "fn add(a: Int, a: Int) -> Int\n  missing + a\nend\n\nfn main()\n  add(1, 2)\nend\n";
    let found = errors(text);
    let at = |what: &str| found.iter().position(|x| x.contains(what));
    let (twice, missing) = (at("declared twice"), at("undefined variable"));
    assert!(twice.is_some() && twice < missing, "{found:?}");
}

/// A file may import what another only imports, and may not pass it on.
#[test]
fn an_import_of_an_import_is_internal() {
    let base = ("base", "pub fn one() -> Int\n  1\nend\n");
    let mid = (
        "mid",
        "import base.one as uno\n\npub fn two() -> Int\n  uno() + 1\nend\n",
    );
    let plain = "import mid.uno\n\nfn main()\n  _ = uno()\nend\n";
    assert_eq!(errors_beside(&[base, mid], plain), [""; 0]);
    let again = "pub import mid.uno\n\nfn main()\nend\n";
    let want = "1:16 `uno` is internal, and `pub import` re-exports public items only";
    assert_eq!(errors_beside(&[base, mid], again), [want]);
}

/// The names of a file come first, then its types, its bodies and the impls
/// that no declaration owes.
#[test]
fn the_errors_of_a_file_come_in_the_order_they_are_found() {
    let text = "\
fn first() -> Int
    missing1
end

struct Q
    x: Int
end

struct Z
    f: (Int) -> Int
    q: Q
end

derive Display for Z

fn sub(_x: Nope)
end

fn main()
    dbg (first(), Z{f: fn x -> x, q: Q{x: 1}})
    import nowhere
    missing2
end
";
    let want = [
        "21:12 no module `nowhere`",
        "16:12 unknown type \"Nope\"",
        "2:5 undefined variable 'missing1'",
        "10:5 no impl of `Display` for `(Int) -> Int`",
        "22:5 undefined variable 'missing2'",
        "21:12 imports must appear at the top",
        "11:5 no impl of `Display` for `Q`",
    ];
    let found = errors(text);
    let agree = found.len() == want.len();
    let agree = agree && found.iter().zip(want).all(|(x, y)| x.starts_with(y));
    assert!(agree, "{found:#?}");
}

/// A variant with no enum is an argument that cannot choose an impl, which is
/// the one thing to say of the call.
#[test]
fn a_variant_that_chooses_no_impl_has_one_error() {
    let holds = "impl Holds<Color> for Box\n  fn holds?(_b: Box, x: Color) -> Bool\n    x == .Red\n  end\nend\n";
    let text = format!(
        "interface Holds<T>\n  fn holds?(b: self, x: T) -> Bool\nend\n\n\
         enum Color\n  Red\nend\n\nenum Shade\n  Red\nend\n\nstruct Box\n  n: Int\nend\n\n\
         {holds}\n{}\nfn main()\n  _ = Box.holds?(Box{{n: 1}}, .Red)\nend\n",
        holds.replace("Color", "Shade"),
    );
    let want = "30:7 `Holds.holds?` for `Box` has impls at `Color` and `Shade`; the argument's \
                type does not choose one: annotate it";
    assert_eq!(errors(&text), [want]);
}

/// Parentheses around a stage are its one error: the call in them is filled by
/// the pipe, and what it gives goes on.
#[test]
fn a_stage_in_parentheses_is_one_error() {
    let text = "fn f(t: String) -> Option<Int>
    _ = t |> (try String.to_int()) |> Int.add(1)
    _ = t |> (String.to_int())
    _ = t |> (must String.to_int()) |> Int.add(1)
    _ = t |> (not String.upper?())
    _ = t |> (try String.to_int(1))
    None
end
";
    let stage = "a pipe stage is a call, such as `f()`, or a keyword stage (`dbg`, `if`, `case`, \
                 `then`)";
    let want = [
        format!("2:14 {stage}"),
        format!("3:14 {stage}"),
        format!("4:14 {stage}"),
        format!("5:14 {stage}"),
        format!("6:14 {stage}"),
        "6:33 expected 1 argument, got 2 (counting the piped value)".to_string(),
    ];
    assert_eq!(errors(text), want);
}

/// A variant on either side of a comparison takes its enum from the other
/// side, wherever it stands in its own.
#[test]
fn a_variant_takes_its_enum_from_the_other_side_of_a_comparison() {
    let sides = [
        (".Green", "Color.Green"),
        ("(.Green)", "Color.Green"),
        (".Blue(1)", "Color.Blue(1)"),
        ("Some(.Green)", "Some(Color.Green)"),
        ("[.Green]", "[Color.Green]"),
        ("(.Green, 1)", "(Color.Green, 1)"),
        ("{c: .Green}", "{c: Color.Green}"),
    ];
    let sides = sides.map(|(bare, named)| {
        ["==", "!="].map(|op| format!("    _ = {bare} {op} {named}\n    _ = {named} {op} {bare}\n"))
    });
    let of = |lines: &str| {
        errors(&format!(
            "enum Color\n    Green\n    Blue(Int)\nend\n\nderive Comparable for Color\n\n\
             fn main()\n{lines}end\n"
        ))
    };
    let lines = sides.concat().concat();
    assert_eq!(of(&lines), Vec::<String>::new(), "{lines}");
    let refused =
        of("    _ = .Green < Color.Green\n    _ = .Green == .Green\n    _ = .Red == Color.Green\n");
    let want = [
        "10:16 neither operand of `==` names its enum; qualify one variant with the enum's name \
         (write `E.Green` for `.Green`)",
        "11:9 no variant 'Red' on enum Color",
    ];
    assert_eq!(refused, want);
}

/// Two interfaces of one name are told apart by the file of the other.
#[test]
fn an_interface_beside_one_of_its_name_has_its_file() {
    let text = "\
import std::calendar

interface DateParts
    fn stamp(value: self) -> String
end

struct Q
    n: Int
end

impl DateParts for Q
    fn stamp(_: Q) -> String
        \"local\"
    end
end

fn as_value(x: calendar.DateParts) -> Int
    calendar.DateParts.day(x)
end

fn main()
    _d = as_value(Q{n: 1})
end
";
    let found = errors(text);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("calendar.DateParts"), "{found:?}");
}

/// A name that a file which is not there was to give is not the prelude's.
#[test]
fn a_name_of_a_missing_module_hides_the_preludes() {
    let text = "import shapes.Struct\n\nfn main()\n  Struct.nope()\nend\n";
    let want = "1:8 no module `shapes`: no file shapes.nomi in this file's directory";
    assert_eq!(errors(text), [want]);
}

/// A generic function that is an argument where nothing asks for a function
/// type has none, and a function that is not generic is a value there.
#[test]
fn a_function_where_no_function_type_is_asked_for() {
    let same = "fn same<T>(x: T) -> T\n  x\nend\n\n";
    let text = format!("{same}fn main()\n  f = same(Int.abs)\n  _ = f(-1)\nend\n");
    assert_eq!(errors(&text), [""; 0]);
    let text = format!("{same}fn main()\n  f = same(same)\n  _ = f(1)\nend\n");
    let found = errors(&text);
    let want = "6:12 cannot infer type parameter T of generic function 'same' used as a value";
    assert!(found[0].starts_with(want), "{found:?}");
}

/// A type variable that nothing decides is closed to a type that meets what
/// the `where` of a call asks of it.
#[test]
fn an_open_type_is_closed_by_a_where() {
    let text = "\
interface Marker
    fn mark(m: self) -> String
end

impl Marker for Unit
    fn mark(_m: Unit) -> String
        \"unit\"
    end
end

fn marked<T>(m: Option<T>) -> String where T: Marker
    case m
        Some(v) -> Marker.mark(v)
        None -> \"none\"
    end
end

fn main()
    dbg marked(None)
end
";
    let program = checked(&[], text);
    assert!(program.diagnostics.is_empty());
    let calls = program.elaboration.calls.values();
    let marked = calls.filter(|x| {
        let name = x.decl.map(|x| program.text(program.decls[x].name));
        name == Some("marked")
    });
    let types = marked.flat_map(|x| x.instance.iter().map(|y| program.display(y.1)));
    assert_eq!(types.collect::<Vec<_>>(), ["Unit"]);
}

/// The place of a call says when nothing decided the type it asks for.
#[test]
fn a_place_says_that_nothing_decided_its_type() {
    let text = "fn same<T>(x: T) -> T\n  x\nend\n\nfn main()\n  _ = same(missing(1))\n  \
                x: Int = other(2)\n  _ = x\nend\n";
    let program = checked(&[], text);
    let int = |x: &nomi_check::elaborate::Place| program.display(x.ty) == "Int";
    let entry = program.diagnostics[0].file;
    let places = program.elaboration.places.iter();
    let mut found: Vec<_> = places
        .filter(|(at, x)| at.0 == entry && int(x))
        .map(|x| x.1.open)
        .collect();
    found.sort_unstable();
    found.dedup();
    assert_eq!(found, [false, true]);
}

/// In a default, a message has the interface's name for the type of `self`.
#[test]
fn a_default_names_its_interface_for_self() {
    let text = "fn shown(x: Display) -> String
    Display.to_string(x)
end

interface Scale
    fn format(scale: self) -> String
        shown(scale)
    end

    fn many(scale: self) -> Int
        n: Int = [scale]
        n
    end

    fn text(scale: self) -> String
        scale
    end

    fn got(scale: self) -> Int
        must scale
        1
    end

    fn cased(scale: self) -> Int
        case scale
            Ok(_) -> 1
        end
    end
end
";
    let found = errors(text);
    let want = [
        "7:15 argument 1: expected Display, got Scale",
        "11:18 type mismatch: expected Int, got List<Scale>",
        "16:9 return type mismatch: expected String, got Scale",
        "20:9 `must` unwraps a Result or an Option, and `scale` is Scale",
        "26:13 enum pattern requires an enum type, got Scale",
    ];
    assert_eq!(found, want);
}

/// A typed literal is checked with the program, so nothing unwraps one.
#[test]
fn a_typed_literal_taken_for_a_result_gets_a_hint() {
    let text = "import std::url.Url

fn cased?(v: String) -> Bool
    case Url\"https://example.com/${v}\"
        Ok(_) -> True
    end
end

fn needed(v: String) -> Url
    must Url\"https://example.com/${v}\"
end

fn tried(v: String) -> Result<Url, String>
    Ok(try Url\"https://example.com/${v}\")
end
";
    let want = [
        "5:9 enum pattern requires an enum type, got Url; a `Url` literal is a Url, not a Result: it \
         is checked when the program is checked",
        "10:5 `must` unwraps a Result or an Option, and `Url\"https://example.com/${v}\"` is Url; \
         remove the `must`: the value is not wrapped",
        "14:8 `try` requires a Result or Option, got Url; a `Url` literal is checked when the program \
         is checked, so this one is already a Url: remove the `try`",
    ];
    assert_eq!(helped_beside(&[], text), want);
}

/// An impl that its package does not get to write has that one error, though
/// std has the impl too.
#[test]
fn an_orphan_is_not_a_duplicate_too() {
    let text = "impl Display for Int
    fn to_string(_n: Int) -> String
        \"x\"
    end
end
";
    let orphan = "orphan impl: `Display` (declared in package \"std\") for `Int` (declared in \
                  package \"std\") cannot be implemented in package";
    let found = errors(text);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with(&format!("2:8 {orphan}")), "{found:?}");
}

/// A host type with a name of the prelude is refused, and the name still means
/// the prelude's.
#[test]
fn a_host_type_does_not_take_the_name_of_true() {
    let text = "host type True end

fn same?() -> Bool
    True == True
end
";
    let found = errors(text);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].starts_with("1:11 orphan impl: `Debug`"),
        "{found:?}"
    );
}

/// The left operand of an operator's function called by name is what the type
/// argument names.
#[test]
fn an_operators_type_argument_names_its_left_operand() {
    let text = "fn bound() -> Float
    i = 1
    Add.add<Float>(i, 2.0)
end

fn literals() -> Float
    Add.add<Float>(1, 2)
end
";
    assert_eq!(errors(text), ["3:20 argument 1: expected Float, got Int"]);
}

/// A type that was refused has its error, and what the program does with it
/// adds none.
#[test]
fn a_refused_type_is_one_error() {
    let of_operator = "type Day Int end

impl Add<Int, Dya> for Day
    fn add(lhs: Day, _rhs: Int) -> Day
        lhs
    end
end

fn main()
    day = Day(10) + 4
    dbg day
end
";
    let of_part = "struct Changes
    email: Nope
end

fn label(x: Display) -> String
    \"${x}\"
end

fn main()
    _ = label(Changes{email: 1})
end
";
    let of_rule = "struct Box<T>
    value: T
    count: Int
    when count >= 0
end
";
    let rule = "a validated struct takes no type parameters: `Box`'s rule is checked on values of \
                one struct; a generic subtype narrows a type, `subtype Box<T> ...` with a `when` \
                rule";
    assert_eq!(errors(of_operator), ["3:15 unknown type \"Dya\""]);
    assert_eq!(errors(of_part), ["2:12 unknown type \"Nope\""]);
    assert_eq!(errors(of_rule), [format!("1:12 {rule}")]);
}

/// A use that asks for an impl more than once says so once, where it is.
#[test]
fn a_lacking_impl_is_asked_for_once_at_a_place() {
    let text = "interface Named
    fn name(x: self) -> String
end

struct Bare
    n: Int
end

struct Measure<P>
    unit: P
end

impl Equatable for Measure<P> where P: Named
    fn equal?(_a: Measure<P>, _b: Measure<P>) -> Bool
        True
    end
end

impl Hashable for Measure<P> where P: Named
    fn hash(_m: Measure<P>) -> Int
        1
    end
end

fn same?<T>(x: T) -> Bool where T: Equatable
    x == x
end

fn main()
    m = Measure{unit: Bare{n: 0}}
    _ = m in Set[m]
    _ = same?(([m], 1))
end
";
    let program = checked(&[], text);
    let found: Vec<_> = program.diagnostics.iter().collect();
    assert_eq!(found.len(), 1, "{:?}", errors(text));
    let message = found[0].problem.message(&program);
    assert_eq!(
        message,
        "no impl of `Named` for `Bare` (required by a `where` bound)"
    );
    let at = |x: nomi_syntax::token::Pos| (x.line, x.col);
    let beside: Vec<_> = found[0].related.iter().map(|x| at(x.pos)).collect();
    assert_eq!((at(found[0].pos), &beside[..]), ((31, 14), &[(32, 9)][..]));
}

/// A function that fits where it is asked for does not fit where another
/// argument fixed the type parameter.
#[test]
fn a_type_parameter_takes_a_function_of_exactly_its_type() {
    let text = "fn shown(x: Display) -> String
    Display.to_string(x)
end

fn float_str(x: Float) -> String
    Float.to_string(x)
end

fn pick<T>(c: Bool, a: T, b: T) -> T
    if c then a else b
end

fn main()
    _ = pick(True, float_str, shown)
end
";
    let want = [
        "14:31 argument 3: expected (Float) -> String, got (Display) -> String; a type parameter takes \
         a function of exactly its type; pass a lambda of that type instead",
    ];
    assert_eq!(helped_beside(&[], text), want);
}

/// The value a pipe passes is the first argument, so a type argument says
/// what a literal there is, and refuses a value of another type.
#[test]
fn a_type_argument_says_what_a_piped_literal_is() {
    let text = "fn kept<T>(x: T) -> T
    x
end

fn literals() -> Float
    (1 |> Add.add<Float>(2)) + (1 |> kept<Float>()) + ((1 + 1) |> kept<Float>())
end

fn bound() -> Float
    i = 1
    a = i |> Add.add<Float>(2.0)
    b = i |> kept<Float>()
    a + b
end
";
    let want = [
        "11:9 argument 1: expected Float, got Int",
        "12:14 `kept` takes a Float as its first argument, but the pipe passes an Int",
    ];
    assert_eq!(errors(text), want);
}

/// The type that an operator interface's function is called through is its
/// left operand's, in a call and in a pipe.
#[test]
fn a_type_says_what_the_left_operand_is() {
    let text = "struct V
    x: Int
end

impl Multiply<Int, V> for V
    fn multiply(lhs: V, rhs: Int) -> V
        V{x: lhs.x * rhs}
    end
end

fn doubled<T>(x: T) -> T
where
    T: Add<T, T>
    T.add(1, x)
end

fn main()
    i = 1
    f = 1.5
    v = V{x: 1}
    _ = (Float.add(i, 2), i |> Float.add(2))
    _ = (Int.divide(f, 2), f |> Int.divide(2))
    _ = (String.add(1, 2), 1 |> String.add(2))
    _ = (List.add(1, [2]), V.multiply(2, v), Int.remainder(f, 2))
    _ = Decimal.divide(1, i)
    _ = Int.add(f, bogus)
end
";
    let want = [
        "14:11 argument 1: expected T, got Int",
        "21:20 argument 1: expected Float, got Int",
        "21:27 argument 1: expected Float, got Int",
        "22:21 argument 1: expected Int, got Float",
        "22:28 argument 1: expected Int, got Float",
        "23:21 argument 1: expected String, got Int",
        "23:28 argument 1: expected String, got Int",
        "24:19 argument 1: expected List<_>, got Int",
        "24:39 argument 1: expected V, got Int",
        "24:60 argument 1: expected Int, got Float",
        "25:27 argument 2: expected NonZeroDecimal, got Int",
        "26:17 argument 1: expected Int, got Float",
        "26:20 undefined variable 'bogus'",
    ];
    assert_eq!(errors(text), want);
}

/// The type that any interface's function is called through is the one that the
/// call is for, whether the function is of one of several impls, of the
/// interface's default, or of an impl that the compiler makes. So is the one
/// that a type argument names.
#[test]
fn a_type_says_what_an_interfaces_function_is_called_for() {
    let text = "interface Shape
    fn area(of: self) -> Int
    fn twice(of: self) -> Int
        area(of) * 2
    end
end

struct Square
    side: Int
end

impl Shape for Square
    fn area(of: Square) -> Int
        of.side * of.side
    end
end

struct Line
    length: Int
end

impl Shape for Line
    fn area(of: Line) -> Int
        of.length * 0
    end
end

struct Box<T>
    value: T
end

impl Shape for Box<Int>
    fn area(of: Box<Int>) -> Int
        of.value
    end
end

fn same<T>(x: T) -> T
    x
end

fn main()
    xs = [1]
    square = Square{side: 2}
    shape: Shape = square
    _ = (String.contains?([1], 1), xs |> String.contains?(1))
    _ = (Bool.hash(1), Option.inspect(xs), Option.equal?(xs, xs))
    _ = (Line.twice(square), square |> Line.twice())
    _ = (Line.twice(shape), Box.twice(shape), Line.twice<Square>(square))
    _ = (Shape.twice<Line>(shape), same<Line>(shape))
    _ = (Square.twice(square), Shape.twice(shape), Box.twice(Box{value: 1}))
    _ = (Option.equal?(Some(1), None), Option.equal?(None, Some(1)))
    figure: Figure = Figure.Dot
    _ = (Option.equal?(Some(square), Some(figure)), same<Square>(figure))
end

enum Figure
    embeds Square
    Dot
end

derive Equatable for Square
derive Equatable for Figure
";
    let want = [
        "46:27 argument 1: expected String, got List<Int>",
        "46:42 `String.contains?` takes a String as its first argument, but the pipe passes a \
         List<Int>",
        "47:20 argument 1: expected Bool, got Int",
        "47:39 argument 1: expected Option<_>, got List<Int>",
        "47:58 argument 1: expected Option<_>, got List<Int>",
        "47:62 argument 2: expected Option<_>, got List<Int>",
        "48:21 argument 1: expected Line, got Square",
        "48:40 `Line.twice` takes a Line as its first argument, but the pipe passes a Square",
        "49:21 argument 1: expected Line, got Shape",
        "49:39 argument 1: expected Box<_>, got Shape",
        "49:47 expected 0 type argument(s), got 1",
        "50:28 argument 1: expected Line, got Shape",
        "50:47 argument 1: expected Line, got Shape",
        "54:66 argument 1: expected Square, got Figure",
    ];
    assert_eq!(errors(text), want);
}

/// `todo` is of whatever type its place has: here the one that the call is
/// through or that its type argument names.
#[test]
fn todo_is_what_the_function_is_called_for() {
    let text = "fn main()
    _ = (Float.add(todo, 1), todo |> Float.add(1), Add.add<Float>(todo, 1))
    _ = (String.contains?(todo, \"a\"), Int.divide(todo, 2), Float.add(1, todo))
    _ = Float.add(todo, \"a\")
    _ = Add.add(todo, 1)
end
";
    let want = [
        "4:25 argument 2: expected Float, got String",
        "5:9 no matching Add impl for Infallible + Int",
    ];
    assert_eq!(errors(text), want);
}

const OPEN: &str = "struct Box<T>
    value: Option<T>
end

fn read<T>() -> (Box<T>, Bool)
    (Box{value: None}, True)
end

fn needs(_box: Box<Int>) end

fn counted(_n: Int) end

";

fn errors_of_bindings(text: &str) -> Vec<String> {
    let lines = OPEN.lines().count() as u32;
    let program = checked(&[], &format!("{OPEN}{text}"));
    let errors = program.diagnostics.iter().map(|x| {
        let message = x.problem.message(&program);
        format!("{}:{} {message}", x.pos.line - lines, x.pos.col)
    });
    errors.collect()
}

fn open_by_pattern(at: &str, name: &str) -> String {
    format!(
        "{at} binding '{name}' type is not locally determined: it has unsolved type parameter(s) \
         — give the call a type argument (`f<T>(…)`) or annotate the matched value (`v: T = …`)"
    )
}

/// The statement that binds a name settles its type, and a later use does
/// not, whether a name or a pattern stands before the `=`.
#[test]
fn a_binding_settles_the_types_of_its_names() {
    let found = errors_of_bindings(
        "fn f()
    a = None
    _: Option<Int> = a
    (b, _) = (None, 1)
    _: Option<Int> = b
    (box, _) = read()
    needs(box)
    Box{value:} = Box{value: None}
    _: Option<Int> = value
end

test \"g\"
    assert (box, _) = read()
    needs(box)
    Ok(xs) = Ok([]) else
        return
    end
    _: List<Int> = xs
    Ok(z) = Option.to_result(None, \"none\") else
        return
    end
    _: Int = z
    Iter.reduce([1], ([], 0), fn acc, x ->
        (kept, n) = acc
        ([x, ..kept], n)
    end)
end
",
    );
    let value = "binding 'a' type is not locally determined: it has unsolved type parameter(s) — \
                 add an annotation (`a: T = …`) or a type argument (`f<T>(…)`)";
    let alone = "the type of 'z' is not determined: nothing fixes the type the pattern binds it \
                 to — annotate the matched value (`v: T = …`) or give a call a type argument \
                 (`f<T>(…)`)";
    let want = [
        format!("2:5 {value}"),
        open_by_pattern("4:6", "b"),
        open_by_pattern("6:6", "box"),
        open_by_pattern("8:9", "value"),
        open_by_pattern("13:13", "box"),
        open_by_pattern("15:8", "xs"),
        format!("19:8 {alone}"),
        open_by_pattern("24:10", "kept"),
    ];
    assert_eq!(found, want);
}

/// What the statement says is enough: a type argument, an annotation, and
/// what an `else` stands in with. The arms of a `case` and an `if` bind a
/// name to whatever is known, and the pattern of a lambda's parameter to what
/// the whole call settles.
#[test]
fn what_settles_the_type_of_a_name_that_a_pattern_binds() {
    let found = errors_of_bindings(
        "fn f() -> Int
    (box, _) = read<Int>()
    needs(box)
    none: Option<Int> = None
    (a, _) = (none, 1)
    Ok(z) = Option.to_result(None, \"none\") else 0
    (half, _) = (1, 2)
    if Some(b) = Some(None) then
        _ = b
    end
    case Option.to_result(None, \"none\")
        Ok(n) -> counted(n)
        Err(_) -> Unit
    end
    (kept, _) = Iter.reduce([1], ([], 0), fn (kept, n), x -> ([x, ..kept], n))
    z + Iter.count(kept) + half + Option.with_default(a, 0)
end
",
    );
    assert_eq!(found, Vec::<String>::new());
}

fn open_binding(at: &str, name: &str) -> String {
    format!(
        "{at} binding '{name}' type is not locally determined: it has unsolved type parameter(s) \
         — add an annotation (`{name}: T = …`) or a type argument (`f<T>(…)`)"
    )
}

/// The whole type has to be known, and not only its head, whatever a later
/// line makes of the name.
#[test]
fn a_binding_settles_every_part_of_its_type() {
    let found = errors_of_bindings(
        "fn takes(_r: Result<Int, String>) end

fn f()
    x = Ok(42)
    takes(x)
    n = Some(Ok(42))
    why = fn s: String -> Err(s)
    pair = (None, 1)
    (a, _) = (Ok(1), 2)
    Ok(b) = Ok(Err(1)) else
        return
    end
    Iter.each([1], fn i ->
        inner = Err(i)
        _ = inner
    end)
    _ = (n, why, pair, a, b)
end

once kept = Ok(42)
",
    );
    let want = [
        open_binding("4:5", "x"),
        open_binding("6:5", "n"),
        open_binding("7:5", "why"),
        open_binding("8:5", "pair"),
        open_by_pattern("9:6", "a"),
        open_by_pattern("10:8", "b"),
        open_binding("14:9", "inner"),
        open_binding("20:6", "kept"),
    ];
    assert_eq!(found, want);
}

/// What stands on the line settles it: a type argument, an annotation,
/// another arm, what an `else` gives. A value that no name is bound to, a
/// lambda's parameter, and a name that an arm or an `if` binds may have a type
/// with a part that nothing says.
#[test]
fn what_settles_every_part_of_a_type() {
    let found = errors_of_bindings(
        "fn takes(_r: Result<Int, String>) end

fn gives() -> Result<Int, String>
    x = Ok<Int, String>(42)
    y: Result<Int, String> = Ok(42)
    z = if counting?() then Ok(1) else Err(\"no\")
    w = case x
        Ok(n)  -> Ok(n + 1)
        Err(e) -> Err(e)
    end
    Ok(v) = Ok(None) else Some(1)
    _ = Ok(42)
    takes(Ok(42))
    _ = (y, z, w, v)
    Ok(42)
end

fn counting?() -> Bool
    True
end

fn g()
    dbg Ok(42)
    _ = case {\"a\" => None}
        m -> Map.size(m)
    end
    if Some(b) = Some(Ok(1)) then dbg b
    Iter.each([Ok(1)], fn r -> dbg r)
end
",
    );
    assert_eq!(found, Vec::<String>::new());
}

/// What an error in the value leaves open is not a second error.
#[test]
fn an_error_in_a_value_is_the_one_reported() {
    let found = errors_of_bindings(
        "fn f()
    x = Ok(bogus)
    g = fn _n: Nope -> 1
    (a, _) = (Some(bogus), 1)
    _ = (x, g, a)
end

once kept = [bogus]
",
    );
    let want = [
        "2:12 undefined variable 'bogus'",
        "3:16 unknown type \"Nope\"",
        "4:20 undefined variable 'bogus'",
        "8:14 undefined variable 'bogus'",
    ];
    assert_eq!(found, want);
}

const ITEMS: &str = "struct Size
    width: Int
end

struct Item
    name: String
    count: Int
    size: Size
end

subtype Port Int
    when fn p -> p > 0
end

fn take_port(p: Port) -> Int
    p
end

";

/// The errors where a fold reads `read` of its state, `q`, which is an `Item`
/// once the callback has said so, in a file of `ITEMS`.
fn errors_of_state(read: &str) -> Vec<String> {
    let lines = ITEMS.lines().count() as u32;
    let text = format!(
        "{ITEMS}fn total(items: List<Item>) -> Int
    Iter.reduce(items, (None, 0), fn (found, n), item ->
        (Some(item), n + Option.with_default(Option.map(found, fn q -> {read}), 0))
    end).second
end
"
    );
    let program = checked(&[], &text);
    let errors = program.diagnostics.iter().map(|x| {
        let message = x.problem.message(&program);
        format!("{} {message}", x.pos.line - lines)
    });
    errors.collect()
}

/// A member of a value whose type is open is checked once it is known.
#[test]
fn a_member_waits_for_the_type_of_its_value() {
    for read in [
        "q.count",
        "q.size.width",
        "q.count + q.size.width * 2",
        "q.count / 2",
        "if q.name == \"a\" then q.count else 0",
        "case q.count\n            0 -> 1\n            c -> c\n        end",
    ] {
        assert_eq!(errors_of_state(read), Vec::<String>::new(), "{read}");
    }
}

#[test]
fn what_waited_is_held_to_what_its_value_has() {
    let cases = [
        ("q.nope", "3 struct 'Item' has no field 'nope'"),
        ("q.size.nope", "3 struct 'Size' has no field 'nope'"),
        ("q.name", "3 type mismatch: expected Int, got String"),
        (
            "q.count + q.name",
            "3 `+` needs two values of one type, and these are Int and String",
        ),
        (
            "q.count / 0",
            "3 division by zero: the divisor is the literal 0",
        ),
        (
            "take_port(q.count)",
            "3 type mismatch: expected Port, got Int",
        ),
        ("q.to_string()", "3 struct 'Item' has no field 'to_string'"),
    ];
    for (read, want) in cases {
        assert_eq!(errors_of_state(read), [want], "{read}");
    }
}

/// A member of a value whose type nothing decides is an error at the member,
/// and one for all that hangs on it.
#[test]
fn a_member_of_what_nothing_decides_is_an_error() {
    let cases = [
        (
            "fn a() -> Int\n    run(fn q -> q.a.b + q.c)\nend\n",
            "2:17 cannot infer type for parameter q",
        ),
        (
            "fn a() -> Int\n    _ = make().x\n    1\nend\n",
            "2:9 cannot infer type for `make()`",
        ),
    ];
    let given = "fn make<T>() -> T
    todo
end

fn run<T>(f: (T) -> T) -> Int
    _ = f
    1
end
";
    for (text, want) in cases {
        let found = errors(&format!("{text}\n{given}"));
        assert_eq!(found, [want], "{text}");
    }
}

/// An operator on operands that nothing decides is of `Int`s by the end of the
/// statement that it is in.
#[test]
fn an_operator_waits_for_its_operands() {
    let text = "fn twice<T>(f: (T, T) -> T) -> (T) -> T
    fn a -> f(a, a)
end

fn a() -> Int
    g = twice(fn a, b -> a + b + 1)
    g(2)
end

fn b(port: Port) -> Option<Int>
    Iter.reduce([port], (None, None), fn (found, _), p ->
        (Some(p), Option.map(found, fn q -> q + q))
    end).second
end

subtype Port Int
    when fn p -> p > 0
end
";
    assert_eq!(errors(text), Vec::<String>::new());
}

/// A test in a doc comment runs under no `boot`, and is refused where the
/// function it is of reads a field of the application: one of the file, of a
/// type's body, or of an `impl`.
#[test]
fn a_test_in_a_comment_runs_under_no_boot() {
    let text = "struct App
    port: Int
end

fn boot(_startup: Startup) -> Result<App, String>
    Ok(App{port: 80})
end

//! assert of_file(1) == 81
fn of_file(n: Int) -> Int
    App.port + n
end

struct P
    n: Int

    //! assert P.of_struct(P{n: 1}) == 81
    fn of_struct(p: P) -> Int
        App.port + p.n
    end
end

enum E
    A

    //! assert E.of_enum(.A) == 80
    fn of_enum(_e: E) -> Int
        App.port
    end
end

subtype Small Int
    when fn n -> n < 10

    //! assert Small.of_subtype(1) == 81
    fn of_subtype(n: Small) -> Int
        App.port + n
    end
end

interface Ported
    fn ported(x: self) -> Int
end

impl Ported for P
    //! assert Ported.ported(P{n: 1}) == 81
    fn ported(p: P) -> Int
        App.port + p.n
    end
end

fn main()
    dbg of_file(1)
end
";
    let found = errors(text);
    let want = [(9, 11), (17, 19), (26, 28), (35, 37), (46, 48)].map(|(test, read)| {
        let col = if test == 9 { 1 } else { 5 };
        format!(
            "{test}:{col} this test has no boot, but code it runs reads `App.port` (main.nomi:{read})"
        )
    });
    assert_eq!(found, want);
}
