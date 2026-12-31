//! The hovers of marks: the brackets of a literal or a pattern, the dot and
//! the parenthesis of a variant, the `..` of a spread, a `_`, a punned label,
//! an operator, a pipe, and a lambda's `fn` and `->`.
//!
//! Each node says which bytes it answers for. Of two nodes around a place the
//! inner one answers.

use nomi_check::arena::{DeclId, TypeId};
use nomi_check::known::Item;
use nomi_check::print::spelled;
use nomi_check::program::{DeclKind, LocalKind, Meaning, Means, Program, Shape as Declared};
use nomi_query::Named;
use nomi_syntax::ast::*;
use nomi_syntax::shape::{cast, Shape};
use nomi_syntax::token::Pos;

use crate::names;
use crate::site::{a_type, result, Site};
use crate::types::Values;
use crate::{add, fence, lambdas, operators, pipes, signature, At, Hover};

/// The rule by which a literal in square brackets is what it is.
const LIST_RULE: &str = "An unnamed `[…]` builds the List, Vector or Set its position expects, \
                         and a List where nothing expects one.";

/// Some bytes of a line, and what to show for them.
struct Mark {
    start: Pos,
    len: usize,
    text: Option<String>,
}

/// The hover of the mark at a place.
pub fn hover(at: At) -> Option<Hover> {
    let site = Site::new(at);
    let marks = (0..site.path.len()).rev().map(|i| claim(&site, i));
    let mark = pun(&site).or_else(|| marks.flatten().next())?;
    Some(Hover {
        markdown: mark.text?,
        start: mark.start,
        end: mark.start.right(mark.len),
    })
}

/// The mark of `len` bytes from `start`, when the place is in it.
fn mark(
    site: &Site,
    start: Pos,
    len: usize,
    text: impl FnOnce() -> Option<String>,
) -> Option<Mark> {
    let pos = site.at.pos;
    let is_in = pos.line == start.line && start.col <= pos.col && pos < start.right(len);
    is_in.then(|| Mark {
        start,
        len,
        text: text(),
    })
}

