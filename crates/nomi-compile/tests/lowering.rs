//! What a build does with the functions that a program asks for.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use nomi_build::program::Missing;
use nomi_check::arena::FileId;
use nomi_compile::{Compiled, Refused, Setting};
use nomi_image::{FuncId, Temp};
use nomi_vm::{run_on, run_tests, Clock, Host, Program, Stopper, TestFile, Unit};

/// More functions than any of these programs has with what it calls of std.
const MOST: usize = 5_000;

/// The image of the program `text`.
fn compiled(text: &str) -> Compiled {
    compiled_of(&[("main", text)])
}

/// The image of the program of `files`, whose first is its entry. It panics when
/// the build goes on past [`MOST`] functions.
fn compiled_of(files: &[(&str, &str)]) -> Compiled {
    let mut sources = nomi_compile::std::shared().clone();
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
    let program = nomi_compile::check(&sources, &names);
    let program = program.unwrap_or_else(|why| refused(why));
    let lowered = AtomicUsize::new(0);
    sources.stop = Some(Arc::new(move || {
        let n = lowered.fetch_add(1, Ordering::Relaxed);
        assert!(n < MOST, "the build does not end");
        false
    }));
    let made = nomi_compile::lower(&sources, program, setting);
    made.unwrap_or_else(|why| refused(why))
}

fn refused(why: Refused) -> ! {
    match why {
        Refused::Checker(all) => panic!("{}", nomi_compile::lines(&all)),
        Refused::Builder(gap) => panic!("{}", gap.0),
    }
}

fn printed(made: Compiled) -> String {
    let program = Program::load(&made.bytes().expect("it is an image")).expect("it links");
    let out = Arc::new(Mutex::new(Vec::new()));
    let to = out.clone();
    let host = Host {
        output: Some(Box::new(move |_, octets: &[u8]| {
            to.lock().unwrap().extend_from_slice(octets)
        })),
        ..Host::default()
    };
    run_on(&Arc::new(program), u64::MAX, Clock::Moved(0), host);
    let out = out.lock().unwrap();
    String::from_utf8(out.clone()).expect("it is text")
}

/// The one function that `made` is without, where it says so.
fn missing(made: &Compiled) -> (&Missing, usize, usize) {
    let [one] = &*made.gaps else {
        let all: Vec<_> = made.gaps.iter().map(|x| &x.what).collect();
        panic!("it is made without {all:?}");
    };
    (one, one.pos.line as usize, one.pos.col as usize)
}

const ENDLESS: &str = "the chain does not terminate";

#[test]
fn instances_that_grow_without_end_are_refused() {
    let made = compiled(
        r#"import std::io

interface Up
    fn up(value: self, n: Int) -> Int
end

struct Box<T>
    value: T
end

struct Wrap<T>
    inner: T
end

impl Up for Box<T>
    fn up(b: Box<T>, n: Int) -> Int
        if n <= 0 then 0 else 1 + Up.up(Wrap{inner: b}, n - 1)
    end
end

impl Up for Wrap<T>
    fn up(w: Wrap<T>, n: Int) -> Int
        if n <= 0 then 0 else 1 + Up.up(Box{value: w}, n - 1)
    end
end

fn main()
    io.print("${Up.up(Box{value: 1}, 3)}")
end
"#,
    );
    let (one, line, col) = missing(&made);
    assert_eq!(one.part.as_deref(), Some("this struct literal"));
    assert!(
        one.what.starts_with("`fn Up.up for Wrap<Box<"),
        "{}",
        one.what
    );
    assert!(one.why.0.ends_with(ENDLESS), "{}", one.why.0);
    assert_eq!((line, col), (23, 41));
    // What a run calls is there.
    assert_eq!(printed(made), "3\n");
}

#[test]
fn instances_that_grow_through_a_list_are_refused() {
    let made = compiled(
        r#"import std::io

interface Up
    fn up(value: self, n: Int) -> Int
end

impl Up for List<T>
    fn up(b: List<T>, n: Int) -> Int
        if n <= 0 then 0 else 1 + Up.up({"a" => b}, n - 1)
    end
end

impl Up for Map<K, T>
    fn up(w: Map<K, T>, n: Int) -> Int
        if n <= 0 then 0 else 1 + Up.up([w], n - 1)
    end
end

fn main()
    io.print("${Up.up([1], 3)}")
end
"#,
    );
    let (one, ..) = missing(&made);
    assert_eq!(one.part, None);
    assert!(one.why.0.ends_with(ENDLESS), "{}", one.why.0);
    assert_eq!(printed(made), "3\n");
}

/// Nothing calls the rule at the interface that bounds its type, and the
/// elements have no one order there.
#[test]
fn a_rule_that_only_a_type_can_answer_is_not_missing() {
    const SORTED: &str = r#"import std::io

subtype Sorted<T> List<T> where T: Comparable
    when fn xs -> xs == Iter.sort(xs)
end
"#;
    let unused = format!("{SORTED}\nfn main()\n    io.print(\"ran\")\nend\n");
    let made = compiled(&unused);
    assert!(made.gaps.is_empty(), "{}", made.gaps[0].what);
    assert_eq!(printed(made), "ran\n");

    let used = format!(
        r#"{SORTED}
fn main()
    io.print("${{Option.some?(Sorted.option_from([1, 2]))}}")
    io.print("${{Option.some?(Sorted.option_from([2, 1]))}}")
end
"#
    );
    let made = compiled(&used);
    assert!(made.gaps.is_empty(), "{}", made.gaps[0].what);
    assert_eq!(printed(made), "True\nFalse\n");
}

