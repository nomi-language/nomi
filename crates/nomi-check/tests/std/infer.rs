//! What unification answers, over types a program writes.

use nomi_check::arena::TypeId;
use nomi_check::infer::{Infer, Mode};
use nomi_check::program::{Meaning, Program};
use nomi_check::types::TypeKind;

use crate::std_sources;

/// A program's types: those of the parameters of its function `f`, whose type
/// parameters are variables.
struct Case {
    program: Program,
    infer: Infer,
    types: Vec<TypeId>,
}

const DECLARATIONS: &str = "
import std::json.{Json, ToJson}

subtype Port PositiveInt
    when fn n -> n < 65536
end

subtype Small PositiveInt
    when fn n -> n < 10
end

type UserId Int end

struct Circle
    radius: Int
end

enum Shape
    embeds Circle
    Square(Int)
end

struct Box<T>
    held: T
end

struct Sink<T>
    take: (T) -> Unit
end

struct Cell<T>
    get: () -> T
    set: (T) -> Unit
end
";

fn case(signature: &str) -> Case {
    let mut sources = std_sources();
    let text = format!("{DECLARATIONS}\nfn f{signature}\n    todo\nend\n");
    let file = sources.add("", "main", &text);
    let file = file.unwrap_or_else(|_| panic!("{signature} does not parse"));
    let mut program = nomi_check::check(&sources);
    let errors = program.diagnostics.iter();
    let errors = errors.filter(|x| x.problem.code() != "unused-import");
    let errors: Vec<String> = errors.map(|x| x.problem.message(&program)).collect();
    assert_eq!(errors, Vec::<String>::new(), "{signature}");
    let name = program.names.intern("f");
    let scope = program.files[file].scope;
    let decl = program.lookup_decl(scope, name).expect("f");
    let Meaning::Function(function) = program.meaning(decl).clone() else {
        panic!("f is no function");
    };
    let mut infer = Infer::default();
    let ty = infer.instantiate(&mut program, function.ty, &function.params);
    let types = program
        .types
        .as_func(ty)
        .expect("a function")
        .params
        .to_vec();
    Case {
        program,
        infer,
        types,
    }
}

impl Case {
    fn unify(&mut self, mode: Mode, want: usize, have: usize) -> Result<(), String> {
        let (want, have) = (self.types[want], self.types[have]);
        let result = self.infer.unify(&mut self.program, mode, want, have);
        result.map_err(|x| x.message(&self.program))
    }

    fn shown(&mut self, i: usize) -> String {
        let ty = self.infer.resolved(&mut self.program, self.types[i]);
        self.program.display(ty)
    }
}

/// `want` and `have` as types a value of the second is given for the first.
#[track_caller]
fn assigns(want: &str, have: &str) {
    let mut case = case(&format!("(_a: {want}, _b: {have})"));
    assert_eq!(case.unify(Mode::Assign, 0, 1), Ok(()), "{want} <- {have}");
}

#[track_caller]
fn refuses(want: &str, have: &str, message: &str) {
    let mut case = case(&format!("(_a: {want}, _b: {have})"));
    let got = case.unify(Mode::Assign, 0, 1);
    assert_eq!(got, Err(message.to_string()), "{want} <- {have}");
}

#[test]
fn a_value_goes_where_a_wider_type_is_asked_for() {
    assigns("Int", "Port");
    refuses("Port", "Int", "cannot unify Port with Int");
    assigns("Shape", "Circle");
    refuses("Circle", "Shape", "cannot unify Circle with Shape");
    refuses("Int", "UserId", "cannot unify Int with UserId");
    assigns("Display", "Int");
    assigns("Iter<Int>", "List<Int>");
    refuses(
        "Comparable",
        "Circle",
        "Circle does not implement Comparable",
    );
}

