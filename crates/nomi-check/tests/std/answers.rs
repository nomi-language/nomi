//! What answers a use of an interface for an instance of a generic body, and
//! what else a builder asks of the tables.

use nomi_check::arena::{DeclId, TypeId};
use nomi_check::known::Item;
use nomi_check::program::{DeclKind, ImplOrigin, Meaning, Program};
use nomi_check::reach::Runs;

use crate::std_sources;

const DECLARATIONS: &str = "
import std::json.FromJson
import std::parse.ParseFields

struct Box<T>
    held: T
end

interface Turns<T>
    fn turn(x: self) -> T
    fn twice(x: self) -> (T, T)
        (Turns.turn(x), Turns.turn(x))
    end
end

impl Turns<Int> for Box<Bool>
    fn turn(_x: Box<Bool>) -> Int
        1
    end
end

impl Turns<String> for Box<Bool>
    fn turn(_x: Box<Bool>) -> String
        \"1\"
    end
end

impl Display for Box<T> where T: Display
    fn to_string(x: Box<T>) -> String
        \"${x.held}\"
    end
end

struct Pair
    a: Int
end

derive Comparable for Pair

fn load<T, U>(_t: T, _u: U) -> Unit where T: FromJson
    Unit
end

fn fields<T>(_t: T) -> Unit where T: ParseFields
    Unit
end

type Even<T> List<T>
    when fn xs -> Int.remainder(List.length(xs), 2) == 0
end

subtype Small Int
    when fn n -> n < 10
end

subtype Digit Small
    when fn n -> n >= 0
end

struct Span
    from: Int
    to: Int
    when fn x -> x.from <= x.to
end

fn ruled(a: Even<String>, b: Digit, c: Span, d: Int) -> Unit
    _ = (a, b, c, d)
    Unit
end

impl Turns<List<Digit>> for Box<String>
    fn turn(_x: Box<String>) -> List<Digit>
        []
    end
end

impl Turns<List<Small>> for Box<Float>
    fn turn(_x: Box<Float>) -> List<Small>
        []
    end
end

impl Turns<Vector<Digit>> for Box<Float>
    fn turn(_x: Box<Float>) -> Vector<Digit>
        []
    end
end

fn types(
    a: Box<Bool>,
    b: Box<Int>,
    c: Pair,
    d: (Int, Int),
    e: Display,
    f: Box<Pair>,
    g: Int,
    h: String,
    i: Box<String>,
    j: Box<Float>,
    k: List<Int>,
    l: List<Small>,
    m: Vector<Int>,
) -> Unit
    _ = (a, b, c, d, e, f, g, h, i, j, k, l, m)
    Unit
end
";

/// A second impl for `Box<Float>`, which differs from the first in the subtype.
const SECOND: &str = "
impl Turns<List<Digit>> for Box<Float>
    fn turn(_x: Box<Float>) -> List<Digit>
        []
    end
end
";

struct Case {
    program: Program,
    /// What the parameters of `types` are, in order.
    types: Vec<TypeId>,
}

impl Case {
    fn new() -> Case {
        let (case, errors) = Case::of(DECLARATIONS);
        assert_eq!(errors, [""; 0]);
        case
    }

    fn of(text: &str) -> (Case, Vec<String>) {
        let mut sources = std_sources();
        let file = sources.add("", "main", text);
        let file = file.unwrap_or_else(|_| panic!("the declarations do not parse"));
        let program = nomi_check::check(&sources);
        let errors = program.diagnostics.iter().filter(|x| x.file == file);
        let errors: Vec<String> = errors.map(|x| x.problem.message(&program)).collect();
        let mut case = Case {
            program,
            types: Vec::new(),
        };
        case.types = case.params("types");
        (case, errors)
    }

    /// The types of the parameters of the function `name`.
    fn params(&self, name: &str) -> Vec<TypeId> {
        let Meaning::Function(of) = self.program.meaning(self.find(name)) else {
            panic!("`{name}` is no function");
        };
        let of = self.program.types.as_func(of.ty).expect("its type");
        of.params.to_vec()
    }

    /// The one declaration of the program's own with this name.
    fn find(&self, name: &str) -> DeclId {
        let program = &self.program;
        let mut own = program.decls.ids().filter(|&x| {
            let of = &program.decls[x];
            &*program.files[of.file].module == "main" && program.text(of.name) == name
        });
        own.next().unwrap_or_else(|| panic!("no `{name}`"))
    }

    fn member(&self, interface: DeclId, name: &str) -> DeclId {
        let program = &self.program;
        let mut all = program.decls.ids().filter(|&x| {
            let of = &program.decls[x];
            of.parent == Some(interface) && program.text(of.name) == name
        });
        all.next().unwrap_or_else(|| panic!("no `{name}`"))
    }

    /// What runs, as the function's interface or impl, its name and what the
    /// type parameters around it are.
    fn answer(&mut self, member: DeclId, args: &[TypeId], ty: TypeId) -> String {
        let answer = self.program.answer(member, args, ty);
        let program = &self.program;
        let (decl, instance) = match answer {
            Some(Runs::Function { decl, instance, .. }) => (decl, instance),
            other => return format!("{other:?}"),
        };
        let kind = match program.decls[decl].kind {
            DeclKind::Member => "default",
            _ => "own",
        };
        let instance = instance.iter().map(|&(param, ty)| {
            let name = program.text(program.types.params[param].name);
            format!(" {name}={}", program.display(ty))
        });
        kind.to_string() + &instance.collect::<String>()
    }
}

