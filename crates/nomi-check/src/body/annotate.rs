//! The annotation that makes one type of values that are joined.
//!
//! Where nothing says which way a value flows, two types must be one, so two
//! lists that are added, two that are spread, the branches of an `if` and the
//! items of a list are refused when they differ, even where both would be
//! values of a third type. An annotation says the way, and the help writes it:
//! ``annotate the binding: `mine: List<(Route, Handler)> = ...` ``.
//!
//! The type is found by going over the two together. Where they differ it is
//! an alias that the file can name and that both parts are values of. One that
//! the function's signature names comes before others, and of several nothing
//! is said. Where there is none, it is the same question of the parts of a
//! list, a map, a tuple or what a function gives, and then the one of the two
//! that the other is a value of. When no type is found so, it is the type of
//! one side. A type is said only when the values check against it.

use nomi_syntax::ast::{
    Binding, FuncDef, Head, ListLit, Node, NodeKind, QualifiedType, SimpleType,
};
use nomi_syntax::shape::{cast, walk, Field};

use super::block::ungrouped;
use super::names::Found;
use super::{Checker, Mode, Ty};
use crate::arena::{DeclId, TypeId};
use crate::diagnostic::{Edit, Fix};
use crate::known::Item;
use crate::program::{Means, Shape, Target};
use crate::table::HashSet;
use crate::types::TypeKind;

/// A type, as the file writes it.
#[derive(Clone)]
struct Written {
    text: String,
    ty: TypeId,
}

/// What the types `parts` are written as, and the types.
fn apart(parts: Vec<Written>) -> (Vec<String>, Vec<TypeId>) {
    parts.into_iter().map(|x| (x.text, x.ty)).unzip()
}

/// Several aliases would do, and nothing says which.
struct Ambiguous;

type Join = Result<Option<Written>, Ambiguous>;

