//! What a problem names and what to do about it: the arguments a tool acts on
//! by a problem's code, and the hints printed under it. The hints that need
//! the place of the problem are the diagnostic's own
//! ([`Diagnostic::help`](crate::diagnostic::Diagnostic)).

use crate::arena::TypeId;
use crate::coherence::Incoherence;
use crate::conformance::{Nonconforming, Nonconformity};
use crate::coverage::Coverage;
use crate::diagnostic::{Case, Problem};
use crate::exit::{BadExit, Closed};
use crate::known::Item;
use crate::lack::Lack;
use crate::misfit::Misfit;
use crate::mispattern::Mispattern;
use crate::names::Name;
use crate::program::{LocalKind, Program, Shape};
use crate::refusal::{Over, Refusal};
use crate::rules::entry::Misstart;
use crate::rules::exits::{Above, Exits, Useless};
use crate::rules::iteration::Misplaced;
use crate::rules::returns::Idle;
use crate::rules::unused::Unused;
use crate::rules::visibility::Unseen;
use crate::types::TypeKind;

const IN_A_FUNCTION: &str = "move it into a function, such as `fn main`";

impl Problem {
    /// The name it says to write in place of the one at its start, after
    /// that one.
    pub(crate) fn renamed(&self) -> Option<(&str, String)> {
        match self {
            Problem::MissingQuestionMark { name } => Some((name, format!("{name}?"))),
            Problem::StrayFunctionMark { name, .. } | Problem::StrayQuestionMark { name, .. } => {
                Some((name, name.trim_end_matches('?').to_string()))
            }
            _ => None,
        }
    }

    /// What it names, for code that acts on one kind of problem.
    pub fn args(&self, program: &Program) -> Vec<String> {
        let text = |x: &Name| program.text(*x).to_string();
        if let Some((name, new)) = self.renamed() {
            return vec![name.to_string(), new];
        }
        match self {
            Problem::UnknownType { name } | Problem::TypeArgCount { name, .. } => {
                vec![name.to_string()]
            }
            Problem::UndefinedName { name, .. }
            | Problem::MissingField { name, .. }
            | Problem::HashOfOwnEquality { ty: name } => {
                vec![text(name)]
            }
            Problem::Mismatch {
                what: Misfit::Argument(_) | Misfit::Membership(_),
                want,
                have,
            } => {
                let (want, have) = program.display_both(*want, *have);
                vec![want, have]
            }
            Problem::NoTypeMember { owner, name } => vec![owner.to_string(), text(name)],
            Problem::NoField {
                ty,
                name,
                code: true,
            } => vec![program.display(*ty), text(name)],
            Problem::Lack(Lack::Unknowable(x)) => x.args(program),
            Problem::Lack(Lack::Bound {
                ty,
                param,
                bound,
                asked,
                ..
            }) => {
                let shown = |bound| program.display_bound(*ty, bound);
                let ((ty, asked), (_, bound)) = (shown(*asked), shown(*bound));
                vec![ty, asked, text(param), bound]
            }
            Problem::Lack(Lack::Key {
                key,
                part,
                hash: Some(_),
                ..
            }) => vec![program.display(*key), program.display(*part)],
            Problem::Unseen(x) => match &**x {
                Unseen::Name { name, home, .. } => {
                    let file = matches!(&**x, Unseen::Name { private: true, .. });
                    let tail = if file { ".nomi" } else { "" };
                    vec![text(name), format!("{home}{tail}")]
                }
                Unseen::Reexported { name, level, .. } => {
                    vec![text(name), word(*level).to_string()]
                }
                Unseen::Exposed { in_body: true, .. } => Vec::new(),
                Unseen::Exposed { name, level, .. } => {
                    vec![text(name), word(*level).to_string()]
                }
                Unseen::Member {
                    name,
                    public,
                    owner,
                    owner_level,
                    ..
                } => {
                    let own = if *public { "public" } else { "internal" };
                    let level = word(*owner_level);
                    vec![text(name), own.into(), text(owner), level.into()]
                }
            },
            Problem::Coverage(Coverage::Missing {
                place: "case",
                values,
                variants: true,
                ..
            }) => values.iter().map(|x| x.to_string()).collect(),
            Problem::Refused(Refusal::NoData { label } | Refusal::NoBraces { label, .. }) => {
                vec![label.to_string()]
            }
            Problem::Refused(Refusal::Opaque { whole, .. }) => vec![text(whole)],
            Problem::Pattern(Mispattern::LeavesOut { fields, .. }) => {
                fields.iter().map(text).collect()
            }
            Problem::Pattern(Mispattern::NeedsPayload { name, .. }) => vec![text(name)],
            Problem::Nonconforming(x) => match x.how {
                Nonconformity::Missing => vec![text(&x.function)],
                _ => Vec::new(),
            },
            Problem::NotEveryVariant { name, lacking, .. } => {
                [name].into_iter().chain(lacking).map(text).collect()
            }
            Problem::LostResult { ty, .. } => vec![program.display(*ty)],
            Problem::Incoherent(x) => match &**x {
                Incoherence::OfType { ty, .. } => vec![ty.to_string()],
                _ => Vec::new(),
            },
            Problem::Astray(x) => x.args(),
            Problem::Misdeclared(x) => x.args(),
            Problem::Mistested(x) => x.args(),
            Problem::Unworded(x) => x.args(),
            Problem::Underivable(x) => x.args(),
            _ => Vec::new(),
        }
    }

