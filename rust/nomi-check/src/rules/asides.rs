//! What is said of a program's own files that is no error, beside what its
//! bodies say as they are checked: a type parameter that an interface value
//! stands for as well (docs/style.md).
//!
//! A type parameter qualifies when the function means the same without it.
//! It is one parameter's whole type and is named nowhere else in the
//! signature. It has one bound, an interface. The body names it only to call
//! that interface's functions that take one `self` and give none back, and
//! uses the parameter only as an argument, as the head of a pipe or in a
//! string. No call in the file passes the function type arguments.

use std::collections::HashSet;

use nomi_syntax::ast::{
    Binary, Call, FieldAccess, FuncDef, GenericType, GroupedExpr, Ident, NamedArg, Node, NodeKind,
    Param, SimpleType, StringInterp, TypeExpr, TypeIdent, TypeKind as Written, TypeParam, Unary,
    Unwrap, Visibility,
};
use nomi_syntax::lexer;
use nomi_syntax::shape::{cast, walk, Field};
use nomi_syntax::token::{Pos, Token, TokenKind};

use crate::arena::{DeclId, FileId, ParamId, TypeId};
use crate::aside::Aside;
use crate::declare::Declaring;
use crate::diagnostic::{Diagnostic, Edit, Fix, Problem};
use crate::print::spelled;
use crate::program::{Meaning, Means, Program, Shape};
use crate::source::{starts_at, Extent};
use crate::types::{FuncType, TypeKind};

use super::visibility::rank;
use super::{bare, At, Rules};

/// Puts what is said of `files` and of every `embed` in the order a check
/// prints it.
pub(crate) fn asides(declared: &mut Declaring<'_>, files: &[FileId]) {
    let sources = declared.sources;
    let own = |file: FileId| sources.is_held(file);
    for &file in files.iter().filter(|x| own(**x)) {
        Rules { declared, file }.interface_values();
        Rules { declared, file }.plainer_fixes();
    }
    let found = std::mem::take(&mut declared.program.asides);
    let mut found: Vec<Diagnostic> = found.into_values().collect();
    found.retain(|x| own(x.file) || matches!(&x.problem, Problem::Aside(x) if x.is_of_files()));
    let of_a_run = |x: &Diagnostic| matches!(&x.problem, Problem::Aside(x) if x.of_a_run());
    found.sort_by_key(|x| (x.file, x.pos));
    let (mut said, mut rest): (Vec<_>, Vec<_>) = found.into_iter().partition(of_a_run);
    rest.sort_by_cached_key(|x| (sources[x.file].module.to_string() + ".nomi", x.pos));
    said.append(&mut rest);
    declared.program.warnings = said;
}

/// A type parameter that may be written as an interface value.
struct Candidate<'a> {
    function: &'a FuncDef,
    /// Where the function's name is.
    named: Pos,
    param: &'a TypeParam,
    /// The parameter whose type it is.
    value: &'a Param,
    in_where: bool,
    bound: String,
    /// The interface as the bound names it, which calls its functions.
    owner: String,
    /// Where the body calls them by the type parameter.
    calls: Vec<Pos>,
}

/// How many times `ty` names `name`.
fn mentions(ty: &TypeExpr, name: &str) -> usize {
    let mut count = 0;
    walk(ty.view(), &mut |_, x| {
        let named = cast::<SimpleType>(x).map(|x| &x.name);
        let named = named.or_else(|| cast::<GenericType>(x).map(|x| &x.name));
        let named = named.or_else(|| cast::<TypeIdent>(x).map(|x| &x.name));
        count += usize::from(named.is_some_and(|x| **x == *name));
        true
    });
    count
}

