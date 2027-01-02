//! What a name before a bracket or a brace may be, and what an error says of
//! one that may not.

use crate::errors::{errors_beside, helped_beside};

const SHAPES: &str = "pub typealias Path Vector<Int>\n";

/// Aliases of each collection of std, with a statement that uses one.
fn aliased(statement: &str) -> String {
    format!(
        "import shapes\nimport shapes.{{Path as Steps}}\nimport std::vectors.{{Vector as Row}}\n\n\
         typealias Path Vector<Int>\ntypealias Way Path\ntypealias Tags Set<String>\n\
         typealias Ints List<Int>\ntypealias Ages Map<String, Int>\n\n\
         fn run(path: Path, names: Vector<String>, ints: List<Int>)\n    {statement}\nend\n"
    )
}

/// The errors of `statement` in [`aliased`], without the unused imports.
fn of_aliased(statement: &str) -> Vec<String> {
    let all = errors_beside(&[("shapes", SHAPES)], &aliased(statement));
    let of_statement = all.into_iter().filter(|x| x.starts_with("12:"));
    of_statement.collect()
}

#[test]
fn an_alias_of_a_vector_or_a_set_heads_its_literal() {
    for statement in [
        "dbg Path[1, 2] == Vector[1, 2]",
        "dbg Path[] == path",
        "dbg Path[..path, 3]",
        "dbg Way[1] == path",
        "dbg shapes.Path[1] == path",
        "dbg Steps[1] == path",
        "dbg Row[\"a\"] == names",
        "dbg Tags[\"a\"] == Set[\"a\"]",
        "dbg path is Path[1, ..]",
        "dbg path is shapes.Path[1, ..]",
    ] {
        assert_eq!(of_aliased(statement), [""; 0], "{statement}");
    }
}

#[test]
fn an_alias_says_what_its_literal_holds() {
    let cases = [
        (
            "dbg Path[\"a\"]",
            "12:14 vector element type mismatch: expected Int, got String",
        ),
        (
            "dbg Path[] == names",
            "12:16 equality type mismatch: Vector<Int> vs Vector<String>",
        ),
        (
            "dbg names is Path[_, ..]",
            "12:18 pattern names Path, but the value is a Vector<String>",
        ),
        (
            "dbg ints is Path[_, ..]",
            "12:17 pattern names Path, but the value is a List<Int>",
        ),
        (
            "dbg Tags[\"a\", \"a\"]",
            "12:19 element `\"a\"` is given twice in this set literal; a set holds it once",
        ),
    ];
    for (statement, want) in cases {
        assert_eq!(of_aliased(statement), [want], "{statement}");
    }
}

#[test]
fn an_alias_of_a_list_or_a_map_heads_no_literal() {
    let list = "12:9 a list literal has no name in front";
    let map = "12:9 a map literal has no name in front";
    for (statement, want) in [
        ("dbg Ints[1, 2]", list),
        ("dbg Ints[]", list),
        ("dbg Ages{\"a\" => 1}", map),
        ("dbg Ages{}", map),
        ("dbg Ages[]", map),
        ("dbg Ages[\"a\"]", map),
    ] {
        assert_eq!(of_aliased(statement), [want], "{statement}");
    }
}

const IDS: &str = "pub opaque type Ids List<Int> end\n\npub opaque struct Point\n    x: Int\nend\n";

/// The errors, each with its helps, of `statement` among types of every form.
fn of_formed(statement: &str) -> Vec<String> {
    let text = format!(
        "import ids\nimport std::concurrency.ConcurrentScope\n\n\
         typealias Row<T> List<T>\ntypealias Spot {{x: Int}}\ntypealias Pair (Int, Int)\n\n\
         struct Point\n    x: Int\nend\n\n\
         enum Shape\n    Dot\n    Circle(Int)\n    Items(List<Int>)\n    Box{{w: Int}}\nend\n\n\
         type Keys List<Int> end\n\ntype Kvs Map<String, Int> end\n\n\
         type Outer Keys end\n\nsubtype Port Int\n    when fn n -> n > 0\nend\n\n\
         fn run<T>(value: T, items: List<Int>, pair: Pair, other: ids.Ids)\n    {statement}\nend\n"
    );
    let all = helped_beside(&[("ids", IDS)], &text);
    let of_statement = all.into_iter().filter(|x| x.starts_with("30:"));
    of_statement.collect()
}

