//! What the compiler says of a program that it refuses.

use std::collections::BTreeMap;
use std::sync::Arc;

use nomi_check::arena::FileId;
use nomi_check::render::Report;
use nomi_check::source::{Entry, EntryKind, Folder, Package, Sources, Stamp};
use nomi_compile::{Refused, Setting};

/// What is said of the program of `files`, whose first is its entry: each error
/// with its place, and then its help.
fn said(files: &[(&str, &str)]) -> Vec<String> {
    said_over(nomi_compile::std::shared().clone(), files)
}

/// [`said`], of a program over `sources`.
fn said_over(mut sources: Sources, files: &[(&str, &str)]) -> Vec<String> {
    let mut names: BTreeMap<FileId, String> = BTreeMap::new();
    for (name, text) in files {
        let file = sources.add("", name, text).expect("it parses");
        names.insert(file, format!("{name}.nomi"));
        sources.entry.get_or_insert(file);
    }
    let setting = Setting {
        names: &names,
        paths: &names,
        root: "",
        manifest: None,
    };
    match nomi_compile::compile(&sources, setting) {
        Ok(_) => Vec::new(),
        Err(Refused::Checker(all)) => all.iter().flat_map(lines).collect(),
        Err(Refused::Builder(gap)) => panic!("{}", gap.0),
    }
}

/// The files of a package's directory, each by its path.
struct Held(&'static [&'static str]);

impl Folder for Held {
    fn entries(&self, path: &str) -> Option<Vec<Entry>> {
        let below = match path {
            "." => String::new(),
            _ => format!("{path}/"),
        };
        let inside = self.0.iter().filter_map(|x| x.strip_prefix(&*below));
        let inside = inside.map(|x| match x.split_once('/') {
            Some((name, _)) => (name, EntryKind::Directory),
            None => (x, EntryKind::File),
        });
        let all: BTreeMap<_, _> = inside.collect();
        let entry = |(name, kind): (&str, _)| Entry {
            name: name.into(),
            kind,
        };
        (!all.is_empty()).then(|| all.into_iter().map(entry).collect())
    }

    fn stamp(&self, _path: &str) -> Result<Stamp, String> {
        let sum = "".into();
        Ok(Stamp { size: 0, sum })
    }

    fn source(&self, path: &str) -> String {
        path.to_string()
    }
}

fn lines(x: &Report) -> Vec<String> {
    let first = format!("{}:{}:{}: {}", x.path, x.pos.line, x.pos.col, x.message);
    let help = x.hints.iter().map(|x| format!("help: {x}"));
    std::iter::once(first).chain(help).collect()
}

#[test]
fn a_literal_under_a_call_form_is_checked() {
    let text = said(&[(
        "main",
        r"import std::io

type Few List<Int>
    when fn xs -> List.length(xs) < 5
end

subtype One Few
    when fn Few(xs) -> List.length(xs) < 2
end

type Fewer Few
    when fn Few(xs) -> List.length(xs) < 4
end

fn main()
    io.inspect(Fewer(One([1, 2])))
end
",
    )]);
    assert_eq!(
        text,
        [
            r"main.nomi:16:22: this One literal breaks its rule: `fn Few(xs) -> List.length(xs) < 2` is false",
            r"help: a literal is checked when the program is compiled; a value known only when it runs goes through `One.option_from(...)`, an `Option<One>`"
        ]
    );
}

#[test]
fn a_record_piped_into_a_call_form_is_no_literal() {
    let text = said(&[(
        "main",
        r"struct Span
    low:  Int
    high: Int
    when fn span -> span.low <= span.high
end

fn main()
    r = {low: 3, high: 1}
    dbg Span(r)
end
",
    )]);
    assert_eq!(
        text,
        [
            r"main.nomi:9:14: Span(...) takes a literal: Span is a validated struct, and a record computed when the program runs may not satisfy its rule",
            r"help: check the record with `Span.option_from(...)`, which is `Some` when it satisfies `fn span -> span.low <= span.high` and `None` when not"
        ]
    );
}

#[test]
fn an_opaque_type_is_not_built_in_another_file() {
    let text = said(&[
        (
            "main",
            r"import lib

fn main()
    dbg lib.Span{low: 1}
end
",
        ),
        (
            "lib",
            r"pub opaque struct Span
    low: Int
    high: Int
end
",
        ),
    ]);
    assert_eq!(
        text,
        [
            r"main.nomi:4:13: constructor of opaque type 'Span' is private to `lib.nomi` — use an exported constructor function"
        ]
    );
}

#[test]
fn a_nested_call_form_is_one_error() {
    let text = said(&[(
        "main",
        r"subtype Small Int
    when fn n -> n < 100
end

type Percent Small
    when fn n -> n <= 50
end

fn f(n: Int) -> Percent
    Percent(Small(n))
end

fn main()
    dbg f(1)
end
",
    )]);
    assert_eq!(
        text,
        [
            r"main.nomi:10:19: Small(...) takes a literal: Small is a subtype, and an Int computed when the program runs may not satisfy its rule",
            r"help: check the value with `Small.option_from(...)`, which is `Some` when it satisfies `fn n -> n < 100` and `None` when not",
            r"help: or test it with the pattern `Small(name)`: in a `case` arm, as `if Small(name) = value`, or as `value is Small(_)`"
        ]
    );
}

#[test]
fn an_embedded_literal_is_checked() {
    let text = said(&[(
        "main",
        r"struct Span
    low:  Int
    high: Int
    when fn s -> s.low <= s.high
end

enum Held
    embeds Span
    Plain(Int)
end

fn main()
    dbg Held.Span{low: 9, high: 1}
end
",
    )]);
    assert_eq!(
        text,
        [
            r"main.nomi:13:9: this Span literal breaks its rule: `fn s -> s.low <= s.high` is false",
            r"help: a literal is checked when the program is compiled; a value known only when it runs goes through `Span.option_from(...)`, an `Option<Span>`"
        ]
    );
}

