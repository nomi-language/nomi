//! Patterns: tests, the parts they read and the names they bind.
//!
//! Lowering a pattern goes on in the block where it matched. Where it does
//! not, control goes to the block given, or to the function's one block for
//! a pattern that has to match.

use nomi_image::*;

use super::flow::Bound;
use super::{Builder, Def, Val};
use crate::body::*;
use crate::input::{gap, Payload, Point, Result, Shape, Str, Ty, Type, TypeId};

/// A variant of an enum, as a test and a read of it name it.
#[derive(Clone)]
pub(super) struct VariantOf {
    decl: TypeId,
    name: Str,
    pub(super) payload: Payload,
}

impl VariantOf {
    pub(super) fn name(&self) -> &str {
        &self.name
    }
}

impl Builder<'_> {
    /// Goes on in a new block when `cond` holds, else to `next`.
    pub(super) fn pass(&mut self, at: Point, cond: Temp, next: Option<BlockId>) {
        let next = match next.or(self.frame().unmatched) {
            Some(next) => next,
            None => {
                let block = self.block(at, "pattern mismatch");
                let from = self.enter(block);
                let pos = self.pos(at);
                self.emit(Instr::NoMatch(NoMatch { pos }));
                self.jump(at, block);
                self.enter(from);
                self.frame().unmatched = Some(block);
                block
            }
        };
        let passed = self.block(at, "pattern passed");
        self.branch(at, cond, passed, next);
        self.enter(passed);
    }

    pub(super) fn matches(
        &mut self,
        at: Point,
        subj: Temp,
        kind: MatchKind,
        with: impl FnOnce(&mut Self, &mut Match),
    ) -> Temp {
        let ty = self.bool();
        let dst = self.temp(ty, Def::Other);
        let mut m = Match {
            pos: self.pos(at),
            dst,
            subj,
            arg: Temp::NONE,
            kind,
            sym: None,
            text: StrId(0),
            idx: 0,
            embeds: None,
        };
        with(self, &mut m);
        self.emit(Instr::Match(m));
        dst
    }

    pub(super) fn variant_of(&self, decl: TypeId, name: &str) -> Result<VariantOf> {
        match &self.tables.decl(decl).shape {
            Shape::Enum(variants) => match variants.iter().find(|v| &*v.name == name) {
                Some(v) => Ok(VariantOf {
                    decl,
                    name: v.name.clone(),
                    payload: v.payload.clone(),
                }),
                None => gap("a variant its enum does not declare"),
            },
            _ => gap("a variant of no enum"),
        }
    }

    fn embedded(&mut self, v: &VariantOf) -> Option<SymbolId> {
        match v.payload {
            Payload::Embedded(ty) => match &*self.tables.kind(self.tables.plain(ty)) {
                Type::Named(decl, _) => Some(self.type_sym(*decl)),
                _ => None,
            },
            _ => None,
        }
    }

    pub(super) fn variant_test(&mut self, at: Point, subj: Val, v: &VariantOf) -> Result<Temp> {
        let embeds = self.embedded(v);
        Ok(self.matches(at, subj.t, MatchKind::Variant, |b, m| {
            m.sym = Some(b.type_sym(v.decl));
            m.text = b.pool.str(&v.name);
            m.embeds = embeds;
        }))
    }

    fn payload_part(
        &mut self,
        at: Point,
        subj: Val,
        v: &VariantOf,
        field: Option<(usize, &str)>,
        ty: Ty,
    ) -> Val {
        let embeds = self.embedded(v);
        self.proj(at, subj, ty, ProjKind::Payload, |b, p| {
            p.sym = Some(b.type_sym(v.decl));
            p.text = b.pool.str(&v.name);
            p.embeds = embeds;
            if let Some((index, field)) = field {
                p.field = b.pool.str(field);
                p.idx = index as i64;
            }
        })
    }

    /// The value a variant holds, or the one of a field. One with no parts is
    /// not read: it is made again.
    pub(super) fn payload_value(
        &mut self,
        at: Point,
        subj: Val,
        v: &VariantOf,
        field: Option<(usize, &str)>,
        ty: Ty,
    ) -> Val {
        match &*self.tables.kind(ty) {
            Type::Unit if !self.of_prelude(subj.ty) && !self.outcome(subj.ty) => {
                self.unit_const(at)
            }
            Type::Named(decl, _) if self.is_marker(ty) => self.marker(at, ty, *decl),
            _ => self.payload_part(at, subj, v, field, ty),
        }
    }

    /// Whether `ty` is how a task ended, which the runtime has.
    fn outcome(&self, ty: Ty) -> bool {
        match &*self.tables.kind(ty) {
            Type::Named(decl, _) => &*self.tables.decl(*decl).module == "std/tasks",
            _ => false,
        }
    }

    fn of_prelude(&self, ty: Ty) -> bool {
        match &*self.tables.kind(ty) {
            Type::Named(decl, _) => crate::valtype::prelude(&self.tables.decl(*decl)),
            _ => false,
        }
    }

    /// What a variant holds: its one value, or a record of its fields.
    pub(super) fn variant_value(&mut self, at: Point, subj: Val, v: &VariantOf) -> Result<Val> {
        match &v.payload {
            Payload::None => gap("the value of a variant that holds none"),
            Payload::Value { ty, .. } | Payload::Embedded(ty) => {
                let ty = self.part(subj.ty, *ty);
                let value = self.payload_value(at, subj, v, None, ty);
                match (&v.payload, self.inner_type(ty)) {
                    (Payload::Embedded(_), Some((_, inner))) => Ok(self.inner(at, value, inner)),
                    _ => Ok(value),
                }
            }
            Payload::Fields(fields) => {
                let mut parts = Vec::new();
                for (i, f) in fields.iter().enumerate() {
                    let ty = self.part(subj.ty, f.ty);
                    let value = self.payload_part(at, subj, v, Some((i, &f.name)), ty);
                    parts.push((f.name.clone(), value));
                }
                parts.sort_by(|a, b| a.0.cmp(&b.0));
                let ty = parts.iter().map(|(n, v)| (n.clone(), v.ty)).collect();
                let ty = self.tables.ty(Type::Record(ty));
                let names: Vec<_> = parts.iter().map(|(n, _)| self.pool.str(n)).collect();
                let ops = parts.iter().map(|(_, v)| v.t).collect();
                Ok(self.make(at, ty, false, MakeKind::Record, ops, |_, m| {
                    m.names = List::from(names)
                }))
            }
        }
    }

    /// `v` as a value of the enum whose variant embeds its type.
    pub(super) fn embed_make(&mut self, at: Point, ty: Ty, of: &VariantOf, v: Val) -> Val {
        let embeds = self.embedded(of);
        let ops = if self.is_marker(v.ty) {
            Vec::new()
        } else {
            vec![v.t]
        };
        self.make(at, ty, true, MakeKind::Variant, ops, |b, m| {
            m.typ = Some(b.type_sym(of.decl));
            m.text = b.pool.str(&of.name);
            m.embeds = embeds;
        })
    }

    fn is_marker(&self, ty: Ty) -> bool {
        match &*self.tables.kind(ty) {
            Type::Named(decl, _) => matches!(
                self.tables.decl(*decl).shape,
                Shape::Wrapper { inner: None, .. }
            ),
            _ => false,
        }
    }

    /// What a binding whose `else` may answer a value reads, and what its
    /// pattern does with it.
    pub(super) fn fallback(&mut self, p: &Pattern) -> Result<(VariantOf, Bound)> {
        let PatternKind::Variant {
            decl,
            variant,
            payload,
            fields,
            whole,
        } = &p.kind
        else {
            return gap("a fallback of a pattern that names no variant");
        };
        let of = self.variant_of(*decl, variant)?;
        let bound = match (whole, payload, fields) {
            (Some(whole), ..) => Bound::Name(*whole),
            (_, Some(p), _) if matches!(p.kind, PatternKind::Any) => Bound::Nothing,
            (_, Some(p), _) => Bound::Pattern((**p).clone()),
            (_, _, Some(fields)) => Bound::Pattern(Pattern {
                always: true,
                kind: PatternKind::Record(fields.clone()),
                ..p.clone()
            }),
            _ => Bound::Nothing,
        };
        Ok((of, bound))
    }

    /// Tests `v` against `p` and binds its names.
    pub(super) fn pattern(&mut self, p: &Pattern, v: Val, next: Option<BlockId>) -> Result<()> {
        let at = p.pos;
        match &p.kind {
            PatternKind::Any | PatternKind::Name(None) => Ok(()),
            PatternKind::Name(Some(local)) => self.bind(at, *local, v),
            PatternKind::As(inner, local) => {
                self.pattern(inner, v, next)?;
                self.bind(at, *local, v)
            }
            PatternKind::Or(choices) => self.either(at, choices, v, next),
            PatternKind::Literal(value) => {
                let lit = self.lower(value)?;
                self.literal(at, v.t, lit.t, next);
                Ok(())
            }
            PatternKind::Prefix(prefix, text, rest) => {
                let lit = self.lower(prefix)?;
                let ok = self.matches(at, v.t, MatchKind::StrPrefix, |_, m| m.arg = lit.t);
                self.pass(at, ok, next);
                if matches!(rest.kind, PatternKind::Any | PatternKind::Name(None)) {
                    return Ok(());
                }
                let len = text.len() as i64;
                let part = self.proj(rest.pos, v, v.ty, ProjKind::StrSuffix, |_, p| p.idx = len);
                self.pattern(rest, part, next)
            }
            PatternKind::Tuple(parts) => {
                let kind = self.tables.kind(v.ty);
                let Type::Tuple(types) = &*kind else {
                    return gap("a tuple pattern over no tuple");
                };
                for (i, (part, &ty)) in parts.iter().zip(types.iter()).enumerate() {
                    if !matches!(part.kind, PatternKind::Any) {
                        let item = self.item(at, v, i, ty);
                        self.pattern(part, item, next)?;
                    }
                }
                Ok(())
            }
            PatternKind::Variant { .. } | PatternKind::Struct(..) if p.always && !binds(p) => {
                Ok(())
            }
            PatternKind::Record(_) if p.always && !binds(p) => Ok(()),
            PatternKind::Struct(_, fields) => {
                let v = match self.inner_type(v.ty) {
                    Some((_, inner)) => self.inner(at, v, inner),
                    None => v,
                };
                self.fields(at, fields, v, next)
            }
            PatternKind::Record(fields) => self.fields(at, fields, v, next),
            PatternKind::Rule(local, option_from, inner) => {
                let joins = self.frame().joins.take();
                let bound = self.bind(at, *local, v);
                self.frame().joins = joins;
                bound?;
                let read = match self.frame_ref().places.get(local) {
                    Some(&super::Place::Temp(t, ty)) => Val { t, ty, ..v },
                    _ => v,
                };
                let line = Point { col: 0, ..at };
                let answer = self.call_with(line, option_from, vec![read])?;
                let (some, _) = self.outcomes(answer.ty)?;
                let ok = self.variant_test(at, answer, &some)?;
                self.pass(at, ok, next);
                self.pattern(inner, v, next)
            }
            PatternKind::Wrapper(_, inner) => {
                let Some((_, ty)) = self.inner_type(v.ty) else {
                    return gap("the pattern of a type that wraps none");
                };
                let part = self.inner(at, v, ty);
                self.pattern(inner, part, next)
            }
            PatternKind::Variant {
                decl,
                variant,
                payload,
                fields,
                whole,
            } => {
                if self.is(v.ty, &Type::Bool) {
                    let ok = self.matches(at, v.t, MatchKind::Variant, |b, m| {
                        m.sym = Some(b.pool.plain("std/bool", "Bool"));
                        m.text = b.pool.str(variant);
                    });
                    self.pass(at, ok, next);
                    // `True` and `False` are types of their own there.
                    let named = payload.as_ref().filter(|p| binds(p));
                    return match named.map(|p| (p, self.tables.kind(p.ty))) {
                        Some((p, kind)) => {
                            let Type::Named(decl, _) = &*kind else {
                                return gap("a pattern that names `True` or `False` as a Bool");
                            };
                            let v = self.marker(at, p.ty, *decl);
                            self.pattern(p, v, next)
                        }
                        None => Ok(()),
                    };
                }
                let of = self.variant_of(*decl, variant)?;
                if !p.always {
                    let ok = self.variant_test(at, v, &of)?;
                    self.pass(at, ok, next);
                }
                if let Some(fields) = fields {
                    return self.variant_parts(at, fields, v, &of, next);
                }
                let rest = payload
                    .as_ref()
                    .filter(|p| !matches!(p.kind, PatternKind::Any));
                if rest.is_none() && whole.is_none() {
                    return Ok(());
                }
                let value = self.variant_value(at, v, &of)?;
                if let Some(local) = whole {
                    self.bind(at, *local, value)?;
                }
                match rest {
                    Some(rest) => self.pattern(rest, value, next),
                    None => Ok(()),
                }
            }
            PatternKind::List { heads, rest, tails } => {
                self.sequence_pattern(at, heads, rest.as_deref(), tails, v, next)
            }
            PatternKind::Set(elements, rest) => {
                self.set_pattern(at, elements, rest.as_deref(), v, next)
            }
            PatternKind::Map(found, entries) => self.map_pattern(at, *found, entries, v, next),
        }
    }

    pub(super) fn literal(&mut self, at: Point, subj: Temp, lit: Temp, next: Option<BlockId>) {
        let ok = self.matches(at, subj, MatchKind::Lit, |_, m| m.arg = lit);
        self.pass(at, ok, next);
    }

    fn fields(
        &mut self,
        at: Point,
        fields: &[(Str, Pattern)],
        v: Val,
        next: Option<BlockId>,
    ) -> Result<()> {
        for (name, part) in fields {
            if matches!(part.kind, PatternKind::Any) {
                continue;
            }
            let Some(ty) = self.field_type(v.ty, name) else {
                return gap("a pattern's field its type does not declare");
            };
            let value = self.field(at, v, name, ty);
            self.pattern(part, value, next)?;
        }
        Ok(())
    }

    fn variant_parts(
        &mut self,
        at: Point,
        fields: &[(Str, Pattern)],
        v: Val,
        of: &VariantOf,
        next: Option<BlockId>,
    ) -> Result<()> {
        let declared = match &of.payload {
            Payload::Fields(declared) => declared,
            Payload::Embedded(_) => {
                let ty = match of.payload {
                    Payload::Embedded(ty) => self.part(v.ty, ty),
                    _ => v.ty,
                };
                let value = self.payload_part(at, v, of, None, ty);
                return self.fields(at, fields, value, next);
            }
            _ => return gap("a variant's fields where it holds none"),
        };
        for (name, part) in fields {
            if matches!(part.kind, PatternKind::Any) {
                continue;
            }
            let Some(i) = declared.iter().position(|f| f.name == *name) else {
                return gap("a pattern's field its variant does not declare");
            };
            let ty = self.part(v.ty, declared[i].ty);
            let value = self.payload_part(at, v, of, Some((i, name)), ty);
            self.pattern(part, value, next)?;
        }
        Ok(())
    }

    /// `a | b`: each alternative copies its names to the same temporaries,
    /// which are bound where they meet.
    fn either(
        &mut self,
        at: Point,
        choices: &[Pattern],
        v: Val,
        next: Option<BlockId>,
    ) -> Result<()> {
        let arm = self.block(at, "or matched");
        let outer = self.frame().joins.take();
        let mut joins = Vec::new();
        for (i, choice) in choices.iter().enumerate() {
            let other = choices
                .get(i + 1)
                .map(|c| (c.pos, self.block(c.pos, "or alternative")));
            self.frame().joins = Some(joins);
            self.pattern(choice, v, other.map(|(_, b)| b).or(next))?;
            joins = self.frame().joins.take().unwrap_or_default();
            self.jump(choice.pos, arm);
            let Some((at, other)) = other else {
                break;
            };
            self.enter(other);
            if choice.always {
                let pos = self.pos(at);
                self.emit(Instr::NoMatch(NoMatch { pos }));
                self.jump(at, arm);
                break;
            }
        }
        self.frame().joins = outer;
        self.enter(arm);
        for (local, t, ty) in joins {
            self.bind(
                at,
                local,
                Val {
                    t,
                    ty,
                    steady: true,
                },
            )?;
        }
        Ok(())
    }

    /// A key the map has none for goes on to `next`, as what it has does when
    /// the entry's pattern does not match it.
    fn map_pattern(
        &mut self,
        at: Point,
        found: Ty,
        entries: &[(Expr, Pattern)],
        v: Val,
        next: Option<BlockId>,
    ) -> Result<()> {
        let kind = self.tables.kind(v.ty);
        let Type::Map(_, had) = &*kind else {
            return gap("a map's pattern over no Map");
        };
        let option = self.plain(found);
        for (key, part) in entries {
            let k = self.lower(key)?;
            let got = self.host(key.pos, "Map.get", vec![v.t, k.t], option);
            let (some, _) = self.outcomes(option)?;
            let ok = self.variant_test(at, got, &some)?;
            self.pass(at, ok, next);
            let value = self.payload_value(at, got, &some, None, *had);
            self.pattern(part, value, next)?;
        }
        Ok(())
    }

    /// Without a rest, nothing may be left once its elements are taken out.
    fn set_pattern(
        &mut self,
        at: Point,
        elements: &[Expr],
        rest: Option<&Pattern>,
        v: Val,
        next: Option<BlockId>,
    ) -> Result<()> {
        let kind = self.tables.kind(v.ty);
        let Type::Set(elem) = &*kind else {
            return gap("a set's pattern over no Set");
        };
        let named = rest.filter(|p| !matches!(p.kind, PatternKind::Any));
        let mut left = v;
        for e in elements {
            let item = self.want(e, *elem)?;
            let bool = self.bool();
            let ok = self.host(e.pos, "Set.contains?", vec![v.t, item.t], bool);
            self.pass(e.pos, ok.t, next);
            if named.is_some() || rest.is_none() {
                left = self.host(e.pos, "Set.remove", vec![left.t, item.t], v.ty);
            }
        }
        match (rest, named) {
            (None, _) => {
                let int = self.tables.ty(Type::Int);
                let size = self.host(at, "Set.size", vec![left.t], int);
                let zero = self.int_const(at, 0);
                self.literal(at, size.t, zero.t, next);
                Ok(())
            }
            (_, Some(rest)) => self.pattern(rest, left, next),
            _ => Ok(()),
        }
    }

    fn sequence_pattern(
        &mut self,
        at: Point,
        heads: &[Pattern],
        rest: Option<&Pattern>,
        tails: &[Pattern],
        v: Val,
        next: Option<BlockId>,
    ) -> Result<()> {
        let kind = self.tables.kind(v.ty);
        let (elem, vector) = match &*kind {
            Type::List(t) => (*t, false),
            Type::Vector(t) => (*t, true),
            _ => return gap("a sequence's pattern over a type that wraps it"),
        };
        let fixed = heads.len() + tails.len();
        let test = match (rest.is_some(), vector) {
            (false, false) => Some(MatchKind::ListLen),
            (false, true) => Some(MatchKind::VectorLen),
            (true, _) if fixed == 0 => None,
            (true, false) => Some(MatchKind::ListMin),
            (true, true) => Some(MatchKind::VectorMin),
        };
        if let Some(test) = test {
            let ok = self.matches(at, v.t, test, |_, m| m.idx = fixed as i64);
            self.pass(at, ok, next);
        }
        let kind = if vector {
            ProjKind::VectorElem
        } else {
            ProjKind::Elem
        };
        let element = |b: &mut Self, p: &Pattern, of: Val, index: i64| -> Result<()> {
            if matches!(p.kind, PatternKind::Any) {
                return Ok(());
            }
            let item = b.proj(at, of, elem, kind, |_, p| p.idx = index);
            b.pattern(p, item, next)
        };
        for (i, head) in heads.iter().enumerate() {
            element(self, head, v, i as i64)?;
        }
        let rest = rest.filter(|p| !matches!(p.kind, PatternKind::Any));
        let (skip, drop) = (heads.len() as i64, tails.len() as i64);
        if vector {
            for (i, tail) in tails.iter().enumerate() {
                element(self, tail, v, i as i64 - drop)?;
            }
        } else if !tails.is_empty() {
            let last = self.proj(at, v, v.ty, ProjKind::Suffix, |_, p| p.idx = -drop);
            for (i, tail) in tails.iter().enumerate() {
                element(self, tail, last, i as i64)?;
            }
        }
        let Some(rest) = rest else {
            return Ok(());
        };
        let part = match (vector, tails.is_empty()) {
            (false, true) if heads.is_empty() => v,
            (false, true) => self.proj(at, v, v.ty, ProjKind::Suffix, |_, p| p.idx = skip),
            (_, _) => {
                let kind = if vector {
                    ProjKind::VectorSlice
                } else {
                    ProjKind::ListSlice
                };
                self.proj(at, v, v.ty, kind, |_, p| (p.idx, p.drop) = (skip, drop))
            }
        };
        self.pattern(rest, part, next)
    }

    pub(super) fn is_test(&mut self, at: Point, value: &Expr, p: &Pattern) -> Result<Val> {
        let v = self.lower(value)?;
        let v = self.held(value.pos, v);
        let ty = self.bool();
        let result = self.slot(at, ty);
        let missed = self.block(at, "is miss");
        let exit = self.block(at, "exit");
        self.pattern(p, v, Some(missed))?;
        for answer in [true, false] {
            if !answer {
                self.enter(missed);
            }
            let c = self.bool_const(at, answer);
            self.copy_to(at, result, c.t);
            self.jump(at, exit);
        }
        self.enter(exit);
        Ok(Val {
            t: result,
            ty,
            steady: true,
        })
    }

    // --- try and must ------------------------------------------------------

    fn outcomes(&self, ty: Ty) -> Result<(VariantOf, VariantOf)> {
        let Type::Named(decl, _) = &*self.tables.kind(ty) else {
            return gap("a `try` or `must` of no Option or Result");
        };
        match &self.tables.decl(*decl).shape {
            Shape::Enum(v) if v.len() == 2 => Ok((
                self.variant_of(*decl, &v[0].name)?,
                self.variant_of(*decl, &v[1].name)?,
            )),
            _ => gap("a `try` or `must` of no Option or Result"),
        }
    }

    pub(super) fn try_value(
        &mut self,
        at: Point,
        value: &Expr,
        whole: Point,
        text: &str,
        from: Option<&crate::body::Callee>,
    ) -> Result<Val> {
        let v = self.lower(value)?;
        let (good, bad) = self.outcomes(v.ty)?;
        let returns = self.frame().returns;
        let v = self.settled(value.pos, v);
        if let (Payload::Value { ty, .. }, Type::Named(id, _)) =
            (&bad.payload, &*self.tables.kind(returns))
        {
            let (have, want) = (self.part(v.ty, *ty), self.part(returns, *ty));
            if have != want {
                let test = self.variant_test(at, v, &bad)?;
                let failed = self.block(at, "try convert");
                let next = self.block(at, "try unwrap");
                self.branch(at, test, failed, next);
                self.enter(failed);
                let error = self.payload_value(at, v, &bad, None, have);
                let error = match from {
                    Some(from) => self.call_with(at, from, vec![error])?,
                    None => self.converted(at, error, want)?,
                };
                let steady = false;
                let error = Val { steady, ..error };
                let made = self.variant_make(at, returns, *id, bad.name(), vec![error]);
                let (pos, text) = (self.pos(at), self.pool.str(text));
                self.emit(Instr::Try(Try {
                    pos,
                    src: made.t,
                    text,
                }));
                self.jump(at, next);
                self.enter(next);
                let out = self.success(whole, v, &good)?;
                let steady = true;
                return Ok(Val { steady, ..out });
            }
        }
        let (pos, text) = (self.pos(at), self.pool.str(text));
        self.emit(Instr::Try(Try {
            pos,
            src: v.t,
            text,
        }));
        let out = self.success(whole, v, &good)?;
        Ok(Val {
            steady: true,
            ..out
        })
    }

    /// The type of the one value `of` holds in a `ty`.
    pub(super) fn success_type(&self, ty: Ty, of: &VariantOf) -> Result<Ty> {
        match of.payload {
            Payload::Value { ty: part, .. } => Ok(self.part(ty, part)),
            _ => gap("a variant that holds no value"),
        }
    }

    pub(super) fn success(&mut self, at: Point, v: Val, good: &VariantOf) -> Result<Val> {
        match good.payload {
            Payload::Value { ty, .. } => {
                let ty = self.part(v.ty, ty);
                Ok(self.payload_part(at, v, good, None, ty))
            }
            _ => gap("an Option or a Result whose success holds no value"),
        }
    }

    pub(super) fn must(&mut self, at: Point, value: &Expr, text: &str) -> Result<Val> {
        let v = self.lower(value)?;
        let v = self.settled(at, v);
        let (good, bad) = self.outcomes(v.ty)?;
        let ok = self.variant_test(at, v, &good)?;
        let succeeded = self.block(at, "`must` succeeded");
        let failed = self.block(at, "`must` failed");
        self.branch(at, ok, succeeded, failed);
        self.enter(failed);
        let pos = self.pos(at);
        let text = self.text_const(pos, text);
        let unit = self.unit();
        match bad.payload {
            Payload::None => self.host(at, "vm.bang_none", vec![text.t], unit),
            Payload::Value { ty, .. } => {
                let ty = self.part(v.ty, ty);
                let error = self.payload_part(at, v, &bad, None, ty);
                let shown = match self.is(ty, &Type::String) {
                    true => error,
                    false => self.failed_text(at, error),
                };
                self.host(at, "vm.bang_failed", vec![text.t, shown.t], unit)
            }
            _ => return gap("a `must` of a failure with several values"),
        };
        self.jump(at, succeeded);
        self.enter(succeeded);
        let out = self.success(at, v, &good)?;
        Ok(Val {
            steady: true,
            ..out
        })
    }
}