#[test]
fn a_name_before_a_literal_of_another_form_says_what_it_takes() {
    let cases = [
        (
            "dbg Row[1]",
            "30:9 `Row` takes 1 type argument, and a name before a bracket or a brace takes \
             none; `Row<T>` is a typealias for List<T>: write `[...]`",
        ),
        (
            "dbg Row{\"a\" => 1}",
            "30:9 `Row` takes 1 type argument, and a name before a bracket or a brace takes \
             none; `Row<T>` is a typealias for List<T>: write `[...]`",
        ),
        (
            "dbg items is Row[_, ..]",
            "30:18 `Row` takes 1 type argument, and a name before a bracket or a brace takes \
             none; `Row<T>` is a typealias for List<T>: write `[...]`",
        ),
        (
            "dbg Spot{x: 1}",
            "30:9 `Spot` is a typealias for {x: Int}, which is written with no name in front; \
             write `{field: value}`",
        ),
        (
            "dbg Spot[1]",
            "30:9 `Spot` is a typealias for {x: Int}, which is written with no name in front; \
             write `{field: value}`",
        ),
        (
            "dbg Pair[1, 2]",
            "30:9 `Pair` is a typealias for (Int, Int), which is written with no name in front; \
             write `(...)`",
        ),
        (
            "dbg pair is Pair(_, _)",
            "30:17 `Pair` is a typealias for (Int, Int), which is written with no name in \
             front; write `(...)`",
        ),
        (
            "dbg T[1]",
            "30:9 `T` is a type parameter, which stands for a type that the caller picks, so \
             nothing is written as one",
        ),
        (
            "dbg T{x: 1}",
            "30:9 `T` is a type parameter, which stands for a type that the caller picks, so \
             nothing is written as one",
        ),
        (
            "dbg Vector{\"a\"}",
            "30:9 a vector is written in brackets, not in braces; write `Vector[\"a\"]`",
        ),
        (
            "dbg Vector{\"a\" => 1}",
            "30:9 a vector is written in brackets, not in braces; write `Vector[...]`, or \
             `{\"a\" => 1}` for a map",
        ),
        (
            "dbg Set{x: 1}",
            "30:9 a set is written in brackets, not in braces; write `Set[...]`",
        ),
        (
            "dbg Map{x: 1}",
            "30:9 a map literal has no name in front; write `{key => value}`",
        ),
        (
            "dbg Keys{\"a\" => 1}",
            "30:9 Keys wraps List<Int>, which is no map; `Keys{key => value}` requires a type \
             over one; build one with `Keys[...]`",
        ),
        (
            "dbg Keys{x: 1}",
            "30:9 `Keys` is a distinct type, not a struct, so a struct literal cannot build it; \
             build one with `Keys[...]`",
        ),
        (
            "dbg Kvs[\"a\"]",
            "30:9 Kvs wraps Map<String, Int>, which is no list, vector or set; `Kvs[...]` \
             requires a type over one; build one with `Kvs{key => value}`",
        ),
        (
            "dbg Outer[1]",
            "30:9 Outer wraps Keys, which is no list, vector or set; `Outer[...]` requires a \
             type over one; build one with `Outer(...)`",
        ),
        (
            "dbg Port[1]",
            "30:9 Port is a subtype of Int, which is no list, vector or set; `Port[...]` \
             requires a subtype of one; its literal is an Int's: write `Port(...)` on one, or \
             check a value with `Port.option_from(...)`",
        ),
        (
            "dbg Point[1]",
            "30:9 Point is not a type over a list, vector or set; `Point[...]` requires `type \
             Point List<T>`, `Vector<T>` or `Set<T>`; build one with `Point{field: value}`",
        ),
        (
            "dbg Shape[1]",
            "30:9 Shape is not a type over a list, vector or set; `Shape[...]` requires `type \
             Shape List<T>`, `Vector<T>` or `Set<T>`; build one of its variants, as \
             `Shape.Variant{...}` or `Shape.Variant(...)`",
        ),
        (
            "dbg Shape.Dot[1]",
            "30:9 variant Shape.Dot carries no data; write Shape.Dot without brackets",
        ),
        (
            "dbg Shape.Circle[1]",
            "30:9 variant Shape.Circle holds Int, which is no list, vector or set; \
             `Shape.Circle[...]` requires a variant that holds one; write `Shape.Circle(...)`",
        ),
        (
            "dbg Shape.Box[1]",
            "30:9 variant Shape.Box holds {w: Int}, which is no list, vector or set; \
             `Shape.Box[...]` requires a variant that holds one; write `Shape.Box{field: \
             value}`",
        ),
        (
            "dbg Shape.Items{\"a\" => 1}",
            "30:9 variant Shape.Items holds List<Int>, which is no map; `Shape.Items{key => \
             value}` requires a variant that holds one; write `Shape.Items[...]`",
        ),
        (
            "dbg Shape.Item[1]",
            "30:9 no variant 'Item' on enum Shape; did you mean 'Items'?",
        ),
        (
            "dbg Shape.Item{x: 1}",
            "30:9 no variant 'Item' on enum Shape; did you mean 'Items'?",
        ),
        (
            "dbg Some[1]",
            "30:9 nothing here says that the variant Some holds a list, vector or set, which \
             `Some[...]` requires; write `Some(...)`",
        ),
        (
            "dbg items is Keys[_, ..]",
            "30:18 pattern names Keys, but the value is a List<Int>",
        ),
        (
            "dbg ids.Ids[1]",
            "30:9 constructor of opaque type 'Ids' is private to `ids.nomi` — use an exported \
             constructor function",
        ),
        (
            "dbg ids.Point{x: 1}",
            "30:13 constructor of opaque type 'Point' is private to `ids.nomi` — use an \
             exported constructor function",
        ),
        (
            "dbg ConcurrentScope{}",
            "30:9 `ConcurrentScope` is a built-in type, not a struct, so a struct literal \
             cannot build it; `ConcurrentScope` has no fields to fill in; its values come from \
             its own functions or literals",
        ),
    ];
    for (statement, want) in cases {
        assert_eq!(of_formed(statement), [want], "{statement}");
    }
}