/// What the node `i` around a place answers for there.
fn claim(site: &Site, i: usize) -> Option<Mark> {
    let around = site.path[i];
    let (id, pos) = (around.head.id, around.head.pos);
    let of = around.shape;
    macro_rules! node {
        ($kind:ty, $x:ident => $claim:expr) => {
            if let Some($x) = cast::<$kind>(of) {
                return $claim;
            }
        };
    }
    node!(StructLit, x => {
        let text = || struct_literal(site, i, x);
        let own = brackets(site, i, x.type_name.as_deref(), x.type_name.is_none(), text);
        own.or_else(|| {
            let spread = x.spread.as_ref()?;
            mark(site, x.spread_pos, 2, || struct_spread(site, i, x, spread))
        })
    });
    node!(ListLit, x => {
        let name = x.type_name.as_deref();
        let own = brackets(site, i, name, name.is_none(), || collection(site, i, name, true));
        own.or_else(|| spreads(site, site.value(id), &x.spreads))
    });
    node!(MapLit, x => {
        let name = x.type_name.as_deref();
        let own = brackets(site, i, name, name.is_none(), || collection(site, i, name, false));
        own.or_else(|| spreads(site, site.value(id), &x.spreads))
    });
    node!(TupleLit, _x => brackets(site, i, None, true, || {
        Some(fence(&shape_word(&site.text(site.value(id)?))))
    }));
    node!(ListPattern, x => {
        let own = brackets(site, i, x.type_name.as_deref(), true, || list_pattern(site, i, x));
        own.or_else(|| {
            let rest = x.tail_spread.as_ref()?;
            let rest = matches!(rest.kind, NodeKind::IdentPattern(_)).then_some(rest.head.pos)?;
            let dots = Pos::new(rest.line, rest.col.checked_sub(2)?);
            let name = || names::hover(site.moved(rest)).map(|x| x.markdown);
            mark(site, dots, 2, name)
        })
    });
    node!(MapPattern, x => {
        let name = x.type_name.as_deref();
        brackets(site, i, name, name.is_none(), || map_pattern(site, i, x))
    });
    node!(StructPattern, x => {
        let name = x.type_name.as_deref();
        brackets(site, i, name, name.is_none(), || struct_pattern(site, i, x))
    });
    node!(TuplePattern, x => {
        if x.flat {
            return None;
        }
        brackets(site, i, None, true, || {
            let what = value_text(site, i);
            Some(with_binds(site, format!("tuple pattern: matches {what}"), x.patterns.iter()))
        })
    });
    node!(DotVariant, x => dot_variant(site, pos, &x.name));
    node!(DotVariantType, x => dot_variant(site, pos, &x.name));
    node!(EnumPattern, x => {
        let has_parens = x.payload.is_some() || !x.binding.is_empty();
        let (name, end) = type_name(&x.variant)?;
        let is_dot = matches!(x.variant.kind, TypeKind::DotVariantType(_));
        has_parens.then(|| opening(site, name, end, is_dot)).flatten()
    });
    node!(Call, x => {
        let (name, len) = match &x.func.kind {
            NodeKind::Ident(y) => (x.func.head.pos, y.name.len()),
            NodeKind::TypeIdent(y) => (x.func.head.pos, y.name.len()),
            NodeKind::FieldAccess(y) => (y.field.head.pos, y.field.kind.name.len()),
            NodeKind::DotVariant(y) => (x.func.head.pos.right(1), y.name.len()),
            _ => return None,
        };
        let is_dot = matches!(x.func.kind, NodeKind::DotVariant(_));
        opening(site, name, name.right(len), is_dot)
    });
    node!(Binary, x => match x.op.0 {
        "|>" if pipes::has_operator(around.head, x) => {
            mark(site, pos, 2, || pipes::hover(site, i, x))
        }
        "|>" => None,
        op if operators::is_operator(op) => {
            mark(site, pos, op.len(), || operators::binary(site, id, x))
        }
        _ => None,
    });
    node!(Unary, x => mark(site, pos, x.op.0.len(), || operators::unary(site, id, x)));
    node!(Is, x => mark(site, pos, 2, || operators::is_test(site, x)));
    node!(RangeLit, x => {
        mark(site, pos, 2 + usize::from(x.inclusive), || operators::range(site, id, x))
    });
    node!(Lambda, x => {
        let text = || lambdas::hover(site, i, x);
        let own = mark(site, pos, 2, text).or_else(|| mark(site, x.arrow_pos, 2, text));
        own.or_else(|| {
            let types = site.value(id).and_then(|x| site.at.program.types.as_func(x));
            discarded(site, &x.params, |i| types?.params.get(i).copied())
        })
    });
    node!(FuncDef, x => {
        let word = Pos::new(pos.line, x.fn_col);
        let own = mark(site, word, 2, || names::hover(site.moved(pos)).map(|x| x.markdown));
        own.or_else(|| {
            let types = &site.at.program.locals;
            let ty = |i: usize| {
                let mut own = types.iter().map(|x| x.1).filter(|x| x.file == site.at.file);
                own.find(|y| y.pos == x.params[i].pos)?.ty
            };
            discarded(site, &x.params, ty)
        })
    });
    node!(WildcardPattern, _x => mark(site, pos, 1, || wildcard(site, i)));
    node!(Binding, x => {
        if &*x.name != "_" {
            return None;
        }
        mark(site, pos, 1, || {
            let asked = site.asked(x.value.head.id).filter(|_| x.type_annotation.is_some());
            let ty = asked.map(|x| x.ty).or(site.value(x.value.head.id));
            Some(discard(site, ty, false))
        })
    });
    node!(Ident, x => {
        let is_old = &*x.name == "old" && matches!(site.named(pos)?.means, Means::Old);
        is_old.then(|| mark(site, pos, 3, || current_value(site, i))).flatten()
    });
    None
}

/// The head of a literal or a pattern, through the bracket that opens it, and
/// the bracket that closes it. The bracket is the first byte of one with no
/// name, or it follows the name or one byte.
fn brackets(
    site: &Site,
    i: usize,
    name: Option<&TypeExpr>,
    is_first: bool,
    text: impl FnOnce() -> Option<String> + Copy,
) -> Option<Mark> {
    let head = site.path[i].head;
    let open = match name {
        Some(name) => type_name(name)?.1,
        None => head.pos.right(usize::from(!is_first)),
    };
    let len = (open.col + 1).checked_sub(head.pos.col)? as usize;
    let own = mark(site, head.pos, len, text);
    let end = head.span.end;
    let closes = end.col > 1 && head.span.is_known();
    own.or_else(|| {
        let close = closes.then(|| Pos::new(end.line, end.col - 1))?;
        mark(site, close, 1, text)
    })
}

