//! The hovers of the operators: the types on both sides, what the operator
//! does with them, and the impl that does it.

use nomi_check::arena::{ParamId, TypeId};
use nomi_check::elaborate::{Reach, Through};
use nomi_check::known::Item;
use nomi_check::print::spelled;
use nomi_check::program::{DeclKind, ImplOrigin};
use nomi_check::types::TypeKind;
use nomi_syntax::ast::{Binary, Is, NodeId, RangeLit, TypeExpr, Unary};

use crate::signature;
use crate::site::Site;
use crate::tree::Function;
use crate::types::Values;
use crate::{add, fence};

/// What an operator is for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Does {
    /// Arithmetic or an order, by an impl of this interface.
    Calls(&'static str),
    Compares,
    Holds,
    Joins,
}

/// Each operator between two values.
const OPERATORS: &[(&str, Does)] = &[
    ("+", Does::Calls("Add")),
    ("-", Does::Calls("Subtract")),
    ("*", Does::Calls("Multiply")),
    ("/", Does::Calls("Divide")),
    ("&&&", Does::Calls("BitwiseAnd")),
    ("|||", Does::Calls("BitwiseOr")),
    ("^^^", Does::Calls("BitwiseXor")),
    ("<<<", Does::Calls("ShiftLeft")),
    (">>>", Does::Calls("ShiftRight")),
    ("<", Does::Calls("Comparable")),
    ("<=", Does::Calls("Comparable")),
    (">", Does::Calls("Comparable")),
    (">=", Does::Calls("Comparable")),
    ("==", Does::Compares),
    ("!=", Does::Compares),
    ("and", Does::Joins),
    ("or", Does::Joins),
    ("in", Does::Holds),
];

fn does(op: &str) -> Option<Does> {
    OPERATORS.iter().find(|x| x.0 == op).map(|x| x.1)
}

/// Whether a mark between two values has a hover of its own.
pub(crate) fn is_operator(op: &str) -> bool {
    does(op).is_some()
}

fn is(site: &Site, ty: Option<TypeId>, item: Item) -> bool {
    ty.is_some_and(|x| site.args(x, item).is_some())
}

pub(crate) fn binary(site: &Site, id: NodeId, of: &Binary) -> Option<String> {
    let op = of.op.0;
    let does = does(op)?;
    let (a, b) = (site.value(of.left.head.id), site.value(of.right.head.id));
    let (left, right) = (site.known(a), site.known(b));
    if left.is_none() && right.is_none() {
        return None;
    }
    let result = site.known(site.value(id));
    let result = result.filter(|_| left.is_some() && right.is_some());
    let result = result.map_or(String::new(), |x| format!(" -> {x}"));
    let or_open = |x: Option<String>| x.unwrap_or("_".to_string());
    let mut out = fence(&format!(
        "{} {op} {}{result}",
        or_open(left),
        or_open(right)
    ));

    let program = site.at.program;
    let through = program.elaboration.operators.get(&(site.at.file, id));
    let by = through.and_then(|x| Some((x, written(site, x)?)));
    match does {
        Does::Calls(interface) => {
            if interface != "Comparable" {
                add(&mut out, arithmetic(site, op, a));
            }
            let line = by.map(|x| impl_line(site, x.0, x.1));
            add(
                &mut out,
                &line.unwrap_or_else(|| bound(site, interface, a).unwrap_or_default()),
            );
            if interface == "Comparable" && is(site, a, Item::Float) {
                add(&mut out, "IEEE: `nan <= nan` is `False`.");
            }
        }
        Does::Compares => add(&mut out, &equality(site, a, by).unwrap_or_default()),
        Does::Holds => {
            add(
                &mut out,
                "Whether the collection holds the value: `Contains.contains?(c, x)`, with the \
                 value evaluated first.",
            );
            if is(site, b, Item::Map) {
                add(&mut out, "A map holds its keys.");
            }
        }
        Does::Joins => {
            let when = if op == "and" { "True" } else { "False" };
            add(
                &mut out,
                &format!("Short-circuits: the right side runs only when the left is `{when}`."),
            );
        }
    }
    Some(out)
}