/// The names of the functions that a call in `tree` passes type arguments.
fn called_with_types(tree: &[Node]) -> HashSet<&str> {
    let mut out = HashSet::new();
    super::every(tree, &mut |at| {
        let call = cast::<Call>(at.shape).filter(|x| !x.type_args.is_empty());
        match call.map(|x| &x.func.kind) {
            Some(NodeKind::Ident(x)) => out.insert(&*x.name),
            Some(NodeKind::FieldAccess(x)) => out.insert(&*x.field.kind.name),
            _ => false,
        };
    });
    out
}

impl<'a> Rules<'_, 'a> {
    fn interface_values(&mut self) {
        let tree = self.tree();
        let mut found = Vec::new();
        for node in tree {
            let (generics, items): (&[TypeParam], &[Node]) = match &node.kind {
                NodeKind::FuncDef(x) => {
                    found.extend(self.candidates(node, x, &[], x.visibility));
                    continue;
                }
                NodeKind::ImplBlock(x) if x.interface.is_none() => (&x.generics, &x.items),
                NodeKind::StructDef(x) => (&x.type_params, &x.items),
                NodeKind::EnumDef(x) => (&x.type_params, &x.items),
                NodeKind::TypeDef(x) => (&x.type_params, &x.items),
                NodeKind::ExternType(x) => (&x.type_params, &x.items),
                _ => continue,
            };
            for item in items {
                if let NodeKind::FuncDef(x) = &item.kind {
                    found.extend(self.candidates(item, x, generics, Visibility::Private));
                }
            }
        }
        if found.is_empty() {
            return;
        }
        let explicit = called_with_types(tree);
        let tokens = lexer::lex(self.declared.sources[self.file].text.as_bytes());
        for x in found {
            if explicit.contains(&*x.function.name) {
                continue;
            }
            let Some(edits) = x.edits(&tokens) else {
                continue;
            };
            let what = Aside::AsInterface {
                param: x.param.name.clone(),
                value: x.value.name.clone(),
                bound: x.bound.as_str().into(),
            };
            let fix = Fix::new(format!("Write `{}: {}`", x.value.name, x.bound), edits);
            let at = Extent::of_name(x.param.pos, &x.param.name);
            let file = self.file;
            let program = &mut *self.declared.program;
            program.aside(file, at, what, None, Some(fix));
        }
    }

    /// The type parameters of the function `node` that qualify. `outer` are
    /// those of the type around it, and `level` is who sees its signature.
    fn candidates(
        &self,
        node: &'a Node,
        x: &'a FuncDef,
        outer: &'a [TypeParam],
        level: Visibility,
    ) -> Vec<Candidate<'a>> {
        let decl = self.declared.by_node.get(&(self.file, node.head.id));
        let meaning = decl.map(|&x| self.program().meaning(x));
        let (Some(Meaning::Function(of)), false) = (meaning, x.export) else {
            return Vec::new();
        };
        let Some(of) = self.program().types.as_func(of.ty) else {
            return Vec::new();
        };
        let names: Vec<&str> = outer
            .iter()
            .chain(&x.type_params)
            .map(|x| &*x.name)
            .collect();
        let params = x.type_params.iter();
        let found = params.filter_map(|param| {
            let mut found = self.candidate(x, param, of, (&names, level))?;
            found.named = node.head.pos;
            Some(found)
        });
        found.collect()
    }

    fn candidate(
        &self,
        x: &'a FuncDef,
        param: &'a TypeParam,
        ty: &FuncType,
        (names, level): (&[&str], Visibility),
    ) -> Option<Candidate<'a>> {
        let name = &*param.name;
        let body = x.body.as_ref()?;
        let once = names.iter().filter(|x| **x == name).count() == 1;
        if param.default.is_some() || !once || ty.params.len() != x.params.len() {
            return None;
        }
        let of_it = x.where_clauses.iter().filter(|x| *x.name == *name);
        let of_it = of_it.flat_map(|x| &x.bounds);
        let mut bounds = param.bounds.iter().chain(of_it);
        let (Some(bound), None) = (bounds.next(), bounds.next()) else {
            return None;
        };
        let inline = x.type_params.iter().flat_map(|x| &x.bounds);
        let wheres = x.where_clauses.iter().flat_map(|x| &x.bounds);
        let others = inline.chain(wheres).chain(x.return_type_expr.as_deref());
        if others.map(|x| mentions(x, name)).sum::<usize>() != 0 {
            return None;
        }
        if names.iter().any(|x| mentions(bound, x) != 0) {
            return None;
        }
        let typed = |x: &Param| {
            x.type_annotation
                .as_deref()
                .map_or(0, |x| mentions(x, name))
        };
        let mut takes = x.params.iter().enumerate().filter(|x| typed(x.1) != 0);
        let (Some((at, value)), None) = (takes.next(), takes.next()) else {
            return None;
        };
        let whole = value.type_annotation.as_deref().map(|x| &x.kind);
        let whole = matches!(whole, Some(Written::SimpleType(x)) if *x.name == *name);
        let plain = value.destructure.is_none() && value.default.is_none() && !value.type_only;
        if !whole || !plain {
            return None;
        }
        let program = self.program();
        let &TypeKind::Param(id) = program.types.kind(ty.params[at]) else {
            return None;
        };
        let wheres = ty.wheres.iter().filter(|x| x.0 == id);
        let inline = &program.types.params[id].bounds;
        let mut bounds: Vec<TypeId> = wheres.flat_map(|x| x.1.iter().copied()).collect();
        bounds.extend(inline);
        bounds.dedup();
        let [only] = bounds[..] else {
            return None;
        };
        let (interface, _) = program.types.as_named(only)?;
        let owner = match &bound.kind {
            Written::QualifiedType(x) => {
                let (_, member) = crate::scope::head_name(&x.member)?;
                format!("{}.{member}", x.module)
            }
            _ => crate::scope::head_name(bound)?.1,
        };
        let called = program.text(program.decls[interface].name);
        let bare = matches!(bound.kind, Written::SimpleType(_));
        if !owner.ends_with(called) || bare && takes_itself(program, interface) {
            return None;
        }
        if self.names_type_below(bound, level) {
            return None;
        }
        let mut walk = Uses {
            rules: self,
            name,
            id,
            interface,
            value,
            calls: Vec::new(),
        };
        let fits = body.kind.stmts.iter().all(|x| walk.fits(At::node(x), None));
        fits.then_some(Candidate {
            function: x,
            named: Pos::default(),
            param,
            value,
            in_where: param.bounds.is_empty(),
            bound: spelled(bound),
            owner,
            calls: walk.calls,
        })
    }

    /// Whether `ty` names a type of this file's scope that fewer files see
    /// than see what is of `level`.
    fn names_type_below(&self, ty: &TypeExpr, level: Visibility) -> bool {
        let program = self.program();
        let names = &program.module_scope(self.file).names;
        let mut below = false;
        walk(ty.view(), &mut |_, x| {
            let name = cast::<SimpleType>(x).map(|x| &x.name);
            let name = name.or_else(|| cast::<GenericType>(x).map(|x| &x.name));
            let decl = name.and_then(|x| names.get(&program.names.find(x)?));
            if let Some(decl) = decl.and_then(|x| x.target.decl()) {
                let of = &program.decls[decl];
                below |= of.kind.is_type() && rank(of.visibility) < rank(level);
            }
            x.name() != "QualifiedType"
        });
        below
    }

    /// Gives each call whose `Option` a `must` unwraps the change to the
    /// function that gives the value itself.
    fn plainer_fixes(&mut self) {
        let mut fixes = Vec::new();
        let mut grouped = None;
        super::every(self.tree(), &mut |at| {
            if let Some(x) = cast::<GroupedExpr>(at.shape) {
                grouped = at.head().zip(Some(x.expr.head.id));
                return;
            }
            let Some(x) = cast::<Unwrap>(at.shape) else {
                return;
            };
            let (Some(head), NodeKind::Call(call)) = (at.head(), &bare(&x.expr).kind) else {
                return;
            };
            let NodeKind::FieldAccess(callee) = &call.func.kind else {
                return;
            };
            let group = grouped.filter(|x| x.1 == head.id).map(|x| x.0.span);
            fixes.push((head.pos, &*x.expr, &*callee.object, group));
        });
        let file = self.file;
        let program = &mut *self.declared.program;
        for (must, operand, owner, group) in fixes {
            let start = starts_at(owner);
            let Some(found) = program.asides.get(&(file, start)) else {
                continue;
            };
            let Problem::Aside(what) = &found.problem else {
                continue;
            };
            let Aside::Plainer {
                subtype,
                function,
                named: true,
                ..
            } = **what
            else {
                continue;
            };
            let (subtype, function) = (program.text(subtype), program.text(function));
            let title = format!("Call `{subtype}.{function}` and drop the `must`");
            let from = group.map_or(must, |x| x.start);
            let mut edits = vec![
                Edit::new(from, starts_at(operand), String::new()),
                Edit::new(start, owner.head.span.end, subtype.to_string()),
            ];
            if let Some(group) = group {
                edits.push(Edit::new(operand.head.span.end, group.end, String::new()));
            }
            if let Some(found) = program.asides.get_mut(&(file, start)) {
                found.fix = Some(Fix::new(title, edits));
            }
        }
    }
}

