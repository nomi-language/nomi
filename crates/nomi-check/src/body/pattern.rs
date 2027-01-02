//! Patterns: what each takes apart, and the names it binds.

use nomi_syntax::ast::TypeKind as Written;
use nomi_syntax::ast::{
    AsPattern, EnumPattern, ListPattern, Node, NodeKind, StructPattern, StructPatternField,
    TypeExpr, VariantKind,
};
use nomi_syntax::token::Pos;

use crate::arena::{DeclId, TypeId};
use crate::declare::annotation::Bare;
use crate::diagnostic::{Edit, Fix, Matched, Problem};
use crate::elaborate::{Pattern, Step};
use crate::infer::Mode;
use crate::known::Item;
use crate::misfit::Misfit;
use crate::mispattern::Mispattern;
use crate::misshapen::{Misshapen, SetElement};
use crate::names::Name;
use crate::print::spelled;
use crate::program::{DeclKind, Label, LocalKind, Meaning, Means, Shape, Target, Use, Variant};
use crate::suggest::did_you_mean;
use crate::types::TypeKind;

use super::flow::Above;
use super::instead::{compare_with, Compared};
use super::literal::kind_name;
use super::names::Found;
use super::syntax::{is_collection_name, names_among, names_in, pattern_text, Bound};
use super::{Checker, Ty};
use crate::source::{before, Extent};

/// The name after any module or type.
pub(crate) fn last_name(head: &TypeExpr) -> &str {
    match &head.kind {
        Written::SimpleType(x) => &x.name,
        Written::GenericType(x) => &x.name,
        Written::QualifiedType(x) => last_name(&x.member),
        Written::DotVariantType(x) => &x.name,
        _ => "",
    }
}

/// Where a field of a struct pattern ends.
fn field_end(field: &StructPatternField) -> Pos {
    match &field.pattern {
        Some(pattern) => pattern.head.span.end,
        // `name:`, whose colon follows it.
        None if field.name_pos == field.binding_pos => field.name_pos.right(field.name.len() + 1),
        None => field.binding_pos.right(field.binding.len()),
    }
}

/// What a pattern has before its parts.
fn written_head(pattern: &Node) -> Option<&TypeExpr> {
    match &pattern.kind {
        NodeKind::EnumPattern(x) => Some(&x.variant),
        NodeKind::StructPattern(x) => x.type_name.as_deref(),
        NodeKind::ListPattern(x) => x.type_name.as_deref(),
        NodeKind::MapPattern(x) => x.type_name.as_deref(),
        _ => None,
    }
}