/// Where the last name of a type starts, and where the type ends.
fn type_name(of: &TypeExpr) -> Option<(Pos, Pos)> {
    let pos = of.head.pos;
    let whole = pos.right(spelled(of).len());
    let end = if of.head.span.is_known() {
        of.head.span.end
    } else {
        whole
    };
    Some(match &of.kind {
        TypeKind::SimpleType(_) | TypeKind::GenericType(_) => (pos, end),
        TypeKind::DotVariantType(_) => (pos.right(1), end),
        TypeKind::QualifiedType(x) => type_name(&x.member)?,
        _ => return None,
    })
}

/// The variant that a name stands for.
fn variant(site: &Site, name: Pos) -> Option<(Named, DeclId)> {
    let named = site.named(name)?;
    let Means::Decl(decl) = named.means else {
        return None;
    };
    let is_variant = site.at.program.decls[decl].kind == DeclKind::Variant;
    is_variant.then_some((named, decl))
}

/// The name of a variant with its enum's.
fn variant_name(site: &Site, decl: DeclId) -> String {
    let program = site.at.program;
    let of = &program.decls[decl];
    let own = program.text(of.name);
    match of.parent {
        Some(owner) => format!("{}.{own}", program.text(program.decls[owner].name)),
        None => own.to_string(),
    }
}

/// The parenthesis after a variant's name.
fn opening(site: &Site, name: Pos, end: Pos, is_dot: bool) -> Option<Mark> {
    let is_in = site.at.pos == end;
    let (named, decl) = is_in.then(|| variant(site, name)).flatten()?;
    let text = || names::of_variant(site.moved(name), named, decl, is_dot);
    mark(site, end, 1, text)
}

/// `.Name`: the dot says what may be written there, and the name says what is.
fn dot_variant(site: &Site, pos: Pos, name: &str) -> Option<Mark> {
    let own = pos.right(1);
    let on_dot = || {
        let (_, decl) = variant(site, own)?;
        let owner = site.at.program.decls[decl].parent?;
        let path = crate::tree::declaration(site.at.program, site.at.sources, owner)?;
        let shape = path.last()?.shape;
        let of = cast::<EnumDef>(shape)?;
        let mut out = fence(&signature::type_of(shape, None)?);
        add(&mut out, &format!("*`{}` from the expected type*", of.name));
        add(&mut out, &of.doc);
        Some(out)
    };
    mark(site, pos, 1, on_dot).or_else(|| {
        mark(site, pos, 1 + name.len(), || {
            let (named, decl) = variant(site, own)?;
            names::of_variant(site.moved(own), named, decl, true)
        })
    })
}

/// A type that is all marks, after the word for its shape.
pub(crate) fn shape_word(ty: &str) -> String {
    match ty.starts_with('{') {
        true => format!("anonymous struct {ty}"),
        false if signature::is_tuple(ty) => format!("tuple {ty}"),
        false => ty.to_string(),
    }
}

/// What the name of a literal or a pattern says: a variant, or a type.
fn by_name(site: &Site, name: &TypeExpr) -> Option<(Named, DeclId, bool)> {
    let named = site.named(type_name(name)?.0)?;
    let Means::Decl(decl) = named.means else {
        return None;
    };
    let is_variant = site.at.program.decls[decl].kind == DeclKind::Variant;
    Some((named, decl, is_variant))
}

fn is_struct(program: &Program, ty: TypeId) -> bool {
    let decl = program.types.as_named(ty).map(|x| program.decls[x.0].kind);
    decl == Some(DeclKind::Struct)
}

fn struct_literal(site: &Site, i: usize, of: &StructLit) -> Option<String> {
    let id = site.path[i].head.id;
    let program = site.at.program;
    let has_args = |ty: &TypeId| program.types.as_named(*ty).is_some_and(|x| !x.1.is_empty());
    let ty = site.value(id);
    if let Some(name) = &of.type_name {
        let (named, decl, is_variant) = by_name(site, name)?;
        if is_variant {
            let is_dot = matches!(name.kind, TypeKind::DotVariantType(_));
            return names::of_variant(site.moved(named.pos), named, decl, is_dot);
        }
        let body = names::type_of(site.at, decl, true)?;
        let ty = ty.filter(|x| has_args(x) && is_struct(program, *x));
        return Some(match ty {
            Some(ty) => format!("{}\n\n---\n\n{body}", fence(&site.text(ty))),
            None => body,
        });
    }
    let target = program.elaboration.targets.get(&(site.at.file, id));
    let Some(&target) = target else {
        return Some(fence(&shape_word(&site.text(ty?))));
    };
    let from = "*from the expected type*";
    let body = names::type_of(site.at, nomi_query::declared(program, target)?, false)?;
    if has_args(&target) {
        let own = fence(&site.text(target));
        return Some(format!("{own}\n\n{from}\n\n---\n\n{body}"));
    }
    // What says where the struct is from goes under its declaration.
    Some(match body.split_once("\n```") {
        Some((head, rest)) => format!("{head}\n```\n\n{from}{rest}"),
        None => format!("{body}\n\n{from}"),
    })
}