/// What an operator does with numbers and text.
fn arithmetic(site: &Site, op: &str, ty: Option<TypeId>) -> &'static str {
    if is(site, ty, Item::Int) {
        return match op {
            "&&&" | "|||" | "^^^" => {
                "Two's complement at any size: a negative Int has endless leading ones."
            }
            "<<<" => {
                "Times 2 to the count, exact: no bit is shifted out. The count is a \
                 NonNegativeInt."
            }
            ">>>" => {
                "Arithmetic shift: divides by 2 to the count, rounding toward negative \
                 infinity. The count is a NonNegativeInt."
            }
            "/" => "Truncates toward zero. The divisor is a NonZeroInt, so it never traps.",
            _ => "Exact at any size: never overflows.",
        };
    }
    if is(site, ty, Item::Float) {
        return "IEEE 754: never traps.";
    }
    if is(site, ty, Item::Decimal) {
        return match op {
            "/" => {
                "Rounds half-even to 34 significant digits; `Decimal.divide` names a scale. \
                 The divisor is a NonZeroDecimal."
            }
            _ => "Exact: never rounds.",
        };
    }
    if op == "+" && (is(site, ty, Item::String) || is(site, ty, Item::List)) {
        return "Concatenates.";
    }
    ""
}

/// The impl that answers an operator, and whether a `derive` wrote it. None
/// where the value's shape answers or a type parameter does.
fn written(site: &Site, through: &Through) -> Option<(nomi_check::arena::ImplId, bool)> {
    let program = site.at.program;
    let derived = |x: &nomi_check::arena::ImplId| program.impls[*x].origin == ImplOrigin::Derive;
    match through.reach? {
        Reach::Impl(id) => Some((id, derived(&id))),
        Reach::Structure => {
            let (decl, _) = program.types.as_named(through.receiver)?;
            let of = program.answers.get(&(decl, through.interface))?;
            of.iter().copied().find(derived).map(|x| (x, true))
        }
        Reach::Held | Reach::Instance => None,
    }
}

fn impl_line(
    site: &Site,
    through: &Through,
    (id, is_derived): (nomi_check::arena::ImplId, bool),
) -> String {
    let program = site.at.program;
    let interface = program.text(program.decls[through.interface].name);
    let head = program.head(id);
    let params = head.map_or(&[][..], |x| &x.params);
    // An impl for a type is what answers for its subtypes.
    let own = head.map(|x| x.receiver).filter(|_| params.is_empty());
    let receiver = match own {
        Some(own) => site.text(own),
        None => {
            let values = Values {
                widens: true,
                ..Values::new(program)
            };
            values.text(through.receiver)
        }
    };
    if is_derived {
        let of = &program.impls[id].receiver;
        let is_struct = of.is_some_and(|x| program.decls[x].kind == DeclKind::Struct);
        let how = match is_struct && interface == "Comparable" {
            true => ", which compares field by field in declaration order",
            false => "",
        };
        return format!("Derived: `derive {interface} for {receiver}`{how}.");
    }
    let args: Vec<String> = through.args.iter().map(|x| site.text(*x)).collect();
    let args = match args.is_empty() {
        true => String::new(),
        false => format!("<{}>", args.join(", ")),
    };
    let file = program.impls[id].file;
    let source = &site.at.sources[file];
    let module = &source.module;
    let place = match file == site.at.file {
        true => "this file".to_string(),
        false if module.starts_with("std/") => format!("`{module}`"),
        false => format!("`{module}.nomi`"),
    };
    format!("`impl {interface}{args} for {receiver}` in {place}.")
}

/// The bound of a type parameter that an operator on its values goes through.
fn bound(site: &Site, interface: &str, ty: Option<TypeId>) -> Option<String> {
    let program = site.at.program;
    let &TypeKind::Param(param) = program.types.kind(ty?) else {
        return None;
    };
    let of = param_bound(site, param, interface)?;
    let name = program.text(program.types.params[param].name);
    Some(format!("Through the bound `{name}: {}`.", spelled(of)))
}