#[test]
fn a_variant_with_a_rule_is_no_function() {
    let text = said(&[(
        "main",
        r"type Percent Int
    when fn n -> n >= 0 and n <= 100
end

enum Amount
    embeds Percent
    Flat(Int)
end

fn main()
    Iter.map([150], Amount.Percent) |> Iter.to_list() |> dbg
end
",
    )]);
    assert_eq!(
        text,
        [
            r"main.nomi:11:28: `Amount.Percent` builds a Percent, a validated type, and has no constructor function: its call form `Amount.Percent(...)` takes only a literal",
            r"help: to check values when the program runs, pass `Percent.option_from`, a `(Int) -> Option<Percent>`"
        ]
    );
}

#[test]
fn a_grouped_literal_is_checked() {
    let text = said(&[(
        "main",
        r"subtype Port Int
    when fn n -> n > 0
end

fn main()
    p: Port = (-3)
    dbg p
end
",
    )]);
    assert_eq!(
        text,
        [
            r"main.nomi:6:15: (-3) is not a Port: `fn n -> n > 0` is false",
            r"help: a literal is checked when the program is compiled; a value known only when it runs goes through `Port.option_from(...)`, an `Option<Port>`"
        ]
    );
}

#[test]
fn a_literal_of_another_subtype_does_not_fit() {
    let text = said(&[(
        "main",
        r#"subtype Short<T> List<T>
    when fn xs -> List.length(xs) < 4
end

subtype Tiny<T> List<T>
    when fn xs -> List.length(xs) < 2
end

fn main()
    dbg Tiny(Short(["a"]))
end
"#,
    )]);
    assert_eq!(
        text,
        [
            r#"main.nomi:10:14: Tiny(...) takes a literal of List<String>, and `Short(["a"])` is a literal of Short<String>"#
        ]
    );
}

#[test]
fn a_written_impl_asks_its_where_clause() {
    let text = said(&[(
        "main",
        r"struct Bare
    n: Int
end

struct Measure<P>
    amount: Int
    unit:   P
end

impl Equatable for Measure<P> where P: Display
    fn equal?(a: Measure<P>, b: Measure<P>) -> Bool
        a.amount == b.amount
    end
end

fn main()
    a = Measure{amount: 1, unit: Bare{n: 0}}
    dbg a == a
end
",
    )]);
    assert_eq!(
        text,
        [
            r"main.nomi:18:11: no impl of `Display` for `Bare` (required by a `where` bound)",
            r"help: `Measure<P>`'s `Equatable` impl requires `P: Display`",
            r"help: add `derive Display` to `Bare` or write an `impl Display for Bare` block"
        ]
    );
}

#[test]
fn a_module_of_std_of_no_such_name_is_said_first() {
    let text = said(&[(
        "main",
        r"import std::phrase

fn main()
    _ = phrase.date(1)
end
",
    )]);
    assert_eq!(
        text,
        [
            r"main.nomi:4:16: `date` is internal to package `std`",
            r"help: `date` is not part of std's public surface",
            r"main.nomi:4:21: argument 1: expected Date, got Int"
        ]
    );
}

#[test]
fn a_step_that_only_a_walk_calls_is_placed_at_its_module() {
    let text = said(&[
        (
            "main",
            r"import lib

fn main()
    dbg Iter.to_list(Iter.map([1, 2], fn x -> lib.keep(x)))
end
",
        ),
        (
            "lib",
            r"pub fn keep(n: Int) -> Int
    if n < 0 then continue
    n * 2
end
",
        ),
    ]);
    assert_eq!(
        text,
        [
            r"main.nomi:4:47: `lib.keep` uses `continue`, so it cannot be called: pass it as an iteration callback itself, as in `Iter.map(xs, lib.keep)`",
            r"help: to decide in this callback instead, return an `Option` or an enum from `lib.keep` and write `continue` here"
        ]
    );
}

#[test]
fn two_functions_that_a_literal_reaches_are_ambiguous() {
    let text = said(&[(
        "main",
        r#"import std::literals.{Fragment, Literal}

type Pick
    fn from_fragments(_fragments: List<Fragment<String>>) -> String
        "its own"
    end
end

impl Literal for Pick
    fn from_fragments(_fragments: List<Fragment<String>>) -> String
        "the interface's"
    end
end

fn main()
    _ = Pick"x"
end
"#,
    )]);
    assert_eq!(
        text,
        [
            r"main.nomi:4:8: `Pick.from_fragments` is already `Literal`'s `from_fragments` for `Pick`, and Nomi does not overload, so a call `Pick.from_fragments(...)` would name both; give this function another name",
            r#"main.nomi:16:9: typed literal 'Pick"..."' is ambiguous: `Pick.from_fragments` also names the type function declared at line 4, and a typed literal has no way to say which one it means — move one of them out of `impl Pick` or rename it"#
        ]
    );
}

#[test]
fn a_body_that_ends_in_a_type_starts_at_its_keyword() {
    let text = said(&[(
        "main",
        r"fn f() -> Int
    type B Int end
end

fn main()
    _ = f()
end
",
    )]);
    assert_eq!(
        text,
        [r"main.nomi:2:5: return type mismatch: expected Int, got Unit"]
    );
}

#[test]
fn a_route_of_another_functions_names_it() {
    let text = said(&[(
        "main",
        r#"import std::http.{Response, Route}

fn main()
    r = Route"GET /users/{id}"
    _ = Response{}
    _ = Route.path(r)
end
"#,
    )]);
    assert_eq!(
        text,
        [
            r"main.nomi:6:20: argument 1: expected Route, got Route<{id: String}>",
            r"help: this route has parameters, `{id: String}`; use `Route.path_with(route, params)` to fill them into the link"
        ]
    );
}

#[test]
fn a_routes_parameters_are_read_and_shown() {
    let text = said(&[(
        "main",
        r#"import std::http.Route

subtype Port Int
    when fn n -> n > 0
end

fn main()
    a: Route<{id: Port}> = "GET /ports/{id}"
    b: Route<{id: Bool}> = "GET /flags/{id}"
    dbg (a, b)
end
"#,
    )]);
    assert_eq!(
        text,
        [
            r"main.nomi:9:28: a route's parameters are read from its path and written into links as text: each field's type implements `Parse` and `Display`, and `Bool`, the type of `id`, does not implement `Parse`"
        ]
    );
}

