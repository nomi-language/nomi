//! What each query answers over small programs, beside std.
//!
//! The answers for every program of the repository are held to Go's by
//! `nomi-check/tests/std/editor.rs`. These say what a query is for.

use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use nomi_check::arena::FileId;
use nomi_check::program::{Label, LocalKind, Means, Program};
use nomi_check::source::Sources;
use nomi_query::{
    definition, frames_at, impls_of, is_callee, label_at, meaning_at, names_at, nodes_at,
    spell_type, uses_of, written,
};
use nomi_syntax::token::Pos;

fn add_modules(sources: &mut Sources, dir: &Path, module: &str) {
    for entry in fs::read_dir(dir).expect("a directory of std") {
        let path = entry.expect("an entry").path();
        let name = path.file_stem().and_then(|x| x.to_str()).expect("a name");
        let module = format!("{module}/{name}");
        if path.is_dir() {
            if name != "_fixtures" {
                add_modules(sources, &path, &module);
            }
        } else if path.extension().is_some_and(|x| x == "nomi") {
            let text = fs::read_to_string(&path).expect("a module's text");
            sources.add_broken("std", &module, &text);
        }
    }
}

static STD: LazyLock<Sources> = LazyLock::new(|| {
    let mut sources = Sources::default();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../std");
    add_modules(&mut sources, &dir, "std");
    sources
});

struct Checked {
    sources: Sources,
    program: Program,
    file: FileId,
}

/// Checks the files `more` beside `text`, which is the one that is asked of.
fn check_with(more: &[(&str, &str)], text: &str) -> Checked {
    let mut sources = STD.clone();
    for (module, text) in more {
        sources.add_broken("", module, text);
    }
    let file = sources.add_broken("", "main", text);
    sources.entry = Some(file);
    let program = nomi_check::check_bodies_of(&sources, |x| &*sources[x].package != "std");
    Checked {
        sources,
        program,
        file,
    }
}

impl Checked {
    fn is_right(&self) {
        assert!(self.sources[self.file].errors.is_empty());
        assert!(self.program.diagnostics.is_empty());
    }

    /// Where the `nth` time `text` is written starts, the first being 0.
    fn at(&self, text: &str, nth: usize) -> Pos {
        let all = &self.sources[self.file].text;
        let (start, _) = all.match_indices(text).nth(nth).expect("the text has it");
        let before = &all[..start];
        let line = before.matches('\n').count() + 1;
        let col = start - before.rfind('\n').map_or(0, |x| x + 1) + 1;
        Pos::new(line as u32, col as u32)
    }

    fn means(&self, pos: Pos) -> Means {
        let named = meaning_at(&self.program, &self.sources, self.file, pos);
        named.unwrap_or_else(|| panic!("no name at {pos:?}")).means
    }

    /// The names that `pos` sees of the file's own.
    fn own(&self, pos: Pos) -> Vec<&str> {
        let names = names_at(&self.program, self.file, pos).into_iter();
        let own = names.filter(|x| {
            let home = definition(&self.program, x.means);
            home.is_some_and(|x| x.0 == self.file)
        });
        own.map(|x| self.program.text(x.name)).collect()
    }

    /// Every use of what is at `pos` in the file asked of, as line:column.
    fn uses(&self, pos: Pos) -> Vec<String> {
        let uses = uses_of(&self.program, self.means(pos)).into_iter();
        let own = uses.filter(|x| x.0 == self.file);
        own.map(|x| format!("{}:{}", x.1.line, x.1.col)).collect()
    }
}

const POINTS: &str = "\
struct Point
    x: Int
    y: Int
end

fn moved(point: Point, by: Int) -> Point
    x = point.x + by
    y = point.y
    Point{x:, y:}
end

fn main()
    here = Point{x: 1, y: 2}
    dbg moved(here, by: 3)
end
";

#[test]
fn a_name_means_the_same_wherever_in_it_the_place_is() {
    let of = check_with(&[], POINTS);
    of.is_right();
    let call = of.at("moved(here", 0);
    let decl = of.means(call);
    assert!(matches!(decl, Means::Decl(_)), "{decl:?}");
    assert_eq!(of.means(call.right(4)), decl);
    let after = meaning_at(&of.program, &of.sources, of.file, call.right(5));
    assert_eq!(after, None, "`(` is no part of the name");
    assert_eq!(
        definition(&of.program, decl),
        Some((of.file, of.at("moved", 0)))
    );
    let named = meaning_at(&of.program, &of.sources, of.file, of.at("moved", 0));
    assert!(named.is_some_and(|x| x.defines && x.means == decl));
}