fn param_bound<'a>(site: &Site<'a>, param: ParamId, interface: &str) -> Option<&'a TypeExpr> {
    let program = site.at.program;
    let name = program.text(program.types.params[param].name);
    let mut functions = site
        .path
        .iter()
        .rev()
        .filter(|x| x.shape.name() == "FuncDef");
    let of = Function::of(functions.next()?.shape)?;
    let own = of.type_params.iter().filter(|x| &*x.name == name);
    let own = own.flat_map(|x| &x.bounds);
    let wheres = of.wheres.iter().filter(|x| &*x.name == name);
    let mut all = own.chain(wheres.flat_map(|x| &x.bounds));
    all.find(|x| spelled(x).split('<').next() == Some(interface))
}

fn equality(
    site: &Site,
    ty: Option<TypeId>,
    by: Option<(&Through, (nomi_check::arena::ImplId, bool))>,
) -> Option<String> {
    let program = site.at.program;
    if is(site, ty, Item::Float) {
        return Some("Compares the values; `nan == nan` is `True`.".to_string());
    }
    if is(site, ty, Item::Decimal) {
        return Some("Compares the values, ignoring scale: `1.50d == 1.5d`.".to_string());
    }
    let ty = ty?;
    let kind = program.types.kind(ty);
    if let TypeKind::Named(decl, args) = kind {
        let is_host = program.decls[*decl].kind == DeclKind::HostType;
        // A `Regex<C>` and a `Type<T>` are over a value of their own.
        if is_host && args.is_empty() && !is_collection(site, ty) {
            return Some("Compares the values.".to_string());
        }
    }
    if let Some((through, by)) = by.filter(|x| !x.1 .1) {
        return Some(format!("Uses {}", impl_line(site, through, by)));
    }
    let parts = match kind {
        _ if is_collection(site, ty) => "element by element",
        TypeKind::Tuple(_) => "element by element",
        TypeKind::Record(_) => "field by field",
        TypeKind::Named(decl, _) => match program.decls[*decl].kind {
            DeclKind::Enum => "the variant and its payload",
            DeclKind::Struct => "field by field",
            DeclKind::Distinct | DeclKind::HostType => "the value it wraps",
            _ => return None,
        },
        _ => return None,
    };
    Some(format!("Structural: compares {parts}."))
}

fn is_collection(site: &Site, ty: TypeId) -> bool {
    let items = [Item::List, Item::Map, Item::Set, Item::Vector];
    items.iter().any(|x| site.args(ty, *x).is_some())
}

pub(crate) fn unary(site: &Site, id: NodeId, of: &Unary) -> Option<String> {
    let operand = site.value(of.right.head.id);
    let is_int = is(site, operand, Item::Int);
    let result = site.value(id);
    Some(match of.op.0 {
        "not" => {
            let ty = site.known(operand.or(result))?;
            fence(&format!("not {ty} -> Bool")) + "\n\nLogical not."
        }
        "~~~" => {
            let result = site
                .known(result)
                .map_or(String::new(), |x| format!(" -> {x}"));
            let what = match is_int {
                true => "Bitwise not: every bit flipped, `-n - 1`, at any size.",
                false => "Bitwise not.",
            };
            fence(&format!("~~~{}{result}", site.known(operand)?)) + "\n\n" + what
        }
        "-" => {
            let ty = site.known(operand)?;
            let what = match is_int {
                true => "Negation, exact at any size.",
                false => "Negation.",
            };
            fence(&format!("-{ty} -> {ty}")) + "\n\n" + what
        }
        _ => return None,
    })
}

pub(crate) fn is_test(site: &Site, of: &Is) -> Option<String> {
    let value = site.known(site.value(of.value.head.id))?;
    let pattern = signature::pattern(&of.pattern);
    let pattern = match pattern.is_empty() {
        true => nomi_format::render_node(&of.pattern),
        false => pattern,
    };
    Some(
        fence(&format!("{value} is {pattern} -> Bool"))
            + "\n\nTests whether the value matches the pattern, as a `case` arm would. It binds \
               nothing.",
    )
}

pub(crate) fn range(site: &Site, id: NodeId, of: &RangeLit) -> Option<String> {
    let ty = site.known(site.value(id))?;
    let ends = match of.inclusive {
        true => "Inclusive: from the start through the end.",
        false => "Exclusive: from the start up to, not including, the end.",
    };
    Some(fence(&ty) + "\n\n" + ends)
}