/// A literal of a list, a vector, a set or a map.
fn collection(site: &Site, i: usize, name: Option<&TypeExpr>, is_list: bool) -> Option<String> {
    let ty = site.value(site.path[i].head.id);
    let Some(name) = name else {
        let text = site.text(ty?);
        let mut out = fence(&shape_word(&text));
        add(&mut out, &format!("{}.", asked_by(site, i, &text)));
        if is_list {
            add(&mut out, LIST_RULE);
        }
        return Some(out);
    };
    // The example of a module of std can name what the module does not.
    let Some((named, decl, is_variant)) = by_name(site, name) else {
        return Some(fence(&site.text(ty?)));
    };
    if is_variant {
        let is_dot = matches!(name.kind, TypeKind::DotVariantType(_));
        return names::of_variant(site.moved(named.pos), named, decl, is_dot);
    }
    let program = site.at.program;
    let of = program.type_decl(decl)?;
    let inner = match &of.shape {
        Declared::Distinct { inner, .. } => *inner,
        _ if is_list => None,
        _ => crate::types::base(program, decl),
    };
    let Some(inner) = inner else {
        return match is_list {
            true => Some(fence(&site.text(ty?))),
            false => names::type_of(site.at, decl, true),
        };
    };
    let args = ty
        .and_then(|x| program.types.as_named(x))
        .map_or(&[][..], |x| x.1);
    let given: Vec<_> = of
        .params
        .iter()
        .copied()
        .zip(args.iter().copied())
        .collect();
    let values = Values {
        given: &given,
        ..Values::new(program)
    };
    let own = ty.map_or_else(
        || program.text(program.decls[decl].name).to_string(),
        |x| site.text(x),
    );
    let mut out = fence(&own);
    add(&mut out, &format!("a `{}`", values.text(inner)));
    let path = crate::tree::declaration(program, site.at.sources, decl);
    add(
        &mut out,
        path.map_or("", |x| x.last().map_or("", |x| names::doc(x.shape))),
    );
    Some(out)
}

/// The type of a literal that no name gives one, and what does.
fn asked_by(site: &Site, i: usize, ty: &str) -> String {
    let what = a_type(ty);
    let what = format!("A{}", &what[1..]);
    let id = site.path[i].head.id;
    let asked = site.asked(id);
    if let Some(filled) = site.filled(i) {
        let of = &filled.callee;
        return match filled.text() {
            Some(text) => format!("{what}, from the parameter `{text}` of `{of}`"),
            None => format!("{what}, from argument {} of `{of}`", filled.slot + 1),
        };
    }
    let Some(asked) = asked else {
        return format!("{what} (no expected type)");
    };
    let from = written_for(site, i, id);
    let from = from.unwrap_or_else(|| {
        let asked = site.piped(i).unwrap_or_else(|| site.text(asked.ty));
        format!("the expected type `{asked}`")
    });
    format!("{what}, from {from}")
}

/// The annotation, the field or the function's result that a literal is for.
fn written_for(site: &Site, i: usize, id: NodeId) -> Option<String> {
    let mut above = site.path[..i].iter().rev().peekable();
    let first = above.peek()?.shape;
    if let Some(x) = cast::<Binding>(first) {
        let ty = x.type_annotation.as_ref()?;
        return Some(format!("the annotation `{}: {}`", x.name, spelled(ty)));
    }
    if let Some(x) = cast::<StructLit>(first) {
        let field = x.fields.iter().find(|x| x.value.head.id == id)?;
        return Some(format!("the field `{}`", field.name));
    }
    if first.name() == "ExprStmt" {
        above.next();
    }
    let block = cast::<Block>(above.next()?.shape)?;
    let of = cast::<FuncDef>(above.next()?.shape)?;
    let is_result = result(&block.stmts).is_some_and(|x| x.head.id == id);
    let is_result = is_result && of.return_type_expr.is_some();
    is_result.then(|| format!("the result type of `{}`", of.name))
}