#[test]
fn a_call_that_names_no_instance_says_so() {
    let text = said(&[(
        "main",
        r#"interface Units
    fn symbol() -> String
end

struct Wrap<T>
    v: T
end

impl Units for Wrap<T> where T: Units
    fn symbol() -> String
        "w${T.symbol()}"
    end
end

fn main()
    dbg Wrap.symbol()
end
"#,
    )]);
    assert_eq!(
        text,
        [
            r"main.nomi:16:9: `Wrap.symbol` names no instance of `Wrap`, and its impl is for every `Wrap<T>`, so this call does not say which one it runs for",
            r"help: call it through the interface with the instance as its type argument: `Units.symbol<Wrap<_>>()`, with the type for each `_`"
        ]
    );
}

#[test]
fn a_piped_value_is_counted_before_type_arguments() {
    let text = said(&[(
        "main",
        r"fn g() -> Int
    1
end

fn main()
    dbg (1 |> g<Int>())
end
",
    )]);
    assert_eq!(
        text,
        [
            r"main.nomi:6:15: expected 0 arguments, got 1 (counting the piped value)",
            r"main.nomi:6:15: expected 0 type argument(s), got 1"
        ]
    );
}

#[test]
fn an_import_whose_name_is_not_read_is_unused() {
    let text = said(&[
        (
            "main",
            r"import lib.{self, ToV}

fn main()
    dbg ToV.to_v(1)
end
",
        ),
        (
            "lib",
            r"pub interface ToV
    fn to_v(value: self) -> Int
end

impl ToV for Int
    fn to_v(n: Int) -> Int
        n
    end
end
",
        ),
    ]);
    assert_eq!(
        text,
        [
            r"main.nomi:1:13: imported name 'self' (binding 'lib') is unused — remove it from the import"
        ]
    );
}

#[test]
fn a_cycle_of_types_across_files_is_the_entrys() {
    let text = said(&[
        (
            "main",
            r"import b

pub type A b.B end

fn main() end
",
        ),
        (
            "b",
            r"import main

pub type B List<main.A> end
",
        ),
    ]);
    assert_eq!(
        text,
        [
            r"main.nomi:3:10: type 'A' is defined in terms of itself (A → B → A)",
            r"help: a distinct type's inner type is its representation and cannot contain 'A' itself; declare a struct or an enum to make a recursive type"
        ]
    );
}

#[test]
fn a_subtype_of_a_type_parameter_says_how_to_check_its_base() {
    let text = said(&[(
        "main",
        r"fn head(xs: List<Int>) -> Int
    NonEmptyList.first(xs)
end

fn main()
    dbg head([1])
end
",
    )]);
    assert_eq!(
        text,
        [
            r"main.nomi:2:24: argument 1: expected NonEmptyList<T>, got List<Int>",
            r"help: NonEmptyList is a subtype of List<T>; check the value with `NonEmptyList.option_from(...)`, which is `Some` when it satisfies `fn list -> not Iter.empty?(list)` and `None` when not"
        ]
    );
}

#[test]
fn a_type_of_std_says_its_arguments_are_exact() {
    let text = said(&[(
        "main",
        r#"import std::http.Route

fn main()
    a = Route"GET /users/{id}"
    b: Route<{id: Int}> = a
    dbg b
end
"#,
    )]);
    assert_eq!(
        text,
        [
            r"main.nomi:5:27: type mismatch: expected Route<{id: Int}>, got Route<{id: String}>",
            r"help: Route<{id: String}> does not convert to Route<{id: Int}>: Route's type arguments compare exactly, since its values carry them; build a new Route<{id: Int}> from the value's parts"
        ]
    );
}

#[test]
fn an_impl_of_nothing_the_program_declares_names_its_package() {
    let text = said(&[(
        "main",
        r"impl Hashable for Int
    fn hash(_n: Int) -> Int
        0
    end
end

fn main() end
",
    )]);
    let own = "cannot be implemented in package \"<program>\" (function `hash`)";
    assert!(text.iter().any(|x| x.contains(own)), "{text:?}");
}

#[test]
fn a_literal_path_is_one_that_an_embed_has() {
    let mut sources = nomi_compile::std::shared().clone();
    let files = Held(&["main.nomi", "static/index.html", "static/css/site.css"]);
    let own = Package {
        files: Some(Arc::new(files)),
        ..Package::default()
    };
    sources.describe("", own);
    let text = r#"import std::embed.Files

embed site `static`

fn main()
    dbg Files.read(site, "static/index.html")
    dbg Files.read(site, "static/indx.html")
    dbg Files.walk(site, "static/js")
end
"#;
    assert_eq!(
        said_over(sources, &[("main", text)]),
        [
            "main.nomi:7:26: `static/indx.html` is not embedded in `site`",
            "help: did you mean `static/index.html`?",
            "main.nomi:8:26: `static/js` is not an embedded directory of `site`",
            "help: did you mean `static/css`?",
        ]
    );
}

#[test]
fn a_slot_says_what_it_takes() {
    let text = said(&[(
        "main",
        r#"import std::html.Html

fn main()
    dbg Html"<p>${fn x: Int -> x}</p>"
    dbg Html"<p class='${Some(Some(1))}'></p>"
end
"#,
    )]);
    assert_eq!(
        text,
        [
            r#"main.nomi:4:19: this slot takes a `ToHtml` or a `Display`, and a `(Int) -> Int` is neither"#,
            r#"help: an element's content takes a value that renders itself (`ToHtml`: a `String`, a number, an `Html`, a `List<Html>`, an `Option` of one), or any other `Display` value, escaped as text"#,
            r#"main.nomi:5:26: this slot does not show an `Option<Option<Int>>`"#,
            r#"help: an `Option` writes its value or nothing, and the inner `Option` would show as `Some(...)`: flatten it with `Option.flatten`"#,
        ]
    );
}