/// The values that are to have one type.
pub(super) enum Joined<'a> {
    /// The branches of an `if` or a `case`.
    Branches(&'a Node),
    /// The items of a list.
    Items(&'a ListLit),
    /// Each of these, with its type.
    Each {
        values: Vec<(&'a Node, TypeId)>,
        /// Of values spread in a literal, whose elements differ: the kind of
        /// the literal, its items, and the element that is asked for.
        spread: Option<(Item, &'a [Node], Ty)>,
    },
}

/// What the file can write a type by.
struct Names {
    aliases: Vec<Written>,
    modules: Vec<String>,
    /// The types that the signature of the function names.
    signed: HashSet<String>,
}

impl<'a> Checker<'_, 'a> {
    /// Adds the annotation that makes one type of an `a` and a `b` to what was
    /// said last, where that came after the first `said` problems and has no
    /// help of its own.
    pub(super) fn help_to_annotate(&mut self, said: usize, of: &Joined<'a>, a: TypeId, b: TypeId) {
        let problems = &self.declared.program.diagnostics;
        let unhelped = problems.len() > said && problems.last().is_some_and(|x| x.help.is_empty());
        if !unhelped || self.body.is_trial || self.open(a) || self.open(b) {
            return;
        }
        let names = self.names_of_types();
        let Some((found, mut bindings)) = self.annotation(&names, of, a, b) else {
            return;
        };
        let text = &found.text;
        let mut seen = HashSet::default();
        bindings.retain(|x| seen.insert(x.0.id));
        let help = |(_, x): &(&Head, &Binding)| {
            format!("annotate the binding: `{}: {text} = ...`", x.name)
        };
        let help: Vec<String> = match &bindings[..] {
            [] => vec![format!(
                "bind the value with an annotation: `value: {text} = ...`"
            )],
            all => all.iter().map(help).collect(),
        };
        let fix = match &bindings[..] {
            [(head, x)] => {
                let at = head.pos.right(x.name.len());
                let edit = Edit::new(at, at, format!(": {text}"));
                Some(Fix::new(
                    format!("Annotate `{}` as `{text}`", x.name),
                    vec![edit],
                ))
            }
            _ => None,
        };
        if let Some(last) = self.program().diagnostics.last_mut() {
            last.help = help;
            last.fix = fix;
        }
    }

    /// [`Checker::help_to_annotate`] what `x`, a literal of a `kind`, spreads,
    /// whose elements are of the types `differ`.
    pub(super) fn help_to_annotate_spreads(
        &mut self,
        said: usize,
        x: &'a ListLit,
        kind: Item,
        differ: (TypeId, TypeId),
    ) {
        let values = x.spreads.iter().map(|x| {
            let ty = self.quietly(|c| c.expr(&x.head).map(|x| c.resolved(x)));
            Some((&*x.head, ty?))
        });
        if let Some(values) = values.collect::<Option<Vec<_>>>() {
            let spread = Some((kind, &x.items[..], None));
            let of = Joined::Each { values, spread };
            self.help_to_annotate(said, &of, differ.0, differ.1);
        }
    }

    /// The type to write, and the bindings to write it at.
    fn annotation(
        &mut self,
        names: &Names,
        of: &Joined<'a>,
        a: TypeId,
        b: TypeId,
    ) -> Option<(Written, Vec<(&'a Head, &'a Binding)>)> {
        let joined = self.join(names, a, b).ok()?;
        let joined = joined.map(|x| self.whole_of(of, x)).unwrap_or(None);
        if let Some(found) = &joined {
            if let Some(at) = self.checks_as(of, found.ty) {
                return Some((found.clone(), at));
            }
        }
        let mut found = Vec::new();
        for side in [a, b] {
            let side = self.spell(names, side).and_then(|x| self.whole_of(of, x));
            let side = side.filter(|x| joined.as_ref().is_none_or(|y| y.text != x.text));
            if let Some(side) = side {
                let at = self.checks_as(of, side.ty);
                found.extend(at.map(|at| (side, at)));
            }
        }
        found.pop().filter(|_| found.is_empty())
    }

    /// The type of what is annotated, whose parts are of the type `part`.
    fn whole_of(&mut self, of: &Joined<'a>, part: Written) -> Option<Written> {
        let kind = match of {
            Joined::Items(_) => Item::List,
            Joined::Each {
                spread: Some(x), ..
            } => x.0,
            _ => return Some(part),
        };
        let ty = self.std(kind, &[part.ty])?;
        let name = self.text(self.name_of(self.known(kind)?));
        let text = format!("{name}<{}>", part.text);
        Some(Written { text, ty })
    }

    /// The bindings to annotate as a `ty` for the values to have that type.
    /// None when that does not check.
    fn checks_as(&mut self, of: &Joined<'a>, ty: TypeId) -> Option<Vec<(&'a Head, &'a Binding)>> {
        match of {
            Joined::Branches(of) => {
                let of = ungrouped(of);
                let fits = self.is_when_asked(of, ty);
                let own = |_: &Head, x: &Binding| ungrouped(&x.value).head.id == of.head.id;
                fits.then(|| self.binding_that(own).into_iter().collect())
            }
            Joined::Items(of) => {
                let item = self.args_of(ty, Item::List)?.first().copied()?;
                let fits = of.items.iter().all(|x| self.is_when_asked(x, item));
                let own = |_: &Head, x: &Binding| match &ungrouped(&x.value).kind {
                    NodeKind::ListLit(x) => std::ptr::eq(&**x, *of),
                    _ => false,
                };
                fits.then(|| self.binding_that(own).into_iter().collect())
            }
            Joined::Each { values, spread } => {
                if let &Some((kind, items, element)) = spread {
                    let own = self.args_of(ty, kind)?.first().copied()?;
                    let is_asked = element.is_none_or(|x| self.resolved(x) == own);
                    if !is_asked || !items.iter().all(|x| self.is_when_asked(x, own)) {
                        return None;
                    }
                }
                let mut out = Vec::new();
                for &(node, have) in values {
                    if self.resolved(have) != ty {
                        let binding = self.binding_read(node)?;
                        if !self.is_when_asked(&binding.1.value, ty) {
                            return None;
                        }
                        out.push(binding);
                    }
                }
                (!out.is_empty()).then_some(out)
            }
        }
    }

    /// Whether `node` checks as a value of `ty` where one is asked for.
    fn is_when_asked(&mut self, node: &'a Node, ty: TypeId) -> bool {
        let before = std::mem::replace(&mut self.body.is_trial, true);
        let fits = self.quietly(|c| {
            let said = c.program().diagnostics.len();
            let have = c.expr_wanting(node, Some(ty));
            let fits = have.is_some_and(|x| c.unify(Mode::Assign, ty, x));
            fits && c.program().diagnostics.len() == said
        });
        self.body.is_trial = before;
        fits
    }

    /// The binding without an annotation that `node`, a name, reads.
    fn binding_read(&mut self, node: &'a Node) -> Option<(&'a Head, &'a Binding)> {
        let node = ungrouped(node);
        let (NodeKind::Ident(name), Some(Means::Local(local))) =
            (&node.kind, self.meaning_at(node.head.pos))
        else {
            return None;
        };
        let pos = self.program().locals[local].pos;
        self.binding_that(|head, x| head.pos == pos && x.name == name.name)
    }

    /// The one binding without an annotation that `is` holds of.
    fn binding_that(
        &self,
        is: impl Fn(&Head, &Binding) -> bool,
    ) -> Option<(&'a Head, &'a Binding)> {
        self.syntax_that(|head, x: &Binding| x.type_annotation.is_none() && is(head, x))
    }

    /// The names that the file has for types.
    fn names_of_types(&mut self) -> Names {
        let mut out = Names {
            aliases: Vec::new(),
            modules: Vec::new(),
            signed: HashSet::default(),
        };
        let (file, sources) = (self.file(), self.declared.sources);
        let program = &self.declared.program;
        let alias = |target: Target| {
            let Shape::Alias { target } = program.type_decl(target.decl()?)?.shape else {
                return None;
            };
            let is_one = !matches!(program.types.kind(target), TypeKind::Conjunction(_));
            (is_one && !program.types.has_params(target)).then_some(target)
        };
        for (&name, of) in &program.module_scope(file).names {
            let name = program.text(name);
            if let Some(ty) = alias(of.target) {
                let text = name.to_string();
                out.aliases.push(Written { text, ty });
            }
            let Target::Module(home) = of.target else {
                continue;
            };
            out.modules.push(name.to_string());
            for (&member, of) in &program.module_scope(home).names {
                let seen = !of.imported && program.sees(sources, file, of.visibility, home);
                if let Some(ty) = alias(of.target).filter(|_| seen) {
                    let text = format!("{name}.{}", program.text(member));
                    out.aliases.push(Written { text, ty });
                }
            }
        }
        out.aliases.sort_by(|a, b| a.text.cmp(&b.text));
        out.modules.sort();
        let of = self.body.function.and_then(|x| program.decls[x].node);
        let of = of.and_then(|id| self.syntax_that(|head, _: &FuncDef| head.id == id));
        if let Some((_, of)) = of {
            let params = of.params.iter().filter_map(|x| x.type_annotation.as_ref());
            for ty in params.chain(&of.return_type_expr) {
                walk(ty.view(), &mut |_, shape| {
                    if let Some(x) = cast::<SimpleType>(shape) {
                        out.signed.insert(x.name.to_string());
                    } else if let Some(x) = cast::<QualifiedType>(shape) {
                        let member = crate::print::spelled(&x.member);
                        out.signed.insert(format!("{}.{member}", x.module));
                    }
                    true
                });
            }
        }
        out
    }

    /// `ty` as the file writes it. None when it has no name for a part of it.
    fn spell(&mut self, names: &Names, ty: TypeId) -> Option<Written> {
        let ty = self.resolved(ty);
        let all = |c: &mut Self, items: &[TypeId]| -> Option<String> {
            let items = items.iter().map(|&x| Some(c.spell(names, x)?.text));
            Some(items.collect::<Option<Vec<_>>>()?.join(", "))
        };
        let text = match self.kind(ty).clone() {
            TypeKind::Tuple(items) if items.is_empty() => "Unit".to_string(),
            TypeKind::Tuple(items) => format!("({})", all(self, &items)?),
            TypeKind::Func(f) if f.defaults == 0 && f.wheres.is_empty() => {
                let ret = self.spell(names, f.ret)?.text;
                let ret = match self.kind(f.ret) {
                    TypeKind::Func(_) => format!("({ret})"),
                    _ => ret,
                };
                format!("({}) -> {ret}", all(self, &f.params)?)
            }
            TypeKind::Named(decl, args) => {
                let name = self.name_here(names, decl)?;
                match args.is_empty() {
                    true => name,
                    false => format!("{name}<{}>", all(self, &args)?),
                }
            }
            _ => return None,
        };
        Some(Written { text, ty })
    }

    /// The name that `decl` has in the file, its own or below a module's.
    fn name_here(&self, names: &Names, decl: DeclId) -> Option<String> {
        let name = self.text(self.name_of(decl));
        if matches!(self.find(name), Some(Found::Decl(x)) if x == decl) {
            return Some(name.to_string());
        }
        let program = &self.declared.program;
        let sources = self.declared.sources;
        let mut modules = names.modules.iter();
        let module = modules.find(|module| {
            let Some(Found::Module(home)) = self.find(module) else {
                return false;
            };
            let names = &program.module_scope(home).names;
            let of = names.get(&self.name_of(decl));
            of.is_some_and(|x| {
                x.target.decl() == Some(decl)
                    && program.sees(sources, self.file(), x.visibility, home)
            })
        });
        Some(format!("{}.{name}", module?))
    }

    /// A type that an `a` and a `b` are both values of.
    fn join(&mut self, names: &Names, a: TypeId, b: TypeId) -> Join {
        let (a, b) = (self.resolved(a), self.resolved(b));
        if a == b {
            return Ok(self.spell(names, a));
        }
        let mut fit = Vec::new();
        for alias in &names.aliases {
            if self.would(Mode::Assign, alias.ty, a) && self.would(Mode::Assign, alias.ty, b) {
                fit.push(alias);
            }
        }
        if fit.iter().any(|x| names.signed.contains(&x.text)) {
            fit.retain(|x| names.signed.contains(&x.text));
        }
        match fit[..] {
            [] => {}
            [only] => return Ok(Some(only.clone())),
            _ => return Err(Ambiguous),
        }
        if let Some(found) = self.join_parts(names, a, b)? {
            return Ok(Some(found));
        }
        let to_a = self.would(Mode::Assign, a, b);
        let to_b = self.would(Mode::Assign, b, a);
        Ok(match (to_a, to_b) {
            (true, false) => self.spell(names, a),
            (false, true) => self.spell(names, b),
            _ => None,
        })
    }

    /// [`Checker::join`] of each part of two lists, maps, tuples or functions.
    /// The parameters of two functions must be the same.
    fn join_parts(&mut self, names: &Names, a: TypeId, b: TypeId) -> Join {
        let (one, other) = (self.kind(a).clone(), self.kind(b).clone());
        let parts = match (&one, &other) {
            (TypeKind::Named(x, of), TypeKind::Named(y, with)) if x == y => {
                let known = self.program().known.item(*x);
                if !matches!(known, Some(Item::List | Item::Map)) {
                    return Ok(None);
                }
                let Some(parts) = self.join_each(names, of, with)? else {
                    return Ok(None);
                };
                let (texts, types) = apart(parts);
                let name = self.text(self.name_of(*x));
                let text = format!("{name}<{}>", texts.join(", "));
                let ty = self.program().types.named(*x, &types);
                return Ok(Some(Written { text, ty }));
            }
            (TypeKind::Tuple(of), TypeKind::Tuple(with)) if of.len() == with.len() => {
                match self.join_each(names, of, with)? {
                    Some(x) => x,
                    None => return Ok(None),
                }
            }
            (TypeKind::Func(f), TypeKind::Func(g)) => {
                let plain = [f, g]
                    .iter()
                    .all(|x| x.defaults == 0 && x.wheres.is_empty());
                if !plain || f.params != g.params {
                    return Ok(None);
                }
                let params = f.params.iter().map(|&x| Some(self.spell(names, x)?.text));
                let Some(params) = params.collect::<Option<Vec<_>>>() else {
                    return Ok(None);
                };
                let Some(ret) = self.join(names, f.ret, g.ret)? else {
                    return Ok(None);
                };
                let text = format!("({}) -> {}", params.join(", "), ret.text);
                let ty = self.program().types.func(&f.params, ret.ty);
                return Ok(Some(Written { text, ty }));
            }
            _ => return Ok(None),
        };
        let (texts, types) = apart(parts);
        let text = format!("({})", texts.join(", "));
        let ty = self.program().types.tuple(&types);
        Ok(Some(Written { text, ty }))
    }

    /// The parts that each pair of `of` and `with` joins as.
    fn join_each(
        &mut self,
        names: &Names,
        of: &[TypeId],
        with: &[TypeId],
    ) -> Result<Option<Vec<Written>>, Ambiguous> {
        let mut parts = Vec::new();
        for (&a, &b) in of.iter().zip(with) {
            let Some(part) = self.join(names, a, b)? else {
                return Ok(None);
            };
            parts.push(part);
        }
        Ok(Some(parts))
    }
}