/// A spread, as code, and what it spreads.
fn spread_text(site: &Site, head: &Node) -> Option<(String, String)> {
    let ty = a_type_of(site, site.value(head.head.id)?);
    Some(match &head.kind {
        NodeKind::CurrentValue(_) => (
            "`..`".to_string(),
            format!("the value this literal updates, {ty},"),
        ),
        NodeKind::Ident(x) => (format!("`..{}`", x.name), format!("`{}`, {ty},", x.name)),
        _ => ("`..`".to_string(), format!("the value after it, {ty},")),
    })
}

fn a_type_of(site: &Site, ty: TypeId) -> String {
    format!("a `{}`", site.text(ty))
}

fn struct_spread(site: &Site, i: usize, of: &StructLit, spread: &Node) -> Option<String> {
    let (dots, what) = spread_text(site, spread)?;
    let mut text = format!("struct update: {dots} copies every field of {what}");
    if let Some(ty) = site.value(site.path[i].head.id) {
        text.push_str(&format!(" into the new `{}`", site.text(ty)));
    }
    let names = of.fields.iter().filter(|x| !x.name.is_empty());
    let names: Vec<String> = names.map(|x| format!("`{}`", x.name)).collect();
    text.push_str(&match &names[..] {
        [] => String::new(),
        [one] => format!("; the field written after it ({one}) replaces that one"),
        all => format!(
            "; the fields written after it ({}) replace those",
            all.join(", ")
        ),
    });
    Some(text)
}

fn spreads(site: &Site, ty: Option<TypeId>, all: &[Spread]) -> Option<Mark> {
    let kind = kind_of(site, ty);
    all.iter().find_map(|spread| {
        mark(site, spread.pos, 2, || {
            let (dots, what) = spread_text(site, &spread.head)?;
            let puts = match kind {
                "map" => format!("entry of {what} here; a later key replaces an earlier one"),
                "set" => format!("member of {what} here"),
                _ => format!("element of {what} here, in order"),
            };
            Some(format!("{kind} spread: {dots} puts every {puts}"))
        })
    })
}

/// Which collection a type is, or is over.
fn kind_of(site: &Site, ty: Option<TypeId>) -> &'static str {
    let program = site.at.program;
    let mut next = ty;
    while let Some(ty) = next {
        for (item, kind) in [
            (Item::Vector, "vector"),
            (Item::Set, "set"),
            (Item::Map, "map"),
            (Item::List, "list"),
        ] {
            if site.args(ty, item).is_some() {
                return kind;
            }
        }
        let decl = program
            .types
            .as_named(ty)
            .and_then(|x| program.type_decl(x.0));
        next = decl.and_then(|x| match &x.shape {
            Declared::Distinct { inner, .. } => *inner,
            Declared::Subtype { parents, .. } => parents.first().copied(),
            _ => None,
        });
    }
    "list"
}

/// The value that a pattern is matched with: "a `List<Int>`".
fn value_text(site: &Site, i: usize) -> String {
    match site.matched(site.path[i].head.id) {
        Some(ty) => a_type_of(site, ty),
        None => "a value".to_string(),
    }
}

/// `text` with the names that a pattern binds, and their types.
fn with_binds<'n>(site: &Site, text: String, of: impl Iterator<Item = &'n Node>) -> String {
    let of = of.filter_map(|x| match &x.kind {
        NodeKind::IdentPattern(y) => Some((&*y.name, x.head.pos)),
        _ => None,
    });
    bound(site, text, of)
}

fn bound<'n>(site: &Site, text: String, of: impl Iterator<Item = (&'n str, Pos)>) -> String {
    let types = of.filter_map(|(name, pos)| {
        let ty = local(site, pos)?.1?;
        Some(format!("`{name}` is `{}`", site.text(ty)))
    });
    let types: Vec<String> = types.collect();
    match types.is_empty() {
        true => text,
        false => format!("{text}; {}", types.join(", ")),
    }
}