#[test]
fn a_slot_asks_for_the_bounds_of_an_impl() {
    let text = said(&[(
        "main",
        r#"import std::sql.{Sql, ToSql, Value}

interface Unit2
    fn symbol(unit: self) -> String
end

struct Bare
    n: Int
end

struct Measure<P>
    amount: Int
    unit: P
end

impl ToSql for Measure<P> where P: Unit2
    fn to_sql(m: Measure<P>) -> Value
        Value.Int(m.amount)
    end
end

fn main()
    m = Measure{amount: 1, unit: Bare{n: 0}}
    dbg Sql"SELECT ${m}"
    dbg Sql"SELECT ${Some(Bare{n: 1})}"
end
"#,
    )]);
    assert_eq!(
        text,
        [
            r#"main.nomi:25:26: slot expression of type 'Option<Bare>' does not implement 'ToSql' (required by tag 'Sql')"#,
            r#"main.nomi:24:22: no impl of `Unit2` for `Bare` (required by this `Sql` slot)"#,
            r#"help: `Measure<P>`'s `ToSql` impl requires `P: Unit2`"#,
            r#"help: write an `impl Unit2 for Bare` block"#,
        ]
    );
}

#[test]
fn bad_markup_is_said_before_an_unread_name() {
    let text = said(&[(
        "main",
        r#"import std::html.Html

fn page(name: String) -> Html
    Html"<dvi></dvi>"
end

fn main()
    dbg page("a")
end
"#,
    )]);
    assert_eq!(
        text,
        [
            r#"main.nomi:4:10: unknown element `<dvi>`; a custom element's name has a hyphen"#,
            r#"main.nomi:3:9: parameter 'name' is never read"#,
            r#"help: read it in the body, or prefix it with '_' if the function does not need it"#,
        ]
    );
}

#[test]
fn an_import_that_binds_nothing_is_not_unused() {
    let text = said(&[
        (
            "main",
            r#"import users

fn users() -> Int
    1
end

fn main()
    dbg users()
end
"#,
        ),
        (
            "users",
            r#"pub fn count() -> Int
    6
end
"#,
        ),
    ]);
    assert_eq!(
        text,
        [
            r#"main.nomi:1:8: 'users' is already defined in this scope as a function on line 3, so `import users` cannot bind it"#,
            r#"help: import it under another name with `as`"#,
        ]
    );
}

#[test]
fn main_takes_nothing() {
    let text = said(&[(
        "main",
        r#"fn main(args: List<String>)
    dbg args
end
"#,
    )]);
    assert_eq!(
        text,
        [
            r#"main.nomi:1:9: `main` takes no parameters"#,
            r#"help: a program reads its arguments in `fn boot(startup: Startup)` with `Startup.args(startup)`, and keeps what `main` needs in the application struct"#,
        ]
    );
}

#[test]
fn the_names_of_an_applications_fields_are_its_own() {
    let text = said(&[(
        "main",
        r#"struct App
    port: Int

    fn port() -> Int
        1
    end
end

struct Point
    x: Int
end

fn boot(_startup: Startup) -> Result<App, String>
    Ok(App{port: 1})
end

fn main()
    with Point.x = 1
    dbg App.port
end
"#,
    )]);
    assert_eq!(
        text,
        [
            r#"main.nomi:4:8: `App` is an application type, so `App.port` reads its field `port`; rename this member"#,
            r#"main.nomi:18:16: `with` replaces an application field, such as `MyApp.logger`; `Point.x` is not one"#,
        ]
    );
}

#[test]
fn the_errors_of_a_lambdas_tries_are_one_type() {
    let text = said(&[(
        "main",
        r#"fn a() -> Result<Int, String>
    Ok(1)
end

fn b() -> Result<Int, Int>
    Ok(2)
end

fn main()
    f = fn -> Ok(try a() + try b())
    dbg f()
    g: () -> Result<Int, String> = fn -> Ok(try b())
    dbg g()
end
"#,
    )]);
    assert_eq!(
        text,
        [
            r#"main.nomi:10:9: inconsistent error types in `try` expressions: String vs Int"#,
            r#"main.nomi:12:36: inconsistent error types in `try` expressions: String vs Int"#,
        ]
    );
}

#[test]
fn a_loop_without_a_state_says_how_to_have_one() {
    let text = said(&[(
        "main",
        r#"fn main()
    _ = Iter.loop(1, fn ->
        break
    end)
end
"#,
    )]);
    assert_eq!(
        text,
        [
            r#"main.nomi:2:22: this lambda takes no parameters, but a (S) -> S takes 1 parameter"#,
            r#"help: take the parameter and ignore it: `fn _ -> ...`"#,
            r#"main.nomi:2:19: a stateless `Iter.loop` takes no starting state"#,
            r#"help: remove the starting state, or give the callback a parameter for the state: `Iter.loop(<start>, fn state -> ...)`"#,
        ]
    );
}

#[test]
fn a_noun_with_parameters_is_said_whatever_their_types() {
    let text = said(&[(
        "main",
        r#"noun book(n: Int) `.input {$count :integer} .match $count one {{book}} * {{books}}`

fn main()
    dbg book
end
"#,
    )]);
    assert_eq!(
        text,
        [
            r#"main.nomi:1:6: `noun book` takes no parameters"#,
            r#"help: its forms read one value, `$count`, how many things the text names, which a phrase gives with `:nomi:noun count=...`"#,
        ]
    );
}

#[test]
fn an_iterator_in_a_slot_is_collected_first() {
    let text = said(&[(
        "main",
        r#"import std::sql.Sql

fn main()
    xs = [1, 2] |> Iter.map(fn x -> x + 1)
    dbg Sql"SELECT ${xs}"
end
"#,
    )]);
    assert_eq!(
        text,
        [
            "main.nomi:5:22: this value is an `Iter<Int>`, and Iter<Int> does not require ToSql \
             of its implementors",
            "help: an `Iter` is a lazy sequence; collect it with `Iter.to_list()` first",
        ]
    );
}