    /// What to do about it, a line each.
    pub fn hints(&self, program: &Program) -> Vec<String> {
        let text = |x: &Name| program.text(*x);
        if let Some((_, new)) = self.renamed() {
            return vec![match self {
                Problem::MissingQuestionMark { .. } => "the `?` is part of the name, written \
                                                        wherever the function is named: \
                                                        `List.empty?(items)`"
                    .into(),
                _ => format!("name it `{new}`"),
            }];
        }
        let one = match self {
            Problem::Misdeclared(x) => return x.hints(program),
            Problem::Mistested(x) => return x.hints(),
            Problem::Misshapen(x) => return x.hints(program),
            Problem::Unproven(x) => return x.hints(program),
            Problem::Unworded(x) => return x.hints(),
            Problem::Unembedded(x) => return x.hints(),
            Problem::Astray(x) => return x.hints(),
            Problem::Unshown(x) => return vec![x.hint().into()],
            Problem::Lack(x) => return x.hints(program),
            Problem::Uncallable(x) => return x.hints(program),
            Problem::Unused(x) => return of_unused(x),
            Problem::Pattern(x) => return of_pattern(program, x),
            Problem::AlreadyDefined { .. } => "pick a different name".into(),
            Problem::LoopWithoutState { .. } => {
                "to end with a value, give the loop a state, as in `Iter.loop(0, fn n -> …)` with \
                 `break n`; or write `break` alone"
                    .into()
            }
            Problem::BareReceiver {
                name,
                params,
                interface,
            } => {
                let params: Vec<&str> = params.iter().map(text).collect();
                let of = interface.as_ref();
                let of = of.map_or(String::new(), |x| format!("{x} for "));
                format!(
                    "an impl block of a generic type names its type parameters: write `impl \
                     {of}{name}<{}>`",
                    params.join(", ")
                )
            }
            Problem::UnsaidParam { name, function, .. } => {
                let (name, function) = (text(name), text(function));
                format!(
                    "use `{name}` in the signature of `{function}`, or declare the function's own \
                     type parameter (`fn {function}<{name}>(...)`)"
                )
            }
            Problem::LooseStatement {
                what: "a binding",
                name: Some(name),
            } => format!(
                "write `once {name} = ...` for a value the file computes once, or move the \
                 binding into a function"
            ),
            Problem::LooseStatement {
                what: "a destructuring binding",
                ..
            } => "bind each value with its own `once name = ...`, or move the binding into a \
                  function"
                .into(),
            Problem::LooseStatement { .. } => IN_A_FUNCTION.into(),
            Problem::ParamNeedsType { name } => format!(
                "write `{}: Type`; only a lambda's parameter types may be left out",
                text(name)
            ),
            Problem::UntypedParam { name, in_item } => {
                let rest = match in_item {
                    true => {
                        ", in this element or another one: the parameter at the same place in \
                         every element takes it"
                    }
                    false => "; a later use of the lambda does not give it one",
                };
                format!(
                    "annotate the parameter with its type, as in `fn {}: T -> ...`{rest}",
                    text(name)
                )
            }
            Problem::UntypedValue { value } => format!(
                "give it a type where it is made, as in `v: T = {value}`, and read the member of \
                 `v`"
            ),
            Problem::NameCase {
                what: "type parameter",
                case: Case::Pascal,
                of_function: true,
                ..
            } => "a type parameter is a type name, so it starts with an uppercase letter, such as \
                  `T`"
            .into(),
            Problem::UnusedTypeParam { name, .. } => format!(
                "remove `{}` from the type parameters, or use it in a parameter's type or the \
                 return type",
                text(name)
            ),
            Problem::Elseless {
                dropped, optional, ..
            } => match (dropped, optional) {
                (Some(_), _) => {
                    "`_ = ...` runs the branch for its effect and drops its value".into()
                }
                (None, true) => "an `if` has a value only with an `else`; `else None` gives it \
                                 `None` when no branch runs"
                    .into(),
                (None, false) => "an `if` has a value only with an `else`, whose branch gives the \
                                  value when no other branch runs"
                    .into(),
            },
            Problem::NothingToUpdate => "a bare `..` stands for the value already at a field or \
                                         key of an update, as in `{..user, address: {.., city: \
                                         \"NYC\"}}`; anywhere else, name the base: `{..base, \
                                         field: value}`"
                .into(),
            Problem::TakesNothing { count, .. } => match count {
                1 => "take the parameter and ignore it: `fn _ -> ...`".into(),
                _ => format!(
                    "take the parameters and ignore them: `fn {} -> ...`",
                    vec!["_"; *count].join(", ")
                ),
            },
            Problem::NotAStage { .. } | Problem::VariantStage { .. } => {
                "the pipe passes its value as the first argument of the call after `|>`; a name \
                 without parentheses is a function reference"
                    .into()
            }
            Problem::StageParam { name, stage, .. } => format!(
                "write the body below `{stage} fn {} ->`, closed by `end`, to keep the pipe \
                 inside it",
                text(name)
            ),
            Problem::LostResult { fails: true, .. } => {
                "handle the error in the function's body, or discard it there with `_ = ...`".into()
            }
            Problem::LostResult { .. } => {
                "end its body with `Unit`, or discard the value there with `_ = ...`".into()
            }
            Problem::UndecidedArguments { of, open, .. }
            | Problem::UndecidedItems { of, open, .. } => {
                let names: Vec<String> = open.iter().map(|x| text(x).to_string()).collect();
                let them = if names.len() == 1 { "it" } else { "them" };
                format!(
                    "`{of}` needs to know {}, and nothing in the call or in how its result is \
                     used fixes {them}",
                    crate::diagnostic::joined(&names)
                )
            }
            Problem::TypeCycle { path, subtype } => {
                let name = path.first().map_or("", text);
                match subtype {
                    true => format!(
                        "a subtype's parents are types its values already are, and their parents \
                         in turn, so none of them can be '{name}' itself"
                    ),
                    false => format!(
                        "a distinct type's inner type is its representation and cannot contain \
                         '{name}' itself; declare a struct or an enum to make a recursive type"
                    ),
                }
            }
            Problem::AliasCycle { .. } => {
                "a typealias is another name for its target, so the target cannot name the alias; \
                 a recursive type is a struct or an enum"
                    .into()
            }
            Problem::ValueCycle { kind, name, path } => {
                let shown = text(name);
                if *kind == "enum" {
                    return vec![format!(
                        "no value of '{shown}' can be built without one already, since every \
                         variant needs one; add a variant that does not, such as one with no \
                         payload"
                    )];
                }
                let own = path.first().filter(|x| x.0 == *name).and_then(|x| x.1);
                let field = own.map_or("a field on this path".to_string(), |x| {
                    format!("field '{}'", text(&x))
                });
                format!(
                    "no value of '{shown}' can be built without one already; wrap {field} in \
                     `Option`, or hold it in a `List` or in an enum with a variant that does not \
                     need one"
                )
            }
            Problem::NotAStruct { opaque: true, .. } => return Vec::new(),
            Problem::NotAStruct { ty, base, .. } => {
                return match how_built(program, *ty, *base) {
                    None if !is_interface(program, *ty) => vec![format!(
                        "`{}` has no fields to fill in; its values come from its own functions \
                         or literals",
                        program.display(*ty)
                    )],
                    help => help.into_iter().collect(),
                }
            }
            Problem::Coverage(Coverage::Missing { variants, .. }) => match variants {
                true => "add an arm for each missing variant, or a `_` arm".into(),
                false => "add an arm for the missing value, or a `_` arm".into(),
            },
            Problem::Useless(Useless::With) => {
                "a `with` replaces the field until the end of its block: put the code that needs \
                 it after the `with`, in the same block"
                    .into()
            }
            Problem::Useless(Useless::Unreachable { above, exits }) => {
                match matches!(above, Above::Loop) || *exits == Exits::NEVER {
                    true => "remove it, or give the loop a `break` that ends it".into(),
                    false => "remove it".into(),
                }
            }
            Problem::Idle(Idle::Return { alone: true, .. }) => {
                "remove it; if the function isn't written yet, write `todo` instead".into()
            }
            Problem::Idle(Idle::Return { .. }) => "remove it".into(),
            Problem::Idle(Idle::Branches(what)) => format!(
                "remove the `{what}`; keep what it tests only if evaluating that has an effect \
                 you need"
            ),
            Problem::Misplaced(Misplaced::StateOfNone) => {
                "remove the starting state, or give the callback a parameter for the state: \
                 `Iter.loop(<start>, fn state -> ...)`"
                    .into()
            }
            Problem::Misplaced(Misplaced::Iterate) => {
                "skip states after the step instead: `Iter.iterate(seed, step) |> \
                 Iter.filter(keep)`"
                    .into()
            }
            Problem::Endless(x) => return x.help().into_iter().collect(),
            Problem::Incoherent(x) => return x.help(program).into_iter().collect(),
            Problem::NestedRows => "combine the two row lists into one, as in `subtests pairs, \
                                    (a, b)`, or write the inner rows as a test of their own"
                .into(),
            Problem::RowsUndecided { .. } => {
                "give the rows a type, as in `rows: List<Int> = []`".into()
            }
            Problem::UncheckedOperand {
                op,
                shifts,
                want,
                operand,
            } => {
                return operand
                    .help(program, op, *shifts, *want)
                    .into_iter()
                    .collect()
            }
            Problem::UnlikeFields { .. } => {
                "match the variant in a `case` and read the field there".into()
            }
            Problem::NotEveryVariant { .. } => {
                "match the value with `case` to read a field only some variants have".into()
            }
            Problem::Refused(Refusal::Elements { whole, .. }) => {
                let whole = text(whole);
                format!(
                    "build it from the elements, `{whole}(a, b)`, or from a tuple, `{whole}((a, \
                     b))`"
                )
            }
            Problem::BadExit(BadExit::From { what, place }) => of_exit(program, what, place),
            Problem::Misstart(Misstart::MainTakes) => {
                "a program reads its arguments in `fn boot(startup: Startup)` with \
                 `Startup.args(startup)`, and keeps what `main` needs in the application struct"
                    .into()
            }
            Problem::Misstart(Misstart::MainReturns) => {
                "to show a value, print it with `io.print` and return `Ok(Unit)`".into()
            }
            Problem::Unseen(x) => match &**x {
                Unseen::Name { fetched: true, .. } | Unseen::Reexported { fetched: true, .. } => {
                    return Vec::new()
                }
                Unseen::Name { private: true, .. } => {
                    "drop `private` to name it from the other files of its package, or write \
                      `pub` to name it from any package"
                        .into()
                }
                Unseen::Name { name, home, .. } if &**home == "std" => {
                    let name = text(name);
                    let hint = format!("`{name}` is not part of std's public surface");
                    match program.home_in_std(name) {
                        Some(home) => {
                            let page = home.replace("::", "/");
                            format!(
                                "{hint}; the public `{name}` is in `std::{home}`, \
                                 https://nomi-lang.org/reference/{page}/"
                            )
                        }
                        None => hint,
                    }
                }
                Unseen::Name { .. } => {
                    "write `pub` on its declaration to name it from another package".into()
                }
                Unseen::Reexported { .. } => {
                    "write `pub` on its declaration, or import it without `pub`".into()
                }
                _ => return Vec::new(),
            },
            Problem::Nonconforming(x) => return of_impl(program, x),
            Problem::Aside(x) => return x.hint().into_iter().collect(),
            _ => return Vec::new(),
        };
        vec![one]
    }
}