#[test]
fn a_punned_label_is_a_use_of_the_field_and_of_the_value() {
    let of = check_with(&[], POINTS);
    let label = of.at("x:, y:}", 0);
    let Means::Local(local) = of.means(label) else {
        panic!("{:?}", of.means(label));
    };
    assert_eq!(of.program.locals[local].pos, of.at("x = point", 0));
    let Some(Label::Field(field)) = label_at(&of.program, &of.sources, of.file, label) else {
        panic!("the label is a field's");
    };
    let at = definition(&of.program, field.means);
    assert_eq!(at, Some((of.file, of.at("x: Int", 0))));
    assert_eq!(of.uses(of.at("x: Int", 0)), ["7:15", "9:11", "13:18"]);
    assert_eq!(of.uses(of.at("x = point", 0)), ["9:11"]);
}

#[test]
fn an_arguments_label_is_the_parameter_it_names() {
    let of = check_with(&[], POINTS);
    let label = label_at(&of.program, &of.sources, of.file, of.at("by: 3", 0));
    let Some(Label::Parameter { of: decl, name, .. }) = label else {
        panic!("{label:?}");
    };
    assert_eq!(decl.map(Means::Decl), Some(of.means(of.at("moved", 0))));
    assert_eq!(of.program.text(name), "by");
}

#[test]
fn a_place_sees_what_is_defined_before_it() {
    let of = check_with(
        &[],
        "\
fn f<T>(given: T, n: Int) -> Int
    n = n + 1
    each = fn m: Int -> m * n
    m = case n
        0     -> each(1)
        other -> other
    end
    m
end
",
    );
    // `each` is written before its lambda, and `m` before its `case`, though
    // they have no value there yet. `main` is the file itself.
    let names = of.own(of.at("m * n", 0));
    assert_eq!(names, ["m", "each", "n", "given", "T", "main", "f"]);
    let names = of.own(of.at("other", 1));
    assert_eq!(
        names,
        ["other", "m", "each", "n", "given", "T", "main", "f"]
    );
    // The body's own `n` hides the parameter's.
    let names = names_at(&of.program, of.file, of.at("each(1)", 0));
    let n = names.iter().find(|x| of.program.text(x.name) == "n");
    let Some(Means::Local(n)) = n.map(|x| x.means) else {
        panic!("{n:?}");
    };
    assert_eq!(of.program.locals[n].kind, LocalKind::Binding);
    let around = frames_at(&of.program, of.file, of.at("other", 1));
    assert_eq!(around.len(), 4, "the arm, the body, the parameters, `T`");
}

#[test]
fn a_file_with_errors_is_asked_like_any_other() {
    let of = check_with(
        &[],
        "\
fn half(first: Int) -> Int
    second = first + 1
    second.
end

fn main()
    dbg half(2)
end
",
    );
    assert!(!of.sources[of.file].errors.is_empty());
    let names = of.own(of.at("second.", 0).right(7));
    assert_eq!(names, ["second", "first", "half", "main"]);
    assert_eq!(of.uses(of.at("half", 0)), ["7:9"]);
}

#[test]
fn a_use_is_found_in_every_file() {
    let shapes = "pub struct Circle\n    size: Int\nend\n";
    let text = "\
import
    shapes.{self, Circle}
end

fn grown(circle: Circle) -> shapes.Circle
    {..circle, size: circle.size + 1}
end
";
    let of = check_with(&[("shapes", shapes)], text);
    of.is_right();
    let circle = of.means(of.at("Circle)", 0));
    assert_eq!(of.uses(of.at("Circle)", 0)), ["2:19", "5:18", "5:36"]);
    let home = definition(&of.program, circle).expect("it is declared");
    assert_eq!(&*of.sources[home.0].module, "shapes");
}

#[test]
fn the_nodes_around_a_place_are_its_declarations_to_its_own() {
    let of = check_with(&[], POINTS);
    let source = &of.sources[of.file];
    let around = |pos| {
        let nodes = nodes_at(source, pos).into_iter();
        nodes.map(|x| x.shape.name()).collect::<Vec<_>>()
    };
    let at = around(of.at("point.x", 0));
    assert_eq!(at.first(), Some(&"FuncDef"));
    assert_eq!(at[at.len() - 3..], ["Binary", "FieldAccess", "Ident"]);
    let at = around(of.at("Point, by", 0));
    assert_eq!(at, ["FuncDef", "SimpleType"]);
    assert!(around(Pos::new(5, 1)).is_empty(), "between declarations");
}

#[test]
fn a_call_is_found_wherever_a_pipe_has_it() {
    let of = check_with(
        &[],
        "\
fn half(n: Int) -> Option<Int>
    Some(n)
end

fn applied(n: Int, f: (Int) -> Option<Int>) -> Option<Int>
    f(n)
end

fn twice(n: Int) -> Option<Int>
    n
    |> case half()
        Some(x) -> applied(x, half)
        None    -> half(1)
    end
end
",
    );
    of.is_right();
    let is_callee = |nth| is_callee(&of.sources, of.file, of.at("half", nth));
    assert_eq!([1, 2, 3].map(is_callee), [true, false, true]);
}