/// Whether the arguments that a bare `interface` leaves out are the
/// implementing type, as those of `Add` are.
fn takes_itself(program: &Program, interface: DeclId) -> bool {
    let Some(of) = program.type_decl(interface) else {
        return false;
    };
    let Shape::Interface { self_param, .. } = of.shape else {
        return false;
    };
    let mut defaults = of.params.iter().map(|&x| program.types.params[x].default);
    defaults.any(|x| {
        let kind = x.map(|x| program.types.kind(x));
        matches!(kind, Some(TypeKind::Param(x)) if *x == self_param)
    })
}

fn holds(program: &Program, ty: TypeId, param: ParamId) -> bool {
    let mut found = false;
    program.types.walk(ty, &mut |x| {
        found |= matches!(x, TypeKind::Param(x) if *x == param);
    });
    found
}

/// A walk over a body for what an interface value could not do.
struct Uses<'r, 'd, 'a> {
    rules: &'r Rules<'d, 'a>,
    name: &'a str,
    id: ParamId,
    interface: DeclId,
    value: &'a Param,
    calls: Vec<Pos>,
}

impl<'a> Uses<'_, '_, 'a> {
    fn fits(&mut self, at: At<'a>, parent: Option<At<'a>>) -> bool {
        let shape = at.shape;
        let own = |name: &str| *name == *self.name;
        if cast::<TypeIdent>(shape).is_some_and(|x| own(&x.name)) {
            let head = at.head();
            let callee = parent.and_then(|x| cast::<FieldAccess>(x.shape));
            let callee = callee.filter(|x| head.is_some_and(|y| x.object.head.id == y.id));
            if !callee.is_some_and(|x| self.callable(&x.field.kind.name)) {
                return false;
            }
            self.calls.extend(head.map(|x| x.pos));
        } else if cast::<SimpleType>(shape).is_some_and(|x| own(&x.name))
            || cast::<GenericType>(shape).is_some_and(|x| own(&x.name))
        {
            return false;
        } else if let Some(x) = cast::<FuncDef>(shape) {
            if x.type_params.iter().any(|x| own(&x.name)) {
                return false;
            }
        } else if cast::<Ident>(shape).is_some_and(|x| x.name == self.value.name) {
            if self.is_value(at) && !parent.is_some_and(|x| passes(x, at)) {
                return false;
            }
        } else if let Some(x) = cast::<Binary>(shape) {
            if x.op.0 != "|>" && (self.holds(&x.left) || self.holds(&x.right)) {
                return false;
            }
        } else if cast::<Unary>(shape).is_some_and(|x| self.holds(&x.right)) {
            return false;
        }
        let around = if at.head().is_some() {
            Some(at)
        } else {
            parent
        };
        let mut fits = true;
        at.below(&mut |x| fits = fits && self.fits(x, around));
        fits
    }