fn word(level: nomi_syntax::ast::Visibility) -> &'static str {
    crate::rules::visibility::word(level)
}

fn of_unused(what: &Unused) -> Vec<String> {
    let Unused::Local {
        name,
        kind,
        in_text,
    } = what
    else {
        return Vec::new();
    };
    let text = format!(
        "`${name}` in a string is text and reads nothing: Nomi interpolates with `${{{name}}}`"
    );
    let ignore = match kind {
        LocalKind::Param => {
            "read it in the body, or prefix it with '_' if the function does not need it"
        }
        LocalKind::Binding => "prefix it with '_' if the value is intentionally ignored",
    };
    let text = in_text.then_some(text);
    text.into_iter().chain([ignore.to_string()]).collect()
}

fn of_pattern(program: &Program, what: &Mispattern) -> Vec<String> {
    if let Mispattern::NamesRecord { .. } = what {
        return vec!["drop the type name to destructure an anonymous struct".into()];
    }
    let Mispattern::LeavesOut { head, fields, bare } = what else {
        return Vec::new();
    };
    let first = fields.first().map_or("", |x| program.text(*x));
    let whole =
        bare.then(|| format!("write `{head}{{..}}` to match the variant whatever its fields hold"));
    let each = format!(
        "name each field it leaves out (`{first}: _` matches one without binding it), or end the \
         pattern with `..` to leave the rest unmatched"
    );
    whole.into_iter().chain([each]).collect()
}