/// What binds the names of a pattern.
#[derive(Clone, Copy)]
pub(super) enum Binds<'a> {
    /// An `if` or an arm, where it may fail to match.
    Tests(Compared<'a>),
    /// A statement, for what follows.
    Destructures,
    /// A statement with an `else`.
    Either(Compared<'a>),
    /// An `is`, which has no use for a name.
    Always,
}

/// A pattern whose head is a subtype's name.
#[derive(Clone, Copy)]
pub(super) struct Tested {
    pub subtype: TypeId,
    /// Whether a value may not be one, so that the pattern tests it.
    pub tests: bool,
}

/// A field of a struct, a variant or a record, with its type for one value.
#[derive(Clone, Copy)]
pub(super) struct FieldType {
    pub name: Name,
    pub ty: TypeId,
    pub means: Means,
    pub has_default: bool,
}

/// Whether it is `Unit`, the value.
pub(super) fn is_unit_pattern(x: &EnumPattern) -> bool {
    names_unit(x) && x.payload.is_none() && x.binding.is_empty()
}

fn names_unit(x: &EnumPattern) -> bool {
    matches!(&x.variant.kind, Written::SimpleType(x) if *x.name == *"Unit")
}

impl<'a> Checker<'_, 'a> {
    pub(super) fn variant(&mut self, variant: DeclId) -> Option<Variant> {
        match self.program().meaning(variant) {
            Meaning::Variant(x) => Some(x.clone()),
            _ => None,
        }
    }

    /// `ty`, which speaks of the parameters of `whole`'s declaration, for
    /// `whole`.
    pub(super) fn for_type(&mut self, ty: TypeId, whole: TypeId) -> TypeId {
        let Some((decl, args)) = self.named(whole) else {
            return ty;
        };
        let params = self.program().type_decl(decl).map(|x| x.params.clone());
        let params = params.filter(|x| x.len() == args.len()).unwrap_or_default();
        self.program().types.substitute(ty, &params, &args)
    }

    /// The variant of `whole` called `name`.
    pub(super) fn variant_named(&mut self, whole: TypeId, name: &str) -> Option<DeclId> {
        let (decl, _) = self.named(whole)?;
        let name = self.program().names.find(name)?;
        let found = self.program().members.get(&(decl, name)).copied()?;
        let is = self.program().decls[found].kind == crate::program::DeclKind::Variant;
        is.then_some(found)
    }

    /// The variant a pattern's head names, of the type matched when it is
    /// known.
    pub(super) fn pattern_variant(&mut self, head: &TypeExpr, subject: Ty) -> Option<DeclId> {
        let name = last_name(head).to_string();
        if let Written::SimpleType(_) = &head.kind {
            if let Some(Found::Decl(decl)) = self.find(&name) {
                if self.variant(decl).is_some() {
                    return Some(decl);
                }
            }
        }
        self.variant_named(subject?, &name)
    }

    /// What a value of `variant` holds, for the enum `whole`.
    pub(super) fn payload_of(&mut self, variant: DeclId, whole: TypeId) -> Ty {
        let of = self.variant(variant)?;
        if let Some(data) = of.data {
            return Some(self.for_type(data, whole));
        }
        if of.fields.is_empty() {
            return None;
        }
        let fields: Vec<(Name, TypeId)> = of
            .fields
            .iter()
            .map(|x| (x.name, self.for_type(x.ty, whole)))
            .collect();
        Some(self.program().types.intern(TypeKind::Record(fields.into())))
    }

    /// Notes what a pattern's head names: a variant, a type, and any module
    /// or type before it.
    pub(super) fn pattern_head(&mut self, head: &'a TypeExpr, variant: Option<DeclId>) {
        let pos = head.head.pos;
        match &head.kind {
            Written::SimpleType(x) => {
                let found = variant.or_else(|| match self.find(&x.name) {
                    Some(Found::Decl(decl)) => Some(decl),
                    _ => None,
                });
                if let Some(decl) = found {
                    self.used(pos, Means::Decl(decl), None);
                }
            }
            Written::DotVariantType(_) => {
                if let Some(decl) = variant {
                    self.used(pos.right(1), Means::Decl(decl), None);
                }
            }
            Written::QualifiedType(x) => {
                let name = self.intern(&x.module);
                let scope = self.body.env.scope;
                let target = self.program().lookup(scope, name).map(|x| x.target);
                match target {
                    Some(Target::Decl(_)) if variant.is_none() => {
                        if let Some(decl) = self.head_type(head) {
                            self.used(pos, Means::Decl(decl), None);
                            self.used(x.member.head.pos, Means::Decl(decl), None);
                        }
                    }
                    Some(Target::Decl(decl)) => self.used(pos, Means::Decl(decl), None),
                    Some(Target::Module(file)) => {
                        let env = self.body.env.clone();
                        self.declared
                            .note_module(&env, pos, (&x.module, last_name(head)));
                        if variant.is_none() {
                            let member = self.intern(last_name(&x.member));
                            let scope = self.program().module_scope(file);
                            let found = scope.names.get(&member).map(|x| x.target);
                            if let Some(Target::Decl(decl)) = found {
                                self.used(x.member.head.pos, Means::Decl(decl), None);
                            }
                        }
                    }
                    // `json.Json.Null`: a type after a module.
                    _ => {
                        if let Some(lost) = self.lost_path(head) {
                            let env = self.body.env.clone();
                            self.declared.note_module(&env, pos, lost);
                        } else if let Some((module, owner)) = x.module.rsplit_once('.') {
                            let env = self.body.env.clone();
                            let of = self.declared.type_named(&env, Some(module), owner);
                            if let Some(of) = of {
                                self.declared.note_module(&env, pos, (module, owner));
                                self.used(pos.right(module.len() + 1), Means::Decl(of), None);
                            }
                        }
                    }
                }
                if let Some(decl) = variant {
                    self.used(x.member.head.pos, Means::Decl(decl), None);
                }
            }
            _ => {}
        }
    }

    /// The path that `head` starts with, `db::schema`, and the name after it,
    /// when nothing binds the path.
    fn lost_path(&mut self, head: &'a TypeExpr) -> Option<(&'a str, &'a str)> {
        let Written::QualifiedType(x) = &head.kind else {
            return None;
        };
        let (path, member) = match x.module.split_once('.') {
            Some((path, rest)) => (path, rest.split('.').next().unwrap_or(rest)),
            None => (&*x.module, last_name(&x.member)),
        };
        if !path.contains("::") {
            return None;
        }
        let name = self.intern(path);
        let scope = self.body.env.scope;
        let found = self.program().lookup(scope, name);
        found.is_none().then_some((path, member))
    }

    /// The type a pattern's head names, when it names one.
    pub(super) fn head_type(&mut self, head: &'a TypeExpr) -> Option<DeclId> {
        let env = self.body.env.clone();
        let decl = match &head.kind {
            Written::SimpleType(x) => self.declared.type_named(&env, None, &x.name),
            Written::QualifiedType(x) => {
                let name = last_name(&x.member).to_string();
                if x.module.starts_with(char::is_uppercase) {
                    let name = format!("{}.{name}", x.module);
                    return self.declared.type_named(&env, None, &name);
                }
                self.declared.type_named(&env, Some(&x.module), &name)
            }
            _ => None,
        };
        decl.or_else(|| self.dotted_head(head))
    }

    /// `json.Json.ShapeError`: a type that is written after a module and
    /// another type.
    pub(super) fn dotted_head(&mut self, head: &TypeExpr) -> Option<DeclId> {
        let Written::QualifiedType(x) = &head.kind else {
            return None;
        };
        let (module, owner) = x.module.rsplit_once('.')?;
        let name = format!("{owner}.{}", last_name(&x.member));
        let env = self.body.env.clone();
        self.declared.type_named(&env, Some(module), &name)
    }

    /// The enum that a literal's head says its variant is of.
    pub(super) fn head_subject(&mut self, head: &TypeExpr) -> Ty {
        let of = match &head.kind {
            Written::DotVariantType(_) => return self.body.expected.map(|x| self.base(x)),
            Written::QualifiedType(x) => x,
            _ => return None,
        };
        let decl = match (self.find(&of.module), of.module.rsplit_once('.')) {
            (Some(Found::Decl(decl)), _) => decl,
            (_, Some((module, name))) => {
                let env = self.body.env.clone();
                self.declared.type_named(&env, Some(module), name)?
            }
            _ => return None,
        };
        let decl = self.program().unaliased(decl);
        Some(self.program().types.named(decl, &[]))
    }

    /// Checks `pattern` against a value of `ty`, and notes what it is.
    pub(super) fn pattern(&mut self, pattern: &'a Node, ty: Ty) {
        let value = ty.map(|ty| self.resolved(ty));
        let whole = value.map(|ty| self.base(ty));
        self.take_apart(pattern, value, whole);
        let Some(ty) = value else {
            return;
        };
        let head = written_head(pattern);
        let variant = head.and_then(|x| self.pattern_variant(x, whole));
        let tested = self.body.tested.get(&pattern.head.id);
        let of = Pattern {
            ty,
            variant,
            subtype: tested.map(|x| (x.subtype, x.tests)),
            always: self.always(pattern, value),
        };
        self.note(pattern.head.id, Step::Pattern(of));
    }

    fn take_apart(&mut self, pattern: &'a Node, value: Ty, whole: Ty) {
        let pos = pattern.head.pos;
        match &pattern.kind {
            NodeKind::WildcardPattern(_) => self.wildcard(pos, value),
            NodeKind::IdentPattern(x) => {
                self.define(&x.name, pos, LocalKind::Binding, value);
            }
            NodeKind::AsPattern(x) => {
                self.named_twice(x);
                self.pattern(&x.pattern, value);
                let local = self.define(&x.name, x.name_pos, LocalKind::Binding, value);
                if !self.body.in_or {
                    let facts = self.match_facts(local, &x.pattern, true);
                    self.bind_facts(local, &facts);
                }
            }
            NodeKind::OrPattern(x) => self.either(pattern, &x.alternatives, value),
            NodeKind::IntLit(_)
            | NodeKind::FloatLit(_)
            | NodeKind::DecimalLit(_)
            | NodeKind::PercentLit(_) => {
                if let Some(ty) = whole.filter(|&x| self.takes_number(pattern, x)) {
                    self.number_as(pattern, ty);
                    let own = super::literal::literal_form(pattern);
                    if self.number_item(ty) != own {
                        self.record(pattern, Some(ty));
                    }
                } else {
                    self.literal_pattern(pattern, whole);
                }
            }
            NodeKind::CodepointLit(_) | NodeKind::StringLit(_) => {
                self.literal_pattern(pattern, whole)
            }
            // `"prefix" + rest`
            NodeKind::Binary(x) => {
                let other = whole.filter(|&x| !self.is(Some(x), Item::String));
                if let Some(ty) = other {
                    self.needs(pos, "string prefix pattern requires a String scrutinee", ty);
                }
                let string = self.std(Item::String, &[]);
                self.pattern(&x.right, string);
            }
            NodeKind::TuplePattern(x) => {
                let items = whole.and_then(|ty| self.tuple_items(pos, ty, x.patterns.len()));
                for (i, part) in x.patterns.iter().enumerate() {
                    self.pattern(part, items.as_ref().map(|x| x[i]));
                }
            }
            NodeKind::EnumPattern(x) => self.enum_pattern(pattern, x, value, whole),
            NodeKind::StructPattern(x) => self.struct_pattern(pattern, x, value, whole),
            NodeKind::ListPattern(x) => self.list_pattern(pattern, x, value, whole),
            NodeKind::MapPattern(x) => {
                let head = x.type_name.as_deref();
                let shape = self.under_head(pattern, head, value, whole);
                let args = shape.and_then(|ty| self.args_of(ty, Item::Map).map(<[TypeId]>::to_vec));
                if let (Some(ty), None) = (shape, &args) {
                    self.needs(pos, "map pattern requires a map type", ty);
                }
                let value = args.and_then(|x| x.get(1).copied());
                // A key reads the names around the pattern.
                for entry in &x.entries {
                    self.expr(&entry.key);
                }
                for entry in &x.entries {
                    self.pattern(&entry.pattern, value);
                }
            }
            _ => {}
        }
    }

    /// Reports the names that `pattern` binds twice.
    pub(super) fn bound_once(&mut self, pattern: &'a Node) {
        let names = names_in(pattern);
        for (i, of) in names.iter().enumerate() {
            if names[..i].iter().any(|x| x.name == of.name) {
                let name = self.intern(of.name);
                let what = Mispattern::BoundTwice { name };
                self.problem(of.pos, Problem::Pattern(what));
            }
        }
    }

    /// Reports the names in `pattern`, which may fail to match, that read as
    /// a comparison with a `once`.
    pub(super) fn shadows_once(&mut self, pattern: &'a Node, with: Compared<'a>) {
        for of in names_among(pattern, true).into_iter().filter(|x| x.alone) {
            let Some(Found::Decl(decl)) = self.find(of.name) else {
                continue;
            };
            if self.program().decls[decl].kind == DeclKind::Once {
                let name = self.intern(of.name);
                let what = Mispattern::ShadowsOnce { name };
                let help = compare_with(pattern, &of, with);
                self.problem_helped(of.pos, Problem::Pattern(what), [help], None);
            }
        }
    }

    /// [`Checker::pattern`] where every value must match. That some does not
    /// is reported before what else is wrong with the pattern.
    pub(super) fn must_match(&mut self, pattern: &'a Node, ty: Ty, place: Matched) {
        let before = self.program().diagnostics.len();
        self.bound_once(pattern);
        self.pattern(pattern, ty);
        let others = self.program().diagnostics.split_off(before);
        let mut found = Vec::new();
        self.refutable(pattern, ty, &mut found);
        for pos in found {
            self.problem(pos, Problem::Refutable { place });
        }
        self.program().diagnostics.extend(others);
    }

    /// Finds the parts of `pattern`, checked before, that a value of `ty` may
    /// not match.
    pub(super) fn refutable(&mut self, pattern: &'a Node, ty: Ty, found: &mut Vec<Pos>) {
        let pos = pattern.head.pos;
        match &pattern.kind {
            NodeKind::WildcardPattern(_) | NodeKind::IdentPattern(_) => {}
            // The alternatives may cover together what each alone does not.
            NodeKind::OrPattern(_) => {
                if ty.is_some() && !self.always(pattern, ty) {
                    found.push(pos);
                }
            }
            NodeKind::AsPattern(x) => self.refutable(&x.pattern, ty, found),
            NodeKind::EnumPattern(x) => {
                let payload = x.payload.as_deref();
                if let Some(of) = self.body.tested.get(&pattern.head.id).copied() {
                    match payload {
                        _ if of.tests => found.push(pos),
                        Some(payload) => self.refutable(payload, ty, found),
                        None => {}
                    }
                    return;
                }
                let Some(ty) = ty.map(|x| self.base(x)) else {
                    return;
                };
                let inner = match self.shape_of(ty) {
                    Some(Shape::Distinct { inner, .. }) => inner.map(|x| self.for_type(x, ty)),
                    Some(Shape::Enum { variants }) => match *variants {
                        [only] => self.payload_of(only, ty),
                        _ => return found.push(pos),
                    },
                    _ if matches!(x.variant.kind, Written::SelfType(_)) => self.self_inner(),
                    _ => return,
                };
                if let Some(payload) = payload {
                    self.refutable(payload, inner, found);
                }
            }
            NodeKind::TuplePattern(x) => {
                let ty = ty.map(|x| self.base(x));
                let items = ty.and_then(|x| match self.kind(x) {
                    TypeKind::Tuple(items) => Some(items.clone()),
                    _ => None,
                });
                let items = items.unwrap_or_default();
                if items.len() == x.patterns.len() {
                    for (part, &ty) in x.patterns.iter().zip(&*items) {
                        self.refutable(part, Some(ty), found);
                    }
                }
            }
            NodeKind::StructPattern(x) => {
                let of = self.body.tested.get(&pattern.head.id);
                if of.is_some_and(|x| x.tests) {
                    return found.push(pos);
                }
                let fields = ty.and_then(|x| self.fields_of(x)).unwrap_or_default();
                for part in &x.fields {
                    if let Some(inner) = &part.pattern {
                        let name = self.intern(&part.name);
                        let ty = fields.iter().find(|x| x.name == name).map(|x| x.ty);
                        self.refutable(inner, ty, found);
                    }
                }
            }
            NodeKind::ListPattern(_) | NodeKind::MapPattern(_) => found.push(pos),
            // A literal has no column.
            _ => found.push(Pos { col: 0, ..pos }),
        }
    }

    /// Reports a pattern that a value of `ty` is not matched by.
    fn mispattern(&mut self, at: impl Into<Extent>, what: Mispattern) {
        self.problem(at, Problem::Pattern(what));
    }

    fn needs(&mut self, pos: Pos, what: impl Into<Box<str>>, ty: TypeId) {
        self.needs_helped(pos, what, ty, None);
    }

    fn needs_helped(
        &mut self,
        pos: Pos,
        what: impl Into<Box<str>>,
        ty: TypeId,
        help: Option<String>,
    ) {
        if !self.is_refused(ty) {
            let (what, ty) = (what.into(), self.told(ty));
            let problem = Problem::Pattern(Mispattern::Needs { what, ty });
            self.problem_helped(pos, problem, help, None);
        }
    }

    fn tuple_items(&mut self, pos: Pos, ty: TypeId, have: usize) -> Option<Vec<TypeId>> {
        let TypeKind::Tuple(items) = self.kind(ty).clone() else {
            self.needs(pos, "tuple pattern requires a tuple type", ty);
            return None;
        };
        let want = items.len();
        if have != want {
            self.mispattern(pos, Mispattern::TupleCount { have, want });
            return None;
        }
        Some(items.to_vec())
    }

    fn refuse_taking(&mut self, pos: Pos, of: DeclId) -> bool {
        let Some((whole, home)) = self.opaque_outside(of) else {
            return false;
        };
        self.mispattern(pos, Mispattern::Opaque { whole, home });
        true
    }

    /// The type of another file that `variant` embeds, where it is opaque.
    fn opaque_embedded(&mut self, variant: DeclId) -> Option<DeclId> {
        let embedded = self.variant(variant)?.embedded?;
        let decl = self.named(embedded)?.0;
        self.opaque_outside(decl).map(|_| decl)
    }

    /// Reports a pattern that takes apart what `variant` embeds, where that is
    /// an opaque type of another file.
    fn refuse_taking_embedded(&mut self, pos: Pos, variant: DeclId) -> bool {
        let of = self.opaque_embedded(variant);
        of.is_some_and(|x| self.refuse_taking(pos, x))
    }

    /// Reports a head that names another type than `dt`, a value's own.
    fn names_other(&mut self, pos: Pos, head: &'a TypeExpr, dt: DeclId, ty: TypeId) -> bool {
        let other = !self.names_type(head, dt);
        if other {
            self.of_another(pos, head, ty);
        }
        other
    }

    /// Whether `head` names the type `dt`, or a subtype of it.
    fn names_type(&mut self, head: &'a TypeExpr, dt: DeclId) -> bool {
        match &head.kind {
            Written::DotVariantType(x) => *x.name == *self.text(self.name_of(dt)),
            _ => self.head_type(head).is_some_and(|x| {
                let decl = self.program().unaliased(x);
                decl == dt || self.over_subtype(decl, dt)
            }),
        }
    }

    /// Reports a head that is not the type of the value, a `ty`.
    fn of_another(&mut self, pos: Pos, head: &'a TypeExpr, ty: TypeId) {
        if self.no_literal_name(head.head.pos, head) {
            return;
        }
        let (named, of) = match (&head.kind, self.head_type(head)) {
            (Written::DotVariantType(x), _) => (x.name.clone(), None),
            (_, None) => return self.unresolved(head),
            (_, Some(decl)) => {
                let decl = self.program().unaliased(decl);
                let of = self.program().types.named(decl, &[]);
                (spelled(head).into(), Some(of))
            }
        };
        self.mispattern(pos, Mispattern::NamesOther { named, of, ty });
    }

    /// Reports a variant of `whole` whose name nothing brought here alone.
    fn bare_variant(&mut self, head: &'a TypeExpr, variant: DeclId) {
        let Written::SimpleType(x) = &head.kind else {
            return;
        };
        // Of these every file has the name alone, std's own among them.
        if ["Some", "None", "Ok", "Err"].contains(&&*x.name) {
            return;
        }
        let brought = match self.find(&x.name) {
            Some(Found::Decl(decl)) => self.variant(decl).is_some() && !self.is_bare(decl),
            _ => false,
        };
        if let (false, Some(owner)) = (brought, self.program().decls[variant].parent) {
            let (name, owner) = (self.name_of(variant), self.name_of(owner));
            self.mispattern(head.head.pos, Mispattern::BareVariant { name, owner });
        }
    }

    /// Reports the name before a variant's, where it is not that of `whole`,
    /// the enum of the value matched.
    fn qualified_by_other(&mut self, head: &'a TypeExpr, whole: DeclId) -> bool {
        let Written::QualifiedType(x) = &head.kind else {
            return false;
        };
        // It has the error of its path.
        if self.lost_path(head).is_some() {
            return true;
        }
        let qualifier = &*x.module;
        let start = head.head.pos;
        let found = match (self.find(qualifier), qualifier.rsplit_once('.')) {
            (None, Some((module, name))) => {
                let env = self.body.env.clone();
                let of = self.declared.type_named(&env, Some(module), name);
                of.map(Found::Decl)
            }
            (found, _) => found,
        };
        let no_type = |what: &str| Mispattern::QualifiedByNoType {
            qualifier: qualifier.into(),
            what: what.into(),
        };
        let what = match found {
            Some(Found::Unresolved) => return true,
            Some(Found::Module(_)) => Problem::Pattern(no_type("a module")),
            Some(Found::Decl(named)) => {
                self.used(start, Means::Decl(named), None);
                let of = self.program().unaliased(named);
                if of == whole {
                    return false;
                }
                let decl = &self.program().decls[of];
                let (kind, name, parent) = (decl.kind, decl.name, decl.parent);
                match kind {
                    DeclKind::Variant => {
                        let owner = parent.map(|x| self.name_of(x));
                        let owner = owner.map_or("", |x| self.text(x));
                        Problem::Pattern(no_type(&format!("a variant of {owner}")))
                    }
                    DeclKind::Function | DeclKind::HostFunction => {
                        Problem::Pattern(no_type("a function"))
                    }
                    _ if kind.is_type() => {
                        let name = self.text(name);
                        let of = match kind {
                            DeclKind::Enum => format!("enum {name}"),
                            DeclKind::Struct => format!("struct {name}"),
                            DeclKind::Interface => format!("interface {name}"),
                            DeclKind::Distinct => format!("type {name}"),
                            _ => format!("type {qualifier}"),
                        };
                        Problem::Pattern(Mispattern::QualifiedByOther {
                            written: spelled(head).into(),
                            of: of.into(),
                            whole: self.name_of(whole),
                        })
                    }
                    _ => return self.unknown_qualifier(start, qualifier),
                }
            }
            Some(Found::Local(local)) => {
                self.used(start, Means::Local(local), None);
                return self.unknown_qualifier(start, qualifier);
            }
            _ => return self.unknown_qualifier(start, qualifier),
        };
        let member = last_name(&x.member);
        let has = self.program().names.find(member);
        let has = has.and_then(|x| self.program().members.get(&(whole, x)));
        let help = has.is_some().then(|| {
            let whole = self.text(self.name_of(whole));
            format!("write `{whole}.{member}`, or `.{member}`")
        });
        let end = start.right(qualifier.len());
        self.problem_helped(Extent { start, end }, what, help, None);
        true
    }

    fn unknown_qualifier(&mut self, start: Pos, qualifier: &str) -> bool {
        let env = self.body.env.clone();
        let help = self.program().type_help(&env, qualifier);
        let name = qualifier.into();
        let end = start.right(qualifier.len());
        let problem = Problem::UnknownType { name };
        self.problem_helped(Extent { start, end }, problem, help, None);
        true
    }

    fn no_variant(&mut self, pos: Pos, head: &'a TypeExpr, whole: TypeId) {
        if let Some((decl, _)) = self.named(whole) {
            let (name, owner) = (self.intern(last_name(head)), self.name_of(decl));
            let help = self.closest_variant(decl, last_name(head));
            let what = Problem::Pattern(Mispattern::NoVariant { name, owner });
            self.problem_helped(pos, what, help, None);
        }
    }

    fn wildcard(&mut self, pos: Pos, ty: Ty) {
        if ty.is_some() {
            self.used(pos, Means::Wildcard, ty);
        }
    }

    fn literal_pattern(&mut self, pattern: &'a Node, whole: Ty) {
        let item = match &pattern.kind {
            NodeKind::IntLit(_) => Item::Int,
            NodeKind::FloatLit(_) => Item::Float,
            NodeKind::DecimalLit(_) | NodeKind::PercentLit(_) => Item::Decimal,
            NodeKind::CodepointLit(_) => Item::Codepoint,
            NodeKind::EnumPattern(_) => Item::Unit,
            _ => Item::String,
        };
        let own = self.std(item, &[]);
        if let (Some(own), Some(whole)) = (own, whole) {
            if !self.unify(crate::infer::Mode::Same, whole, own) {
                let literal = self.written(pattern);
                self.mismatch(
                    Misfit::Pattern { literal },
                    (pattern.head.pos, pattern),
                    whole,
                    own,
                );
            }
        }
    }

    /// The alternatives of an `or`, which bind the same names.
    fn either(&mut self, node: &'a Node, alternatives: &'a [Node], ty: Ty) {
        let problems = self.program().diagnostics.len();
        let in_or = std::mem::replace(&mut self.body.in_or, true);
        let depth = self.body.frames.len();
        let mut wrong = Vec::new();
        for (i, alternative) in alternatives.iter().enumerate() {
            let before = self.body.frames.len();
            self.pattern(alternative, ty);
            if i == 0 {
                continue;
            }
            self.bound_once(alternative);
            if ty.is_some_and(|x| !self.is_refused(x)) {
                self.binds_as_first(&alternatives[0], alternative, &mut wrong);
            }
            let later: Vec<super::Frame> = self.body.frames.drain(before..).collect();
            for frame in later {
                let super::Frame::Local(name, id) = frame else {
                    continue;
                };
                let first = self.body.frames[depth..].iter().find_map(|x| match x {
                    super::Frame::Local(of, first) if *of == name => Some(*first),
                    _ => None,
                });
                if let Some(first) = first {
                    let pos = self.declared.program.locals[id].pos;
                    self.used(pos, Means::Local(first), None);
                }
                let locals = &self.declared.program.locals;
                let types = first.map(|x| (locals[x].ty, locals[id].ty));
                match types {
                    Some((Some(one), Some(other))) => {
                        if !self.unify(crate::infer::Mode::Same, one, other) {
                            let pos = self.declared.program.locals[id].pos;
                            let first = pattern_text(&alternatives[0]).into();
                            let first = (first, self.resolved(one));
                            let next = (pattern_text(alternative).into(), self.resolved(other));
                            wrong.push((pos.into(), Mispattern::OfTwoTypes { name, first, next }));
                        }
                    }
                    Some(_) => {}
                    // What the body around then finds is what is meant.
                    None => self.body.frames.push(frame),
                }
            }
        }
        self.body.in_or = in_or;
        for (pos, what) in wrong {
            self.problem(pos, Problem::Pattern(what));
        }
        if ty.is_some() && self.program().diagnostics.len() == problems {
            let cover = self.cover(node, ty);
            self.reached_by(node, &cover, ty, &Above::default());
        }
    }

    /// Finds the names that only one of two alternatives binds.
    fn binds_as_first(
        &mut self,
        first: &'a Node,
        next: &'a Node,
        wrong: &mut Vec<(Extent, Mispattern)>,
    ) {
        let (ones, others) = (names_in(first), names_in(next));
        let has = |all: &[Bound], of: &Bound| all.iter().any(|x| x.name == of.name);
        let missing = ones.iter().filter(|x| !has(&others, x));
        let missing = missing.map(|x| (x, Extent::from(next), first, next));
        let more = others.iter().filter(|x| !has(&ones, x));
        let more = more.map(|x| (x, x.pos.into(), next, first));
        for (of, pos, binds, lacks) in missing.chain(more) {
            let what = Mispattern::NotInEach {
                name: self.intern(of.name),
                binds: pattern_text(binds).into(),
                lacks: pattern_text(lacks).into(),
            };
            wrong.push((pos, what));
        }
    }

    fn enum_pattern(&mut self, node: &'a Node, x: &'a EnumPattern, value: Ty, whole: Ty) {
        let bind = |c: &mut Self, ty: Ty| match &x.payload {
            Some(payload) => c.pattern(payload, ty),
            None if !x.binding.is_empty() => {
                let pos = Pos::new(node.head.pos.line, x.binding_col);
                c.define(&x.binding, pos, LocalKind::Binding, ty);
            }
            None => {}
        };
        if let Written::SelfType(_) = &x.variant.kind {
            let inner = self.self_taken(node.head.pos, whole);
            return bind(self, inner);
        }
        let variant = self.pattern_variant(&x.variant, whole);
        self.pattern_head(&x.variant, variant);
        let Some(whole) = whole.filter(|&x| !self.is_refused(x)) else {
            return bind(self, None);
        };
        let pos = node.head.pos;
        if names_unit(x) {
            if is_unit_pattern(x) {
                return self.literal_pattern(node, Some(whole));
            }
            self.problem(pos, Problem::Pattern(Mispattern::UnitPayload));
            return bind(self, None);
        }
        let value = value.unwrap_or(whole);
        if variant.is_none() {
            if let Some(tested) = self.subtype_head(node, &x.variant, value) {
                let both = self.program().intersection(&[value, tested.subtype]);
                return self.after_head(node, x, tested.subtype, Some(both));
            }
        }
        // A host type with parameters is a type over something else.
        let plain = [Item::List, Item::Map];
        let plain = plain.into_iter().any(|x| self.is(Some(whole), x));
        let is_over = match self.shape_of(whole) {
            Some(Shape::Distinct { .. }) => true,
            Some(Shape::Host) => {
                !plain && matches!(self.kind(whole), TypeKind::Named(_, x) if !x.is_empty())
            }
            _ => false,
        };
        match (self.shape_of(whole), self.named(whole)) {
            (_, Some((decl, _))) if is_over => {
                let refused =
                    self.names_other(pos, &x.variant, decl, whole) || self.refuse_taking(pos, decl);
                let inner = self.inner_of(whole).filter(|_| !refused);
                self.after_head(node, x, whole, inner);
            }
            (Some(Shape::Enum { .. }), Some((decl, _))) => {
                if self.refuse_taking(pos, decl) {
                    return bind(self, None);
                }
                if self.qualified_by_other(&x.variant, decl) {
                    return bind(self, None);
                }
                let of = |c: &mut Self, x: DeclId| c.program().decls[x].parent == Some(decl);
                let Some(variant) = variant.filter(|&x| of(self, x)) else {
                    self.no_variant(pos, &x.variant, whole);
                    return bind(self, None);
                };
                self.enum_variant(node, x, variant);
                let payload = self.payload_of(variant, whole);
                bind(self, payload);
            }
            _ if self.no_literal_name(pos, &x.variant) => bind(self, None),
            _ => {
                let named = self.head_type(&x.variant);
                let shape = named.and_then(|x| self.program().type_decl(x));
                match shape.map(|x| &x.shape) {
                    Some(Shape::Distinct { .. } | Shape::Subtype { .. }) => {
                        let named = spelled(&x.variant).into();
                        let (of, ty) = (None, whole);
                        self.mispattern(pos, Mispattern::NamesOther { named, of, ty });
                    }
                    _ => {
                        let tag = self.body.case_literal.clone();
                        let help = tag.map(|tag| {
                            let is = self.program().display(whole);
                            format!(
                                "a `{tag}` literal is a {is}, not a Result: it is checked when \
                                 the program is checked"
                            )
                        });
                        let (what, ty) = ("enum pattern requires an enum type", whole);
                        self.needs_helped(pos, what, ty, help);
                    }
                }
                bind(self, None);
            }
        }
    }

    /// Checks what `x`, a pattern whose head names `of`, writes after it
    /// against `inner`, the value under the head.
    fn after_head(&mut self, node: &'a Node, x: &'a EnumPattern, of: TypeId, inner: Ty) {
        let Some(payload) = &x.payload else {
            if !x.binding.is_empty() {
                let pos = Pos::new(node.head.pos.line, x.binding_col);
                self.define(&x.binding, pos, LocalKind::Binding, inner);
            }
            return;
        };
        // `Pair(a, b)` takes the tuple apart too.
        let flat = matches!(&payload.kind, NodeKind::TuplePattern(x) if x.flat);
        let inner = match inner.filter(|_| flat).map(|x| self.base(x)) {
            Some(base) if !matches!(self.kind(base), TypeKind::Tuple(_)) => {
                let named = spelled(&x.variant).into();
                self.mispattern(node.head.pos, Mispattern::NoTuple { named, of });
                None
            }
            Some(base) => Some(base),
            None => inner,
        };
        self.pattern(payload, inner);
    }

    /// Holds a pattern of `variant` to what it has.
    fn enum_variant(&mut self, node: &'a Node, x: &'a EnumPattern, variant: DeclId) {
        let Some(of) = self.variant(variant) else {
            return;
        };
        let pos = node.head.pos;
        let discards = matches!(
            x.payload.as_deref().map(|x| &x.kind),
            Some(NodeKind::WildcardPattern(_))
        );
        let binds = !x.binding.is_empty() && *x.binding != *"_";
        let takes = !discards && (x.payload.is_some() || binds);
        // An embedded struct's payload is the struct, which its own pattern
        // guards.
        let wraps = of.embedded.and_then(|x| self.inner_of(x)).is_some();
        if takes && wraps && self.refuse_taking_embedded(pos, variant) {
            return;
        }
        self.bare_variant(&x.variant, variant);
        let name = self.name_of(variant);
        if x.payload.is_none() && x.binding.is_empty() {
            let nothing = of.embedded.is_some_and(|x| self.holds_nothing(x));
            let refused = of.data.is_none() && of.fields.is_empty();
            let holds = of.kind != VariantKind::Bare && !nothing && !refused;
            if holds {
                let fields: Vec<_> = of.fields.iter().map(|x| x.name).collect();
                let at = match fields.is_empty() {
                    true => pos.into(),
                    false => Extent {
                        start: pos,
                        end: node.head.span.end,
                    },
                };
                self.mispattern(at, Mispattern::NeedsPayload { name, fields });
            }
        } else if of.kind == VariantKind::Bare && (x.payload.is_some() || binds) {
            self.mispattern(pos, Mispattern::NoData { name });
        }
    }

    /// Whether `ty` has one value or none.
    pub(super) fn holds_nothing(&mut self, ty: TypeId) -> bool {
        let items = [Item::Unit, Item::True, Item::False, Item::Infallible];
        items.into_iter().any(|x| self.is(Some(ty), x))
            || matches!(self.shape_of(ty), Some(Shape::Distinct { inner: None, .. }))
    }

    /// The subtype that the head of the pattern `node` names, for a value of
    /// `ty`. One whose rule is a `type`'s, not a test, is none.
    pub(super) fn subtype_head(
        &mut self,
        node: &Node,
        head: &'a TypeExpr,
        ty: TypeId,
    ) -> Option<Tested> {
        let decl = self.head_type(head)?;
        let base = self.base(ty);
        let subtype = self.subtype_for(decl, base)?;
        let tests = ty != subtype && !self.program().subtype_widens(ty, subtype);
        if tests {
            let check = self.intern("option_from");
            self.type_function(decl, check)?;
        }
        let tested = Tested { subtype, tests };
        self.body.tested.insert(node.head.id, tested);
        Some(tested)
    }

    /// The subtype `decl` of `base`, with the arguments that make it one.
    pub(super) fn subtype_for(&mut self, decl: DeclId, base: TypeId) -> Ty {
        let of = self.program().type_decl(decl)?.clone();
        let Shape::Subtype { .. } = of.shape else {
            return None;
        };
        let infer = &mut self.body.infer;
        let args = infer.arguments(&mut self.declared.program, &of.params);
        let ty = self.program().types.named(decl, &args);
        let over = self.program().subtype_base(ty);
        if !self.attempt(crate::infer::Mode::Same, over, base) {
            return None;
        }
        Some(self.resolved(ty))
    }

    /// What a `type` is over, with its arguments in it.
    pub(super) fn inner_of(&mut self, ty: TypeId) -> Ty {
        let ty = self.resolved(ty);
        self.program().inner_of(ty)
    }

    /// The type under the head of a pattern of a list or a map: a
    /// variant's payload, or what a `type` is over.
    fn under_head(&mut self, node: &Node, head: Option<&'a TypeExpr>, value: Ty, whole: Ty) -> Ty {
        let Some(head) = head else {
            let inner = self.inner_of(whole?).or(whole)?;
            return Some(self.base(inner));
        };
        let variant = self.pattern_variant(head, whole);
        self.pattern_head(head, variant);
        let whole = whole.filter(|&x| !self.is_refused(x))?;
        let value = value.unwrap_or(whole);
        if variant.is_none() && self.subtype_head(node, head, value).is_some() {
            let inner = self.inner_of(whole).unwrap_or(whole);
            return Some(self.base(inner));
        }
        let named = self.named(whole);
        let under = match (variant, self.inner_of(whole)) {
            (Some(variant), _) => {
                self.bare_variant(head, variant);
                if self.refuse_taking_embedded(node.head.pos, variant) {
                    return None;
                }
                self.payload_of(variant, whole)
            }
            (None, Some(inner)) => {
                if let Some((decl, _)) = named {
                    self.names_other(node.head.pos, head, decl, whole);
                }
                Some(inner)
            }
            (None, None) if self.names_collection(head, whole) => Some(whole),
            (None, None) => {
                // The value's own name before what it is not is no wrong name.
                let collects = self.sequence_of(whole).is_some() || self.is(Some(whole), Item::Map);
                let own = !collects && named.is_some_and(|x| self.names_type(head, x.0));
                if !own {
                    self.of_another(node.head.pos, head, whole);
                }
                (own || collects).then_some(whole)
            }
        };
        under.map(|ty| self.base(ty))
    }

    /// Whether `head` names the collection of std that `whole` is. `List`
    /// itself, or another of them, stands before a pattern over any, and an
    /// alias is the type that it says.
    fn names_collection(&mut self, head: &'a TypeExpr, whole: TypeId) -> bool {
        let Some(kind) = self.std_head(head) else {
            return false;
        };
        let said = self.said_by_alias(head);
        is_collection_name(head)
            || self.is(Some(whole), kind)
                && said.is_none_or(|said| self.attempt(Mode::Same, whole, said))
    }

    /// Reports `P as name` where `P` alone would name the value.
    fn named_twice(&mut self, x: &AsPattern) {
        let name = x.name.clone();
        let (first, both_as) = match &x.pattern.kind {
            NodeKind::IdentPattern(first) => (first.name.clone(), false),
            NodeKind::AsPattern(first) => (first.name.clone(), true),
            NodeKind::WildcardPattern(_) => {
                return self.misshapen(x.name_pos, Misshapen::WildcardAs { name });
            }
            _ => return,
        };
        let what = Misshapen::TwoNames {
            first,
            name,
            both_as,
        };
        self.misshapen(x.name_pos, what);
    }

    /// Reports an element of a set's pattern that is no value written out.
    fn set_element(&mut self, node: &Node) -> bool {
        let what = match &node.kind {
            NodeKind::IntLit(_)
            | NodeKind::FloatLit(_)
            | NodeKind::DecimalLit(_)
            | NodeKind::PercentLit(_)
            | NodeKind::StringLit(_)
            | NodeKind::CodepointLit(_) => return true,
            NodeKind::WildcardPattern(_) => SetElement::Wildcard,
            NodeKind::IdentPattern(x) => SetElement::Name(x.name.clone()),
            _ => SetElement::Other,
        };
        self.misshapen(node, Misshapen::SetElement(what));
        false
    }

    fn list_pattern(&mut self, node: &Node, x: &'a ListPattern, value: Ty, whole: Ty) {
        let head = x.type_name.as_deref();
        let mut shape = self.under_head(node, head, value, whole);
        let mut item = None;
        let mut is_set = false;
        if let Some(ty) = shape {
            for kind in [Item::List, Item::Vector, Item::Set] {
                if let Some(args) = self.args_of(ty, kind) {
                    item = args.first().copied();
                    is_set = kind == Item::Set;
                }
            }
            if item.is_none() {
                let what = "list pattern requires a list, vector or set";
                self.needs(node.head.pos, what, whole.unwrap_or(ty));
                shape = None;
            }
        }
        let kind = shape.and_then(|x| self.sequence_of(x));
        if let (Some(kind @ (Item::Vector | Item::Set)), Some(rest)) = (kind, &x.tail_spread) {
            let named = matches!(
                rest.kind,
                NodeKind::IdentPattern(_) | NodeKind::WildcardPattern(_)
            );
            if !named {
                let kind = kind_name(kind);
                self.misshapen(x.spread_pos, Misshapen::RestPattern { kind });
            }
        }
        if is_set && !x.tails.is_empty() {
            self.misshapen(x.spread_pos, Misshapen::SetRestFirst);
        }
        for head in &x.heads {
            match item.filter(|_| is_set) {
                Some(item) => {
                    let have = match self.set_element(head) {
                        true => self.expr_as(head, item),
                        false => None,
                    };
                    if let Some(have) = have {
                        let what = Misfit::At("set pattern element type mismatch");
                        self.must_fit(what, head, item, have);
                    }
                }
                None => self.pattern(head, item),
            }
        }
        if let Some(rest) = x.tail_spread.as_deref() {
            if !x.bare_rest || matches!(rest.kind, NodeKind::WildcardPattern(_)) {
                self.pattern(rest, shape);
            }
        }
        for tail in &x.tails {
            self.pattern(tail, item);
        }
    }

    /// The fields of a struct, or of a record.
    pub(super) fn fields_of(&mut self, ty: TypeId) -> Option<Vec<FieldType>> {
        let ty = self.base(ty);
        if let TypeKind::Record(fields) = self.kind(ty).clone() {
            let file = self.file();
            let fields = fields.iter().map(|&(name, ty)| FieldType {
                name,
                ty,
                means: Means::Field {
                    file,
                    name,
                    pos: Pos::default(),
                },
                has_default: false,
            });
            return Some(fields.collect());
        }
        let (decl, _) = self.named(ty)?;
        let Some(Shape::Struct { fields, .. }) = self.shape_of(ty) else {
            return None;
        };
        Some(self.declared_fields(decl, &fields, ty))
    }

    pub(super) fn declared_fields(
        &mut self,
        decl: DeclId,
        fields: &[crate::program::Field],
        whole: TypeId,
    ) -> Vec<FieldType> {
        let file = self.program().decls[decl].file;
        let fields = fields.iter();
        let fields = fields.map(|x| FieldType {
            name: x.name,
            ty: self.for_type(x.ty, whole),
            means: Means::Field {
                file,
                name: x.name,
                pos: x.pos,
            },
            has_default: x.has_default,
        });
        fields.collect()
    }

    fn struct_pattern(&mut self, node: &Node, x: &'a StructPattern, value: Ty, whole: Ty) {
        let head = x.type_name.as_deref();
        let variant = head.and_then(|x| self.pattern_variant(x, whole));
        if let Some(head) = head {
            self.pattern_head(head, variant);
            if let (None, Some(value)) = (variant, value) {
                self.subtype_head(node, head, value);
            }
        }
        let whole = whole.filter(|&x| !self.is_refused(x));
        let of = whole.and_then(|ty| self.matched_fields(node, x, variant, ty));
        let known = of.is_some();
        let (owner, fields) = of.unwrap_or_default();
        let mut all_known = true;
        for part in &x.fields {
            let name = self.intern(&part.name);
            let field = fields.iter().find(|x| x.name == name).copied();
            if known && field.is_none() {
                all_known = false;
                let owner = owner.clone();
                let names = fields.iter().map(|x| self.text(x.name));
                let help = did_you_mean(&part.name, names);
                let what = Problem::Pattern(Mispattern::NoField { name, owner });
                self.problem_helped(node.head.pos, what, help, None);
            }
            let ty = field.map(|x| x.ty);
            match &part.pattern {
                Some(pattern) => self.pattern(pattern, ty),
                None if !part.binding.is_empty() => {
                    self.define(&part.binding, part.binding_pos, LocalKind::Binding, ty);
                }
                None => {}
            }
            let punned = part.binding == part.name && part.name_pos == part.binding_pos;
            if let Some(field) = field {
                self.field_label(part.name_pos, field, punned);
            }
        }
        let is_named = |c: &mut Self, name: Name| x.fields.iter().any(|x| *x.name == *c.text(name));
        let mut left = fields.iter().map(|x| x.name).collect::<Vec<_>>();
        left.retain(|&x| !is_named(self, x));
        if all_known && !x.rest && !left.is_empty() {
            let head = head.map_or("struct".into(), spelled);
            let (head, fields) = (head.into(), left);
            let bare = variant.is_some() && x.fields.is_empty();
            let what = Mispattern::LeavesOut { head, fields, bare };
            let (at, text) = match x.fields.last() {
                None => (before(node.head.span.end, 1), ".."),
                Some(last) => (field_end(last), ", .."),
            };
            let edit = Edit::new(at, at, text.to_string());
            let fix = Fix::new("End the pattern with `..`".to_string(), vec![edit]);
            self.problem_helped(node, Problem::Pattern(what), None, Some(fix));
        }
    }

    /// The fields a struct pattern takes from a value of `whole`, and what a
    /// message calls the type they are of.
    fn matched_fields(
        &mut self,
        node: &Node,
        x: &'a StructPattern,
        variant: Option<DeclId>,
        whole: TypeId,
    ) -> Option<(Box<str>, Vec<FieldType>)> {
        let pos = node.head.pos;
        let head = x.type_name.as_deref();
        let what = "struct pattern requires a struct type";
        if let TypeKind::Record(_) = self.kind(whole) {
            if let Some(head) = head {
                if self.head_type(head).is_some() {
                    let named = spelled(head).into();
                    self.mispattern(pos, Mispattern::NamesRecord { named, ty: whole });
                } else {
                    self.unresolved(head);
                }
                return None;
            }
            let shown = self.program().display(whole).into();
            return Some((shown, self.fields_of(whole)?));
        }
        let Some((decl, _)) = self.named(whole) else {
            self.needs(pos, what, whole);
            return None;
        };
        match self.shape_of(whole) {
            Some(Shape::Enum { .. }) => {
                // A subtype's name in front says no variant.
                let of_subtype = self.body.tested.contains_key(&node.head.id);
                let Some(head) = head.filter(|_| !of_subtype) else {
                    self.needs(pos, what, whole);
                    return None;
                };
                if self.qualified_by_other(head, decl) {
                    return None;
                }
                let of = |c: &mut Self, x: DeclId| c.program().decls[x].parent == Some(decl);
                let Some(variant) = variant.filter(|&x| of(self, x)) else {
                    self.no_variant(pos, head, whole);
                    return None;
                };
                let of = self.variant(variant)?;
                let shut = self.opaque_embedded(variant).is_some();
                if shut && x.fields.is_empty() {
                    // It tests the variant alone.
                    return None;
                }
                if self.refuse_taking_embedded(pos, variant) {
                    return None;
                }
                self.bare_variant(head, variant);
                let shown = self.name_of(variant);
                let shown = self.text(shown).into();
                if !of.fields.is_empty() {
                    return Some((shown, self.declared_fields(variant, &of.fields, whole)));
                }
                let payload = self.payload_of(variant, whole);
                let fields = payload
                    .and_then(|ty| self.fields_of(ty))
                    .unwrap_or_default();
                Some((shown, fields))
            }
            Some(Shape::Struct { .. }) => {
                if self.refuse_taking(pos, decl) {
                    return None;
                }
                if let Some(head) = head.filter(|x| *last_name(x) != *self.shown(whole)) {
                    match self.head_type(head).map(|x| self.program().unaliased(x)) {
                        Some(named) if named == decl => {}
                        Some(named) if self.over_subtype(named, decl) => {}
                        Some(_) => {
                            let named = spelled(head).into();
                            let what = Mispattern::NamesOtherStruct { named, ty: whole };
                            self.mispattern(pos, what);
                            return None;
                        }
                        None => {
                            self.unresolved(head);
                            return None;
                        }
                    }
                }
                Some((self.shown(whole), self.fields_of(whole)?))
            }
            Some(Shape::Distinct { .. }) => {
                let inner = self.inner_of(whole)?;
                let Some(fields) = self.fields_of(inner) else {
                    self.needs(pos, what, whole);
                    return None;
                };
                if head.is_some_and(|x| self.names_other(pos, x, decl, whole))
                    || self.refuse_taking(pos, decl)
                {
                    return None;
                }
                Some((self.shown(inner), fields))
            }
            _ => {
                self.needs(pos, what, whole);
                None
            }
        }
    }

    /// Whether `decl` is a subtype of the type `of` declares.
    pub(super) fn over_subtype(&mut self, decl: DeclId, of: DeclId) -> bool {
        let ty = self.program().types.named(decl, &[]);
        let base = self.base(ty);
        self.named(base).is_some_and(|x| x.0 == of)
    }

    /// Notes the field a name stands for.
    pub(super) fn used_field(&mut self, pos: Pos, field: FieldType) {
        self.field_label(pos, field, false);
    }

    /// Notes the field that the label at `pos` stands for: beside a value's
    /// name when it is `punned`. A record's has no declaration, so it is at
    /// the label itself.
    pub(super) fn field_label(&mut self, pos: Pos, field: FieldType, punned: bool) {
        let means = match field.means {
            Means::Field {
                file,
                name,
                pos: of,
            } if !of.is_known() => Means::Field { file, name, pos },
            means => means,
        };
        let ty = Some(field.ty);
        match punned {
            true => self.body.labels.set(pos, Label::Field(Use { means, ty })),
            false => self.used(pos, means, ty),
        }
    }

    pub(super) fn annotated(&mut self, written: &TypeExpr) -> Ty {
        let env = self.type_env();
        self.declared.resolve(&env, written, Bare::Filled)
    }

    /// What the types a body writes can name, which `self` is not one of.
    pub(super) fn type_env(&self) -> crate::declare::annotation::Env {
        let mut env = self.body.env.clone();
        if let Some((_, this)) = self.body.interface {
            env.params.retain(|x| x.1 != this);
        }
        env
    }
}