#[test]
fn a_set_answers_as_an_interface_value() {
    let made = compiled(
        r#"import std::io

fn has?(xs: Contains<Int>, x: Int) -> Bool
    Contains.contains?(xs, x)
end

fn main()
    xs = Iter.to_set([1, 2])
    io.print("${has?(xs, 2)} ${has?(xs, 3)}")
end
"#,
    );
    assert!(made.gaps.is_empty(), "{}", made.gaps[0].why.0);
    assert_eq!(printed(made), "True False\n");
}

/// What a run of `text` prints, whose build is without nothing.
fn ran(text: &str) -> String {
    let made = compiled(text);
    assert!(made.gaps.is_empty(), "{}", made.gaps[0].why.0);
    printed(made)
}

#[test]
fn a_call_on_an_interface_value_takes_the_defaults_of_its_impl() {
    let text = r#"import std::io

interface Shape
    fn side(value: self) -> Int

    open fn area(value: self, scale: Int = 1, tail: Int = scale + Shape.side(value)) -> Int
        Shape.side(value) * scale + tail
    end
end

struct Circle
    r: Int
end

impl Shape for Circle
    fn side(c: Circle) -> Int
        c.r
    end

    fn area(c: Circle, scale: Int = c.r * 10, tail: Int) -> Int
        c.r * scale + tail
    end
end

struct Dot
    n: Int
end

impl Shape for Dot
    fn side(d: Dot) -> Int
        d.n
    end
end

struct Box<T>
    v: T
end

impl Shape for Box<T>
    fn side(_: Box<T>) -> Int
        1
    end

    fn area(_: Box<T>, scale: Int = 5, tail: Int = scale * 3) -> Int
        scale + tail
    end
end

fn main()
    shapes: List<Shape> = [Circle{r: 2}, Dot{n: 3}, Box{v: "a"}]
    io.print("${shapes |> Iter.map(fn x -> Shape.area(x)) |> Iter.to_list()}")
    io.print("${shapes |> Iter.map(fn x -> Shape.area(x, 2)) |> Iter.to_list()}")
end
"#;
    assert_eq!(ran(text), "[62, 7, 20]\n[8, 11, 8]\n");
}

/// One of a type that an enum embeds is compared with one of the enum as the
/// enum, on either side.
#[test]
fn an_embedded_value_is_compared_as_its_enum() {
    let text = r#"import std::io

struct Circle
    radius: Float
end

enum Shape
    embeds Circle
    Point
end

derive Equatable for Circle

derive Equatable for Shape

enum Grown
    embeds Circle
    Large
end

impl Equatable for Grown
    fn equal?(a: Grown, b: Grown) -> Bool
        case (a, b)
            (.Large, .Large) -> True
            (.Circle{radius: r}, .Circle{radius: q}) -> r + 1.0 == q
            _ -> False
        end
    end
end

fn main()
    c = Circle{radius: 1.0}
    s: Shape = c
    p: Shape = Shape.Point
    io.print("${c == s} ${s == c} ${c == p} ${p != c}")
    io.print("${Some(c) == Some(s)} ${Some(p) == Some(c)} ${Some(c) != Some(p)}")
    g: Grown = Circle{radius: 2.0}
    io.print("${c == g} ${g == c}")
    e: Equatable = c
    io.print("${c == e} ${e == c}")
end
"#;
    let want = "True True False True\nTrue False True\nTrue False\nTrue True\n";
    assert_eq!(ran(text), want);
}

/// An embedded value names its own type and not the enum that it is one of. So
/// what holds it says the enum, also when that is held as an interface.
#[test]
fn an_embedded_value_is_shown_as_its_enum() {
    let text = r#"import std::io

struct Circle
    r: Int
end

derive Display for Circle

enum Shape
    embeds Circle
    Dot
end

impl Display for Shape
    fn to_string(s: Shape) -> String
        case s
            .Circle{r:} -> "shape ${r}"
            .Dot -> "dot"
        end
    end
end

impl Debug for Shape
    fn inspect(s: Shape) -> String
        case s
            .Circle{r:} -> "dshape ${r}"
            .Dot -> "ddot"
        end
    end
end

struct Box<T>
    v: T
end

derive Display for Box<T> where T: Display

struct Nest
    b: Box<Shape>
    c: Circle
end

derive Display for Nest

fn main()
    b: Box<Shape> = Box{v: Circle{r: 1}}
    nest = Nest{b:, c: Circle{r: 2}}
    shown: List<Display> = [b, nest, (b, 1), {x: b}, Box{v: Circle{r: 3}}, Some(b)]
    Iter.each(shown, fn x -> io.print("${x}"))
    seen: List<Debug> = [b, nest, (b, 1), {x: b}, Box{v: Circle{r: 3}}, [b]]
    io.print(Debug.inspect(seen))
end
"#;
    let want = r#"Box{v: shape 1}
Nest{b: Box{v: shape 1}, c: Circle{r: 2}}
(Box{v: shape 1}, 1)
{x: Box{v: shape 1}}
Box{v: Circle{r: 3}}
Some(Box{v: shape 1})
[Box{v: dshape 1}, Nest{b: Box{v: dshape 1}, c: Circle{r: 2}}, (Box{v: dshape 1}, 1), {x: Box{v: dshape 1}}, Box{v: Circle{r: 3}}, [Box{v: dshape 1}]]
"#;
    assert_eq!(ran(text), want);
}