/// Whether a pattern binds a name.
fn binds(p: &Pattern) -> bool {
    let any = |list: &[(Str, Pattern)]| list.iter().any(|(_, p)| binds(p));
    match &p.kind {
        PatternKind::Any | PatternKind::Literal(_) => false,
        PatternKind::Name(local) => local.is_some(),
        PatternKind::As(..) => true,
        PatternKind::Variant {
            payload,
            fields,
            whole,
            ..
        } => {
            whole.is_some()
                || payload.as_ref().is_some_and(|p| binds(p))
                || fields.as_ref().is_some_and(|f| any(f))
        }
        PatternKind::Tuple(items) | PatternKind::Or(items) => items.iter().any(binds),
        PatternKind::Struct(_, fields) | PatternKind::Record(fields) => any(fields),
        PatternKind::Wrapper(_, p) | PatternKind::Prefix(_, _, p) | PatternKind::Rule(_, _, p) => {
            binds(p)
        }
        PatternKind::List {
            heads, rest, tails, ..
        } => heads.iter().chain(tails).chain(rest.as_deref()).any(binds),
        PatternKind::Set(_, rest) => rest.as_deref().is_some_and(binds),
        PatternKind::Map(_, entries) => entries.iter().any(|(_, p)| binds(p)),
    }
}
