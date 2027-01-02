//! Struct literals and updates.

use super::unfit::Place;
use nomi_syntax::ast::TypeKind as Written;
use nomi_syntax::ast::{Node, NodeKind, StructFieldVal, StructLit, TypeExpr, VariantKind};
use nomi_syntax::token::Pos;

use crate::arena::{DeclId, TypeId};
use crate::diagnostic::{Diagnostic, Edit, Fix, Problem};
use crate::elaborate::Step;
use crate::infer::Mode;
use crate::known::Item;
use crate::misfit::Misfit;
use crate::misshapen::{Misshapen, Positional};
use crate::names::Name;
use crate::print::spelled;
use crate::program::{Means, Shape};
use crate::refusal::Refusal;
use crate::source::Extent;
use crate::types::TypeKind;

use super::pattern::FieldType;
use super::syntax::starts_at;
use super::{Checker, Old, Ty};

/// Whether a field is written as its name alone: `Point{x}`.
fn is_punned(field: &StructFieldVal) -> bool {
    match &field.value.kind {
        NodeKind::Ident(x) => x.name == field.name && field.value.head.pos == field.pos,
        _ => false,
    }
}

/// What a literal with fields builds.
enum LiteralOwner {
    Type(Name),
    /// A variant, after its enum.
    Variant(Name, Name),
}

/// Where the name in front of the struct literal `node` is, without what
/// qualifies it.
fn head_at(node: &Node, x: &StructLit) -> Pos {
    match x.type_name.as_deref().map(|x| &x.kind) {
        Some(Written::QualifiedType(x)) => x.member.head.pos,
        _ => node.head.pos,
    }
}