/// What the declaration of `ty` says it is, for a type that has one.
fn shape_of(program: &Program, ty: TypeId) -> Option<&Shape> {
    let (decl, _) = program.types.as_named(ty)?;
    program.type_decl(decl).map(|x| &x.shape)
}

fn is_interface(program: &Program, ty: TypeId) -> bool {
    matches!(shape_of(program, ty), Some(Shape::Interface { .. }))
}

/// How a value of `ty`, which is a `base` in the end, is written, for a type
/// that a file declares.
pub(crate) fn how_built(program: &Program, ty: TypeId, base: TypeId) -> Option<String> {
    let name = program.display_decl(ty);
    let form = after_name(program, ty);
    Some(match shape_of(program, ty)? {
        Shape::Enum { .. } => format!(
            "build one of its variants, as `{name}.Variant{{...}}` or `{name}.Variant(...)`"
        ),
        Shape::Struct { .. } | Shape::Distinct { .. } => {
            format!("build one with `{name}{form}`")
        }
        Shape::Subtype { .. } => {
            let base = program.display(base);
            let a = crate::diagnostic::article_for(&base);
            let on = if form == CALL { " on one" } else { "" };
            format!(
                "its literal is {a} {base}'s: write `{name}{form}`{on}, or check a value with \
                 `{name}.option_from(...)`"
            )
        }
        _ => return None,
    })
}

