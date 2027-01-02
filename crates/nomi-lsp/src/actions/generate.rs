//! A declaration for a call of a function that does not exist.
//!
//! Its signature comes from the call: a parameter for each argument, with the
//! argument's name and type, and the type that the place of the call expects.
//! Where the checker does not know one of them there is no offer, since the
//! error would only move. Nor does it know the type of a place that takes any
//! (`Place::open`), but a statement whose value nothing reads needs none.

use nomi_check::diagnostic::Problem;
use nomi_syntax::ast::{Binary, Call, ExprStmt, FieldAccess, Ident, Node, NodeKind};
use nomi_syntax::token::Pos;

use super::branches::name_of;
use super::code::Code;
use super::variables::is_name;
use super::{Action, Shown, QUICK_FIX};

/// A fix for each such call that the range is in, whether the client sent its
/// diagnostic or not: that is only at the name, and the cursor may be past it.
pub fn functions<'r>(code: &Code<'_, 'r>, shown: &[Shown<'r>]) -> Vec<Action<'r>> {
    let doc = code.doc;
    let program = &doc.view.program;
    let mut out = Vec::new();
    for problem in doc.problems() {
        let (pos, what) = (problem.pos, &problem.problem);
        let offer = match what {
            Problem::UndefinedName { name, upper: false } => beside(code, pos, program.text(*name)),
            Problem::NoTypeMember { owner, name } => in_type(code, pos, owner, program.text(*name)),
            _ => None,
        };
        let Some((title, text)) = offer else {
            continue;
        };
        let message = what.message(program);
        if let Some(mut action) = doc.change(title, QUICK_FIX, text) {
            let of = shown.iter().filter(|x| x.is_of(pos, &message));
            action.of = of.map(|x| x.json).collect();
            out.push(action);
        }
    }
    out
}

/// The function called `name`, below the declaration with the call at `pos`.
fn beside(code: &Code, pos: Pos, name: &str) -> Option<(String, String)> {
    let is_it = |x: &usize| {
        let own = code.is::<Ident>(*x);
        own.is_some_and(|x| &*x.name == name) && code.parts[*x].head.pos == pos
    };
    let at = (0..code.parts.len()).find(is_it)?;
    let signature = signature(code, name, called(code, at)?)?;
    let end = code.doc.lines.offset(code.end);
    if !code.doc.text[..end].ends_with("end") {
        return None;
    }
    let body = code.doc.placeholder(Pos::new(1, 1), &signature);
    let text = format!("\n\n{signature}\n    {body}\nend");
    let title = format!("Generate function '{name}'");
    Some((title, code.doc.with(end..end, &text)))
}

/// The function called `name` of the type `owner`, a struct or an enum of the
/// file, at the end of its body.
fn in_type(code: &Code, pos: Pos, owner: &str, name: &str) -> Option<(String, String)> {
    // With a capital it would be a variant.
    if !name.starts_with(|x: char| x == '_' || x.is_ascii_lowercase()) {
        return None;
    }
    let is_it = |x: &usize| {
        let own = code.is::<FieldAccess>(*x).map(|x| &x.field);
        own.is_some_and(|x| &*x.kind.name == name && x.head.pos == pos)
    };
    let at = (0..code.parts.len()).find(is_it)?;
    if name_of(&code.is::<FieldAccess>(at)?.object) != Some(owner) {
        return None;
    }
    let doc = code.doc;
    let is_owner = |x: &&Node| match &x.kind {
        NodeKind::StructDef(x) => &*x.name == owner && x.type_params.is_empty(),
        NodeKind::EnumDef(x) => &*x.name == owner && x.type_params.is_empty(),
        _ => false,
    };
    let declared = doc.nodes.iter().find(is_owner)?;
    let signature = signature(code, name, called(code, at)?)?;
    let end = code.span_of(&declared.head)?.end;
    let end = end.checked_sub("end".len())?;
    if !doc.text[end..].starts_with("end") {
        return None;
    }
    let body = doc.placeholder(Pos::new(1, 1), &signature);
    let function = format!("\n    {signature}\n        {body}\n    end\n");
    let text = match doc.is_within_line(end) {
        // `struct T end` on one line.
        true => {
            let start = doc.text[..end].trim_end_matches([' ', '\t']).len();
            doc.with(start..end, &function)
        }
        false => {
            let start = doc.line_start(end);
            doc.with(start..start, &function)
        }
    };
    Some((format!("Generate function '{owner}.{name}'"), text))
}

/// The call of what `at` names, when the range is in it.
fn called(code: &Code, at: usize) -> Option<usize> {
    let parent = code.parts[at].parent?;
    let call = code.is::<Call>(parent)?;
    let span = code.span(parent)?;
    let holds = span.start <= code.range.start && code.range.end <= span.end;
    (holds && code.is_at(&call.func, at)).then_some(parent)
}

/// `fn name(params) -> Type` for the call `at`.
fn signature(code: &Code, name: &str, at: usize) -> Option<String> {
    let call = code.is::<Call>(at)?;
    let pipe = code.parent::<Binary>(at).filter(|_| code.is_stage(at));
    let site = if pipe.is_some() {
        code.parts[at].parent?
    } else {
        at
    };
    let piped = pipe.map(|x| &*x.left);
    let mut params: Vec<(String, String)> = Vec::new();
    for arg in piped.into_iter().chain(&call.args) {
        let (own, value) = match &arg.kind {
            NodeKind::NamedArg(x) => (&*x.name, &*x.value),
            NodeKind::Ident(x) => (x.name.trim_start_matches('_'), arg),
            _ => ("", arg),
        };
        let own = match !is_name(own) || params.iter().any(|x| x.0 == own) {
            true => format!("arg{}", params.len() + 1),
            false => own.to_string(),
        };
        let ty = type_text(code, code.type_of(&value.head));
        params.push((own, ty.or_else(|| literal_type(value))?));
    }
    let params: Vec<String> = params.iter().map(|x| format!("{}: {}", x.0, x.1)).collect();
    let signature = format!("fn {name}({})", params.join(", "));
    let places = &code.doc.view.program.elaboration.places;
    let place = places.get(&(code.doc.file, code.parts[site].head.id));
    match type_text(code, place.filter(|x| !x.open).map(|x| x.ty)).as_deref() {
        Some("Unit") => Some(signature),
        Some(ty) => Some(format!("{signature} -> {ty}")),
        None => is_dropped(code, site).then_some(signature),
    }
}

/// A type as an annotation has it. None when a part of it is not known.
fn type_text(code: &Code, ty: Option<nomi_check::arena::TypeId>) -> Option<String> {
    code.doc.view.program.display_from(ty?, |_| false)
}

/// The type that a literal has wherever it is. The arguments of an unknown
/// function in a pipe are not checked.
pub fn literal_type(node: &Node) -> Option<String> {
    let name = match &node.kind {
        NodeKind::StringLit(_) | NodeKind::StringInterp(_) => "String",
        NodeKind::IntLit(_) => "Int",
        NodeKind::FloatLit(_) => "Float",
        NodeKind::TypeIdent(x) if matches!(&*x.name, "True" | "False") => "Bool",
        _ => return None,
    };
    Some(name.into())
}

/// Whether nothing reads the value of the node `at`: it is a statement, and
/// not the last one of its block.
fn is_dropped(code: &Code, at: usize) -> bool {
    let Some((statement, block)) = code.statement(at) else {
        return false;
    };
    let is_all = match code.is::<ExprStmt>(statement) {
        Some(x) => code.is_at(&x.expr, at),
        None => statement == at,
    };
    is_all && !block.stmts.last().is_some_and(|x| code.is_at(x, statement))
}