#[test]
fn a_collection_answers_its_hash_by_every_name_of_it() {
    let text = r#"import std::io

fn same?<T>(a: T, b: T) -> Bool where T: Hashable
    T.hash(a) == T.hash(b)
end

fn hashed(xs: List<Hashable>) -> List<Int>
    xs |> Iter.map(Hashable.hash) |> Iter.to_list()
end

fn main()
    xs: List<Hashable> = [[1, 2], {"a" => 1}, Set[1], Vector[1, 2]]
    ys: List<Hashable> = [[1, 2], {"a" => 1}, Set[1], Vector[1, 2]]
    io.print("${hashed(xs) == hashed(ys)}")
    io.print("${same?([1], [1])} ${same?([1], [2])}")
    f: (List<Int>) -> Int = List.hash
    io.print("${f([1, 2]) == Hashable.hash([1, 2])}")
    all = [[1], [1]] |> Iter.map(List.hash) |> Iter.to_list()
    io.print("${all == [List.hash([1]), Hashable.hash([1])]}")
end
"#;
    assert_eq!(ran(text), "True\nTrue False\nTrue\nTrue\n");
}

#[test]
fn a_once_that_reads_itself_is_named_as_it_is_written() {
    let of_file = r#"import std::io

fn read_seed() -> Int
    seed
end

fn apply(f: () -> Int) -> Int
    f()
end

once seed: Int = apply(read_seed) + 1

fn main()
    io.print("seed ${seed}")
end
"#;
    let said = "line 4: cyclic 'once' binding: 'seed' depends on itself\n";
    assert_eq!(ran(of_file), said);
    let of_type = r#"import std::io

type Seed(Int)

    once first: Int = apply(grow)
end

fn grow() -> Int
    Seed.first + 1
end

fn apply(f: () -> Int) -> Int
    f()
end

fn main()
    io.print("${Seed.first}")
end
"#;
    let said = "line 9: cyclic 'once' binding: 'Seed.first' depends on itself\n";
    assert_eq!(ran(of_type), said);
}

/// A call of std that leaves a default out before what it gives shows what it
/// is given when the function has type parameters, as `Iter.sort_by` does, and
/// its value alone when it has none.
#[test]
fn a_report_has_the_arguments_after_one_left_out() {
    let text = r#"import std::strings.ListWidth

test "generic"
    assert Iter.sort_by(["bb", "a"], key: String.length) == ["bb", "a"]
end

test "not generic"
    w = ListWidth.Short
    assert String.join_list(["a", "b"], Locale"en", width: w) == "a and b"
end
"#;
    let report = report(text);
    let row = |x: &&str| x.starts_with("      ") && !x.starts_with("        ");
    let want = [
        "      String.length",
        "      Iter.sort_by([\"bb\", \"a\"], key: String.length)",
        "      String.join_list([\"a\", \"b\"], Locale\"en\", width: w)",
    ];
    assert_eq!(
        report.lines().filter(row).collect::<Vec<_>>(),
        want,
        "{report}"
    );
}

#[test]
fn an_assertion_by_another_name_has_the_stages_of_a_pipe() {
    let text = r#"import std::testing.{check as verify}

test "piped"
    done = [1, 2] |> Iter.any_match?(fn n -> n > 5)
    assert verify(done)
end
"#;
    let report = report(text);
    let stage = r#"AssertionPipelineStage{expression: "[1, 2]", value: "[1, 2]"}"#;
    assert!(report.contains(stage), "{report}");
}

/// What a run of the tests of `text` reports.
fn report(text: &str) -> String {
    let made = compiled(text);
    assert!(made.gaps.is_empty(), "{}", made.gaps[0].why.0);
    let program = Program::load(&made.bytes().expect("it is an image")).expect("it links");
    let unit = Unit {
        program: Arc::new(program),
        main: false,
        label: String::new(),
        files: Host::default().files,
        display: None,
        stopper: Stopper::default(),
    };
    let tested = run_tests(&[TestFile::Image(unit)], None, u64::MAX, Clock::Moved(0));
    String::from_utf8(tested.ran.output.stdout).expect("it is text")
}

#[test]
fn a_named_step_ends_a_walk_of_another_file() {
    let text = printed(compiled_of(&[
        (
            "main",
            r"import
    std::io
    steps
end

fn main()
    io.inspect(Iter.map([3, -1, 4, 500, 6], steps.keep) |> Iter.to_list())
    io.inspect(Iter.loop(0, steps.step))
end
",
        ),
        (
            "steps",
            r"pub fn keep(n: Int) -> Int
    if n < 0 then continue
    if n > 100 then break n
    n * 2
end

pub fn step(n: Int) -> Int
    if n >= 3 then break n * 100
    n + 1
end
",
        ),
    ]));
    assert_eq!(text, "[6, 8, 500]\n300\n");
}