#[test]
fn what_closes_no_tag_is_said_before_the_tag_left_open() {
    let text = said(&[(
        "main",
        r#"import std::html.Html

fn main()
    dbg Html"<p>a</div>"
end
"#,
    )]);
    assert_eq!(
        text,
        [
            "main.nomi:4:18: `</div>` closes `<p>`, opened at line 4",
            "main.nomi:4:14: `<p>` is not closed in this literal",
        ]
    );
}

#[test]
fn a_type_of_one_value_takes_no_arguments() {
    let text = said(&[("main", "type Mark end\n\nfn main()\n    dbg Mark()\nend\n")]);
    let refused = "main.nomi:4:9: Mark is a zero-sized type and takes no arguments; write Mark";
    assert_eq!(text, [refused]);
}

#[test]
fn patterns_joined_outside_parentheses_say_to_write_them() {
    let text = said(&[(
        "main",
        r#"fn f?(m: Option<Int>) -> Bool
    m is Some(1) or None
end

fn main()
    dbg f?(None)
end
"#,
    )]);
    assert_eq!(
        text,
        [
            "main.nomi:2:21: 'or' operands must be Bool, got Option<_>",
            "help: `or` here joins two Bool values; to test several patterns, put them in \
             parentheses: `m is (Some(1) or None)`",
        ]
    );
}

#[test]
fn a_part_without_equality_is_named_for_a_hash_too() {
    let text = said(&[
        (
            "main",
            r#"import lib.Shape

struct Drv
    v: Shape
end

derive Hashable for Drv

fn main()
    dbg Drv{v: Shape.Dot}
end
"#,
        ),
        (
            "lib",
            r#"pub enum Shape
    Dot
    Fn {f: (Int) -> Int}
end
"#,
        ),
    ]);
    assert_eq!(
        text,
        [
            "main.nomi:4:5: no impl of `Hashable` for `Shape` (required via `derive Hashable for \
             Drv`, field `v`)",
            "help: `Shape` holds `(Int) -> Int`, a function value, which has no equality; write \
             an `impl Hashable for Shape` block that leaves it out",
        ]
    );
}

#[test]
fn the_import_of_an_impl_that_std_has_too_is_not_unused() {
    let text = said(&[
        ("main", "import other\n\nfn main()\n    dbg 1\nend\n"),
        (
            "other",
            r#"impl Display for Int
    fn to_string(_n: self) -> String
        "one"
    end
end
"#,
        ),
    ]);
    let text: Vec<_> = text.iter().map(|x| &x[..40]).collect();
    assert_eq!(
        text,
        [
            "other.nomi:2:8: orphan impl: `Display` (",
            "other.nomi:2:22: `self` is a type only i",
        ]
    );
}

#[test]
fn two_lists_of_functions_say_the_annotation_that_joins_them() {
    let text = said(&[(
        "main",
        r#"interface Reply
    fn body(r: self) -> String
end

struct Page
    text: String
end

impl Reply for Page
    fn body(p: Page) -> String
        p.text
    end
end

typealias Handler (Int) -> Reply

fn page(_n: Int) -> Page
    Page{text: "p"}
end

fn routes() -> List<(String, Handler)>
    [("a", page)]
end

fn main()
    mine = [("b", page)]
    dbg [..mine, ..routes()]
end
"#,
    )]);
    assert_eq!(
        text,
        [
            "main.nomi:27:18: list spread element type mismatch: expected (String, (Int) -> \
             Page), got (String, (Int) -> Reply)",
            "help: annotate the binding: `mine: List<(String, Handler)> = ...`",
        ]
    );
}

#[test]
fn a_literal_of_a_generic_subtype_meets_its_where_clause() {
    let text = said(&[(
        "main",
        r#"subtype Asc<T> List<T> where T: Comparable
    when fn xs -> Iter.zip(xs, Iter.drop(xs, 1)) |> Iter.all_match?(fn (a, b) -> a <= b)
end

struct Circle
    r: Int
end

fn main()
    u: Asc<Circle> = []
    dbg u
end
"#,
    )]);
    assert_eq!(
        text[0],
        "main.nomi:10:22: Circle does not implement Comparable (required by `where T: \
         Comparable`)"
    );
}

#[test]
fn the_errors_of_other_files_are_in_the_order_of_their_names() {
    let wrong = "pub fn f() -> Int\n    \"\"\nend\n";
    let main = "import\n    wire\n    core\nend\n\nfn main()\n    dbg wire.f() + core.f()\nend\n";
    let text = said(&[("main", main), ("wire", wrong), ("core", wrong)]);
    let places = text.iter().filter(|x| x.contains(".nomi:"));
    let places: Vec<_> = places.filter_map(|x| x.split(": ").next()).collect();
    assert_eq!(places, ["core.nomi:2:5", "wire.nomi:2:5"]);
}

#[test]
fn a_dropped_result_is_found_inside_what_a_function_returns() {
    let program = |body: &str| {
        let types = "struct Row\n    saved: Result<Int, String>\nend\n\nfn main()\n";
        said(&[("main", &format!("{types}    Iter.each([1], {body})\nend\n"))])
    };
    assert_eq!(
        program("fn n -> Row{saved: Ok(n)}"),
        [
            "main.nomi:6:20: this function returns Row, but a function returning Unit is \
             expected here, so an `Err` would be lost",
            "help: handle the error in the function's body, or discard it there with `_ = ...`",
        ]
    );
    // What a function would return is not lost with the function.
    let text = program("fn n -> fn _m: Int -> Row{saved: Ok(n)}");
    assert_eq!(
        text[0],
        "main.nomi:6:20: this function returns (Int) -> Row, but a function returning Unit is \
         expected here"
    );
}