impl<'a> Checker<'_, 'a> {
    /// Notes that the label of `written` is `field`'s.
    fn labeled(&mut self, written: &StructFieldVal, field: FieldType) {
        self.field_label(written.pos, field, is_punned(written));
    }

    /// What a message calls a type whose fields are written: its name.
    pub(super) fn shown(&mut self, ty: TypeId) -> Box<str> {
        let ty = self.resolved(ty);
        match self.named(ty) {
            Some((decl, _)) => {
                let name = self.name_of(decl);
                self.text(name).into()
            }
            None => self.program().display(ty).into(),
        }
    }

    pub(super) fn struct_lit(&mut self, node: &'a Node, x: &'a StructLit, want: Ty) -> Ty {
        let before = self.program().diagnostics.len();
        let ty = self.struct_lit_as(node, x, want);
        if !x.positional.is_empty() {
            let since = &self.program().diagnostics[before..];
            let told = |x: &Diagnostic| {
                let Problem::Misshapen(what) = &x.problem else {
                    return false;
                };
                let of_form = matches!(
                    what,
                    Misshapen::Positional { .. }
                        | Misshapen::InBraces { .. }
                        | Misshapen::NamedLiteral { .. }
                );
                of_form && x.pos == node.head.pos
            };
            if !since.iter().any(told) {
                self.unnamed_values(node, x, None);
            }
        }
        ty
    }

    fn struct_lit_as(&mut self, node: &'a Node, x: &'a StructLit, want: Ty) -> Ty {
        let Some(head) = x.type_name.as_deref() else {
            if let Some(base) = &x.spread {
                return self.update(node, x, base);
            }
            return self.unnamed_struct(node, x, want, None);
        };
        let empty = x.fields.is_empty() && x.positional.is_empty() && x.spread.is_none();
        let subject = self.head_subject(head);
        if let Some(variant) = self.pattern_variant(head, subject) {
            self.head_used(head, Some(variant));
            if let Written::SimpleType(_) = &head.kind {
                self.needs_enum(head.head.pos, variant, true);
            }
            return self.variant_lit(node, x, variant, want);
        }
        self.head_used(head, None);
        let Some(decl) = self.head_decl(head) else {
            match &head.kind {
                Written::DotVariantType(_) => self.no_head(node.head.pos, head, want),
                _ if self.no_variant_head(node.head.pos, head) => {}
                _ => self.unresolved(head),
            }
            let before = self.program().diagnostics.len();
            self.values_of(&x.fields);
            if self.is_headed_by_nothing(head) {
                // Nothing says what its values are to be.
                let mut at = 0;
                self.program().diagnostics.retain(|x| {
                    at += 1;
                    at <= before || matches!(x.problem, Problem::UndefinedName { .. })
                });
            }
            return None;
        };
        // The file of `Set` builds one of its fields.
        let std = self.std_head(head);
        match std.filter(|_| self.opaque_outside(decl).is_some()) {
            Some(Item::Map) if empty => {
                self.named_literal(node, head, "map");
                let args = [self.hole(), self.hole()];
                return self.std(Item::Map, &args);
            }
            Some(Item::Map) => {
                let what = Misshapen::NamedLiteral {
                    kind: "map",
                    name: spelled(head).into(),
                    bare: Some("{key => value}".into()),
                };
                self.misshapen(head.head.pos, what);
                self.values_of(&x.fields);
                self.values_of(&x.positional);
                return None;
            }
            Some(kind) => {
                self.in_braces(node, head, kind, x.fields.is_empty(), None);
                self.values_of(&x.fields);
                self.values_of(&x.positional);
                return None;
            }
            None => {}
        }
        // Braces say what a type of another form is made with, and build
        // nothing of it.
        let under = self.written_as(decl);
        let of_fields = under.is_some_and(|x| self.fields_of(x).is_some());
        let of_map = empty && under.is_some_and(|x| self.is(Some(x), Item::Map));
        let refused = (of_fields || of_map)
            && (self.refuse_opaque(head_at(node, x), decl)
                || self.refuse_opaque_base(node.head.pos, decl));
        if refused {
            self.values_of(&x.fields);
            return None;
        }
        let whole = self.fresh(decl, want)?;
        if let (Some(target), true) = (self.map_under(whole), empty) {
            return Some(target);
        }
        self.whole_lit(node, x, whole, want, None)
    }

    fn head_used(&mut self, head: &'a TypeExpr, variant: Option<DeclId>) {
        self.pattern_head(head, variant);
    }

    fn map_under(&mut self, whole: TypeId) -> Ty {
        let base = self.base(whole);
        let under = self.inner_of(base).unwrap_or(base);
        let under = self.base(under);
        self.is(Some(under), Item::Map).then_some(whole)
    }

    fn values_of(&mut self, fields: &'a [StructFieldVal]) {
        for field in fields {
            self.expr(&field.value);
        }
    }

    /// A literal of `whole`: a struct, or a `type` or a subtype over one.
    fn whole_lit(
        &mut self,
        node: &'a Node,
        x: &'a StructLit,
        whole: TypeId,
        want: Ty,
        owner: Option<Name>,
    ) -> Ty {
        let base = self.base(whole);
        let under = self.inner_of(base);
        // The literal of a type over a subtype is held to the subtype's rule
        // with its own.
        let shape = under.map(|x| self.base(x));
        let decl = self.named(base).map(|x| x.0);
        let owner = owner.or_else(|| Some(self.name_of(decl?)));
        if let Some(under) = shape.filter(|&x| self.fields_of(x).is_some()) {
            let ty = self.unnamed_struct(node, x, Some(under), owner)?;
            if !self.attempt(Mode::Assign, under, ty) {
                self.mismatch("type mismatch", node.head.pos, under, ty);
            }
            return Some(self.resolved(whole));
        }
        let Some((decl, args)) = self.named(base) else {
            self.values_of(&x.fields);
            return Some(whole);
        };
        let Some(fields) = self.open_fields(decl) else {
            self.values_of(&x.fields);
            let (ty, base) = (self.resolved(whole), self.resolved(base));
            let help = self.opaque_help(ty);
            let opaque = help.is_some();
            let what = Problem::NotAStruct { ty, base, opaque };
            self.problem_helped(node.head.pos, what, help, None);
            return Some(whole);
        };
        let params = self.program().type_decl(decl).map(|x| x.params.clone());
        let params = params.unwrap_or_default();
        let mut opening = self.opening(&params);
        for (i, &arg) in args.iter().enumerate().take(params.len()) {
            // What the place says whole is what a field is held to.
            match self.open(arg) {
                true => self.unify(Mode::Same, opening.vars[i], arg),
                false => {
                    opening.vars[i] = self.resolved(arg);
                    true
                }
            };
        }
        // What the place asks for that is not known whole still says how a
        // field is read.
        let hints = want.and_then(|want| {
            let want = self.base(want);
            self.named(want).filter(|x| x.0 == decl).map(|x| x.1)
        });
        let known = hints.iter().flatten().copied();
        for (hint, &arg) in known.zip(&args) {
            if self.open(arg) && !self.unsolved(Some(hint)) {
                self.unify(Mode::Same, arg, hint);
            }
        }
        let owner = LiteralOwner::Type(owner.unwrap_or_else(|| self.name_of(decl)));
        self.fields_lit(node, x, &fields, &mut opening, hints.as_deref(), &owner);
        for (&var, &arg) in opening.vars.clone().iter().zip(&args) {
            if self.open(arg) {
                self.attempt(Mode::Same, arg, var);
            }
        }
        Some(self.close(&opening, whole))
    }

    /// The fields of a struct as its declaration says them.
    fn open_fields(&mut self, decl: DeclId) -> Option<Vec<FieldType>> {
        let of = self.program().type_decl(decl)?.clone();
        let Shape::Struct { fields, .. } = of.shape else {
            return None;
        };
        let args = self.program().types.params_of(&of.params);
        let whole = self.program().types.named(decl, &args);
        Some(self.declared_fields(decl, &fields, whole))
    }

    /// Reports the values of `x` that no field is named for, where the
    /// literal's `fields` are known.
    fn unnamed_values(&mut self, node: &'a Node, x: &'a StructLit, fields: Option<&[FieldType]>) {
        let name: Box<str> = x
            .type_name
            .as_deref()
            .map_or("".into(), |x| spelled(x).into());
        let (given, unnamed) = (x.fields.len() + x.positional.len(), x.positional.len());
        let mut fix = None;
        let fields = fields.map(|fields| {
            let shown = |x: &FieldType| (Box::from(self.text(x.name)), x.has_default);
            let names: Vec<(Box<str>, bool)> = fields.iter().map(shown).collect();
            let rest = names.get(unnamed..);
            let one_line =
                |x: &StructFieldVal| starts_at(&x.value).line == x.value.head.span.end.line;
            let fits = x.fields.is_empty()
                && rest.is_some_and(|x| x.iter().all(|x| x.1))
                && x.positional.iter().all(one_line);
            let fit = fits.then(|| {
                let edits =
                    x.positional.iter().zip(&names).map(|(value, (name, _))| {
                        Edit::new(value.pos, value.pos, format!("{name}: "))
                    });
                fix = Some(Fix::new("Name the fields".to_string(), edits.collect()));
                x.positional
                    .iter()
                    .map(|x| self.written(&x.value))
                    .collect()
            });
            Positional {
                fields: names,
                fit,
                given,
                unnamed,
            }
        });
        self.misshapen(node.head.pos, Misshapen::Positional { name, fields });
        if let Some(last) = self.program().diagnostics.last_mut() {
            last.fix = fix;
        }
        self.values_of(&x.fields);
        self.values_of(&x.positional);
    }

    /// Checks the fields of a literal, whose types speak of `opening`'s
    /// parameters.
    fn fields_lit(
        &mut self,
        node: &'a Node,
        x: &'a StructLit,
        fields: &[FieldType],
        opening: &mut super::solve::Opening,
        hints: Option<&[TypeId]>,
        owner: &LiteralOwner,
    ) {
        let shown: Box<str> = match *owner {
            LiteralOwner::Type(name) => self.text(name).into(),
            LiteralOwner::Variant(owner, name) => {
                format!("{}.{}", self.text(owner), self.text(name)).into()
            }
        };
        if !x.positional.is_empty() {
            return self.unnamed_values(node, x, Some(fields));
        }
        let params = opening.params.clone();
        for written in &x.fields {
            let name = self.intern(&written.name);
            let Some(field) = fields.iter().find(|x| x.name == name).copied() else {
                self.expr(&written.value);
                let problem = match *owner {
                    LiteralOwner::Type(_) => Problem::NoLiteralField {
                        owner: shown.clone(),
                        name,
                    },
                    LiteralOwner::Variant(owner, variant) => Problem::NoVariantField {
                        owner,
                        variant,
                        name,
                    },
                };
                self.problem(written.pos, problem);
                continue;
            };
            let declared = self.open_type(opening, field.ty);
            let mut asked = self.asked(opening, declared);
            if let (Some(hints), true) = (hints, self.foreign(asked)) {
                let twins: Vec<_> = params
                    .iter()
                    .filter_map(|x| self.kept.twins.get(x).copied())
                    .collect();
                // What the place's own call has yet to solve says nothing.
                let (mut from, mut to) = (Vec::new(), Vec::new());
                for (&twin, &hint) in twins.iter().zip(hints) {
                    if !self.foreign(hint) {
                        from.push(twin);
                        to.push(hint);
                    }
                }
                if twins.len() == hints.len() {
                    asked = self.program().types.substitute(asked, &from, &to);
                }
            }
            if let Some(have) = self.expr_as(&written.value, asked) {
                if !self.meet(opening, declared, have, &written.value) {
                    let want = self.asked(opening, declared);
                    let (what, at) = match owner {
                        LiteralOwner::Type(_) => {
                            let owner = shown.clone();
                            (Misfit::Field { name, owner }, Place::from(&*written.value))
                        }
                        LiteralOwner::Variant(..) => {
                            (Misfit::VariantField(name), written.pos.into())
                        }
                    };
                    self.mismatch(what, at, want, have);
                }
            }
            let ty = declared;
            self.labeled(written, FieldType { ty, ..field });
        }
        let given = self.written_fields(x);
        // A struct's are at the start of what qualifies its name.
        let at = match owner {
            LiteralOwner::Type(_) => node.head.pos,
            LiteralOwner::Variant(..) => head_at(node, x),
        };
        self.missing_fields((at, node), fields, &given, &shown);
    }

    /// `Shape.Circle{…}`
    fn variant_lit(&mut self, node: &'a Node, x: &'a StructLit, variant: DeclId, want: Ty) -> Ty {
        let head = x.type_name.as_deref()?;
        let owner = self.program().decls[variant].parent?;
        if self.refuse_opaque_variant(head_at(node, x), variant) {
            self.values_of(&x.fields);
            return None;
        }
        let of = self.variant(variant)?;
        let params = self.program().type_decl(owner)?.params.clone();
        let args = self.program().types.params_of(&params);
        let whole = self.program().types.named(owner, &args);
        let mut fields = self.declared_fields(variant, &of.fields, whole);
        let mut opening = self.opening(&params);
        let result = self.open_type(&opening, whole);
        let mut hints = None;
        if let Some(want) = want {
            let want = self.base(want);
            if let Some((decl, args)) = self.named(want) {
                if decl == owner {
                    for (&var, &arg) in opening.vars.clone().iter().zip(&args) {
                        if !self.unsolved(Some(arg)) && !self.foreign(arg) {
                            self.unify(Mode::Same, var, arg);
                        }
                    }
                    hints = Some(args);
                }
            }
        }
        if of.fields.is_empty() {
            let payload = self.payload_of(variant, whole);
            let held = payload.filter(|_| of.kind == VariantKind::Embedded);
            match held.and_then(|ty| self.fields_of(ty)) {
                Some(held) => fields = held,
                None => {
                    self.values_of(&x.fields);
                    let empty = x.fields.is_empty() && x.positional.is_empty();
                    if empty && payload.is_some_and(|x| self.map_under(x).is_some()) {
                        return Some(self.close(&opening, result));
                    }
                    let label = spelled(head).into();
                    if payload.is_none() {
                        let refusal = Refusal::NoBraces {
                            label,
                            brackets: false,
                        };
                        self.problem(node, Problem::Refused(refusal));
                    } else {
                        let what = Misshapen::BracesOnPayload { label };
                        self.misshapen(node, what);
                    }
                    return Some(self.close(&opening, result));
                }
            }
        }
        if let Some(base) = &x.spread {
            self.expr(base);
        }
        let of = LiteralOwner::Variant(self.name_of(owner), self.name_of(variant));
        self.fields_lit(node, x, &fields, &mut opening, hints.as_deref(), &of);
        Some(self.close(&opening, result))
    }

    /// `{x: 1}`: the struct its place asks for, or a record.
    fn unnamed_struct(
        &mut self,
        node: &'a Node,
        x: &'a StructLit,
        want: Ty,
        owner: Option<Name>,
    ) -> Ty {
        let base = want.map(|want| self.base(want));
        if let (Some(want), Some(base)) = (want, base) {
            if let &TypeKind::Partial(of) = self.kind(base) {
                let of = self.resolved(of);
                if !x.fields.is_empty() && self.fields_of(of).is_some_and(|x| !x.is_empty()) {
                    return self.patch(node, x, of);
                }
            }
            if let Some((decl, _)) = self.named(base) {
                if let Some(Shape::Struct { .. }) = self.shape_of(base) {
                    if self.refuse_opaque(node.head.pos, decl) {
                        self.values_of(&x.fields);
                        return None;
                    }
                    let whole = self.fresh(decl, Some(base))?;
                    let ty = self.whole_lit(node, x, whole, Some(want), owner)?;
                    let built = self.base(ty);
                    self.note(node.head.id, Step::Target(built));
                    return Some(ty);
                }
            }
        }
        let asked = match base.map(|ty| self.kind(ty).clone()) {
            Some(TypeKind::Record(fields)) => fields.to_vec(),
            _ => Vec::new(),
        };
        let patch = self.body.patch.as_ref();
        let patch = patch.is_some_and(|x| x.at == node.head.id);
        let mut fields = Vec::new();
        let mut known = true;
        for field in &x.fields {
            let name = self.intern(&field.name);
            let want = asked.iter().find(|x| x.0 == name).map(|x| x.1);
            let (file, what) = (self.file(), "anon struct field name");
            self.snake(file, field.pos, &field.name, what);
            // An update of a value that nothing is known of.
            let ty = match patch {
                true => {
                    let old = Old::of(self.program().types.unknown(), false, &field.value);
                    self.updating(old, |c| c.expr_wanting(&field.value, want))
                }
                false => self.expr_wanting(&field.value, want),
            };
            let Some(ty) = ty else {
                known = false;
                continue;
            };
            self.value_name(file, field.pos, field.name.clone(), what, ty);
            if fields.iter().any(|x: &(_, _)| x.0 == name) {
                continue;
            }
            fields.push((name, ty));
            let (file, pos) = (self.file(), field.pos);
            let means = Means::Field { file, name, pos };
            let of = FieldType {
                name,
                ty,
                means,
                has_default: false,
            };
            self.labeled(field, of);
        }
        known.then(|| self.program().types.intern(TypeKind::Record(fields.into())))
    }

    /// The fields to change in a `Partial<of>`.
    fn patch(&mut self, node: &'a Node, x: &'a StructLit, of: TypeId) -> Ty {
        let declared = self.fields_of(of).unwrap_or_default();
        let patch = self.body.patch.clone().filter(|x| x.at == node.head.id);
        let mut fields = Vec::new();
        for written in &x.fields {
            let name = self.intern(&written.name);
            let Some(field) = declared.iter().find(|x| x.name == name).copied() else {
                match patch {
                    Some(_) => self.new_value(&written.value),
                    None => self.expr(&written.value),
                };
                let owner = self.shown(of);
                self.problem(written.pos, Problem::NoLiteralField { owner, name });
                continue;
            };
            let have = match &patch {
                Some(patch) => {
                    self.updates_with(&written.value);
                    let old = Old::of(field.ty, false, &written.value);
                    let old = old.read(patch.of.as_ref(), name);
                    self.updating(old, |c| c.expr_as(&written.value, field.ty))
                }
                None => self.expr_as(&written.value, field.ty),
            };
            self.labeled(written, field);
            if let Some(have) = have {
                let owner = self.shown(of);
                let what = Misfit::Field { name, owner };
                if self.must_fit(what, &written.value, field.ty, have) {
                    fields.push((name, have));
                }
            }
        }
        self.refuse_update(node, of);
        if fields.len() < x.fields.len() {
            return None;
        }
        Some(self.program().types.intern(TypeKind::Record(fields.into())))
    }

    /// Whether `have` says what to change in an `of`: a whole one, or a
    /// record of some of its fields.
    pub(super) fn changes(&mut self, of: TypeId, have: TypeId) -> bool {
        if self.fits(of, have) {
            return true;
        }
        let have = self.resolved(have);
        let written = match self.kind(have).clone() {
            TypeKind::Partial(inner) => return self.fits(of, inner),
            TypeKind::Record(fields) => fields,
            _ => return false,
        };
        let Some(declared) = self.fields_of(of) else {
            return false;
        };
        written.iter().all(|&(name, have)| {
            let field = declared.iter().find(|x| x.name == name);
            field.is_some_and(|x| self.fits(x.ty, have))
        })
    }

    /// Checks the values of an update whose fields are not to be known.
    fn updating_all(&mut self, x: &'a StructLit) {
        for written in &x.fields {
            self.new_value(&written.value);
        }
    }

    /// Checks the new value of a field or a key whose old one nothing is known
    /// of.
    pub(super) fn new_value(&mut self, value: &'a Node) -> Ty {
        let old = Old::of(self.program().types.unknown(), false, value);
        self.updating(old, |c| c.expr(value))
    }

    /// `{..base, x: 1}`, which is what its base is. A value may read `old`.
    fn update(&mut self, node: &'a Node, x: &'a StructLit, base: &'a Node) -> Ty {
        self.spreads_old(base);
        let path = self.updated(node, x.spread_pos, base);
        let ty = self.expr(base);
        let whole = ty.map(|ty| self.base(ty));
        let fields = whole.and_then(|whole| {
            let fields = self.fields_of(whole);
            fields.or_else(|| {
                let inner = self.inner_of(whole)?;
                self.fields_of(inner)
            })
        });
        let Some(fields) = fields else {
            self.updating_all(x);
            let ty = whole.filter(|&x| !self.is_refused(x))?;
            let is_map = self.is(Some(ty), Item::Map);
            if is_map && x.fields.is_empty() {
                let at = Extent {
                    start: x.spread_pos,
                    end: base.head.span.end,
                };
                self.spread_alone(at, base, super::literal::NO_ENTRIES);
                return Some(ty);
            }
            let bare = matches!(base.kind, NodeKind::CurrentValue(_));
            let within = bare && self.is(Some(ty), Item::Option);
            let help = match within {
                true => Some(
                    "a bare `..` cannot reach inside an Option, which may hold no value; write a \
                     whole value",
                ),
                false => is_map.then_some("a map update is written `{..base, key => value}`"),
            };
            let help = help.map(String::from);
            let problem = Problem::NotSpreadable {
                into: "struct",
                ty,
                bare: false,
            };
            self.problem_helped(x.spread_pos, problem, help, None);
            return None;
        };
        if let (Some(whole), Some(first)) = (whole, x.fields.first()) {
            let name = self.intern(&first.name);
            if self.refuse_opaque_field(first.pos, whole, name) {
                self.updating_all(x);
                return Some(whole);
            }
            if self.refuse_rebuild(first.pos, whole) {
                self.updating_all(x);
                return Some(whole);
            }
        }
        if x.fields.is_empty() {
            self.spread_alone(x.spread_pos, base, "a struct spread with no fields");
        } else if let Some(whole) = whole {
            self.refuse_update(node, whole);
        }
        let bare = matches!(base.kind, NodeKind::CurrentValue(_));
        let missing = bare && self.body.old.as_ref().is_some_and(|x| x.missing);
        let shown = whole.map_or_else(|| "".into(), |x| self.shown(x));
        for written in &x.fields {
            let name = self.intern(&written.name);
            let Some(field) = fields.iter().find(|x| x.name == name).copied() else {
                self.new_value(&written.value);
                let owner = shown.clone();
                self.problem(written.pos, Problem::NoLiteralField { owner, name });
                continue;
            };
            self.updates_with(&written.value);
            let old = Old::of(field.ty, missing, &written.value).read(path.as_ref(), name);
            let have = self.updating(old, |c| c.expr_as(&written.value, field.ty));
            if let Some(have) = have {
                let owner = shown.clone();
                let what = Misfit::Field { name, owner };
                self.must_fit(what, &written.value, field.ty, have);
            }
            self.labeled(written, field);
        }
        if missing {
            let given = self.written_fields(x);
            let lacking = fields.iter();
            let lacking = lacking.filter(|x| !x.has_default && !given.contains(&x.name));
            let fields: Vec<Box<str>> = lacking.map(|x| self.text(x.name).into()).collect();
            if !fields.is_empty() {
                let owner = shown;
                let what = Misshapen::NothingToStartFrom { owner, fields };
                self.misshapen(x.spread_pos, what);
            }
        }
        whole
    }
}