    fn is_value(&self, at: At<'a>) -> bool {
        let program = self.rules.program();
        let read = at.head().and_then(|x| {
            let read = program.uses.get(&(self.rules.file, x.pos))?;
            match read.means {
                Means::Local(local) => Some(program.locals[local].pos),
                _ => None,
            }
        });
        read == Some(self.value.pos)
    }

    fn holds(&self, node: &Node) -> bool {
        let program = self.rules.program();
        let ty = program.values.get(&(self.rules.file, bare(node).head.id));
        ty.is_some_and(|&ty| holds(program, ty, self.id))
    }

    /// Whether the interface's function `name` can be called for a value of
    /// the interface's type: it takes one `self`, and has no other.
    fn callable(&self, name: &str) -> bool {
        let program = self.rules.program();
        let name = program.names.find(name);
        let member = name.and_then(|x| program.members.get(&(self.interface, x)));
        let member = member.and_then(|&x| program.member(x));
        let shape = program.type_decl(self.interface).map(|x| &x.shape);
        let (Some(member), Some(&Shape::Interface { self_param, .. })) = (member, shape) else {
            return false;
        };
        let mut selves = 0;
        for &param in &member.params {
            if matches!(program.types.kind(param), TypeKind::Param(x) if *x == self_param) {
                selves += 1;
            } else if holds(program, param, self_param) {
                return false;
            }
        }
        selves == 1 && !member.ret.is_some_and(|x| holds(program, x, self_param))
    }
}