#[test]
fn a_pattern_is_qualified_by_the_enum_of_the_value() {
    let program = |pattern: &str| {
        let types = r#"enum Color
    Red
    Blue
end

enum Mood
    Blue
    Of { n: Int }
end

fn main()
    c = Color.Red
"#;
        let case =
            format!("    dbg case c\n        {pattern} -> 1\n        _ -> 0\n    end\nend\n");
        said(&[("main", &format!("{types}{case}"))])
    };
    assert_eq!(program("Color.Blue"), [""; 0]);
    let write = "help: write `Color.Blue`, or `.Blue`";
    assert_eq!(
        program("Mood.Blue"),
        [
            "main.nomi:14:9: pattern `Mood.Blue` is qualified by enum Mood, but the value \
             matched is a Color",
            write,
        ]
    );
    assert_eq!(
        program("Of.Blue"),
        [
            "main.nomi:14:9: `Of` is a variant of Mood, not a type",
            write
        ]
    );
    assert_eq!(
        program("Colour.Blue"),
        [
            "main.nomi:14:9: unknown type \"Colour\"",
            "help: did you mean 'Color'?",
        ]
    );
}

#[test]
fn an_assertion_is_a_statement_or_a_bindings_value() {
    let program = |line: &str| said(&[("main", &format!("test \"t\"\n    {line}\nend\n"))]);
    assert_eq!(program("ok? = assert 1 == 1\n    dbg ok?"), [""; 0]);
    let text = program("assert (assert 1 == 1) and True");
    assert_eq!(
        text[0],
        "main.nomi:2:13: `assert` cannot be an operand of `and`"
    );
    assert_eq!(
        program("dbg(refute 1 == 2)"),
        [
            "main.nomi:2:9: `refute` cannot be used as a value here: an assertion stands as its \
             own statement or as a binding's value",
            "help: write the assertion on its own line, or bind its value first: `ok = refute \
             condition`",
        ]
    );
}

#[test]
fn a_continue_takes_no_value() {
    let text = said(&[(
        "main",
        r#"fn main()
    r = Iter.loop(0, fn i ->
        if i >= 5 then
            break i
        end
        continue i + 1
    end)
    dbg r
end
"#,
    )]);
    assert!(
        text[0].starts_with("main.nomi:6:9: continue takes no value; it goes to the next"),
        "{text:?}"
    );
}

#[test]
fn a_guard_and_an_arms_condition_are_bools() {
    let program = |case: &str| {
        said(&[(
            "main",
            &format!("fn main()\n    x = 5\n    dbg {case}\nend\n"),
        )])
    };
    assert_eq!(
        program("case x\n        n when n + 1 -> 1\n        _ -> 0\n    end"),
        ["main.nomi:4:16: `when` guard must be Bool, got Int"]
    );
    assert_eq!(
        program("case\n        x + 1 -> 1\n        _ -> 0\n    end"),
        ["main.nomi:4:9: case condition must be Bool, got Int"]
    );
}

#[test]
fn a_default_reads_only_the_parameters_before_its_own() {
    let program = |params: &str| {
        let area = format!("fn area({params}) -> Int\n    a + b\nend\n");
        said(&[(
            "main",
            &format!("{area}\nfn main()\n    dbg area(1)\nend\n"),
        )])
    };
    assert_eq!(program("a: Int, b: Int = a"), [""; 0]);
    let text = program("a: Int, b: Int = b");
    assert_eq!(text[0], "main.nomi:1:26: undefined variable 'b'");
    let text = program("a: Int = b, b: Int = 2");
    assert_eq!(text[0], "main.nomi:1:18: undefined variable 'b'");
}

#[test]
fn a_bound_of_an_interface_every_type_has_by_its_shape_makes_no_value_of_it() {
    let program = |value: &str| {
        said(&[(
            "main",
            &format!(
                "struct Q\n    a: Int\nend\n\nfn main()\n    x: Equatable = {value}\n    _ = x\nend\n"
            ),
        )])
    };
    for (value, ty) in [("Q{a: 1}", "Q"), ("(1, Q{a: 1})", "(Int, Q)")] {
        let want = format!("main.nomi:6:20: type mismatch: expected Equatable, got {ty}");
        assert_eq!(program(value)[0], want);
    }
}

#[test]
fn a_type_that_the_place_says_whole_is_what_a_field_is_held_to() {
    let program = |place: &str, given: &str| {
        said(&[(
            "main",
            &format!(
                "struct Box<T>\n    v: T\nend\n\nfn shown(d: Display) -> String\n    \
                 Display.to_string(d)\nend\n\nfn floated(f: Float) -> String\n    \
                 Float.to_string(f)\nend\n\nfn main()\n    b: Box<{place}> = Box{{v: {given}}}\n    \
                 _ = b\nend\n"
            ),
        )])
    };
    assert_eq!(program("(Float) -> String", "shown"), [""; 0]);
    let text = program("(Display) -> String", "floated");
    assert_eq!(text.len(), 1, "{text:?}");
    assert!(text[0].starts_with("main.nomi:14:"), "{text:?}");
}

#[test]
fn an_impls_function_does_not_take_a_type_that_the_interfaces_embeds() {
    let text = said(&[(
        "main",
        r#"struct Circle
    r: Int
end

enum Shape
    embeds Circle
    Dot
end

interface Draw
    fn draw(v: self, on: Shape) -> Int
end

struct Pen
    w: Int
end

impl Draw for Pen
    fn draw(p: Pen, on: Circle) -> Int
        p.w + on.r
    end
end

fn main()
    dbg Draw.draw(Pen{w: 1}, Circle{r: 1})
end
"#,
    )]);
    assert!(
        text[0].contains("and Shape may hold a variant other than Circle"),
        "{text:?}"
    );
}

#[test]
fn a_variant_shaped_like_a_struct_is_no_function() {
    let program = |value: &str| {
        said(&[(
            "main",
            &format!(
                "enum Shape\n    Rect {{w: Int}}\n    Dot Int\nend\n\nfn main()\n    f = {value}\n    \
                 _ = f\nend\n"
            ),
        )])
    };
    assert_eq!(program("Shape.Dot"), [""; 0]);
    assert_eq!(
        program("Shape.Rect"),
        [
            "main.nomi:7:15: Shape.Rect is a struct-shaped variant and is not a function value; \
             build it with Shape.Rect{...} or Shape.Rect({...}), inside a lambda where a function \
             is needed"
        ]
    );
}