#[test]
fn std_testings_check_is_a_function_value() {
    let text = ran(r"import
    std::io
    std::testing.{check as verify}
end

fn main()
    io.inspect([True, False] |> Iter.map(verify) |> Iter.map(Result.ok?) |> Iter.to_list())
end
");
    assert_eq!(text, "[True, False]\n");
}

#[test]
fn a_range_over_a_type_of_the_program_knows_its_count() {
    let text = ran(r"import std::io

type Id Int end

derive Equatable for Id
derive Comparable for Id
derive Debug for Id

impl Discrete for Id
    fn next(Id(n)) -> Option<Id>
        Some(Id(n + 1))
    end

    fn steps_between(Id(a), Id(b)) -> Option<Int>
        Some(b - a)
    end
end

fn main()
    io.inspect(Iter.known_count(Id(1)..=Id(4)))
end
");
    assert_eq!(text, "Some(4)\n");
}

#[test]
fn a_default_reads_what_a_parameters_pattern_names() {
    let text = ran(r"import std::io

fn area((w, h): (Int, Int), scale: Int = h) -> Int
    w * h * scale
end

fn main()
    io.print(area((2, 3)))
    io.print(area(scale: 1, (2, 3)))
end
");
    assert_eq!(text, "18\n6\n");
}

#[test]
fn a_dispatched_default_is_the_impls_and_reads_its_own_arguments() {
    let text = ran(r#"import std::io

interface Shape
    fn side(value: self) -> Int

    open fn area(value: self, scale: Int = 1, tail: Int = scale + Shape.side(value)) -> Int
        Shape.side(value) * scale + tail
    end
end

struct Ring
    r: Int
end

impl Shape for Ring
    fn side(g: Ring) -> Int
        g.r
    end

    fn area(g: Ring, scale: Int = g.r * 10, tail: Int) -> Int
        g.r * scale + tail
    end
end

fn bounded<T>(x: T) -> Int where T: Shape
    T.area(x)
end

fn main()
    ring = Ring{r: 2}
    io.print("${Shape.area(ring)} ${Shape.area(value: ring, tail: 1)} ${bounded(ring)}")
end
"#);
    assert_eq!(text, "62 41 62\n");
}

#[test]
fn instances_of_a_type_around_a_value_dispatch_apart() {
    let text = ran(r#"import std::io

type Tagged<P> Int end

struct Meters
end

struct Feet
end

interface Units
    fn symbol() -> String
end

impl Units for Meters
    fn symbol() -> String
        "m"
    end
end

impl Units for Feet
    fn symbol() -> String
        "ft"
    end
end

interface Named
    fn name(value: self) -> String
end

impl Named for Tagged<P> where P: Units
    fn name(Tagged(n): Tagged<P>) -> String
        "${n} ${Units.symbol<P>()}"
    end
end

fn main()
    a: Tagged<Meters> = Tagged(5)
    b: Tagged<Feet> = Tagged(6)
    all: List<Named> = [a, b]
    io.inspect(all |> Iter.map(Named.name) |> Iter.to_list())
end
"#);
    assert_eq!(
        text,
        r#"["5 m", "6 ft"]
"#
    );
}

#[test]
fn a_value_of_std_is_shown_through_display() {
    let text = ran(r"import
    std::io
    std::calendar.Date
end

fn main()
    days: List<Display> = [Date`2026-01-05`]
    io.inspect(Iter.map(days, Display.to_string) |> Iter.to_list())
end
");
    assert_eq!(
        text,
        r#"["2026-01-05"]
"#
    );
}

#[test]
fn an_iter_is_shown_as_the_debug_of_its_source_says() {
    let lib = r#"pub opaque struct Walk<T>
    item: T
end

impl Iter for Walk<T>
    fn each_while?(walk: Walk<T>, yield: (T) -> Bool) -> Bool
        yield(walk.item)
    end
end

pub fn walk(n: Int) -> Iter<Int>
    Walk{item: n}
end

pub struct Secret
    n: Int
end

impl Debug for Secret
    fn inspect(_secret: Secret) -> String
        "Secret(<hidden>)"
    end
end

impl Iter for Secret
    fn each_while?(secret: Secret, yield: (Int) -> Bool) -> Bool
        yield(secret.n)
    end
end

pub fn secret(n: Int) -> Iter<Int>
    Secret{n:}
end
"#;
    let main = r"import
    lib
    std::io
    std::tasks.Task
end

fn main()
    io.inspect(lib.walk(1))
    io.inspect([lib.secret(2)])
    io.inspect(Task.map([3], fn n -> n))
end
";
    let text = printed(compiled_of(&[("main", main), ("lib", lib)]));
    assert_eq!(
        text,
        "<opaque Walk>\n[Secret(<hidden>)]\n<opaque Spawned>\n"
    );
}

#[test]
fn a_wrapped_type_is_equal_as_its_impl_says() {
    let text = ran(r"import std::io

type Digit Int end

impl Equatable for Digit
    fn equal?(Digit(a), Digit(b)) -> Bool
        Int.remainder(a, 10) == Int.remainder(b, 10)
    end
end

type Wrap Digit end

derive Equatable for Wrap

fn main()
    io.print(Wrap(Digit(1)) == Wrap(Digit(11)))
end
");
    assert_eq!(text, "True\n");
}

#[test]
fn what_bool_embeds_equals_itself() {
    let text = ran(r#"import std::io

fn same?(b: Bool) -> Bool
    case b
        Bool.False(x) -> x == x
        Bool.True(y)  -> y != y
    end
end

fn main()
    io.print("${same?(False)} ${same?(True)}")
end
"#);
    assert_eq!(text, "True False\n");
}

#[test]
fn an_embedded_value_is_an_operand_of_its_enums_equality() {
    let text = ran(r#"import std::io

struct Circle
    r: Int
end

enum Shape
    embeds Circle
    Dot
end

derive Equatable for Circle
derive Equatable for Shape

fn main()
    io.print("${Shape.equal?(Circle{r: 1}, Shape.Dot)}")
end
"#);
    assert_eq!(text, "False\n");
}

#[test]
fn a_value_held_as_an_interface_has_the_hash_of_its_equality() {
    let text = ran(r#"import std::io

interface Show
    fn show(value: self) -> String
end

struct P
    x: Int
end

impl Show for P
    fn show(p: P) -> String
        "p${p.x}"
    end
end

fn main()
    a: Show = P{x: 1}
    b: Show = P{x: 1}
    io.print(Hashable.hash(a) == Hashable.hash(b))
end
"#);
    assert_eq!(text, "True\n");
}

#[test]
fn an_or_pattern_inside_another_binds_the_same_name() {
    let text = ran(r#"import std::io

enum Event
    A(Int)
    B(Int)
end

fn shown(e: Option<Event>) -> String
    case e
        Some(.A(n) or .B(0 as n)) or Some(.B(n)) -> "${n}"
        None                                     -> "none"
    end
end

fn main()
    io.print(shown(Some(.B(7))))
end
"#);
    assert_eq!(text, "7\n");
}

#[test]
fn a_value_whose_impl_asks_for_more_than_it_has_is_built_without_it() {
    let text = r#"interface Unit2
    fn symbol(unit: self) -> String
end

struct Bare
    n: Int
end

struct Measure<P>
    amount: Int
    unit: P
end

impl Display for Measure<P> where P: Unit2
    fn to_string(m: Measure<P>) -> String
        "${m.amount} ${Unit2.symbol(m.unit)}"
    end
end

fn main()
    m = Measure{amount: 1, unit: Bare{n: 2}}
    _ = (m, 3)
    dbg m.unit.n
end
"#;
    assert!(compiled(text).gaps.is_empty());
}

/// A number literal that a pipe passes is what it is as the first argument of
/// the same call.
#[test]
fn a_piped_literal_is_what_the_first_argument_is() {
    let text = r#"
import std::io

fn kept<T>(x: T) -> T
    x
end

fn half(x: Float) -> Float
    x / 2
end

fn main()
    i = 1
    f = 1.5
    io.print("${Add.add<Float>(1, 2)} ${1 |> Add.add<Float>(2)}")
    io.print("${kept<Float>(1)} ${1 |> kept<Float>()}")
    io.print("${kept<List<Float>>([1])} ${[1] |> kept<List<Float>>()}")
    io.print("${kept<Decimal>(1.5)} ${1.5 |> kept<Decimal>()}")
    io.print("${Display.to_string<Float>(1)} ${1 |> Display.to_string<Float>()}")
    io.print("${1 |> half()} ${1 |> Add.add(2)} ${1 |> kept()}")
    io.print("${i |> Add.add<Int>(2)} ${f |> Add.add<Float>(2)} ${i |> kept<Int>()}")
end
"#;
    let want = "3.0 3.0\n1.0 1.0\n[1.0] [1.0]\n1.5 1.5\n1.0 1.0\n0.5 3 1\n3 3.5 1\n";
    assert_eq!(ran(text), want);
}

/// A literal that is the left operand is what the type that the function is
/// called through says, and the function of a generic impl is called for what
/// that operand holds.
#[test]
fn an_operators_function_is_called_through_a_type() {
    let text = r#"
import
    std::duration.Duration
    std::io
end

subtype Small Int
    when fn n -> n < 10
end

fn main()
    i = 1
    f = 1.5
    d = Duration.seconds(5)
    io.print("${Float.add(1, 2)} ${1 |> Float.add(2)} ${Float.add(1, f)} ${Float.add(f, 2)}")
    io.print("${Float.multiply(2 + 1, 2)} ${Float.remainder(7, 2)} ${Int.add(i, 2)}")
    io.print("${Decimal.divide(1, 2)} ${1 |> Decimal.divide(2)} ${Int.divide(7, 2)}")
    io.print("${Int.add(Small(3), 2)} ${String.add("a", "b")} ${Duration.multiply(d, 2)}")
    io.print("${List.add([1], [2])} ${[] |> List.add([2])} ${Map.add({1 => 2}, {2 => 3})}")
end
"#;
    let want = "3.0 3.0 2.5 3.5\n6.0 1.0 3\n0.5 0.5 3\n5 ab 10s\n[1, 2] [2] {1 => 2, 2 => 3}\n";
    assert_eq!(ran(text), want);
}

/// The impl of an interface with several is one of the type that the function is
/// called through, whatever the argument is by itself.
#[test]
fn an_interfaces_function_is_called_for_the_type_it_is_called_through() {
    let text = r#"
import std::io

interface Shift<D>
    fn shift(value: self, by: D) -> self
end

impl Shift<Int> for Float
    fn shift(value: Float, by: Int) -> Float
        value + Int.to_float(by)
    end
end

impl Shift<Bool> for Float
    fn shift(value: Float, by: Bool) -> Float
        if by then value else 0.0
    end
end

impl Shift<Int> for Int
    fn shift(value: Int, by: Int) -> Int
        value + by
    end
end

fn main()
    io.print("${Float.shift(1, 2)} ${1 |> Float.shift(2)} ${Float.shift(1, True)} ${Int.shift(1, 2)}")
end
"#;
    assert_eq!(ran(text), "3.0 3.0 1.0 3\n");
}

/// Each place has a function that calls itself more often than calls nest.
#[test]
fn a_function_makes_tail_calls_wherever_it_is_written() {
    let text = r#"
import
    std::assertions.AssertionFailure
    std::html.Html
    std::io
end

fn deep(f: (Int) -> Int) -> Int
    f(200_000)
end

fn in_block() -> Int
    concurrent _scope
        deep(fn from ->
            fn down(n: Int) -> Int
                if n == 0 then 7 else down(n - 1)
            end

            down(from)
        end)
    end
end

fn in_break() -> Int
    Iter.loop(0, fn _ ->
        break deep(fn from ->
            fn down(n: Int) -> Int
                if n == 0 then 7 else down(n - 1)
            end

            down(from)
        end)
    end)
end

fn in_slot() -> String
    Html.to_string(
        Html"${deep(fn from ->
            fn down(n: Int) -> Int
                if n == 0 then 7 else down(n - 1)
            end

            down(from)
        end)}"
    )
end

fn in_condition() -> Int
    case
        deep(fn from ->
            fn down(n: Int) -> Int
                if n == 0 then 7 else down(n - 1)
            end

            down(from)
        end) == 7 ->
            7

        _ ->
            0
    end
end

fn in_assert() -> Result<Unit, AssertionFailure>
    assert deep(fn from ->
        fn down(n: Int) -> Int
            if n == 0 then 7 else down(n - 1)
        end

        down(from)
    end) == 7

    assert Some(7) = Some(
        deep(fn from ->
            fn down(n: Int) -> Int
                if n == 0 then 7 else down(n - 1)
            end

            down(from)
        end)
    )

    Ok(Unit)
end

interface Walk
    fn start(x: self) -> Int

    open fn nested(x: self) -> Int
        from = Walk.start(x)
        fn down(n: Int) -> Int
            if n == 0 then 7 else down(n - 1)
        end

        down(from)
    end

    open fn own(x: self, n: Int) -> Int
        if n == 0 then 7 else Walk.own(x, n - 1)
    end
end

impl Walk for Int
    fn start(x: Int) -> Int
        x
    end
end

fn in_parameter(
    n: Int = deep(fn from ->
        fn down(n: Int) -> Int
            if n == 0 then 7 else down(n - 1)
        end

        down(from)
    end),
) -> Int
    n
end

struct Held
    n: Int = deep(fn from ->
        fn down(n: Int) -> Int
            if n == 0 then 7 else down(n - 1)
        end

        down(from)
    end)
end

fn main()
    io.print("block ${in_block()}")
    io.print("break ${in_break()}")
    io.print("slot ${in_slot()}")
    io.print("condition ${in_condition()}")
    io.print("assert ${Result.ok?(in_assert())}")
    io.print("interface ${Walk.nested(200_000)} ${Walk.own(1, 200_000)}")
    io.print("parameter ${in_parameter()}")
    io.print("field ${Held{}.n}")
end
"#;
    let want = "block 7\nbreak 7\nslot 7\ncondition 7\nassert True\ninterface 7 7\n\
                parameter 7\nfield 7\n";
    assert_eq!(ran(text), want);

    let report = report(
        "//! fn down(n: Int) -> Int
//!     if n == 0 then 7 else down(n - 1)
//! end
//!
//! assert down(200_000) == 7
fn documented() -> Int
    7
end
",
    );
    assert!(report.contains("1 passed, 0 failed"), "{report}");
}

/// How many functions of the program's own file are regions, and how many are
/// called.
fn lambdas(made: &Compiled) -> (usize, usize) {
    let image = &made.image;
    let homes = image.homes();
    let own = (0..image.funcs.len() as u32).map(FuncId).filter(|id| {
        let func = &image[*id];
        !func.pos.stdlib && &image[func.name] == b"lambda"
    });
    let (regions, called): (Vec<_>, Vec<_>) = own.partition(|id| homes.of(*id).1.is_some());
    (regions.len(), called.len())
}

/// The names are those of a debugger, which can give what they hold to an
/// expression.
#[test]
fn a_lambda_in_the_call_of_an_iter_function_is_a_region() {
    let program = |body: &str| {
        let text = format!(
            "import std::io\n\nfn twice(f: (Int) -> Int, x: Int) -> Int\n    f(f(x))\nend\n\n\
             fn main()\n    xs = [1, 2, 3]\n{body}\nend\n"
        );
        let made = compiled(&text);
        let found = lambdas(&made);
        (found, printed(made))
    };
    let cases = [
        ("    io.print(Iter.reduce(xs, 0, fn sum, x -> sum + x))", (1, 0), "6\n"),
        ("    xs |> Iter.map(fn x -> x * 2) |> Iter.filter(fn x -> x > 2) |> Iter.each(fn x -> io.print(x))", (3, 0), "4\n6\n"),
        ("    io.print(Iter.to_list(Iter.map(xs, fn x -> Iter.count(Iter.map(xs, fn y -> x + y)))))", (2, 0), "[3, 3, 3]\n"),
        ("    f = fn x: Int -> x + 1\n    io.print(Iter.to_list(Iter.map(xs, f)))", (0, 1), "[2, 3, 4]\n"),
        ("    ys = Iter.map(xs, fn x -> x + 1)\n    io.print(Iter.to_list(ys))", (0, 1), "[2, 3, 4]\n"),
        ("    io.print(Iter.to_list(Iter.map(xs, fn x -> twice(fn y -> y * x, x))))", (1, 1), "[1, 8, 27]\n"),
        (
            "    io.print(Iter.repeat(fn x: Int -> x + 1) |> Iter.take(Iter.count(xs)) |> Iter.map(fn f -> f(1)) |> Iter.to_list())",
            (1, 1),
            "[2, 2, 2]\n",
        ),
        (
            "    f = Iter.reduce(xs, fn x: Int -> x, fn _, n -> fn x: Int -> x * n)\n    io.print(f(5))",
            (1, 2),
            "15\n",
        ),
        (
            "    io.print(Iter.to_list(Iter.reduce(1..=2, Iter.map(xs, fn x -> x * 2), fn ys, _ -> ys)))",
            (1, 1),
            "[2, 4, 6]\n",
        ),
    ];
    for (body, want, prints) in cases {
        assert_eq!(program(body), (want, prints.to_string()), "{body}");
    }
}

/// For each lambda of the program that is a region, which parts of its last
/// argument it is given, or nothing when it is given the whole.
fn taken_apart(made: &Compiled) -> Vec<Option<[bool; 2]>> {
    let image = &made.image;
    let own = image.funcs.iter().filter(|x| !x.pos.stdlib);
    let regions = own.flat_map(|x| x.regions.iter());
    let parts = regions.map(|region| match &region.params[..] {
        [.., first, second] if region.pair => Some([first, second].map(|x| *x != Temp::NONE)),
        _ => None,
    });
    parts.collect()
}

/// A lambda whose parameter is a pattern of a pair, and which so reads nothing
/// but its parts, is given them. The tuple is there for any other.
#[test]
fn a_region_that_takes_a_pair_apart_is_given_its_parts() {
    let program = |body: &str| {
        let text = format!(
            "import std::io\n\nfn main()\n    xs = [\"a\", \"b\", \"c\"]\n    {body}\nend\n"
        );
        let made = compiled(&text);
        let found = taken_apart(&made);
        (found, printed(made))
    };
    let (both, whole) = (Some([true, true]), None);
    let cases = [
        (
            "xs |> Iter.with_index() |> Iter.each(fn (i, x) -> io.print(\"${i}${x}\"))",
            vec![both],
            "0a\n1b\n2c\n",
        ),
        (
            "io.print(xs |> Iter.zip(1..=3) |> Iter.reduce(0, fn sum, (_, n) -> sum + n))",
            vec![Some([false, true])],
            "6\n",
        ),
        (
            "io.print(xs |> Iter.with_index() |> Iter.map(fn (_, _) -> 1) |> Iter.to_list())",
            vec![Some([false, false])],
            "[1, 1, 1]\n",
        ),
        (
            "{\"k\" => xs} |> Iter.each(fn (k, v) -> io.print(\"${k}${Iter.count(v)}\"))",
            vec![both],
            "k3\n",
        ),
        // Each stage is given the parts, and what passes is a tuple at the end.
        (
            "io.print(xs |> Iter.with_index() |> Iter.filter(fn (i, _) -> i != 1) |> Iter.to_list())",
            vec![Some([true, false])],
            "[(0, a), (2, c)]\n",
        ),
        // The tuple is a lambda's own, and comes apart where it is given.
        (
            "io.print(xs |> Iter.map(fn x -> (x, x)) |> Iter.map(fn (x, y) -> x + y) |> Iter.to_list())",
            vec![both, whole],
            "[aa, bb, cc]\n",
        ),
        // Of two tuples only the last comes apart.
        (
            "io.print(xs |> Iter.with_index() |> Iter.sort_with(fn (i, _), (j, _) -> Int.compare(j, i)) |> Iter.first())",
            vec![Some([true, false])],
            "Some((2, c))\n",
        ),
        // One inside the other: the outer is taken apart.
        (
            "io.print(xs |> Iter.zip(1..=3) |> Iter.with_index() |> Iter.map(fn (i, (x, n)) -> \"${i}${x}${n}\") |> Iter.to_list())",
            vec![both],
            "[0a1, 1b2, 2c3]\n",
        ),
        (
            "io.print(xs |> Iter.with_index() |> Iter.map(fn pair -> pair) |> Iter.last())",
            vec![whole],
            "Some((2, c))\n",
        ),
        (
            "io.print(xs |> Iter.with_index() |> Iter.filter(fn pair -> pair.first > 0) |> Iter.to_list())",
            vec![whole],
            "[(1, b), (2, c)]\n",
        ),
        (
            "io.print(xs |> Iter.map(fn x -> (x, 1, 2)) |> Iter.map(fn (_, n, m) -> n + m) |> Iter.to_list())",
            vec![whole, whole],
            "[3, 3, 3]\n",
        ),
        // A lambda that names the tuple is given it.
        (
            "last = xs |> Iter.with_index() |> Iter.reduce((0, \"\"), fn _, next -> next)\n    io.print(last)",
            vec![whole],
            "(2, c)\n",
        ),
    ];
    for (body, want, prints) in cases {
        assert_eq!(program(body), (want, prints.to_string()), "{body}");
    }
}

/// `try` and `return` leave the lambda, a deferred call runs for each element,
/// and `break` and `continue` are the iteration's.
#[test]
fn a_region_ends_as_its_lambda_does() {
    let text = r#"
import std::io

fn but_three(x: Int) -> Option<Int>
    if x == 3 then None else Some(x)
end

fn main()
    xs = [4, 3, 2]
    base = [10, 20]
    tried =
        xs
        |> Iter.map(fn x ->
            y = try but_three(x)
            Some(y + Iter.sum(base))
        end)
        |> Iter.to_list()
    io.print(tried)

    Iter.each(xs, fn x ->
        defer io.print("after ${x}")
        if x == 3 then
            return
        end
        io.print("at ${x}")
    end)

    sum = Iter.reduce(1..=10, 0, fn sum, x ->
        if x == 3 then
            continue
        end
        if x == 6 then
            break sum
        end
        sum + x
    end)
    io.print("${sum} ${base}")
end
"#;
    let made = compiled(text);
    assert_eq!(lambdas(&made), (3, 0));
    let want = "[Some(34), None, Some(32)]\nat 4\nafter 4\nafter 3\nat 2\nafter 2\n12 [10, 20]\n";
    assert_eq!(printed(made), want);
}

#[test]
fn an_empty_literal_lowers_in_every_place() {
    let collections = [
        ("List<Int>", "[]", "[]"),
        ("Vector<Int>", "[]", "Vector[]"),
        ("Vector<Int>", "Vector[]", "Vector[]"),
        ("Set<Int>", "[]", "Set[]"),
        ("Set<Int>", "Set[]", "Set[]"),
        ("Map<Int, Int>", "{}", "{}"),
        ("Ids", "Ids[]", "Ids([])"),
        ("Path", "Path[]", "Path(Vector[])"),
        ("Tags", "Tags[]", "Tags(Set[])"),
        ("Kvs", "Kvs{}", "Kvs({})"),
        ("Few", "Few[]", "[]"),
    ];
    for (ty, empty, shown) in collections {
        let text = format!(
            r#"import std::io

type Ids List<Int> end

type Path Vector<Int> end

type Tags Set<Int> end

type Kvs Map<Int, Int> end

subtype Few List<Int>
    when fn items -> List.length(items) < 3
end

struct Held
    given: {ty}
    left: {ty} = {empty}
end

fn same(items: {ty}) -> {ty}
    items
end

fn none() -> {ty}
    {empty}
end

fn main()
    _ = (Ids[1], Path[1], Tags[1], Kvs{{1 => 1}}, Few[1])
    bound: {ty} = {empty}
    held = Held{{given: {empty}}}
    io.print(Debug.inspect([bound, same({empty}), none(), held.given, held.left]))
end
"#
        );
        let made = compiled(&text);
        assert!(made.gaps.is_empty(), "{empty} as a {ty}");
        let all = [shown; 5].join(", ");
        assert_eq!(printed(made), format!("[{all}]\n"), "{empty} as a {ty}");
    }
}

#[test]
fn an_interfaces_function_as_a_value_is_the_impls_that_fits() {
    let text = r#"import std::io

struct Cents
    n: Int
end

impl From<Int> for Cents
    fn from(e: Int) -> Cents
        Cents{n: e}
    end
end

impl From<List<Int>> for Cents
    fn from(e: List<Int>) -> Cents
        Cents{n: Iter.sum(e)}
    end
end

interface Conv<A, B>
    fn one(x: self, a: A) -> String
end

impl Conv<Int, String> for Cents
    fn one(x: Cents, a: Int) -> String
        "${x.n} and ${a}"
    end
end

impl Conv<String, Int> for Cents
    fn one(x: Cents, a: String) -> String
        "${x.n} or ${a}"
    end
end

interface Sized<A>
    fn size(x: self) -> Int
end

impl Sized<String> for Cents
    fn size(x: Cents) -> Int
        x.n
    end
end

fn main()
    a: (PositiveInt) -> Cents = From.from
    b: (List<PositiveInt>) -> Cents = From.from
    c: (Cents, Int) -> String = Conv.one
    d: (Cents, String) -> String = Conv.one
    io.print("${a(3).n} ${b([3, 4]).n}")
    io.print("${c(a(1), 2)}, ${d(a(1), "two")}")
    io.print("${Iter.to_list(Iter.map([Cents{n: 5}], Sized.size))}")
end
"#;
    let made = compiled(text);
    assert!(made.gaps.is_empty());
    assert_eq!(printed(made), "3 7\n1 and 2, 1 or two\n[5]\n");
}