/// The local that is defined at a place: its kind, and its type.
fn local(site: &Site, pos: Pos) -> Option<(LocalKind, Option<TypeId>)> {
    let mut all = site.at.program.locals.iter().map(|x| x.1);
    let own = all.find(|x| x.file == site.at.file && x.pos == pos)?;
    Some((own.kind, own.ty))
}

fn list_pattern(site: &Site, i: usize, of: &ListPattern) -> Option<String> {
    let what = value_text(site, i);
    let bare = what.trim_start_matches("a ");
    // A pattern named by a variant is over what the variant holds.
    let held = || {
        let (_, decl, _) = by_name(site, of.type_name.as_deref()?).filter(|x| x.2)?;
        match site.at.program.meaning(decl) {
            Meaning::Variant(x) => x.data,
            _ => None,
        }
    };
    let kind = kind_of(site, held().or(site.matched(site.path[i].head.id)));
    let has_rest = of.tail_spread.is_some();
    let rest = of.tail_spread.as_deref();
    if kind == "set" {
        let held = values(&of.heads);
        let matches = match (has_rest, of.heads.is_empty()) {
            (false, true) => format!("matches the empty {bare}"),
            (false, false) => format!("matches {what} holding exactly {held}"),
            (true, true) => format!("matches any {bare}"),
            (true, false) => format!("matches {what} containing {held}"),
        };
        return Some(with_binds(
            site,
            format!("set pattern: {matches}"),
            rest.into_iter(),
        ));
    }
    let count = of.heads.len() + of.tails.len();
    let elements = match count {
        1 => "1 element".to_string(),
        n => format!("{n} elements"),
    };
    let matches = match (has_rest, count) {
        (true, 0) => format!("matches any {bare}"),
        (true, _) => format!("matches {what} of at least {elements}"),
        (false, 0) => format!("matches the empty {bare}"),
        (false, _) => format!("matches {what} of exactly {elements}"),
    };
    let binds = of.heads.iter().chain(rest).chain(&of.tails);
    Some(with_binds(
        site,
        format!("{kind} pattern: {matches}"),
        binds,
    ))
}

fn map_pattern(site: &Site, i: usize, of: &MapPattern) -> Option<String> {
    let what = value_text(site, i);
    let keys = values(of.entries.iter().map(|x| &*x.key));
    let matches = match of.entries.len() {
        0 => format!("matches any {}", what.trim_start_matches("a ")),
        1 => format!("matches {what} with the key {keys}"),
        _ => format!("matches {what} with the keys {keys}"),
    };
    let binds = of.entries.iter().map(|x| &*x.pattern);
    Some(with_binds(site, format!("map pattern: {matches}"), binds))
}

fn struct_pattern(site: &Site, i: usize, of: &StructPattern) -> Option<String> {
    let name = of.type_name.as_deref().and_then(|x| by_name(site, x));
    let what = match name {
        Some((_, decl, true)) => format!("`{}`", variant_name(site, decl)),
        _ => value_text(site, i),
    };
    let binds = of.fields.iter().filter_map(|x| match &x.pattern {
        None => Some((&*x.binding, x.binding_pos)),
        Some(pattern) => match &pattern.kind {
            NodeKind::IdentPattern(y) => Some((&*y.name, pattern.head.pos)),
            _ => None,
        },
    });
    Some(bound(
        site,
        format!("struct pattern: matches {what}"),
        binds,
    ))
}

/// The values of a set pattern or the keys of a map pattern, as code.
fn values<'n>(of: impl IntoIterator<Item = &'n Node>) -> String {
    let all = of.into_iter().map(|x| {
        let text = match &x.kind {
            NodeKind::Ident(x) => Some(x.name.to_string()),
            NodeKind::TypeIdent(x) => Some(x.name.to_string()),
            NodeKind::DotVariant(x) => Some(format!(".{}", x.name)),
            _ => names::constant(x),
        };
        format!("`{}`", text.as_deref().unwrap_or("…"))
    });
    all.collect::<Vec<_>>().join(", ")
}

/// The hover of a `_`. `may_fail` is of one in a pattern that may not match.
fn discard(site: &Site, ty: Option<TypeId>, may_fail: bool) -> String {
    match (site.known(ty), may_fail) {
        (None, true) => "discarded: matches any value".to_string(),
        (None, false) => "discarded".to_string(),
        (Some(ty), true) => format!("`{ty}`, discarded: matches any `{ty}`"),
        (Some(ty), false) => format!("`{ty}`, discarded"),
    }
}

