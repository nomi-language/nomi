//! What a build does with the functions that a program asks for.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use nomi_build::program::Missing;
use nomi_check::arena::FileId;
use nomi_compile::{Compiled, Refused, Setting};
use nomi_vm::{run_on, run_tests, Clock, Host, Program, Stopper, TestFile, Unit};

/// More functions than any of these programs has with what it calls of std.
const MOST: usize = 5_000;

/// The image of the program `text`. It panics when the build goes on past
/// [`MOST`] functions.
fn compiled(text: &str) -> Compiled {
    let mut sources = nomi_compile::std::shared().expect("std parses").clone();
    let main = sources.add("", "main", text).expect("it parses");
    sources.entry = Some(main);
    let names: BTreeMap<FileId, String> = BTreeMap::from([(main, "main.nomi".to_string())]);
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
    let report = String::from_utf8(tested.ran.output.stdout).expect("it is text");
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