#[test]
fn an_element_of_a_sets_pattern_is_of_the_sets_type_and_given_once() {
    let program = |pattern: &str| {
        said(&[(
            "main",
            &format!(
                "fn run(s: Set<String>) -> Int\n    case s\n        {pattern} -> 1\n        \
                 _ -> 0\n    end\nend\n\nfn main()\n    dbg run(Set[\"a\"])\nend\n"
            ),
        )])
    };
    assert_eq!(program(r#"["a", ..]"#), [""; 0]);
    let text = program("[1, ..]");
    assert_eq!(
        text[0],
        "main.nomi:3:10: set pattern element type mismatch: expected String, got Int"
    );
    let text = program(r#"["a", "a", ..]"#);
    assert_eq!(
        text[0],
        "main.nomi:3:15: element `\"a\"` is given twice in this set pattern; test it once"
    );
}

#[test]
fn an_update_builds_no_type_that_has_a_rule_or_is_opaque_elsewhere() {
    let lib = "pub struct User\n    name: String\nend\n\npub opaque type Admin User end\n\n\
               pub type Grown User\n    when fn u -> String.length(u.name) > 0\nend\n\n\
               pub fn admin() -> Admin\n    Admin{name: \"Ada\"}\nend\n";
    let program = |body: &str| {
        said(&[
            ("lib", lib),
            (
                "main",
                &format!("import lib\n\nfn main()\n    _a = {body}\nend\n"),
            ),
        ])
    };
    let text = program("{..lib.admin(), name: \"x\"}");
    assert!(
        text[0].starts_with("main.nomi:4:26: cannot update field 'name' of opaque type 'Admin'"),
        "{text:?}"
    );
    let text = program("{..lib.Grown{name: \"y\"}, name: \"x\"}");
    assert!(
        text[0].contains(
            "an update cannot build a Grown, which is built only through a check of its rule"
        ),
        "{text:?}"
    );
}

#[test]
fn an_import_names_no_file_that_its_file_imports() {
    let leaf = "pub fn one() -> Int\n    1\nend\n";
    let facade = "import leaf\n\npub fn two() -> Int\n    leaf.one() + 1\nend\n";
    let main = "import facade.{leaf}\n\nfn main()\n    dbg leaf.one()\nend\n";
    assert_eq!(
        said(&[("leaf", leaf), ("facade", facade), ("main", main)]),
        [
            "main.nomi:1:16: `leaf` is a file that `facade` imports, not an item it exports; \
             import `leaf` directly"
        ]
    );
}

#[test]
fn a_derive_writes_only_stds_interface_of_its_name() {
    let text = said(&[(
        "main",
        "interface ToJson\n    fn to_json(value: self) -> String\nend\n\nstruct User\n    \
         name: String\nend\n\nderive ToJson for User\n\nfn main() end\n",
    )]);
    assert_eq!(
        text,
        [
            "main.nomi:9:8: `derive ToJson for User`: `ToJson` here is the interface this file \
             declares, and derive writes only std's `ToJson` (`std::json`); to derive std's, \
             write `derive json.ToJson for User` with `import std::json`"
        ]
    );
}

#[test]
fn a_type_over_a_collection_spreads_only_in_a_literal_of_its_own() {
    let program = |body: &str| {
        said(&[(
            "main",
            &format!(
                "type Ids List<Int> end\n\ntype Scores Map<String, Int> end\n\n\
                 fn f(ids: Ids, sc: Scores)\n    _ = (ids, sc)\n    _a = {body}\nend\n\n\
                 fn main()\n    f(Ids[1], Scores{{\"a\" => 1}})\nend\n"
            ),
        )])
    };
    assert_eq!(program("Ids[..ids, 3]"), [""; 0]);
    assert_eq!(program("Scores{..sc, \"c\" => 3}"), [""; 0]);
    assert_eq!(
        program("[..ids, 3]"),
        [
            "main.nomi:7:11: list spread `..` requires an Iter of the list's elements, got Ids",
            "help: an Ids spreads only in a literal of Ids, `Ids[..ids, item]`; to spread its \
             list here, take it out first: `Ids(list) = ids`"
        ]
    );
    assert_eq!(
        program("{..sc, \"c\" => 3}")[0],
        "main.nomi:7:11: map spread `..` requires a map, got Scores"
    );
}

#[test]
fn a_range_starts_where_its_first_value_does() {
    let text = said(&[(
        "main",
        "fn first(xs: List<Int>) -> Option<Int>\n    List.first(xs)\nend\n\n\
         fn main()\n    dbg first(0..3)\nend\n",
    )]);
    assert!(
        text[0].starts_with("main.nomi:6:15: argument 1: expected List<Int>"),
        "{text:?}"
    );
}

#[test]
fn a_literal_of_a_type_over_a_subtype_is_held_to_both_rules() {
    let program = |x: &str| {
        said(&[(
            "main",
            &format!(
                "struct Point\n    x: Int\nend\n\nsubtype Right Point\n    \
                 when fn p -> p.x >= 0\nend\n\ntype Kept Right end\n\n\
                 fn main()\n    _a = Kept{{x: {x}}}\nend\n"
            ),
        )])
    };
    assert_eq!(program("1"), [""; 0]);
    let text = program("-1");
    assert!(
        text[0].starts_with("main.nomi:12:10: this Kept literal breaks the rule of Right"),
        "{text:?}"
    );
}

#[test]
fn a_map_is_not_updated_with_a_field() {
    let text = said(&[(
        "main",
        "fn main()\n    m = {\"a\" => 1}\n    _a = {..m, b: 2}\nend\n",
    )]);
    assert_eq!(
        text,
        [
            "main.nomi:3:11: struct spread `..` requires a struct, got Map<String, Int>",
            "help: a map update is written `{..base, key => value}`"
        ]
    );
}

#[test]
fn a_function_over_an_embedded_type_is_not_called_with_the_enum() {
    let text = said(&[(
        "main",
        r#"struct Circle
    r: Int
end

enum Shape
    embeds Circle
    Dot
end

fn take(c: Circle) -> Int
    c.r
end

fn main()
    shapes: List<Shape> = [.Dot]
    dbg Iter.to_list(Iter.map(shapes, take))
end
"#,
    )]);
    assert_eq!(
        text,
        [
            "main.nomi:16:39: argument 2: `take` takes a Circle, but `Iter.map` calls it with a \
             Shape, and a Shape may hold a variant other than Circle",
            "help: pass a function that takes a Shape and matches it first, with `case value` \
             and the arm `.Circle{..} -> take(value) ...`"
        ]
    );
}

/// A type argument says what a literal that a pipe passes is, and so which
/// rule it is held to.
#[test]
fn a_piped_literal_is_held_to_the_rule_of_a_type_argument() {
    let program = |call: &str| {
        format!(
            "fn kept<T>(x: T) -> T\n    x\nend\n\nfn main()\n    p: PositiveInt = {call}\n    dbg p\nend\n"
        )
    };
    let want = "PositiveInt is a subtype of NonZeroInt, and NonZeroInt's rule `fn n -> n != 0`";
    for (call, col) in [
        ("kept<PositiveInt>(0)", 40),
        ("0 |> kept<PositiveInt>()", 22),
    ] {
        let text = said(&[("main", &program(call))]);
        let place = format!("main.nomi:6:{col}: 0 is not a PositiveInt: {want}");
        assert!(text[0].starts_with(&place), "{call}: {text:?}");
    }
    assert_eq!(
        said(&[("main", &program("1 |> kept<PositiveInt>()"))]),
        Vec::<String>::new()
    );
}

#[test]
fn a_map_in_brackets_is_refused_in_every_place() {
    let text = said(&[(
        "main",
        r#"struct Tally
    counts: Map<String, Int>
end

fn size(counts: Map<String, Int>) -> Int
    Map.size(counts)
end

fn none() -> Map<String, Int>
    Map[]
end

fn main()
    counts: Map<String, Int> = Map[]
    dbg size(Map[])
    dbg Tally{counts: Map[]}
    dbg Map[..none(), counts]
end
"#,
    )]);
    let at = |place: &str, write: &str| {
        [
            format!("main.nomi:{place}: a map literal has no name in front"),
            format!("help: write `{write}`"),
        ]
    };
    let places = [
        at("10:5", "{}"),
        at("14:32", "{}"),
        at("15:14", "{}"),
        at("16:23", "{}"),
        at("17:9", "{key => value}"),
    ];
    assert_eq!(text, places.concat());
}

#[test]
fn an_interfaces_function_named_as_a_value_needs_an_impl() {
    let text = said(&[(
        "main",
        r#"struct User
    name: String
end

interface Show
    fn show(value: self) -> String
end

impl Show for List<T> where T: Show
    fn show(items: List<T>) -> String
        "${Iter.to_list(Iter.map(items, Show.show))}"
    end
end

fn all<T>(items: List<T>) -> List<String>
    Iter.to_list(Iter.map(items, Show.show))
end

fn main()
    f: (User) -> String = Show.show
    g: (List<User>) -> String = Show.show
    order: ({x: Int}, {x: Int}) -> Ordering = Comparable.compare
    dbg f(User{name: "Ada"})
    dbg g([])
    dbg order({x: 1}, {x: 2})
    dbg all([1])
end
"#,
    )]);
    let errors: Vec<&String> = text.iter().filter(|x| x.starts_with("main")).collect();
    assert_eq!(
        errors,
        [
            "main.nomi:16:38: this value is a `T`, and `all` does not require Show of `T`",
            "main.nomi:22:57: {x: Int} does not implement Comparable (required by \
             `Comparable.compare`)",
            "main.nomi:20:31: no impl of `Show` for `User` (required by `Show.show`)",
        ]
    );
}

/// A type with two impls of one interface, and one with a single impl.
const CONVERTED: &str = r#"struct Cents
    n: Int
end

impl From<Int> for Cents
    fn from(e: Int) -> Cents
        Cents{n: e}
    end
end

impl From<Bool> for Cents
    fn from(e: Bool) -> Cents
        Cents{n: List.length([e])}
    end
end

struct Flag
    on?: Bool
end

impl From<Bool> for Flag
    fn from(e: Bool) -> Flag
        Flag{on?: e}
    end
end

interface Conv<A, B>
    fn one(x: self, a: A) -> String
    fn size(x: self) -> Int
end

impl Conv<Int, String> for Cents
    fn one(x: Cents, a: Int) -> String
        "${x.n}${a}"
    end
    fn size(x: Cents) -> Int
        x.n
    end
end

impl Conv<String, Int> for Cents
    fn one(x: Cents, a: String) -> String
        "${x.n}${a}"
    end
    fn size(x: Cents) -> Int
        x.n
    end
end

"#;

#[test]
fn an_interfaces_function_needs_the_impl_at_the_arguments_it_is_given() {
    let lines = CONVERTED.lines().count();
    let text = said(&[(
        "main",
        &format!(
            r#"{CONVERTED}fn into<T, U>(x: T) -> U where U: From<Int>
    From.from(x)
end

fn main()
    flag: Flag = From.from("a")
    f: (String) -> Cents = From.from
    size: (Cents) -> Int = Conv.size
    other: Cents = into(1)
    dbg (flag, f("a"), size(other), other)
end
"#
        ),
    )]);
    let asks = "does not implement From<String> (required by `From.from`)";
    let at = |line: usize| lines + line;
    assert_eq!(
        text,
        [
            format!(
                "main.nomi:{}:14: U does not implement From<T> (required by `From.from`)",
                at(2)
            ),
            "help: `U` implements `From<Int>`".into(),
            format!(
                "main.nomi:{}:28: `Conv.size` for `Cents` has impls at `Int, String` and \
                 `String, Int`; only the result's type tells them apart, and nothing here \
                 expects one: annotate the result",
                at(8)
            ),
            format!("main.nomi:{}:27: Flag {asks}", at(6)),
            "help: `Flag` implements `From<Bool>`".into(),
            format!("main.nomi:{}:32: Cents {asks}", at(7)),
            "help: `Cents` implements `From<Int>` and `From<Bool>`".into(),
        ]
    );
}
