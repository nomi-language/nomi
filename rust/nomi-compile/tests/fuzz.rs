//! A program that the checker takes is one that the compiler lowers. For each
//! input, which is checked and lowered as `nomi check` does it:
//!
//! * nothing panics;
//! * a program that is refused has an error with a place, or one of its project;
//! * no function of a program that is taken is left out. If one is, there is a
//!   place and a reason;
//! * each expression that has a value has a type, with no part of it left to be
//!   found. The builder reads those types.
//!
//! The inputs are the repository's programs and the generator's, as they are
//! and with mistakes.
//!
//! ```text
//! NOMI_FUZZ=5000 cargo test --release --manifest-path rust/Cargo.toml \
//!     -p nomi-compile --test fuzz -- --nocapture
//! ```

use std::path::Path;

use nomi_check::arena::{FileId, TypeId};
use nomi_check::program::Program;
use nomi_check::types::TypeKind;
use nomi_compile::command::program::{checked, read, Checked, For, Unmade};
use nomi_syntax::ast::{Binary, NamedArg, Unary};
use nomi_syntax::shape::{cast, Field, Shape, View};
use nomi_syntax::token::Pos;

// The targets of several crates share it, and no one uses all of it.
#[allow(dead_code)]
#[path = "../../nomi-syntax/tests/fuzz/mod.rs"]
mod fuzz;

use fuzz::mutate::mutated;
use fuzz::programs::program;
use fuzz::seeds::ALL;
use fuzz::{generate, replay, Files, Held};

const TARGET: &str = "FuzzFrontEndAcceptsSoItLowers";

/// Where each field holds nothing but values, by the node or the record that it
/// is of. Other fields hold a pattern, a name or a stage of a pipe in the form
/// of an expression, or a block.
const VALUES: &[(&str, &[&str])] = &[
    ("Assertion", &["expr"]),
    ("Binary", &["left", "right"]),
    ("Binding", &["value"]),
    ("Break", &["value"]),
    ("Call", &["args"]),
    ("Is", &["value"]),
    ("ListLit", &["items"]),
    ("MapEntry", &["key", "value"]),
    ("PatternBinding", &["value"]),
    ("PatternDestructure", &["value"]),
    ("Return", &["value"]),
    ("StringExpr", &["expr"]),
    ("StructFieldVal", &["value"]),
    ("TupleLit", &["items"]),
    ("Unary", &["right"]),
];

/// The fields that hold a pattern, and the options of a `derive`, which the
/// checker reads as they are written.
const NO_VALUES: &[&str] = &[
    "cond_pattern",
    "context_pattern",
    "destructure",
    "options",
    "pattern",
];

/// Finds the first expression that has a value and lacks a type.
struct Untyped<'a> {
    program: &'a Program,
    file: FileId,
    found: Option<(Pos, String)>,
}

impl Untyped<'_> {
    /// Looks in `view`, which is a stage of a pipe when `is_stage`: a call that
    /// lacks an argument, maybe under a `not` or a `try`, has no value.
    fn look(&mut self, view: View, is_stage: bool) {
        let shape = match view {
            View::Node(_, shape) | View::Record(shape) => shape,
            View::List(list) => return list.each(&mut |x| self.look(x, false)),
            _ => return,
        };
        let of = VALUES.iter().find(|x| x.0 == shape.name());
        let of = of.map_or(&[][..], |x| x.1);
        let is_pipe = is_pipe(shape);
        let is_prefix = is_stage && cast::<Unary>(shape).is_some();
        shape.fields(&mut |name, view| {
            if NO_VALUES.contains(&name) {
                return;
            }
            let is_stage = name == "right" && (is_pipe || is_prefix);
            if of.contains(&name) && !is_stage {
                match view {
                    View::List(list) => list.each(&mut |x| self.value(x)),
                    view => self.value(view),
                }
            }
            self.look(view, is_stage);
        });
    }

    fn value(&mut self, view: View) {
        let View::Node(mut head, mut shape) = view else {
            return;
        };
        if let Some(named) = cast::<NamedArg>(shape) {
            (head, shape) = (&named.value.head, named.value.kind.inner());
        }
        let why = match self.program.values.get(&(self.file, head.id)) {
            None => "no type",
            Some(&ty) if is_open(self.program, ty) => "a type that was not found",
            Some(_) => return,
        };
        let what = || (head.pos, format!("a {} has {why}", shape.name()));
        self.found.get_or_insert_with(what);
    }
}

fn is_pipe(shape: &dyn Shape) -> bool {
    cast::<Binary>(shape).is_some_and(|x| x.op.0 == "|>")
}

/// Whether `ty`, or a parameter or the result of the function it is, is not
/// known. That of an element may not be: nothing says it for `[]`.
fn is_open(program: &Program, ty: TypeId) -> bool {
    let is_one = |ty: &TypeId| {
        let kind = program.types.kind(*ty);
        matches!(kind, TypeKind::Var(_) | TypeKind::Unknown)
    };
    match program.types.kind(ty) {
        TypeKind::Func(x) => x.params.iter().any(is_one) || is_one(&x.ret),
        _ => is_one(&ty),
    }
}

/// The class of a program that was refused, which is right when a reader learns
/// where to look.
fn refused(why: &Unmade) -> Held {
    let is_placed = match why {
        Unmade::Errors(all) => all
            .iter()
            .any(|x| x.pos.is_known() || x.path.ends_with(".toml")),
        // A file that is not there, or a function that a host is to have.
        Unmade::Other(text) => !text.is_empty(),
        Unmade::Gap(_) => false,
    };
    match is_placed {
        true => Ok("refused"),
        false => Err(format!("it is refused with no place: {}", why.lines())),
    }
}

fn rule(dir: &Path, text: &[u8]) -> Held {
    let Some(files) = Files::of(text) else {
        return Ok("no input");
    };
    let checked = match read(&files.write(dir)).and_then(checked) {
        Ok(checked) => checked,
        Err(why) => return refused(&why),
    };
    let Checked {
        loaded, program, ..
    } = &checked;
    for &file in loaded.paths.keys() {
        let source = &loaded.sources[file];
        let mut untyped = Untyped {
            program,
            file,
            found: None,
        };
        untyped.look(source.tree.view(), false);
        if let Some((pos, what)) = untyped.found {
            let module = &source.module;
            return Err(format!("{module}:{}:{}: {what}", pos.line, pos.col));
        }
    }
    let name = |path: &Path| path.display().to_string();
    let (made, missing) = match checked.image(&name, For::Check) {
        Ok(made) => made,
        // A literal that its type does not take.
        Err(why) => return refused(&why),
    };
    if made.gaps.is_empty() {
        return Ok("lowered");
    }
    let mut all = String::from("it is taken, and these are left out:\n");
    for gap in &made.gaps {
        let (module, pos) = (&gap.module, gap.pos);
        let why = &gap.why.0;
        all += &format!("{} at {module}:{}:{}: {why}\n", gap.name, pos.line, pos.col);
    }
    if missing.iter().any(|x| !x.error.pos.is_known()) {
        all += "and one of them has no place\n";
    }
    Err(all)
}

#[test]
fn the_saved_inputs_are_lowered() {
    let tally = replay(TARGET, |dir, text: &Vec<u8>| rule(dir, text));
    assert!(tally.contains_key("lowered"), "no input is a program");
}

#[test]
fn new_inputs_are_lowered() {
    let made = |n: u64| match n % 4 {
        0 | 1 => program(n),
        2 => ALL[(n as usize * 97) % ALL.len()].clone(),
        _ => mutated(n),
    };
    generate(TARGET, made, |dir, text| rule(dir, text));
}