#[test]
fn a_type_argument_varies_as_the_declaration_uses_it() {
    // A box gives its value out, a sink takes one in, and a cell does both.
    assigns("Box<Int>", "Box<Port>");
    refuses("Box<Port>", "Box<Int>", "cannot unify Port with Int");
    assigns("Sink<Port>", "Sink<Int>");
    refuses("Sink<Int>", "Sink<Port>", "cannot unify Port with Int");
    refuses("Cell<Int>", "Cell<Port>", "cannot unify Int with Port");
    refuses("Cell<Port>", "Cell<Int>", "cannot unify Port with Int");
}

#[test]
fn a_function_takes_more_and_gives_less() {
    assigns("(Port) -> Int", "(Int) -> Port");
    refuses(
        "(Int) -> Int",
        "(Port) -> Int",
        "cannot unify Port with Int",
    );
}

#[test]
fn an_argument_solves_a_type_parameter() {
    let mut case = case("<T>(_a: List<T>, _b: List<String>, _c: T)");
    assert_eq!(case.unify(Mode::Assign, 0, 1), Ok(()));
    assert_eq!(case.shown(2), "String");
}

#[test]
fn a_later_argument_widens_a_type_parameter() {
    let mut shapes = case("<T>(_a: T, _b: Circle, _c: Shape)");
    assert_eq!(shapes.unify(Mode::Assign, 0, 1), Ok(()));
    assert_eq!(shapes.shown(0), "Circle");
    assert_eq!(shapes.unify(Mode::Assign, 0, 2), Ok(()));
    assert_eq!(shapes.shown(0), "Shape");

    let mut ports = case("<T>(_a: T, _b: Port, _c: Small)");
    assert_eq!(ports.unify(Mode::Assign, 0, 1), Ok(()));
    assert_eq!(ports.unify(Mode::Assign, 0, 2), Ok(()));
    assert_eq!(ports.shown(0), "PositiveInt");
}

#[test]
fn an_impl_says_the_arguments_of_its_interface() {
    let mut case = case("<E>(_a: Iter<E>, _b: Map<String, Int>, _c: E)");
    assert_eq!(case.unify(Mode::Assign, 0, 1), Ok(()));
    assert_eq!(case.shown(2), "(String, Int)");
}

#[test]
fn a_bounded_impl_answers_when_its_parameters_do() {
    let mut json = case("(_a: ToJson, _b: List<Int>, _c: List<() -> Int>)");
    assert_eq!(json.unify(Mode::Assign, 0, 1), Ok(()));
    let error = "List<() -> Int> does not implement ToJson".to_string();
    assert_eq!(json.unify(Mode::Assign, 0, 2), Err(error));
}

#[test]
fn a_rollback_undoes_each_solution_since() {
    let mut case = case("<T, U>(_a: (T, U), _b: (Int, String), _c: T, _d: Int, _e: U)");
    assert_eq!(case.unify(Mode::Same, 2, 3), Ok(()));
    let before = case.infer.snapshot();
    assert_eq!(case.unify(Mode::Same, 0, 1), Ok(()));
    assert_eq!(case.shown(4), "String");
    case.infer.rollback(before);
    assert_eq!(case.shown(2), "Int");
    let open = case.infer.resolved(&mut case.program, case.types[4]);
    assert!(case.program.types.has_vars(open));
}

#[test]
fn a_hole_is_one_type_and_never_holds_itself() {
    let mut case = case("(_a: Int, _b: String)");
    let hole = case.infer.hole(&mut case.program);
    let Case {
        program,
        infer,
        types,
    } = &mut case;
    let pair = program.types.tuple(&[hole, types[0]]);
    let itself = infer.unify(program, Mode::Same, hole, pair);
    assert!(itself.is_err());
    assert_eq!(infer.unify(program, Mode::Same, hole, types[0]), Ok(()));
    assert!(infer.unify(program, Mode::Assign, hole, types[1]).is_err());
    let solved = infer.resolved(program, pair);
    assert!(matches!(program.types.kind(solved), TypeKind::Tuple(_)));
    assert_eq!(program.display(solved), "(Int, Int)");
}