const CALL: &str = "(...)";

/// What stands after the name of `ty` in a literal of one.
pub(crate) fn after_name(program: &Program, ty: TypeId) -> &'static str {
    let (mut ty, mut seen, mut wrapped) = (ty, Vec::new(), false);
    loop {
        if let TypeKind::Record(_) = program.types.kind(ty) {
            return "{field: value}";
        }
        let Some((decl, _)) = program.types.as_named(ty) else {
            return CALL;
        };
        match program.known.item(decl) {
            Some(Item::List | Item::Vector | Item::Set) => return "[...]",
            Some(Item::Map) => return "{key => value}",
            _ => {}
        }
        // One that is over itself has its own error.
        if seen.contains(&decl) {
            return CALL;
        }
        seen.push(decl);
        ty = match shape_of(program, ty) {
            Some(Shape::Struct { .. }) => return "{field: value}",
            // The literal of one is written of what it is over, and no deeper.
            Some(Shape::Distinct { inner: Some(x), .. }) if !wrapped => {
                wrapped = true;
                *x
            }
            Some(Shape::Subtype { parents, .. }) if !parents.is_empty() => parents[0],
            _ => return CALL,
        };
    }
}

/// A literal of `ty`, with the name in front that it has.
pub(crate) fn literal_of(program: &Program, ty: TypeId) -> Option<String> {
    let form = after_name(program, ty);
    let decl = match program.types.kind(ty) {
        TypeKind::Record(_) | TypeKind::Tuple(_) => return Some(form.into()),
        TypeKind::Func(_) => return Some("fn ... -> ...".into()),
        TypeKind::Named(decl, _) => *decl,
        _ => return None,
    };
    let name = program.display_decl(ty);
    match program.known.item(decl) {
        Some(Item::List | Item::Map) => return Some(form.into()),
        Some(Item::Vector | Item::Set) => return Some(format!("{name}{form}")),
        _ => {}
    }
    match shape_of(program, ty)? {
        Shape::Enum { .. } => Some(format!("{name}.Variant(...)")),
        Shape::Struct { .. } | Shape::Distinct { .. } | Shape::Subtype { .. } => {
            Some(format!("{name}{form}"))
        }
        _ => None,
    }
}

