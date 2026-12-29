//! The hover of a type parameter: what a caller may choose for it.

use nomi_check::arena::ParamId;
use nomi_check::print::spelled;
use nomi_check::program::Program;
use nomi_check::source::Sources;
use nomi_query::nodes_at;
use nomi_syntax::ast::{TypeExpr, TypeKind};

use crate::tree::generics;

pub(crate) fn hover(program: &Program, sources: &Sources, param: ParamId) -> String {
    let of = &program.types.params[param];
    let name = program.text(of.name);
    let path = nodes_at(&sources[of.file], of.pos);
    let mut around = path.iter().rev().map(|x| generics(x.shape));
    let is_it = |x: &(&[_], _)| {
        let own: &[nomi_syntax::ast::TypeParam] = x.0;
        own.iter().any(|x| x.pos == of.pos && &*x.name == name)
    };
    let (params, wheres) = around.find(is_it).unwrap_or_default();

    let own = params.iter().filter(|x| &*x.name == name);
    let mut own: Vec<String> = own.flat_map(|x| &x.bounds).map(spelled).collect();
    if params.is_empty() && wheres.is_empty() {
        // The `T` of `impl Show for List<T> where T: Show` is declared by its
        // use, and its bounds are in a clause of the block.
        own = crate::signature::bounds_of(program, param, &[]);
    }
    let clauses = wheres.iter().filter(|x| &*x.name == name);
    let clauses: Vec<String> = clauses.flat_map(|x| &x.bounds).map(spelled).collect();
    // The bounds of other parameters that take this one, as `K: Into<T>`.
    let bounds = params
        .iter()
        .flat_map(|x| x.bounds.iter().map(move |y| (&x.name, y)));
    let bounds = bounds.chain(
        wheres
            .iter()
            .flat_map(|x| x.bounds.iter().map(move |y| (&x.name, y))),
    );
    let others = bounds.filter(|x| &**x.0 != name && names(x.1, name));
    let others: Vec<(&str, String)> = others.map(|x| (&**x.0, spelled(x.1))).collect();

    let shown = match own.is_empty() {
        true => String::new(),
        false => format!(": {}", own.join(" and ")),
    };
    let mut out = crate::fence(&format!("<{name}{shown}> type parameter"));
    out.push_str(&format!(
        "\n\n`{name}` is a generic type chosen by the caller. Every `{name}` in this signature \
         means that same chosen type."
    ));
    if own.is_empty() && clauses.is_empty() {
        out.push_str(
            " It has no interface bounds, so this signature does not require specific \
             operations on it.",
        );
    }
    describe(&mut out, name, "bound", &own);
    describe(&mut out, name, "`where` clause", &clauses);
    let generic = own
        .iter()
        .chain(&clauses)
        .find_map(|x| Some((x, argument(x)?)));
    if let Some((bound, argument)) = generic {
        let interface = interface(bound);
        out.push_str(&format!(
            "\n\nA bound with type arguments relates `{name}` to the type argument shown there. \
             For example, `{bound}` means the chosen `{name}` must implement `{interface}` with \
             `{argument}` as the type argument."
        ));
        steps(&mut out, name, argument, bound);
    }
    for (owner, bound) in others {
        out.push_str(&format!(
            "\n\n`{name}` is used as the type argument in `{owner}: {bound}`, so this signature \
             can choose `{name}` separately from `{owner}`."
        ));
        steps(&mut out, owner, name, &bound);
    }
    out
}

fn describe(out: &mut String, name: &str, source: &str, bounds: &[String]) {
    match bounds {
        [] => {}
        [bound] => out.push_str(&format!(
            "\n\nThe {source} means `{name}` can be any concrete type that implements `{bound}`."
        )),
        _ => {
            out.push_str(&format!(
                "\n\nThe {source} bounds mean `{name}` can be any concrete type that implements \
                 all of:"
            ));
            for bound in bounds {
                out.push_str(&format!("\n- `{bound}`"));
            }
        }
    }
}

/// What a bound such as `Steppable<Step>` has between its brackets.
fn argument(bound: &str) -> Option<&str> {
    let (_, after) = bound.split_once('<')?;
    after.rsplit_once('>').map(|x| x.0)
}

fn interface(bound: &str) -> &str {
    bound.split('<').next().unwrap_or(bound)
}

/// What a range's bound and its step may be.
fn steps(out: &mut String, owner: &str, argument: &str, bound: &str) {
    if interface(bound) != "Steppable" {
        return;
    }
    out.push_str(&format!(
        "\n\nExamples:\n- `{owner} = Int`, `{argument} = Int`: an integer range stepped by \
         integers.\n- `{owner} = Date`, `{argument} = Duration`: a date range stepped by \
         durations.\n\n`{argument}` does not have to be the same type as `{owner}`; it only has \
         to be the type used by a matching `{bound}` implementation."
    ));
}

/// Whether `ty` names the type `name`.
fn names(ty: &TypeExpr, name: &str) -> bool {
    match &ty.kind {
        TypeKind::SimpleType(x) => &*x.name == name,
        TypeKind::QualifiedType(x) => names(&x.member, name),
        TypeKind::GenericType(x) => x.params.iter().any(|x| names(x, name)),
        TypeKind::FuncType(x) => {
            let ret = x.ret.as_ref();
            x.params.iter().any(|x| names(x, name)) || ret.is_some_and(|x| names(x, name))
        }
        TypeKind::AnonStructType(x) => {
            let types = x
                .fields
                .iter()
                .filter_map(|x| x.kind.type_annotation.as_ref());
            types.into_iter().any(|x| names(x, name))
        }
        _ => false,
    }
}