/// Whether `parent` uses `at` as an argument, as the head of a pipe or in a
/// string.
fn passes(parent: At<'_>, at: At<'_>) -> bool {
    let is = |node: &Node| at.head().is_some_and(|x| x.id == node.head.id);
    if let Some(x) = cast::<Call>(parent.shape) {
        return !is(&x.func);
    }
    if let Some(x) = cast::<Binary>(parent.shape) {
        return x.op.0 == "|>" && is(&x.left);
    }
    cast::<NamedArg>(parent.shape).is_some() || cast::<StringInterp>(parent.shape).is_some()
}

/// Whether a token is layout or a comment.
fn trivial(x: &Token<'_>) -> bool {
    matches!(
        x.kind,
        TokenKind::Newline | TokenKind::BlankLine | TokenKind::Comment | TokenKind::DocComment
    )
}

fn token_at(tokens: &[Token<'_>], pos: Pos) -> Option<usize> {
    tokens.binary_search_by_key(&pos, |x| x.pos).ok()
}

/// How much deeper in brackets the text after `x` is.
fn deeper(x: &Token<'_>) -> i32 {
    match &*x.text {
        "<" => 1,
        ">" => -1,
        ">>" => -2,
        _ => 0,
    }
}

impl Candidate<'_> {
    /// The changes that take the type parameter out, in the order of the
    /// text.
    fn edits(&self, tokens: &[Token<'_>]) -> Option<Vec<Edit>> {
        let mut edits = vec![self.out_of_list(tokens)?];
        if self.in_where {
            edits.push(self.out_of_where(tokens)?);
        }
        let written = self.value.type_annotation.as_deref()?.head.pos;
        let len = self.param.name.len();
        let named = |at: Pos, text: &str| Edit::new(at, at.right(len), text.to_string());
        edits.push(named(written, &self.bound));
        edits.extend(self.calls.iter().map(|&x| named(x, &self.owner)));
        edits.sort_by_key(|x| x.start);
        let apart = edits.windows(2).all(|x| x[0].end <= x[1].start);
        apart.then_some(edits)
    }

    /// Takes it out of the `<…>` after the function's name, or the whole
    /// list when nothing else is in it.
    fn out_of_list(&self, tokens: &[Token<'_>]) -> Option<Edit> {
        let at = token_at(tokens, self.param.pos)?;
        let open = token_at(tokens, self.named)? + 1;
        if open >= at || tokens[open].text != "<" {
            return None;
        }
        let mut depth = 0;
        let mut commas = Vec::new();
        let mut close = None;
        for (i, x) in tokens.iter().enumerate().skip(open) {
            depth += deeper(x);
            if x.text == "," && depth == 1 {
                commas.push(i);
            }
            if depth <= 0 {
                close = Some(i).filter(|_| x.text == ">");
                break;
            }
        }
        let close = close?;
        if let Some(&last) = commas.last() {
            // A comma before the end separates nothing.
            if tokens[last + 1..close].iter().all(trivial) {
                commas.pop();
            }
        }
        if commas.is_empty() {
            let (start, end) = (tokens[open].pos, tokens[close].finish());
            return Some(Edit::new(start, end, String::new()));
        }
        out_of(tokens, at, &commas, close)
    }

    /// Takes its entry out of the `where` clause, or the whole clause when
    /// nothing else is in it.
    fn out_of_where(&self, tokens: &[Token<'_>]) -> Option<Edit> {
        let mut entries = self.function.where_clauses.iter();
        let entry = entries.rfind(|x| x.name == self.param.name)?;
        let at = token_at(tokens, entry.pos)?;
        let mut depth = 0;
        let mut keyword = None;
        for (i, x) in tokens[..at].iter().enumerate().rev() {
            depth += deeper(x);
            if x.kind == TokenKind::Where && depth == 0 {
                keyword = Some(i);
                break;
            }
            if matches!(x.kind, TokenKind::LBrace | TokenKind::Fn) {
                return None;
            }
        }
        let keyword = keyword?;
        let mut depth = 0;
        let mut commas = Vec::new();
        let mut end = None;
        for (i, x) in tokens.iter().enumerate().skip(keyword + 1) {
            depth += deeper(x);
            match &*x.text {
                "(" | "[" => depth += 1,
                ")" | "]" => depth -= 1,
                "," if depth == 0 => commas.push(i),
                _ => {}
            }
            let ends = matches!(
                x.kind,
                TokenKind::Newline | TokenKind::Comment | TokenKind::Semicolon | TokenKind::Eof
            );
            // The clause ends with its header's line.
            if depth == 0 && ends {
                end = Some(i);
                break;
            }
        }
        let end = end?;
        if commas.is_empty() {
            let before = tokens[..keyword].iter().rfind(|x| !trivial(x))?;
            let text = match tokens[end].kind {
                TokenKind::Comment => " ",
                _ => "",
            };
            let (start, end) = (before.finish(), tokens[end].pos);
            return Some(Edit::new(start, end, text.to_string()));
        }
        out_of(tokens, at, &commas, end)
    }
}

/// Takes the entry at the token `at` out of a list with `commas` that ends
/// before the token `end`: up to the next entry, or from the comma before it
/// when it is the last.
fn out_of(tokens: &[Token<'_>], at: usize, commas: &[usize], end: usize) -> Option<Edit> {
    let edit = |start, end| Some(Edit::new(start, end, String::new()));
    if let Some(&after) = commas.iter().find(|x| **x >= at) {
        let mut next = tokens.iter().enumerate().skip(after + 1);
        let next = next.find(|(i, x)| *i >= end || !trivial(x))?.1;
        return edit(tokens[at].pos, next.pos);
    }
    let last = tokens[at..end].iter().rfind(|x| !trivial(x))?;
    edit(tokens[*commas.last()?].pos, last.finish())
}