fn discarded(site: &Site, params: &[Param], ty: impl Fn(usize) -> Option<TypeId>) -> Option<Mark> {
    let mut all = params.iter().enumerate();
    all.find_map(|(i, x)| {
        let is_discard = &*x.name == "_" && x.destructure.is_none();
        is_discard.then(|| mark(site, x.pos, 1, || Some(discard(site, ty(i), false))))?
    })
}

/// The hover of a `_` in a pattern, by what holds the pattern.
fn wildcard(site: &Site, i: usize) -> Option<String> {
    let id = site.path[i].head.id;
    let above = site.path[..i].iter().enumerate().rev();
    for (j, x) in above {
        let of = x.shape;
        if let Some(rest) = cast::<ListPattern>(of).filter(|x| x.bare_rest) {
            if rest.tail_spread.as_ref().is_some_and(|x| x.head.id == id) {
                return None;
            }
        }
        if let Some(arm) = cast::<CaseBranch>(of) {
            let of = j
                .checked_sub(1)
                .and_then(|x| cast::<Case>(site.path[x].shape));
            let has_no_value = of.is_some_and(|x| x.value.is_none());
            if arm.pattern.head.id == id && has_no_value {
                return Some("Otherwise: runs when no condition above holds.".to_string());
            }
            return Some(discard(site, site.matched(id), true));
        }
        let may_fail = match of.name() {
            "If" | "PatternDestructure" => true,
            "PatternBinding" => cast::<PatternBinding>(of).is_some_and(|x| x.otherwise.is_some()),
            "Is" | "Lambda" | "FuncDef" | "Block" | "TestDecl" | "Subtests" => false,
            _ => continue,
        };
        return Some(discard(site, site.matched(id), may_fail));
    }
    Some(discard(site, site.matched(id), false))
}

/// `request` or `h.owner`: a value written as a path of names.
fn value_path(of: &Node) -> Option<String> {
    match &of.kind {
        NodeKind::Ident(x) => Some(x.name.to_string()),
        NodeKind::FieldAccess(x) => {
            Some(format!("{}.{}", value_path(&x.object)?, x.field.kind.name))
        }
        _ => None,
    }
}

/// The path of the value that the update `i` around a place starts from.
fn updated(site: &Site, i: usize) -> Option<String> {
    let of = cast::<StructLit>(site.path[i].shape)?;
    let spread = of.spread.as_ref()?;
    if !matches!(spread.kind, NodeKind::CurrentValue(_)) {
        return value_path(spread);
    }
    let above = i.checked_sub(1)?;
    let holder = cast::<StructLit>(site.path[above].shape)?;
    let id = site.path[i].head.id;
    let field = holder.fields.iter().find(|x| x.value.head.id == id)?;
    Some(format!("{}.{}", updated(site, above)?, field.name))
}

/// The hover of an `old`: the value that a field or a key has.
fn current_value(site: &Site, i: usize) -> Option<String> {
    let ty = site.named(site.path[i].head.pos).and_then(|x| x.ty);
    let ty = ty.or(site.value(site.path[i].head.id))?;
    let mut below = site.path[i].head.id;
    let mut place = String::new();
    for j in (0..i).rev() {
        let around = site.path[j];
        if let Some(of) = cast::<StructLit>(around.shape) {
            let field = of.fields.iter().find(|x| x.value.head.id == below);
            if let Some(field) = field.filter(|_| of.spread.is_some()) {
                let base = updated(site, j).map_or(String::new(), |x| x + ".");
                place = format!(" of `{base}{}`", field.name);
                break;
            }
        }
        if let Some(of) = cast::<MapLit>(around.shape) {
            let entry = of.entries.iter().find(|x| x.value.head.id == below);
            if let (Some(entry), Some(spread)) = (entry, of.spreads.first()) {
                let base = value_path(&spread.head);
                let base = base.map_or(String::new(), |x| format!(" of `{x}`"));
                let key = nomi_format::render_node(&entry.key);
                place = format!(" of the key `{key}`{base}");
                break;
            }
        }
        below = around.head.id;
    }
    Some(format!("the current value{place}, {}", a_type_of(site, ty)))
}

/// A punned `name:`, which is a label and a name.
fn pun(site: &Site) -> Option<Mark> {
    let own = site.path.iter().enumerate().rev();
    own.into_iter().find_map(|(i, x)| pun_in(site, i, x.shape))
}