#[test]
fn a_test_above_a_function_is_part_of_it() {
    let of = check_with(
        &[],
        "\
struct Point
    x: Int

    //! p = Point{x: 1}
    //! assert Point.double(p) == 2
    //
    fn double(p: Point) -> Int
        p.x * 2
    end
end
",
    );
    of.is_right();
    let nodes = nodes_at(&of.sources[of.file], of.at("double(p) ==", 0)).into_iter();
    let nodes: Vec<&str> = nodes.map(|x| x.shape.name()).collect();
    assert!(
        nodes.starts_with(&["StructDef", "FuncDef", "AttachedTest"]),
        "{nodes:?}"
    );
    let names = of.own(of.at("double(p) ==", 0));
    assert_eq!(names, ["p", "main", "Point"]);
}

#[test]
fn a_type_is_written_with_the_names_of_the_file() {
    let shapes = "pub struct Circle\n    size: Int\nend\n\nstruct Own<T>\n    of: T\nend\n";
    let text = "\
import shapes

fn main()
    many = [shapes.Circle{size: 1}]
    each = fn a: Int, b: Option<Int> -> (a, fn -> b)
    _ = (many, each)
end

fn same<T>(given: T) -> T
    given
end
";
    let of = check_with(&[("shapes", shapes)], text);
    of.is_right();
    let written = |name: &str| {
        let Means::Local(id) = of.means(of.at(name, 0)) else {
            panic!("{name} is a local");
        };
        let ty = of.program.locals[id].ty.expect("its type is known");
        spell_type(&of.program, &of.sources, of.file, ty)
    };
    assert_eq!(written("many").as_deref(), Some("List<shapes.Circle>"));
    let each = "(Int, Option<Int>) -> (Int, () -> Option<Int>)";
    assert_eq!(written("each").as_deref(), Some(each));
    assert_eq!(written("given"), None, "`T` is a parameter of `same` alone");
}

#[test]
fn an_interface_has_the_impls_of_every_form() {
    let text = "\
interface Named
    fn name(value: self) -> String
end

struct Cat
    age: Int
end

struct Dog
    age: Int
end

impl Named for Cat
    fn name(_cat: Cat) -> String
        \"cat\"
    end
end

impl Named for Dog
    fn name(_dog: Dog) -> String
        \"dog\"
    end
end
";
    let of = check_with(&[], text);
    let Means::Decl(named) = of.means(of.at("Named", 0)) else {
        panic!("an interface");
    };
    let impls = impls_of(&of.program, named).into_iter();
    let receivers = impls.filter_map(|x| of.program.impls[x].receiver);
    let names: Vec<&str> = receivers
        .map(|x| of.program.text(of.program.decls[x].name))
        .collect();
    assert_eq!(names, ["Cat", "Dog"]);
}

#[test]
fn an_operator_is_found_wherever_its_value_is() {
    let text = "\
fn cheer(loud: Bool, base: String) -> String
    if loud then base + \"!\" else base
end

group \"a setup before a test\"
    setup {n: 1}

    test \"reads it\", {n:}
        assert n == 1 * 2
    end
end
";
    let of = check_with(&[], text);
    of.is_right();
    let last = |text: &str| {
        let nodes = nodes_at(&of.sources[of.file], of.at(text, 0));
        let last = nodes.last().expect("a node");
        assert_eq!(last.head.pos, of.at(text, 0), "{text}");
        last.shape.name()
    };
    for operator in ["+ \"!\"", "== 1", "* 2"] {
        assert_eq!(last(operator), "Binary");
    }
}

#[test]
fn a_type_with_a_dot_in_its_name_is_one_name() {
    let text = "\
enum Signal.Level
    Low
end

fn low(of: Signal.Level) -> Signal.Level
    case of
        .Low -> Signal.Level.Low
    end
end
";
    let of = check_with(&[], text);
    of.is_right();
    let decl = of.means(of.at("Signal.Level", 0));
    assert!(matches!(decl, Means::Decl(_)), "{decl:?}");
    for nth in 0..4 {
        let whole = of.at("Signal.Level", nth);
        for pos in [whole, whole.right(7)] {
            let named = meaning_at(&of.program, &of.sources, of.file, pos);
            let named = named.expect("a name");
            assert_eq!(named.means, decl, "{pos:?}");
            let at = (of.file, named.pos);
            let whole = (whole, "Signal.Level".len());
            assert_eq!(written(&of.program, &of.sources, at, decl), whole);
        }
    }
}