fn of_exit(program: &Program, what: &str, place: &Closed) -> String {
    let row = matches!(place, Closed::Row);
    match what {
        "return" if row => {
            "end the row with its last statement, or put what follows in an `if` or `case` arm"
                .into()
        }
        "return" => "give each branch of an `if` or `case` its own value instead of exiting".into(),
        "try" => match place {
            Closed::Once(name) => format!(
                "bind the Result or Option and handle it where `{}` is read, or compute the value \
                 inside a function",
                program.text(*name)
            ),
            Closed::Param(_) => "handle the Result or Option inside the default with `case`, or \
                                 compute the value inside the function"
                .into(),
            Closed::Field { .. } => "handle the Result or Option inside the default with `case`, \
                                     or compute the value in a function and pass the field"
                .into(),
            Closed::RowName => "handle the Result or Option inside the name with `case`, or \
                                compute the name in a function"
                .into(),
            Closed::Row => {
                "assert the shape instead: `assert Ok(value) = expr` binds value or fails the row"
                    .into()
            }
        },
        "assert" | "refute" | "subtests" if !row || what != "subtests" => {
            format!("move the `{what}` into a function that returns a Result")
        }
        "break" | "continue" if !row => {
            "give each branch of an `if` or `case` its own value instead of exiting".into()
        }
        _ => "choose the rows before the statement, as in `subtests rows |> Iter.filter(keep), \
              row`"
            .into(),
    }
}

/// How an interface asks for the function that an impl writes otherwise.
/// What to do about a default whose `where self` lists the `missing`, for a
/// type that is `over` others when it is a distinct one.
fn unmet(program: &Program, of: &Nonconforming, missing: &[TypeId], over: &Option<Over>) -> String {
    let (ty, write) = (&of.ty, program.text(of.function));
    let write = format!("write `fn {write}` in this impl");
    let is_distinct = |x: &&TypeId| {
        let of = program.types.as_named(**x);
        of.is_some_and(|x| program.known.is(x.0, crate::known::Item::DistinctInterface))
    };
    let (distinct, others): (Vec<_>, Vec<_>) = missing.iter().partition(is_distinct);
    let others = others.into_iter().map(|&x| program.display(x));
    let others = others.collect::<Vec<_>>().join(" and ");
    let Some(&&distinct) = distinct.last() else {
        return format!("implement {others} for {ty}, or {write}");
    };
    let what = match over {
        None => "is not a distinct type".to_string(),
        Some(x) if x.types.is_empty() => "wraps nothing".to_string(),
        Some(x) => x.shown(program).1,
    };
    let more = match others.is_empty() {
        true => String::new(),
        false => format!(" (implementing {others} alone is not enough)"),
    };
    let distinct = program.display(distinct);
    format!("`{ty}` {what}, so it is not a {distinct}; {write}{more}")
}

fn of_impl(program: &Program, x: &Nonconforming) -> Vec<String> {
    match &x.how {
        Nonconformity::Renamed { want, .. } => {
            vec![format!("rename it '{}'", program.text(*want))]
        }
        Nonconformity::Unmet { missing, over, .. } => vec![unmet(program, x, missing, over)],
        _ => Vec::new(),
    }
}