fn pun_in(site: &Site, i: usize, of: &dyn Shape) -> Option<Mark> {
    let id = site.path[i].head.id;
    let is_pun =
        |value: &Node, pos: Pos| matches!(value.kind, NodeKind::Ident(_)) && value.head.pos == pos;
    let owner = |name: Option<&TypeExpr>, ty: Option<TypeId>| {
        if let Some(name) = name {
            return match by_name(site, name) {
                // A variant through a module is named as the text names it.
                Some((_, decl, true)) if !matches!(name.kind, TypeKind::QualifiedType(_)) => {
                    format!("`{}`", variant_name(site, decl))
                }
                _ => format!("`{}`", spelled(name)),
            };
        }
        let program = site.at.program;
        let target = program
            .elaboration
            .targets
            .get(&(site.at.file, id))
            .copied();
        match target.or(ty).filter(|x| is_struct(program, *x)) {
            Some(ty) => format!("`{}`", site.text(ty)),
            None => "an anonymous struct".to_string(),
        }
    };
    if let Some(x) = cast::<StructLit>(of) {
        let how = match x.spread {
            Some(_) => "replaced by",
            None => "filled from",
        };
        return x
            .fields
            .iter()
            .filter(|x| is_pun(&x.value, x.pos))
            .find_map(|field| {
                mark(site, field.pos, field.name.len(), || {
                    let of = owner(x.type_name.as_deref(), site.value(id));
                    pun_text(
                        site,
                        &field.name,
                        field.pos,
                        &format!("field `{}` of {of}, {how} the ", field.name),
                    )
                })
            });
    }
    if let Some(x) = cast::<StructPattern>(of) {
        // The fields of a variant are the names they bind, with no more said.
        if x.type_name
            .as_ref()
            .is_some_and(|x| by_name(site, x).is_some_and(|x| x.2))
        {
            return None;
        }
        let puns = x
            .fields
            .iter()
            .filter(|x| x.pattern.is_none() && x.binding == x.name && x.name_pos == x.binding_pos);
        return puns.into_iter().find_map(|field| {
            mark(site, field.name_pos, field.name.len(), || {
                let name = &field.name;
                let ty = local(site, field.name_pos)?.1;
                let ty = ty.map_or(String::new(), |x| format!(": {}", site.text(x)));
                let of = owner(x.type_name.as_deref(), site.matched(id));
                Some(format!(
                    "{}\n\nfield `{name}` of {of}, bound to a new binding `{name}`. `{name}:` is \
                     short for `{name}: {name}`.",
                    fence(&format!("{name}{ty}"))
                ))
            })
        });
    }
    let x = cast::<Call>(of)?;
    x.args.iter().find_map(|arg| {
        let NodeKind::NamedArg(named) = &arg.kind else {
            return None;
        };
        if !is_pun(&named.value, arg.head.pos) {
            return None;
        }
        mark(site, arg.head.pos, named.name.len(), || {
            let of = crate::site::callee_text(&x.func);
            let of = of.map_or(String::new(), |x| format!(" of `{x}`"));
            let label = format!("parameter `{}`{of}, from the ", named.name);
            pun_text(site, &named.name, arg.head.pos, &label)
        })
    })
}

/// The hover of a label that reads the name it is.
fn pun_text(site: &Site, name: &str, pos: Pos, label: &str) -> Option<String> {
    let program = site.at.program;
    let named = site.named(pos)?;
    let (word, line, ty) = match named.means {
        Means::Local(id) => {
            let of = program.locals[id];
            let word = match of.kind {
                LocalKind::Param => "parameter",
                LocalKind::Binding => "binding",
            };
            (word, Some(of.pos.line), named.ty.or(of.ty))
        }
        Means::Decl(decl) if program.decls[decl].kind == DeclKind::Once => {
            let of = &program.decls[decl];
            let line = (of.file == site.at.file).then_some(of.pos.line);
            let ty = site.value(site.path.last()?.head.id);
            ("`once` binding", line, named.ty.or(ty))
        }
        _ => return None,
    };
    let ty = ty.map_or(String::new(), |x| format!(": {}", site.text(x)));
    let line = line.map_or(String::new(), |x| format!(" (line {x})"));
    Some(format!(
        "{}\n\n{label}{word} `{name}`{line}. `{name}:` is short for `{name}: {name}`.",
        fence(&format!("{name}{ty}"))
    ))
}
