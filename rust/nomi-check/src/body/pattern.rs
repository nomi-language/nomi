//! Patterns: what each takes apart, and the names it binds.

use nomi_syntax::ast::TypeKind as Written;
use nomi_syntax::ast::{EnumPattern, ListPattern, Node, NodeKind, StructPattern, TypeExpr};
use nomi_syntax::token::Pos;

use crate::arena::{DeclId, TypeId};
use crate::declare::annotation::Bare;
use crate::known::Item;
use crate::misfit::Misfit;
use crate::names::Name;
use crate::program::{LocalKind, Meaning, Means, Shape, Target, Variant};
use crate::types::TypeKind;

use super::{Checker, Ty};

/// The name after any module or type.
pub(super) fn last_name(head: &TypeExpr) -> &str {
    match &head.kind {
        Written::SimpleType(x) => &x.name,
        Written::GenericType(x) => &x.name,
        Written::QualifiedType(x) => last_name(&x.member),
        Written::DotVariantType(x) => &x.name,
        _ => "",
    }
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
            if let Some(super::names::Found::Decl(decl)) = self.find(&name) {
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
                    Some(super::names::Found::Decl(decl)) => Some(decl),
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
                        self.declared.note_module(&env, pos, &x.module);
                        if variant.is_none() {
                            let member = self.intern(last_name(&x.member));
                            let scope = self.program().module_scope(file);
                            let found = scope.names.get(&member).map(|x| x.target);
                            if let Some(Target::Decl(decl)) = found {
                                self.used(x.member.head.pos, Means::Decl(decl), None);
                            }
                        }
                        for segment in &x.path {
                            let name = self.intern(&segment.name);
                            let scope = self.program().module_scope(file);
                            let found = scope.names.get(&name).map(|x| x.target);
                            if let Some(Target::Decl(decl)) = found {
                                self.used(segment.pos, Means::Decl(decl), None);
                            }
                        }
                    }
                    _ => {}
                }
                if let Some(decl) = variant {
                    self.used(x.member.head.pos, Means::Decl(decl), None);
                }
            }
            _ => {}
        }
    }

    /// The type a pattern's head names, when it names one.
    fn head_type(&mut self, head: &'a TypeExpr) -> Option<DeclId> {
        let env = self.body.env.clone();
        match &head.kind {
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
        }
    }

    /// Checks `pattern` against a value of `ty`.
    pub(super) fn pattern(&mut self, pattern: &'a Node, ty: Ty) {
        let value = ty.map(|ty| self.resolved(ty));
        let whole = value.map(|ty| self.base(ty));
        let pos = pattern.head.pos;
        match &pattern.kind {
            NodeKind::WildcardPattern(_) => self.wildcard(pos, value),
            NodeKind::IdentPattern(x) => {
                self.define(&x.name, pos, LocalKind::Binding, value);
            }
            NodeKind::AsPattern(x) => {
                self.pattern(&x.pattern, value);
                let local = self.define(&x.name, x.name_pos, LocalKind::Binding, value);
                if !self.body.in_or {
                    let facts = self.match_facts(local, &x.pattern, true);
                    self.bind_facts(local, &facts);
                }
            }
            NodeKind::OrPattern(x) => self.either(&x.alternatives, value),
            NodeKind::IntLit(_)
            | NodeKind::FloatLit(_)
            | NodeKind::DecimalLit(_)
            | NodeKind::PercentLit(_) => {
                if let Some(ty) = whole.filter(|&x| self.takes_number(pattern, x)) {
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
                let string = self.std(Item::String, &[]);
                self.pattern(&x.right, string);
            }
            NodeKind::TuplePattern(x) => {
                let items = whole.and_then(|ty| match self.kind(ty) {
                    TypeKind::Tuple(items) if items.len() == x.patterns.len() => {
                        Some(items.to_vec())
                    }
                    _ => None,
                });
                for (i, part) in x.patterns.iter().enumerate() {
                    self.pattern(part, items.as_ref().map(|x| x[i]));
                }
            }
            NodeKind::EnumPattern(x) => self.enum_pattern(pattern, x, value, whole),
            NodeKind::StructPattern(x) => self.struct_pattern(pattern, x, value, whole),
            NodeKind::ListPattern(x) => self.list_pattern(pattern, x, value, whole),
            NodeKind::MapPattern(x) => {
                let mut shape = whole;
                if let Some(head) = x.type_name.as_deref() {
                    shape = self.under_head(pattern, head, value, whole);
                }
                let args = shape.and_then(|ty| self.args_of(ty, Item::Map).map(<[TypeId]>::to_vec));
                let value = args.and_then(|x| x.get(1).copied());
                for entry in &x.entries {
                    self.expr(&entry.key);
                    self.pattern(&entry.pattern, value);
                }
            }
            _ => {}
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
            _ => Item::String,
        };
        let own = self.std(item, &[]);
        if let (Some(own), Some(whole)) = (own, whole) {
            if !self.unify(crate::infer::Mode::Same, whole, own) {
                let literal = self.written(pattern);
                self.mismatch(Misfit::Pattern { literal }, pattern.head.pos, whole, own);
            }
        }
    }

    /// The alternatives of an `or`, which bind the same names.
    fn either(&mut self, alternatives: &'a [Node], ty: Ty) {
        let in_or = std::mem::replace(&mut self.body.in_or, true);
        let depth = self.body.frames.len();
        for (i, alternative) in alternatives.iter().enumerate() {
            let before = self.body.frames.len();
            self.pattern(alternative, ty);
            if i == 0 {
                continue;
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
                let locals = &self.declared.program.locals;
                let types = first.map(|x| (locals[x].ty, locals[id].ty));
                if let Some((Some(first), Some(next))) = types {
                    self.unify(crate::infer::Mode::Same, first, next);
                }
            }
        }
        self.body.in_or = in_or;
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
            let inner = whole.and_then(|ty| self.inner_of(ty));
            let inner = inner.or_else(|| self.self_inner());
            return bind(self, inner);
        }
        let variant = self.pattern_variant(&x.variant, whole);
        self.pattern_head(&x.variant, variant);
        let Some(whole) = whole else {
            return bind(self, None);
        };
        if let Some(variant) = variant {
            let payload = self.payload_of(variant, whole);
            return bind(self, payload);
        }
        let value = value.unwrap_or(whole);
        if let Some(tested) = self.subtype_head(node, &x.variant, value) {
            let both = self.program().intersection(&[value, tested.subtype]);
            return bind(self, Some(both));
        }
        let inner = self.inner_of(whole);
        bind(self, inner);
    }

    /// The subtype that the head of the pattern `node` names, for a value of
    /// `ty`. One whose rule is a `type`'s, not a test, is none.
    fn subtype_head(&mut self, node: &Node, head: &'a TypeExpr, ty: TypeId) -> Option<Tested> {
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
        let args = infer.arguments(self.declared.program, &of.params);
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

    /// The type under a list, map or struct pattern's head: a variant's
    /// payload, or what a `type` is over.
    fn under_head(&mut self, node: &Node, head: &'a TypeExpr, value: Ty, whole: Ty) -> Ty {
        let variant = self.pattern_variant(head, whole);
        self.pattern_head(head, variant);
        let whole = whole?;
        let value = value.unwrap_or(whole);
        if variant.is_none() && self.subtype_head(node, head, value).is_some() {
            return Some(whole);
        }
        let under = match variant {
            Some(variant) => self.payload_of(variant, whole),
            None => self.inner_of(whole).or(Some(whole)),
        };
        under.map(|ty| self.base(ty))
    }

    fn list_pattern(&mut self, node: &Node, x: &'a ListPattern, value: Ty, whole: Ty) {
        let mut shape = whole;
        if let Some(head) = x.type_name.as_deref() {
            shape = self.under_head(node, head, value, whole);
        } else if let Some(ty) = whole {
            if let Some(inner) = self.inner_of(ty) {
                shape = Some(self.base(inner));
            }
        }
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
                shape = None;
            }
        }
        for head in &x.heads {
            match item.filter(|_| is_set) {
                Some(item) => {
                    self.expr_as(head, item);
                }
                None => self.pattern(head, item),
            }
        }
        if let Some(rest) = x.tail_spread.as_deref() {
            if !x.bare_rest {
                self.pattern(rest, shape);
            } else if let NodeKind::WildcardPattern(_) = rest.kind {
                self.wildcard(rest.head.pos, shape);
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
        let mut fields = None;
        if let Some(head) = x.type_name.as_deref() {
            let variant = self.pattern_variant(head, whole);
            self.pattern_head(head, variant);
            if let (None, Some(value)) = (variant, value) {
                self.subtype_head(node, head, value);
            }
            if let (Some(variant), Some(whole)) = (variant, whole) {
                let of = self.variant(variant);
                if let Some(of) = of {
                    fields = Some(self.declared_fields(variant, &of.fields, whole));
                    if of.fields.is_empty() {
                        fields = self
                            .payload_of(variant, whole)
                            .and_then(|ty| self.fields_of(ty));
                    }
                }
            }
        }
        if let (None, Some(whole)) = (&fields, whole) {
            fields = self.fields_of(whole);
            if fields.is_none() {
                let inner = self.inner_of(whole);
                fields = inner.and_then(|ty| self.fields_of(ty));
            }
        }
        let fields = fields.unwrap_or_default();
        for part in &x.fields {
            let name = self.intern(&part.name);
            let field = fields.iter().find(|x| x.name == name).copied();
            let ty = field.map(|x| x.ty);
            match &part.pattern {
                Some(pattern) => self.pattern(pattern, ty),
                None if !part.binding.is_empty() => {
                    self.define(&part.binding, part.binding_pos, LocalKind::Binding, ty);
                }
                None => {}
            }
            let punned = part.binding == part.name && part.name_pos == part.binding_pos;
            if let (Some(field), false) = (field, punned) {
                self.used_field(part.name_pos, field);
            }
        }
    }

    /// Notes the field a name stands for. A record's has no declaration, so
    /// it is at the name itself.
    pub(super) fn used_field(&mut self, pos: Pos, field: FieldType) {
        let means = match field.means {
            Means::Field {
                file,
                name,
                pos: of,
            } if !of.is_known() => Means::Field { file, name, pos },
            means => means,
        };
        self.used(pos, means, Some(field.ty));
    }

    pub(super) fn annotated(&mut self, written: &TypeExpr) -> Ty {
        let env = self.body.env.clone();
        self.declared.resolve(&env, written, Bare::Filled)
    }
}