#[test]
fn an_instance_reaches_the_function_that_runs() {
    let mut case = Case::new();
    let known = |case: &Case, item, name| {
        let interface = case.program.known.get(item).expect("a known interface");
        case.member(interface, name)
    };
    let shows = known(&case, Item::Display, "to_string");
    let compares = known(&case, Item::Comparable, "compare");
    let equal = known(&case, Item::Equatable, "equal?");
    let turns = case.find("Turns");
    let (turn, twice) = (case.member(turns, "turn"), case.member(turns, "twice"));
    let [bools, ints, pair, tuple, held, of_pair, int, string, texts, floats, list, smalls, vector] =
        case.types[..]
    else {
        panic!("`types` takes others");
    };
    for (member, args, ty, want) in [
        (shows, &[][..], ints, "own T=Int"),
        (shows, &[], bools, "own T=Bool"),
        (shows, &[], held, "Some(Held)"),
        (shows, &[], tuple, "Some(Structure)"),
        (shows, &[], pair, "None"),
        (compares, &[], pair, "own"),
        (equal, &[], of_pair, "Some(Structure)"),
        (turn, &[int], bools, "own"),
        (twice, &[string], bools, "default self=Box<Bool> T=String"),
        (turn, &[int], ints, "None"),
        // The two impls differ in what is left out.
        (turn, &[], bools, "None"),
        // The argument is the base of what the impl has.
        (turn, &[list], texts, "own"),
        (
            twice,
            &[list],
            texts,
            "default self=Box<String> T=List<Digit>",
        ),
        (turn, &[int], texts, "None"),
        (turn, &[vector], floats, "own"),
        (turn, &[list], floats, "own"),
        (turn, &[smalls], floats, "own"),
    ] {
        let name = case.program.text(case.program.decls[member].name);
        let what = format!("{name} of {}", case.program.display(ty));
        assert_eq!(case.answer(member, args, ty), want, "{what}");
    }
}

#[test]
fn two_impls_that_differ_in_a_subtype_leave_no_answer_for_its_base() {
    let (mut case, errors) = Case::of(&(DECLARATIONS.to_string() + SECOND));
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(
        errors[0].starts_with("duplicate impl: `Turns<"),
        "{errors:?}"
    );
    let turn = case.member(case.find("Turns"), "turn");
    let (floats, list, smalls) = (case.types[9], case.types[10], case.types[11]);
    assert_eq!(case.answer(turn, &[smalls], floats), "own");
    assert_eq!(case.answer(turn, &[list], floats), "None");
}

#[test]
fn a_function_says_which_types_it_reads() {
    let case = Case::new();
    for (name, want) in [("load", &["T"][..]), ("fields", &["T"]), ("types", &[])] {
        let reads = case.program.reads(case.find(name)).into_iter();
        let reads = reads.map(|x| case.program.text(case.program.types.params[x].name));
        assert_eq!(reads.collect::<Vec<_>>(), want, "{name}");
    }
}

#[test]
fn the_arguments_of_an_interface_name_its_impls() {
    let case = Case::new();
    let program = &case.program;
    let mut found = Vec::new();
    for id in program.impls.ids() {
        let of = &program.impls[id];
        if &*program.files[of.file].module != "main" {
            continue;
        }
        if let Some(interface) = of.interface {
            let name = program.text(program.decls[interface].name);
            found.push((name, program.is_apart(id)));
        }
    }
    found.sort_unstable();
    found.dedup();
    assert_eq!(
        found,
        [
            ("Comparable", false),
            ("Display", false),
            ("OptionFrom", true),
            ("Turns", true)
        ]
    );
}

#[test]
fn every_impl_that_no_text_writes_says_what_it_does() {
    let case = Case::new();
    let program = &case.program;
    let mut made = 0;
    for id in program.impls.ids() {
        let of = &program.impls[id];
        let written = matches!(of.origin, ImplOrigin::Block | ImplOrigin::TypeBody);
        let has = program.made.contains_key(&id);
        assert_eq!(has, !written, "{:?} at {:?}", of.origin, of.pos);
        made += usize::from(has);
    }
    assert!(made > 100, "{made} impls that no text writes");
}

#[test]
fn a_rule_reads_what_its_type_is_made_of() {
    let mut case = Case::new();
    let mut found = Vec::new();
    for ty in case.params("ruled") {
        let over = case.program.made_of(ty);
        found.push(over.map_or("-".to_string(), |x| case.program.display(x)));
    }
    assert_eq!(found, ["List<String>", "Int", "{from: Int, to: Int}", "-"]);
}

/// A slot that is an attribute's whole value writes the attribute, so the
/// literal's own text ends before it and the space there.
#[test]
fn a_slot_that_writes_its_attribute_says_which() {
    let text = "import std::html.Html\n\n\
        fn box(on: Bool, tip: Option<String>) -> Html\n    \
        Html\"<input id='${1}' checked=${on}  Title = ${tip}>\"\nend\n";
    let mut sources = std_sources();
    let file = sources.add("", "main", text);
    let file = file.unwrap_or_else(|_| panic!("the program does not parse"));
    let program = nomi_check::check(&sources);
    let own = program.diagnostics.iter().filter(|x| x.file == file);
    let errors: Vec<String> = own.map(|x| x.problem.message(&program)).collect();
    assert_eq!(errors, [""; 0]);
    let slots = program.elaboration.slots.iter();
    let slots = slots.filter(|x| x.0 .0 == file);
    let slots = slots.filter_map(|x| x.1.attribute.as_ref());
    let mut found: Vec<_> = slots.map(|x| (&*x.name, x.starts)).collect();
    found.sort_unstable();
    assert_eq!(found, [("Title", 0), ("checked", "'".len())]);
}
