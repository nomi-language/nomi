//! Expressions: literals, operators, values made and parts read.

use nomi_image::{Make, StmtKind, *};

use super::flow::Sig;
use super::{Builder, Val};
use crate::body::{self, *};
use crate::input::{gap, Payload, Point, Result, Shape, Str, Ty, Type, TypeId};

fn ids<T>(items: Vec<T>) -> List<T> {
    match items.is_empty() {
        true => List::NIL,
        false => List::from(items),
    }
}

/// A `Make` with nothing said but what it is.
fn make(pos: Pos, dst: Temp, kind: MakeKind, ops: Vec<Temp>) -> Make {
    Make {
        pos,
        dst,
        kind,
        typ: None,
        text: StrId(0),
        names: List::NIL,
        ops: ids(ops),
        tail: Temp::NONE,
        incl: false,
        embeds: None,
    }
}

impl Builder<'_> {
    // --- constants ---------------------------------------------------------

    fn constant(&mut self, at: Pos, ty: Ty, kind: ConstKind) -> (Temp, Const) {
        let dst = self.temp(ty);
        let none = StrId(0);
        let c = Const {
            pos: at,
            dst,
            kind,
            num: 0,
            flt: 0.0,
            text: none,
            typ: None,
            big: none,
            sum: None,
        };
        (dst, c)
    }

    pub(super) fn unit_const(&mut self, at: Point) -> Val {
        let (pos, ty) = (self.pos(at), self.unit());
        let (t, c) = self.constant(pos, ty, ConstKind::Unit);
        self.emit(Instr::Const(c));
        Val { t, ty }
    }

    pub(super) fn bool_const(&mut self, at: Point, value: bool) -> Val {
        let (pos, ty) = (self.pos(at), self.bool());
        let (t, c) = self.constant(pos, ty, ConstKind::Bool);
        self.emit(Instr::Const(Const {
            num: value.into(),
            ..c
        }));
        Val { t, ty }
    }

    pub(super) fn int_const(&mut self, at: Point, value: i64) -> Val {
        let (pos, ty) = (self.pos(at), self.tables.ty(Type::Int));
        let (t, c) = self.constant(pos, ty, ConstKind::Int);
        self.emit(Instr::Const(Const { num: value, ..c }));
        Val { t, ty }
    }

    /// A list of the path, the handle and the size of each file.
    fn embedded_files(&mut self, at: Point, files: &[body::Embedded]) -> Val {
        let (pos, int) = (self.pos(at), self.tables.ty(Type::Int));
        let item = self
            .tables
            .ty(Type::Tuple([self.string(), int, int].into()));
        let mut items = Vec::new();
        for f in files {
            self.pool.file(f);
            let path = self.text_const(pos, &f.path);
            let (handle, c) = self.constant(pos, int, ConstKind::Embedded);
            let (text, sum) = (self.pool.str(&f.source), Some(self.pool.str(&f.sum)));
            let num = f.size;
            self.emit(Instr::Const(Const {
                num,
                text,
                sum,
                ..c
            }));
            let size = self.int_const(at, f.size);
            let ops = vec![path.t, handle, size.t];
            let made = self.make(at, item, MakeKind::Tuple, ops, |_, _| {});
            items.push(made.t);
        }
        let ty = self.tables.ty(Type::List(item));
        self.make(at, ty, MakeKind::List, items, |_, _| {})
    }

    pub(super) fn text_const(&mut self, at: Pos, value: &str) -> Val {
        let ty = self.string();
        let (t, c) = self.constant(at, ty, ConstKind::String);
        let text = self.pool.str(value);
        self.emit(Instr::Const(Const { text, ..c }));
        Val { t, ty }
    }

    pub(super) fn marker(&mut self, at: Point, ty: Ty, decl: TypeId) -> Val {
        let pos = self.pos(at);
        let (t, c) = self.constant(pos, ty, ConstKind::Marker);
        let typ = Some(self.type_sym(decl));
        self.emit(Instr::Const(Const { typ, ..c }));
        Val { t, ty }
    }

    // --- values made -------------------------------------------------------

    pub(super) fn make(
        &mut self,
        at: Point,
        ty: Ty,
        kind: MakeKind,
        ops: Vec<Temp>,
        with: impl FnOnce(&mut Self, &mut Make),
    ) -> Val {
        let dst = self.temp(ty);
        let mut m = make(self.pos(at), dst, kind, ops);
        with(self, &mut m);
        self.emit(Instr::Make(m));
        Val { t: dst, ty }
    }

    pub(super) fn wrap(&mut self, at: Point, ty: Ty, decl: TypeId, inner: Val) -> Val {
        self.make(at, ty, MakeKind::Distinct, vec![inner.t], |b, m| {
            m.typ = Some(b.type_sym(decl))
        })
    }

    pub(super) fn variant_make(
        &mut self,
        at: Point,
        ty: Ty,
        decl: TypeId,
        name: &str,
        args: Vec<Val>,
    ) -> Val {
        let ops = args.iter().map(|a| a.t).collect();
        self.make(at, ty, MakeKind::Variant, ops, |b, m| {
            m.typ = Some(b.type_sym(decl));
            m.text = b.pool.str(name);
        })
    }

    /// The type of a part of a declared type, in the instance `ty`.
    pub(super) fn part(&self, ty: Ty, part: Ty) -> Ty {
        match &*self.tables.kind(ty) {
            Type::Named(decl, args) => self.tables.plain(
                self.tables
                    .substitute(part, &self.tables.args_of(*decl, args)),
            ),
            _ => part,
        }
    }

    pub(super) fn inner_type(&self, ty: Ty) -> Option<(TypeId, Ty)> {
        let Type::Named(decl, _) = &*self.tables.kind(ty) else {
            return None;
        };
        match self.tables.decl(*decl).shape {
            Shape::Wrapper {
                inner: Some(inner), ..
            } => Some((*decl, self.part(ty, inner))),
            _ => None,
        }
    }

    pub(super) fn field_type(&self, ty: Ty, name: &str) -> Option<Ty> {
        match &*self.tables.kind(ty) {
            Type::Record(fields) => fields.iter().find(|(n, _)| &**n == name).map(|&(_, t)| t),
            Type::Named(decl, _) => match &self.tables.decl(*decl).shape {
                Shape::Struct(fields) => fields
                    .iter()
                    .find(|f| &*f.name == name)
                    .map(|f| self.part(ty, f.ty)),
                _ => None,
            },
            _ => None,
        }
    }

    /// What a message calls the text that makes the `ty` of `m`.
    fn make_said(&self, ty: Ty, m: &body::Make) -> String {
        let name = |id: &TypeId| self.tables.decl(*id).name.clone();
        let called = match (m, &*self.tables.kind(ty)) {
            (body::Make::Bare(id, variant) | body::Make::Variant(id, variant, _), _) => {
                format!("{}.{variant}", name(id))
            }
            (body::Make::Wrapper(_), Type::Named(id, _)) => name(id).to_string(),
            _ => return "this struct literal".into(),
        };
        format!("this call to `{called}`")
    }

    fn make_value(&mut self, e: &Expr, ty: Ty, m: &body::Make) -> Result<Val> {
        if let Err(why) = self.bounded(ty) {
            self.refused = Some((e.pos, self.make_said(ty, m)));
            return Err(why);
        }
        match m {
            body::Make::Struct(decl, fields, defaults) => {
                self.struct_make(e.pos, ty, *decl, fields, defaults)
            }
            body::Make::Bare(decl, name) => {
                let of = self.variant_of(*decl, name)?;
                match of.payload {
                    Payload::Embedded(own) => {
                        let own = self.part(ty, own);
                        let nothing = Val {
                            t: Temp::NONE,
                            ty: own,
                        };
                        Ok(self.embed_make(e.pos, ty, &of, nothing))
                    }
                    _ => Ok(self.variant_make(e.pos, ty, *decl, name, Vec::new())),
                }
            }
            body::Make::Variant(decl, name, args) => {
                let shape = self.tables.decl(*decl);
                let Shape::Enum(variants) = &shape.shape else {
                    return gap("a variant of no enum");
                };
                let payload = variants
                    .iter()
                    .find(|v| v.name == *name)
                    .map(|v| &v.payload);
                let Some(&(Payload::Value { ty: want, .. } | Payload::Embedded(want))) = payload
                else {
                    return gap("a variant made with values it does not hold");
                };
                let want = self.part(ty, want);
                if matches!(payload, Some(Payload::Embedded(_))) {
                    let of = self.variant_of(*decl, name)?;
                    let v = self.embedded_value(e.pos, args, want)?;
                    return Ok(self.embed_make(e.pos, ty, &of, v));
                }
                let arg = self.packed(e.pos, args, want)?;
                Ok(self.variant_make(e.pos, ty, *decl, name, vec![arg]))
            }
            body::Make::VariantFields(decl, name, fields, defaults) => {
                self.variant_fields(e.pos, ty, *decl, name, fields, defaults)
            }
            body::Make::Wrapper(args) => {
                let Some((decl, want)) = self.inner_type(ty) else {
                    return gap("a value of a type that wraps none");
                };
                let inner = self.packed(e.pos, args, want)?;
                Ok(self.wrap(e.pos, ty, decl, inner))
            }
        }
    }

    /// What a variant that embeds a `want` is made with: one, or what one
    /// wraps.
    fn embedded_value(&mut self, at: Point, args: &[Expr], want: Ty) -> Result<Val> {
        let own = |one: &Expr| self.plain(one.ty) == want;
        match self.inner_type(want) {
            Some((decl, inner)) if !matches!(args, [one] if own(one)) => {
                let inner = self.packed(at, args, inner)?;
                Ok(self.wrap(at, want, decl, inner))
            }
            _ => self.packed(at, args, want),
        }
    }

    /// The one value several arguments are: a tuple of them.
    fn packed(&mut self, at: Point, args: &[Expr], want: Ty) -> Result<Val> {
        match args {
            [one] => self.want(one, want),
            _ => self.tuple(at, args, want),
        }
    }

    fn tuple(&mut self, at: Point, items: &[Expr], ty: Ty) -> Result<Val> {
        let kind = self.tables.kind(ty);
        let Type::Tuple(parts) = &*kind else {
            return gap("a tuple of no tuple type");
        };
        let mut ops = Vec::new();
        for (item, &part) in items.iter().zip(parts.iter()) {
            ops.push(self.want(item, part)?.t);
        }
        Ok(self.make(at, ty, MakeKind::Tuple, ops, |_, _| {}))
    }

    /// A value to match `patterns` against. A tuple written there is not made
    /// when they read its parts alone.
    pub(super) fn subject<'p>(
        &mut self,
        e: &Expr,
        mut patterns: impl Iterator<Item = &'p Pattern>,
    ) -> Result<Val> {
        let ty = self.plain(e.ty);
        let kind = self.tables.kind(ty);
        let (ExprKind::Tuple(items), Type::Tuple(types)) = (&e.kind, &*kind) else {
            return self.lower(e);
        };
        if self.watching() || !patterns.all(takes_apart) {
            return self.lower(e);
        }
        let parts = items.iter().zip(types.iter());
        let parts = parts.map(|(item, &ty)| self.want(item, ty));
        let parts = parts.collect::<Result<Vec<_>>>()?;
        let t = self.temp(ty);
        self.frame().apart.insert(t, parts);
        Ok(Val { t, ty })
    }

    /// The values of a literal's fields: each settled as it is written.
    fn written(
        &mut self,
        ty: impl Fn(&Self, &str) -> Option<Ty>,
        fields: &[(Str, Expr)],
    ) -> Result<Vec<(Str, Val)>> {
        let mut out = Vec::new();
        for (name, value) in fields {
            let Some(want) = ty(self, name) else {
                return gap("a field its type does not declare");
            };
            let v = self.want(value, want)?;
            out.push((name.clone(), v));
        }
        Ok(out)
    }

    fn struct_make(
        &mut self,
        at: Point,
        ty: Ty,
        id: TypeId,
        fields: &[(Str, Expr)],
        defaults: &[Str],
    ) -> Result<Val> {
        let vals = self.written(|b, name| b.field_type(ty, name), fields)?;
        self.struct_of(at, ty, id, vals, defaults)
    }

    /// A struct of the values of its fields, and the defaults of the others.
    fn struct_of(
        &mut self,
        at: Point,
        ty: Ty,
        id: TypeId,
        mut vals: Vec<(Str, Val)>,
        defaults: &[Str],
    ) -> Result<Val> {
        let decl = self.tables.decl(id);
        for name in defaults {
            let Some(want) = self.field_type(ty, name) else {
                return gap("a default of no field");
            };
            let args = self.type_args(ty);
            let v = self.field_default(at, id, None, name, want, &args)?;
            vals.push((name.clone(), v));
        }
        let Shape::Struct(declared) = &decl.shape else {
            return gap("a struct literal of no struct");
        };
        let (names, ops) = self.in_order(declared, &vals)?;
        Ok(self.make(at, ty, MakeKind::Struct, ops, |b, m| {
            m.typ = Some(b.type_sym(id));
            m.names = ids(names);
        }))
    }

    /// The type of a field of the variant `name` of a `ty`.
    pub(super) fn variant_field_type(&self, ty: Ty, name: &str, field: &str) -> Option<Ty> {
        let Type::Named(decl, _) = &*self.tables.kind(ty) else {
            return None;
        };
        let decl = self.tables.decl(*decl);
        let Shape::Enum(variants) = &decl.shape else {
            return None;
        };
        match &variants.iter().find(|v| &*v.name == name)?.payload {
            Payload::Fields(all) => {
                let found = all.iter().find(|f| &*f.name == field)?;
                Some(self.part(ty, found.ty))
            }
            _ => None,
        }
    }

    /// What the parameters of the declared type `ty` stand for.
    fn type_args(&self, ty: Ty) -> Vec<(Str, Ty)> {
        match &*self.tables.kind(ty) {
            Type::Named(decl, args) => self.tables.args_of(*decl, args),
            _ => Vec::new(),
        }
    }

    fn in_order(
        &mut self,
        declared: &[crate::input::Field],
        vals: &[(Str, Val)],
    ) -> Result<(Vec<StrId>, Vec<Temp>)> {
        let (mut names, mut ops) = (Vec::new(), Vec::new());
        for f in declared {
            let Some((_, v)) = vals.iter().find(|(name, _)| *name == f.name) else {
                return gap("a field with no value");
            };
            names.push(self.pool.str(&f.name));
            ops.push(v.t);
        }
        Ok((names, ops))
    }

    fn variant_fields(
        &mut self,
        at: Point,
        ty: Ty,
        id: TypeId,
        name: &str,
        fields: &[(Str, Expr)],
        defaults: &[Str],
    ) -> Result<Val> {
        let decl = self.tables.decl(id);
        let Shape::Enum(variants) = &decl.shape else {
            return gap("a variant of no enum");
        };
        let Some(Payload::Fields(declared)) = variants
            .iter()
            .find(|v| &*v.name == name)
            .map(|v| &v.payload)
        else {
            return gap("a variant with fields it does not hold");
        };
        let of = |b: &Self, field: &str| {
            declared
                .iter()
                .find(|f| &*f.name == field)
                .map(|f| b.part(ty, f.ty))
        };
        let mut vals = self.written(of, fields)?;
        for field in defaults {
            let Some(want) = self.variant_field_type(ty, name, field) else {
                return gap("a default of no field");
            };
            let args = self.type_args(ty);
            let v = self.field_default(at, id, Some(name), field, want, &args)?;
            vals.push((field.clone(), v));
        }
        let (names, ops) = self.in_order(declared, &vals)?;
        Ok(self.make(at, ty, MakeKind::Variant, ops, |b, m| {
            m.typ = Some(b.type_sym(id));
            m.text = b.pool.str(name);
            m.names = ids(names);
        }))
    }

    fn record(&mut self, at: Point, ty: Ty, fields: &[(Str, Expr)]) -> Result<Val> {
        let mut vals = Vec::new();
        for (name, value) in fields {
            let Some(want) = self.field_type(ty, name) else {
                return gap("a field its record type does not have");
            };
            vals.push((name.clone(), self.want(value, want)?));
        }
        Ok(self.record_make(at, ty, vals))
    }

    /// The record of `vals`.
    pub(super) fn record_from(&mut self, at: Point, mut vals: Vec<(Str, Val)>) -> Val {
        vals.sort_by(|a, b| a.0.cmp(&b.0));
        let types: Vec<_> = vals.iter().map(|(n, v)| (n.clone(), v.ty)).collect();
        let ty = self.tables.ty(Type::Record(types.into()));
        self.record_make(at, ty, vals)
    }

    fn record_make(&mut self, at: Point, ty: Ty, mut vals: Vec<(Str, Val)>) -> Val {
        vals.sort_by(|a, b| a.0.cmp(&b.0));
        let names = vals.iter().map(|(name, _)| self.pool.str(name)).collect();
        let ops = vals.iter().map(|(_, v)| v.t).collect();
        self.make(at, ty, MakeKind::Record, ops, |_, m| m.names = ids(names))
    }

    fn update(&mut self, at: Point, u: &Update) -> Result<Val> {
        if let (ExprKind::Old, Some(&Old::None(ty))) = (&u.base.kind, self.frame().old.last()) {
            return self.built_of(at, ty, &u.fields);
        }
        let base = self.lower(&u.base)?;
        if u.fields.is_empty() {
            return Ok(base);
        }
        let Some((decl, inner)) = self.inner_type(base.ty) else {
            return self.merge(at, base, &u.fields);
        };
        let held = self.inner(at, base, inner);
        let made = self.merge(at, held, &u.fields)?;
        let ty = base.ty;
        Ok(self.wrap(at, ty, decl, made))
    }

    /// The struct or the record an update makes where there was none: of the
    /// fields written, and the defaults of the others. A field that is an
    /// update itself has nothing to update either.
    fn built_of(&mut self, at: Point, ty: Ty, fields: &[(Str, Expr)]) -> Result<Val> {
        if let Some((decl, inner)) = self.inner_type(ty) {
            let made = self.built_of(at, inner, fields)?;
            return Ok(self.wrap(at, ty, decl, made));
        }
        let mut vals = Vec::new();
        for (name, value) in fields {
            let Some(want) = self.field_type(ty, name) else {
                return gap("an updated field its type does not declare");
            };
            self.frame().old.push(Old::None(want));
            let v = self.want(value, want);
            self.frame().old.pop();
            vals.push((name.clone(), v?));
        }
        let decl = match &*self.tables.kind(ty) {
            Type::Named(decl, _) => *decl,
            _ => return Ok(self.record_make(at, ty, vals)),
        };
        let Shape::Struct(all) = self.tables.decl(decl).shape.clone() else {
            return gap("an update of no struct");
        };
        let left = all.iter().map(|f| f.name.clone());
        let left: Vec<Str> = left.filter(|n| vals.iter().all(|(v, _)| v != n)).collect();
        self.struct_of(at, ty, decl, vals, &left)
    }

    /// What the field or the key being updated held. A function written in
    /// its new value captures it.
    fn old(&mut self, at: Point) -> Result<Val> {
        let held = |f: &super::Frame| f.old.last().copied();
        let found = (0..self.frames.len()).rev();
        let mut found = found.filter_map(|i| Some((i, held(&self.frames[i])?)));
        match found.next() {
            Some((_, Old::None(ty))) => self.empty(at, ty),
            Some((depth, Old::Is(v))) => {
                Ok(self.carry(depth, v, &format!("..{}:{}", at.line, at.col)))
            }
            None => gap("`old` outside an update"),
        }
    }

    /// `base` with the fields replaced.
    pub(super) fn merge(&mut self, at: Point, base: Val, fields: &[(Str, Expr)]) -> Result<Val> {
        let vals = self.updated(base, fields, &[])?;
        Ok(self.make_update(at, base, &vals))
    }

    /// What `fields` become in an update of `base`. `old` in a field's value
    /// reads what `base` holds there. `done` has the values that were lowered
    /// before `base`, each at its field's index.
    pub(super) fn updated(
        &mut self,
        base: Val,
        fields: &[(Str, Expr)],
        done: &[Option<Val>],
    ) -> Result<Vec<(Str, Val)>> {
        let mut vals = Vec::new();
        for (i, (name, value)) in fields.iter().enumerate() {
            let Some(want) = self.field_type(base.ty, name) else {
                return gap("an updated field its type does not declare");
            };
            let old = reads_old(value);
            if old {
                let v = self.field(value.pos, base, name, want);
                self.frame().old.push(Old::Is(v));
            }
            let v = match done.get(i).copied().flatten() {
                Some(v) => self.convert(value, v, want)?,
                None => self.want(value, want)?,
            };
            if old {
                self.frame().old.pop();
            }
            vals.push((name.clone(), v));
        }
        Ok(vals)
    }

    pub(super) fn make_update(&mut self, at: Point, base: Val, vals: &[(Str, Val)]) -> Val {
        let names = vals.iter().map(|(name, _)| self.pool.str(name)).collect();
        let ops = [base.t].into_iter().chain(vals.iter().map(|x| x.1.t));
        self.make(at, base.ty, MakeKind::Update, ops.collect(), |_, m| {
            m.names = ids(names)
        })
    }

    // --- parts read --------------------------------------------------------

    /// Reads a part.
    pub(super) fn proj(
        &mut self,
        at: Point,
        subj: Val,
        ty: Ty,
        kind: ProjKind,
        with: impl FnOnce(&mut Self, &mut Proj),
    ) -> Val {
        let dst = self.temp(ty);
        let mut p = Proj {
            pos: self.pos(at),
            dst,
            subj: subj.t,
            kind,
            sym: None,
            text: StrId(0),
            idx: 0,
            shape: self.shape(ty),
            field: StrId(0),
            embeds: None,
            drop: 0,
        };
        with(self, &mut p);
        self.emit(Instr::Proj(p));
        Val { t: dst, ty }
    }

    pub(super) fn field(&mut self, at: Point, subj: Val, name: &str, ty: Ty) -> Val {
        match &*self.tables.kind(subj.ty) {
            Type::Named(decl, _) => {
                let decl = *decl;
                self.proj(at, subj, ty, ProjKind::Field, |b, p| {
                    p.sym = Some(b.field_sym(decl, name));
                    p.text = b.pool.str(name);
                })
            }
            _ => self.proj(at, subj, ty, ProjKind::RecordField, |b, p| {
                p.text = b.pool.str(name)
            }),
        }
    }

    pub(super) fn item(&mut self, at: Point, subj: Val, index: usize, ty: Ty) -> Val {
        let apart = self.frame().apart.get(&subj.t);
        if let Some(&part) = apart.and_then(|parts| parts.get(index)) {
            return part;
        }
        self.proj(at, subj, ty, ProjKind::Slot, |_, p| p.idx = index as i64)
    }

    pub(super) fn inner(&mut self, at: Point, subj: Val, ty: Ty) -> Val {
        let decl = match &*self.tables.kind(subj.ty) {
            Type::Named(decl, _) => Some(*decl),
            _ => None,
        };
        self.proj(at, subj, ty, ProjKind::Inner, |b, p| {
            p.sym = decl.map(|d| b.type_sym(d))
        })
    }

    fn read_field(&mut self, e: &Expr, of: &Expr, read: &FieldRead) -> Result<Val> {
        let subj = self.lower(of)?;
        let ty = self.plain(e.ty);
        match read {
            FieldRead::Language(name) => Ok(self.proj(e.pos, subj, ty, ProjKind::Field, |b, p| {
                p.sym = Some(b.pool.plain("field", name));
                p.text = b.pool.str(name);
            })),
            FieldRead::Struct(_, name) | FieldRead::Record(name) => {
                let ty = self.field_type(subj.ty, name).unwrap_or(ty);
                Ok(self.field(e.pos, subj, name, ty))
            }
            FieldRead::Enum(decl, name) => {
                Ok(self.proj(e.pos, subj, ty, ProjKind::EnumField, |b, p| {
                    p.sym = Some(b.type_sym(*decl));
                    p.text = b.pool.str(name);
                }))
            }
            FieldRead::Tuple(index) => {
                let subj = match self.inner_type(subj.ty) {
                    Some((_, inner)) => self.inner(e.pos, subj, inner),
                    None => subj,
                };
                let part = match &*self.tables.kind(subj.ty) {
                    Type::Tuple(parts) => parts.get(*index).copied(),
                    _ => None,
                };
                Ok(self.item(e.pos, subj, *index, part.unwrap_or(ty)))
            }
            FieldRead::Inner => Ok(self.inner(e.pos, subj, ty)),
        }
    }

    // --- collections -------------------------------------------------------

    /// All of a literal's items, then their conversions.
    fn items(&mut self, items: &[Expr], ty: Ty) -> Result<Vec<Temp>> {
        let mut vals = Vec::new();
        for item in items {
            vals.push(self.typed(item, ty)?);
        }
        let mut out = Vec::new();
        for (item, v) in items.iter().zip(vals) {
            out.push(self.convert(item, v, ty)?.t);
        }
        Ok(out)
    }

    pub(super) fn empty(&mut self, at: Point, ty: Ty) -> Result<Val> {
        let kind = match &*self.tables.kind(ty) {
            Type::List(_) => {
                let pos = self.pos(at);
                let (t, c) = self.constant(pos, ty, ConstKind::EmptyList);
                self.emit(Instr::Const(c));
                return Ok(Val { t, ty });
            }
            Type::Map(..) => MakeKind::Map,
            Type::Set(_) => MakeKind::Set,
            Type::Vector(_) => MakeKind::Vector,
            _ => return gap("an empty literal of no collection"),
        };
        Ok(self.make(at, ty, kind, Vec::new(), |_, _| {}))
    }

    fn sequence(&mut self, at: Point, ty: Ty, s: &Seqs) -> Result<Val> {
        let (kind, elem, name) = match &*self.tables.kind(ty) {
            Type::List(t) => (MakeKind::List, *t, "to_list"),
            Type::Set(t) => (MakeKind::Set, *t, "to_set"),
            Type::Vector(t) => (MakeKind::Vector, *t, "to_vector"),
            Type::Named(decl, _) => {
                let Some((_, inner)) = self.inner_type(ty) else {
                    return gap("a literal of no collection");
                };
                let v = self.sequence(at, inner, s)?;
                let v = self.wrap(at, ty, *decl, v);
                return Ok(v);
            }
            _ => return gap("a literal of no collection"),
        };
        let list = kind == MakeKind::List;
        match s.spreads.as_slice() {
            [] if s.items.is_empty() => return self.empty(at, ty),
            [] => {
                let items = self.items(&s.items, elem)?;
                return Ok(self.make(at, ty, kind, items, |_, _| {}));
            }
            [(index, tail)] if list && *index == s.items.len() => {
                let items = self.items(&s.items, elem)?;
                let tail = self.spread(tail, ty, name)?.t;
                return Ok(self.make(at, ty, kind, items, |_, m| m.tail = tail));
            }
            _ => {}
        }
        // The items between two spreads are a collection of their own.
        let mut parts = Vec::new();
        let mut next = 0;
        for (index, value) in &s.spreads {
            if *index > next {
                let items = self.items(&s.items[next..*index], elem)?;
                parts.push(self.make(at, ty, kind, items, |_, _| {}));
                next = *index;
            }
            let v = self.spread(value, ty, name)?;
            let last = next == s.items.len()
                && s.spreads.last().is_some_and(|l| std::ptr::eq(&l.1, value));
            parts.push(match last {
                true => v,
                false if list => v,
                false if self.same_kind(ty, value.ty) => v,
                false => v,
            });
        }
        if next < s.items.len() {
            let items = self.items(&s.items[next..], elem)?;
            parts.push(self.make(at, ty, kind, items, |_, _| {}));
        }
        let join = match kind {
            MakeKind::List => "List.concat",
            MakeKind::Set => "Set.union",
            _ => "Vector.concat",
        };
        // A List shares its end, so it is joined from there.
        let mut parts: std::collections::VecDeque<Val> = parts.into();
        while parts.len() > 1 {
            let (a, b) = match list {
                true => {
                    let b = parts.pop_back();
                    (parts.pop_back(), b)
                }
                false => (parts.pop_front(), parts.pop_front()),
            };
            let (Some(a), Some(b)) = (a, b) else { break };
            let made = self.host(at, join, vec![a.t, b.t], ty);
            match list {
                true => parts.push_back(made),
                false => parts.push_front(made),
            }
        }
        match parts.pop_front() {
            Some(v) => Ok(v),
            None => self.empty(at, ty),
        }
    }

    fn same_kind(&self, a: Ty, b: Ty) -> bool {
        let of = |ty| std::mem::discriminant(&*self.tables.kind(self.tables.plain(ty)));
        of(a) == of(b)
    }

    /// The value spread in a literal of a `ty`, as one: `name` is the
    /// function of `Iter` that collects it.
    fn spread(&mut self, e: &Expr, ty: Ty, name: &str) -> Result<Val> {
        let v = self.lower(e)?;
        if self.same_kind(ty, v.ty) {
            return match v.ty == ty {
                true => Ok(v),
                false => self.convert(e, v, ty),
            };
        }
        // One of a type that wraps a collection spreads the collection.
        if let Some((_, inner)) = self.inner_type(v.ty) {
            let v = self.inner(e.pos, v, inner);
            return self.converted(e.pos, v, ty);
        }
        let own = self.element(v.ty)?;
        let own = self.tables.ty(match &*self.tables.kind(ty) {
            Type::List(_) => Type::List(own),
            Type::Set(_) => Type::Set(own),
            _ => Type::Vector(own),
        });
        let made = self.collected(e.pos, v, name, own)?;
        self.convert(e, made, ty)
    }

    fn map(
        &mut self,
        at: Point,
        ty: Ty,
        entries: &[(Expr, Expr)],
        spreads: &[(usize, Expr)],
        found: Ty,
    ) -> Result<Val> {
        let kind = self.tables.kind(ty);
        let (k, v) = match &*kind {
            Type::Map(k, v) => (k, v),
            Type::Named(decl, _) => {
                let Some((_, inner)) = self.inner_type(ty) else {
                    return gap("a map literal of no Map");
                };
                let v = self.map(at, inner, entries, spreads, found)?;
                let v = self.wrap(at, ty, *decl, v);
                return Ok(v);
            }
            _ => return gap("a map literal of no Map"),
        };
        if entries.is_empty() && spreads.is_empty() {
            return self.empty(at, ty);
        }
        let mut had: Option<Val> = None;
        let mut next = 0;
        let ends = spreads.iter().map(|(i, e)| (*i, Some(e)));
        for (end, spread) in ends.chain([(entries.len(), None)]) {
            if end > next {
                let run = &entries[next..end];
                let mut ops = Vec::new();
                for (key, value) in run {
                    let key = self.want(key, *k)?;
                    ops.push(key.t);
                    ops.push(match had {
                        Some(had) if reads_old(value) => {
                            let found = self.plain(found);
                            self.renewed(value, had, key, found, *v)?
                        }
                        _ => self.want(value, *v)?.t,
                    });
                }
                let made = self.make(at, ty, MakeKind::Map, ops, |_, _| {});
                had = Some(self.merged(at, ty, had, made));
                next = end;
            }
            if let Some(e) = spread {
                let v = self.spread(e, ty, "map")?;
                had = Some(self.merged(at, ty, had, v));
            }
        }
        match had {
            Some(v) => Ok(v),
            None => self.empty(at, ty),
        }
    }

    /// The `value` of an entry, a `ty`, in which `old` is what `had` has at
    /// `key`: nothing, of a collection's type, when it has no such key.
    fn renewed(&mut self, value: &Expr, had: Val, key: Val, found: Ty, ty: Ty) -> Result<Temp> {
        let at = value.pos;
        let got = self.host(at, "Map.get", vec![had.t, key.t], found);
        let (some, _) = self.outcomes(found)?;
        let test = self.variant_test(at, got, &some)?;
        let slot = self.slot(at, ty);
        let present = self.block(at, "update key present");
        let missing = self.block(at, "update key missing");
        let join = self.block(at, "update join");
        self.branch(at, test, present, missing);
        for (block, is) in [(present, true), (missing, false)] {
            self.enter(block);
            let old = match is {
                true => Old::Is(self.payload_value(at, got, &some, None, ty)),
                false => Old::None(ty),
            };
            self.frame().old.push(old);
            let made = self.want(value, ty);
            self.frame().old.pop();
            let made = made?;
            self.copy_to(at, slot, made.t);
            self.jump(at, join);
        }
        self.enter(join);
        Ok(slot)
    }

    fn merged(&mut self, at: Point, ty: Ty, had: Option<Val>, v: Val) -> Val {
        match had {
            Some(had) => self.host(at, "Map.merge", vec![had.t, v.t], ty),
            None => v,
        }
    }

    // --- operators ---------------------------------------------------------

    fn arith(&mut self, at: Point, op: body::ArithOp, l: &Expr, r: &Expr) -> Result<Val> {
        use nomi_image::ArithOp as Op;
        let lhs = self.lower(l)?;
        let rhs = self.lower(r)?;
        let dom = match &*self.tables.kind(lhs.ty) {
            Type::Int => Domain::Int,
            Type::Float => Domain::Float,
            Type::Decimal => Domain::Decimal,
            _ => return gap("an operator the machine has over a type it has none for"),
        };
        let wraps = matches!(
            op,
            body::ArithOp::WrapAdd | body::ArithOp::WrapSub | body::ArithOp::WrapMul
        );
        let op = match op {
            body::ArithOp::Add | body::ArithOp::WrapAdd => Op::Add,
            body::ArithOp::Sub | body::ArithOp::WrapSub => Op::Sub,
            body::ArithOp::Mul | body::ArithOp::WrapMul => Op::Mul,
            body::ArithOp::Div => Op::Div,
            body::ArithOp::Rem => Op::Rem,
            body::ArithOp::And => Op::And,
            body::ArithOp::Or => Op::Or,
            body::ArithOp::Xor => Op::Xor,
            body::ArithOp::Shl => Op::Shl,
            body::ArithOp::Shr => Op::Shr,
        };
        Ok(self.compute(at, op, dom, wraps, lhs, rhs.t))
    }

    pub(super) fn compute(
        &mut self,
        at: Point,
        op: nomi_image::ArithOp,
        dom: Domain,
        wraps: bool,
        lhs: Val,
        rhs: Temp,
    ) -> Val {
        let over = match (dom, wraps) {
            (Domain::Int, false) => Some(Overflow::Exact),
            (Domain::Int, true) => Some(Overflow::Wraps),
            _ => None,
        };
        let dst = self.temp(lhs.ty);
        let pos = self.pos(at);
        self.emit(Instr::Arith(Arith {
            pos,
            dst,
            lhs: lhs.t,
            rhs,
            op,
            dom,
            over,
        }));
        Val { t: dst, ty: lhs.ty }
    }

    fn unary(&mut self, at: Point, op: nomi_image::ArithOp, e: &Expr) -> Result<Val> {
        let v = self.lower(e)?;
        let dom = match &*self.tables.kind(v.ty) {
            Type::Int => Domain::Int,
            Type::Float => Domain::Float,
            Type::Decimal => Domain::Decimal,
            _ => return gap("a unary operator of an impl"),
        };
        Ok(self.compute(at, op, dom, false, v, Temp::NONE))
    }

    pub(super) fn not(&mut self, at: Point, v: Val) -> Val {
        let dst = self.temp(v.ty);
        let pos = self.pos(at);
        self.emit(Instr::Not(Not { pos, dst, val: v.t }));
        Val { t: dst, ..v }
    }

    pub(super) fn concat(&mut self, pos: Pos, parts: Vec<Temp>) -> Val {
        let ty = self.string();
        let dst = self.temp(ty);
        self.emit(Instr::Concat(Concat {
            pos,
            dst,
            parts: List::from(parts),
        }));
        Val { t: dst, ty }
    }

    pub(super) fn join(&mut self, at: Point, l: &Expr, r: &Expr) -> Result<Val> {
        let lhs = self.lower(l)?;
        let rhs = self.lower(r)?;
        if let Type::List(_) = &*self.tables.kind(lhs.ty) {
            let ty = lhs.ty;
            return Ok(self.host(at, "List.concat", vec![lhs.t, rhs.t], ty));
        }
        let pos = self.pos(at);
        Ok(self.concat(pos, vec![lhs.t, rhs.t]))
    }

    fn short_circuit(&mut self, at: Point, and: bool, l: &Expr, r: &Expr) -> Result<Val> {
        let lhs = self.lower(l)?;
        if self.watching() {
            if and {
                let decided = self.block(l.pos, "and.leftdecided");
                let carry = self.block(at, "and.left");
                self.branch(at, lhs.t, carry, decided);
                self.enter(decided);
                self.record_operand(l, lhs.t, true);
                self.jump(at, carry);
                self.enter(carry);
            } else {
                self.record_operand(l, lhs.t, true);
            }
        }
        let ty = self.bool();
        let dst = self.temp(ty);
        let (rhs, join) = self.begin(at, and, l.pos, r.pos, dst, lhs.t);
        if super::exits::leaving_operand(r).is_some() {
            self.with_result(dst, |b| b.arm(rhs, join, r, Sig::of(ty)))?;
        } else {
            self.enter(rhs);
            let v = self.lower(r)?;
            self.record_operand(r, v.t, true);
            self.copy_to(r.pos, dst, v.t);
            self.jump(r.pos, join);
        }
        self.enter(join);
        Ok(Val { t: dst, ty })
    }

    /// The branch of an `and` or an `or`: its right side's block, and the one
    /// after it.
    fn begin(
        &mut self,
        at: Point,
        and: bool,
        left: Point,
        right: Point,
        dst: Temp,
        lhs: Temp,
    ) -> (BlockId, BlockId) {
        self.copy_to(left, dst, lhs);
        let (a, b) = if and {
            ("and.rhs", "and.join")
        } else {
            ("or.rhs", "or.join")
        };
        let rhs = self.block(right, a);
        let join = self.block(at, b);
        let (yes, no) = if and { (rhs, join) } else { (join, rhs) };
        self.branch(at, lhs, yes, no);
        (rhs, join)
    }

    /// `a and b` of two values that are worked out.
    fn both(
        &mut self,
        at: Point,
        lhs: Val,
        rhs: impl FnOnce(&mut Self) -> Result<Val>,
    ) -> Result<Val> {
        let rhs = rhs(self)?;
        let dst = self.temp(lhs.ty);
        let (block, join) = self.begin(at, true, at, at, dst, lhs.t);
        self.enter(block);
        self.copy_to(at, dst, rhs.t);
        self.jump(at, join);
        self.enter(join);
        Ok(Val { t: dst, ty: lhs.ty })
    }

    pub(super) fn compare(
        &mut self,
        at: Point,
        op: body::CompareOp,
        shape: ValShape,
        lhs: Temp,
        rhs: Temp,
        rank: bool,
    ) -> Val {
        let ty = self.bool();
        let dst = self.temp(ty);
        let op = match op {
            body::CompareOp::Eq => nomi_image::CompareOp::Eq,
            body::CompareOp::Ne => nomi_image::CompareOp::Ne,
            body::CompareOp::Lt => nomi_image::CompareOp::Lt,
            body::CompareOp::Le => nomi_image::CompareOp::Le,
            body::CompareOp::Gt => nomi_image::CompareOp::Gt,
            body::CompareOp::Ge => nomi_image::CompareOp::Ge,
        };
        let pos = self.pos(at);
        self.emit(Instr::Compare(Compare {
            pos,
            dst,
            op,
            shape,
            lhs,
            rhs,
            rank,
        }));
        Val { t: dst, ty }
    }

    /// Whether `l` and `r`, compared as values of `of`, are as `op` says.
    pub(super) fn by_value(
        &mut self,
        at: Point,
        op: body::CompareOp,
        of: Ty,
        l: &Expr,
        r: &Expr,
    ) -> Result<Val> {
        let of = self.plain(of);
        let of = (of != self.plain(l.ty)).then_some((of, of));
        let (lhs, rhs) = self.operands(l, r, of, true)?;
        self.compared(at, op, lhs, rhs)
    }

    /// The values of an operator's operands, of the types in `of` or of the
    /// first's. An assertion shows them when they are `compared`.
    pub(super) fn operands(
        &mut self,
        l: &Expr,
        r: &Expr,
        of: Option<(Ty, Ty)>,
        compared: bool,
    ) -> Result<(Val, Val)> {
        let lhs = match of {
            Some((ty, _)) => self.want(l, ty)?,
            None => self.lower(l)?,
        };
        let rhs = self.want(r, of.map_or(lhs.ty, |(_, ty)| ty))?;
        if compared && self.watching() {
            self.record_operand(l, lhs.t, true);
            self.record_operand(r, rhs.t, true);
        }
        Ok((lhs, rhs))
    }

    /// The machine's comparison of two values of one type.
    pub(super) fn compared(
        &mut self,
        at: Point,
        op: body::CompareOp,
        lhs: Val,
        rhs: Val,
    ) -> Result<Val> {
        if !matches!(op, body::CompareOp::Eq | body::CompareOp::Ne) {
            let shape = self.shape(lhs.ty);
            return match shape {
                ValShape::Int | ValShape::Float | ValShape::Bool => {
                    Ok(self.compare(at, op, shape, lhs.t, rhs.t, false))
                }
                _ => {
                    let order = self.order(at, lhs, rhs)?;
                    Ok(self.compare(at, op, ValShape::Variant, order.t, Temp::NONE, true))
                }
            };
        }
        // Both answers of one test are the machine's, except over parts,
        // where the second is the first's opposite.
        let parts = matches!(&*self.tables.kind(lhs.ty), Type::Tuple(_))
            || self.inner_type(lhs.ty).is_some();
        if parts {
            let eq = self.equal(at, body::CompareOp::Eq, lhs, rhs)?;
            return Ok(match op {
                body::CompareOp::Ne => self.not(at, eq),
                _ => eq,
            });
        }
        self.equal(at, op, lhs, rhs)
    }

    fn equal(&mut self, at: Point, op: body::CompareOp, lhs: Val, rhs: Val) -> Result<Val> {
        let kind = self.tables.kind(lhs.ty);
        let shape = match &*kind {
            Type::Unit => {
                let v = self.bool_const(at, op == body::CompareOp::Eq);
                return Ok(v);
            }
            Type::Dyn(..) | Type::Both(_) => ValShape::Iface,
            Type::Tuple(parts) => {
                let mut acc: Option<Val> = None;
                for (i, &part) in parts.iter().enumerate() {
                    let l = self.item(at, lhs, i, part);
                    let r = self.item(at, rhs, i, part);
                    let eq = match acc {
                        None => self.equal_parts(at, l, r)?,
                        Some(acc) => self.both(at, acc, |b| b.equal_parts(at, l, r))?,
                    };
                    acc = Some(eq);
                }
                return acc.map_or_else(|| gap("an empty tuple"), Ok);
            }
            // Each of what `Bool` embeds has one value too.
            Type::Named(decl, _)
                if self.is_marker(lhs.ty) || &*self.tables.decl(*decl).module == "std/bool" =>
            {
                return Ok(self.bool_const(at, op == body::CompareOp::Eq))
            }
            Type::Named(decl, _) => match &self.tables.decl(*decl).shape {
                Shape::Wrapper { inner: Some(_), .. } => {
                    let Some((_, inner)) = self.inner_type(lhs.ty) else {
                        return gap("a type that wraps none");
                    };
                    let l = self.inner(at, lhs, inner);
                    let r = self.inner(at, rhs, inner);
                    return self.equal_parts(at, l, r);
                }
                _ => match self.shape(lhs.ty) {
                    ValShape::Unknown => ValShape::Container,
                    shape => shape,
                },
            },
            _ => match self.shape(lhs.ty) {
                ValShape::Unknown => ValShape::Container,
                shape => shape,
            },
        };
        Ok(self.compare(at, op, shape, lhs.t, rhs.t, false))
    }

    /// Whether two parts are equal: as an impl of the program's says, or as
    /// the language does.
    fn equal_parts(&mut self, at: Point, lhs: Val, rhs: Val) -> Result<Val> {
        if let Ok(Some(of)) = self.checker.shown("Equatable", &[], "equal?", lhs.ty) {
            if !self.std_file(self.tables.func(of.func).file) {
                let (sym, ty) = (self.callee(of), self.bool());
                let out = super::call::Out::direct(sym, false);
                return Ok(self.emit_call(at, out, vec![lhs.t, rhs.t], ty));
            }
        }
        self.equal(at, body::CompareOp::Eq, lhs, rhs)
    }

    // --- everything --------------------------------------------------------

    /// The value of `e`, of the type it has, before any conversion.
    pub(super) fn lower(&mut self, e: &Expr) -> Result<Val> {
        let v = self.form(e)?;
        self.saw(e, v);
        Ok(v)
    }

    fn form(&mut self, e: &Expr) -> Result<Val> {
        let at = e.pos;
        match &e.kind {
            ExprKind::Unit => Ok(self.unit_const(at)),
            ExprKind::Bool(b) => Ok(self.bool_const(at, *b)),
            ExprKind::Int(n) => Ok(self.int_const(at, *n)),
            ExprKind::Embedded(files) => Ok(self.embedded_files(at, files)),
            ExprKind::BigInt(text) => {
                let (pos, ty) = (self.pos(at), self.plain(e.ty));
                let (t, c) = self.constant(pos, ty, ConstKind::Int);
                let big = self.pool.str(text);
                self.emit(Instr::Const(Const { big, ..c }));
                Ok(Val { t, ty })
            }
            ExprKind::Byte(n) => {
                let (pos, ty) = (self.pos(at), self.plain(e.ty));
                let (t, c) = self.constant(pos, ty, ConstKind::Byte);
                self.emit(Instr::Const(Const {
                    num: (*n).into(),
                    ..c
                }));
                Ok(Val { t, ty })
            }
            ExprKind::Float(f) => {
                let (pos, ty) = (self.pos(at), self.plain(e.ty));
                let (t, c) = self.constant(pos, ty, ConstKind::Float);
                self.emit(Instr::Const(Const { flt: *f, ..c }));
                Ok(Val { t, ty })
            }
            ExprKind::Decimal(text) => {
                let (pos, ty) = (self.pos(at), self.plain(e.ty));
                let (t, c) = self.constant(pos, ty, ConstKind::Decimal);
                let text = self.pool.str(text);
                self.emit(Instr::Const(Const { text, ..c }));
                Ok(Val { t, ty })
            }
            ExprKind::Text(text) => {
                let pos = self.pos(at);
                Ok(self.text_const(pos, text))
            }
            ExprKind::Marker(decl) => {
                let ty = self.plain(e.ty);
                Ok(self.marker(at, ty, *decl))
            }
            ExprKind::Witness(of) => {
                let sym = match &*self.tables.kind(*of) {
                    Type::Named(decl, _) => self.type_sym(*decl),
                    _ => {
                        let (name, _) = self.instance_key(*of);
                        self.pool.plain("", &name)
                    }
                };
                let ty = self.plain(e.ty);
                Ok(Val {
                    t: self.reference_to(at, RefKind::TypeWitness, sym, ty),
                    ty,
                })
            }
            ExprKind::Interp(parts) => self.interp(e, parts),
            ExprKind::Local(id) => self.read(at, *id),
            ExprKind::Instance(id, args) => self.instance(at, *id, args),
            ExprKind::Old => self.old(at),
            ExprKind::Once(id) => Ok(self.once(at, *id)),
            ExprKind::App(name) => {
                let ty = self.plain(e.ty);
                let sym = self.pool.plain("app", &format!("${name}"));
                let dst = self.temp(ty);
                let pos = self.pos(at);
                self.emit(Instr::Ref(Ref {
                    pos,
                    dst,
                    kind: RefKind::AppField,
                    sym,
                    keeps: false,
                }));
                Ok(Val { t: dst, ty })
            }
            ExprKind::Func(callee) => self.func_ref(e, callee),
            ExprKind::Forward(f) => self.forwarder(e, f),
            ExprKind::Outer(name, value) => self.outer(self.frames.len() - 1, name, value),
            ExprKind::Literal(l) => self.typed_literal(l),
            ExprKind::Rule(rule, value) => {
                let rule = self.lower(rule)?;
                let v = self.lower(value)?;
                let bool = self.bool();
                Ok(self.host(at, "vm.when_rule", vec![rule.t, v.t], bool))
            }
            ExprKind::Group(inner) | ExprKind::Tagged(inner) => self.lower(inner),
            ExprKind::Block(block) => self.block_value(block, None),
            ExprKind::If(_) | ExprKind::Case(_) => self.found_region(e, false),
            ExprKind::Lambda(lambda) => self.lambda(lambda),
            ExprKind::Not(v) | ExprKind::Negate(v) if self.is(v.ty, &Type::Never) => {
                let v = self.lower(v)?;
                Ok(self.relabel(at, v, self.plain(e.ty)))
            }
            // One whose operand never answers is not worked out.
            ExprKind::Arith(_, l, r)
            | ExprKind::Operator(_, _, l, r)
            | ExprKind::Compare(_, _, l, r)
                if [l, r].iter().any(|e| self.is(e.ty, &Type::Never)) =>
            {
                let mut v = self.lower(l)?;
                if !self.is(l.ty, &Type::Never) {
                    v = self.lower(r)?;
                }
                Ok(self.relabel(at, v, self.plain(e.ty)))
            }
            ExprKind::Not(inner) => {
                let v = self.lower(inner)?;
                Ok(self.not(at, v))
            }
            ExprKind::Negate(inner) => self.unary(at, nomi_image::ArithOp::Neg, inner),
            ExprKind::BitNot(inner) => self.unary(at, nomi_image::ArithOp::Not, inner),
            ExprKind::And(l, r) => self.short_circuit(at, true, l, r),
            ExprKind::Or(l, r) => self.short_circuit(at, false, l, r),
            ExprKind::Arith(op, l, r) => self.arith(at, *op, l, r),
            ExprKind::Join(l, r) => self.join(at, l, r),
            ExprKind::Operator(using, callee, l, r) => self.operator(e, *using, callee, l, r),
            ExprKind::Compare(op, of, l, r) => self.by_value(at, *op, *of, l, r),
            ExprKind::Is(value, pattern) => self.is_test(at, value, pattern),
            ExprKind::Call(call) => self.call(e, call),
            ExprKind::Make(m) => self.make_value(e, self.plain(e.ty), m),
            ExprKind::Update(u) => self.update(at, u),
            ExprKind::Field(of, read) => self.read_field(e, of, read),
            ExprKind::Tuple(items) => {
                let ty = self.plain(e.ty);
                self.tuple(at, items, ty)
            }
            ExprKind::Record(fields) => {
                let ty = self.plain(e.ty);
                self.record(at, ty, fields)
            }
            ExprKind::List(s) | ExprKind::Vector(s) | ExprKind::Set(s) => {
                let ty = self.plain(e.ty);
                self.sequence(at, ty, s)
            }
            ExprKind::Map(entries, spreads, found) => {
                let ty = self.plain(e.ty);
                self.map(at, ty, entries, spreads, *found)
            }
            ExprKind::Range(Some(from), Some(to), inclusive) => {
                let ty = self.plain(e.ty);
                let from = self.lower(from)?;
                let to = self.lower(to)?;
                Ok(
                    self.make(at, ty, MakeKind::Range, vec![from.t, to.t], |_, m| {
                        m.incl = *inclusive
                    }),
                )
            }
            ExprKind::Range(..) => gap("a range with an open end"),
            ExprKind::In(value, call) => {
                let v = self.lower(value)?;
                let outer = self.frame().looked.replace(v);
                let found = self.lower(call);
                self.frame().looked = outer;
                found
            }
            ExprKind::Looked => match self.frame_ref().looked {
                Some(v) => Ok(v),
                None => gap("a value of no `in`"),
            },
            ExprKind::Piped(value, text, stage) => {
                let v = match &value.kind {
                    ExprKind::Pipe(inner, text, start) => self.stage(inner, text, *start)?,
                    _ => {
                        let v = self.lower(value)?;
                        let start = value.span.map_or(value.pos, |s| s.start);
                        self.stage_value(text, v, start);
                        v
                    }
                };
                let v = self.passed(value, v);
                let mut head = &**value;
                while let ExprKind::Group(inner) = &head.kind {
                    head = inner;
                }
                // Branches that are made to be one interface are no value yet.
                let joined = matches!(head.kind, ExprKind::If(..) | ExprKind::Case(..))
                    && matches!(&*self.tables.kind(v.ty), Type::Dyn(..));
                if !joined {
                    self.mark(Some(*stage), StmtKind::Stage);
                }
                Ok(v)
            }
            ExprKind::Pipe(value, text, start) => {
                let v = self.stage(value, text, *start)?;
                self.end_pipe(e.span);
                Ok(v)
            }
            ExprKind::Tap(value, local, call) => {
                let v = self.lower(value)?;
                self.frame()
                    .places
                    .insert(*local, super::Place::Temp(v.t, v.ty));
                self.lower(call)?;
                Ok(v)
            }
            ExprKind::Try(value, whole, text, from) => {
                self.try_value(at, value, *whole, text, from.as_deref())
            }
            ExprKind::Must(value, text) => self.must(at, value, text),
            ExprKind::Dbg(value, text) => {
                let v = self.lower(value)?;
                self.dbg(at, v, text)
            }
            ExprKind::Ascribe(value) => {
                let ty = self.plain(e.ty);
                let v = self.want(value, ty)?;
                let want = self.val(ty);
                let own = self
                    .frame_ref()
                    .types
                    .get(v.t.0 as usize)
                    .cloned()
                    .flatten();
                let v = match own {
                    Some(own) if own != want => self.relabel(e.pos, v, ty),
                    _ => v,
                };
                Ok(v)
            }
            ExprKind::Concurrent(name, block) => self.concurrent(e, *name, block),
            ExprKind::Held(name, value, inner) => {
                let v = self.lower(value)?;
                self.bind(value.pos, *name, v)?;
                self.make_value(e, self.plain(e.ty), inner)
            }
            ExprKind::Assert(a) => self.assertion(a, self.plain(e.ty)),
            ExprKind::Todo(reason) => {
                let ty = self.plain(e.ty);
                Ok(self.trap(at, ty, true, reason))
            }
            ExprKind::Unreachable(reason) => {
                let ty = self.plain(e.ty);
                Ok(self.trap(at, ty, false, reason))
            }
            ExprKind::After(first, e) => {
                self.lower(first)?;
                self.lower(e)
            }
            ExprKind::Return(_) | ExprKind::Break(_) | ExprKind::Continue => {
                gap("a jump where a value is wanted")
            }
        }
    }

    fn trap(&mut self, at: Point, ty: Ty, todo: bool, reason: &str) -> Val {
        let dst = self.temp(ty);
        let (pos, reason) = (self.pos(at), self.pool.str(reason));
        self.emit(match todo {
            true => Instr::Todo(Todo { pos, dst, reason }),
            false => Instr::Unreachable(Unreachable { pos, dst, reason }),
        });
        Val { t: dst, ty }
    }

    fn stage(&mut self, value: &Expr, text: &str, start: Point) -> Result<Val> {
        let v = self.lower(value)?;
        self.stage_value(text, v, start);
        Ok(v)
    }

    /// Notes what a stage of a pipe answered, for a debugger.
    fn stage_value(&mut self, text: &str, v: Val, start: Point) {
        let made = self.body.as_ref().is_some_and(|b| b.made);
        if made || start.made || start.line < 1 || start.col < 1 {
            return;
        }
        let stage = PipeStage {
            text: self.pool.str(text),
            temp: v.t,
            pos: self.pos(start),
        };
        self.frame().stages.push(stage);
    }

    /// Notes the pipe `span` covers, of the stages in it.
    fn end_pipe(&mut self, span: Option<crate::input::Span>) {
        let all = std::mem::take(&mut self.frame().stages);
        let Some(span) = span else {
            return;
        };
        let inside = |p: &PipeStage| {
            let at = (p.pos.line, p.pos.col);
            (span.start.line, span.start.col) <= at && at <= (span.end.line, span.end.col)
        };
        let (stages, rest): (Vec<_>, Vec<_>) = all.into_iter().partition(inside);
        self.frame().stages = rest;
        if stages.len() >= 2 {
            let pos = self.span(span.start, span.end);
            self.frame().pipes.push(Pipe {
                pos,
                stages: List::from(stages),
            });
        }
    }

    /// The value of `e` where a `ty` is wanted, before a conversion that is
    /// not part of making it: a branch or a block answers a `ty` itself.
    pub(super) fn typed(&mut self, e: &Expr, ty: Ty) -> Result<Val> {
        let mut e = e;
        while let ExprKind::Group(inner) = &e.kind {
            if !e.steps.is_empty() {
                break;
            }
            e = inner;
        }
        match &e.kind {
            ExprKind::Block(block) => self.block_value(block, Some(ty)),
            ExprKind::Todo(reason) => Ok(self.trap(e.pos, ty, true, reason)),
            ExprKind::Unreachable(reason) => Ok(self.trap(e.pos, ty, false, reason)),
            ExprKind::Dbg(value, text) => {
                let v = self.typed(value, ty)?;
                self.dbg(e.pos, v, text)
            }
            ExprKind::If(_) | ExprKind::Case(_) => self.region_value(e, ty),
            ExprKind::Tuple(items) if self.alike(e.ty, ty) => self.tuple(e.pos, items, ty),
            ExprKind::Record(fields) if self.alike(e.ty, ty) => self.record(e.pos, ty, fields),
            ExprKind::Make(m) if self.alike(e.ty, ty) => self.make_value(e, ty, m),
            _ => self.lower(e),
        }
    }

    /// Whether both are instances of one type, tuples of one length, or records
    /// of the same fields.
    fn alike(&self, made: Ty, wanted: Ty) -> bool {
        match (
            &*self.tables.kind(self.plain(made)),
            &*self.tables.kind(wanted),
        ) {
            (Type::Named(a, _), Type::Named(b, _)) => a == b,
            (Type::Tuple(a), Type::Tuple(b)) => a.len() == b.len(),
            (Type::Record(a), Type::Record(b)) => {
                a.len() == b.len() && a.iter().zip(b.iter()).all(|(a, b)| a.0 == b.0)
            }
            _ => false,
        }
    }

    /// The value of `e` as a `ty`.
    pub(super) fn want(&mut self, e: &Expr, ty: Ty) -> Result<Val> {
        let v = self.typed(e, ty)?;
        self.convert(e, v, ty)
    }

    // --- text --------------------------------------------------------------

    fn interp(&mut self, e: &Expr, parts: &[Part]) -> Result<Val> {
        let whole = match e.span {
            Some(span) => self.span(span.start, span.end),
            None => self.pos(e.pos),
        };
        let mut out = Vec::new();
        for part in parts {
            let hole = match part {
                Part::Text(text) => {
                    out.push(self.text_const(whole, text).t);
                    continue;
                }
                Part::Hole(hole) => hole,
            };
            let mut v = self.lower(hole)?;
            if self.is(v.ty, &Type::Never) {
                v = self.relabel(hole.pos, v, self.string());
            }
            out.push(self.display(hole.pos, v)?.t);
        }
        let ty = self.string();
        match out.as_slice() {
            [] => Ok(self.text_const(whole, "")),
            [one] => Ok(Val { t: *one, ty }),
            _ => Ok(self.concat(whole, out)),
        }
    }

    pub(super) fn render(&mut self, at: Point, v: Val, kind: RenderKind, erased: bool) -> Val {
        let ty = self.string();
        let dst = self.temp(ty);
        let pos = self.pos(at);
        self.emit(Instr::Render(Render {
            pos,
            dst,
            src: v.t,
            kind,
            erased,
            impls: List::NIL,
        }));
        Val { t: dst, ty }
    }

    /// `v` as `Display` shows it.
    pub(super) fn display(&mut self, at: Point, v: Val) -> Result<Val> {
        let kind = self.tables.kind(v.ty);
        match &*kind {
            Type::String => Ok(v),
            Type::Int | Type::Float | Type::Bool | Type::Unit | Type::Decimal => {
                Ok(self.render(at, v, RenderKind::Display, false))
            }
            Type::Dyn(decl, _) if &*self.tables.decl(*decl).module == "std/display" => {
                Ok(self.render(at, v, RenderKind::Display, true))
            }
            // One of several interfaces, of which `Display` is one.
            Type::Both(_) => Ok(self.render(at, v, RenderKind::Display, true)),
            _ if self.simple(v.ty) => Ok(self.render(at, v, RenderKind::Display, false)),
            Type::Tuple(parts) => {
                let held = v;
                let mut ops = Vec::new();
                for (i, &part) in parts.iter().enumerate() {
                    let item = self.item(at, held, i, part);
                    ops.push(self.display(at, item)?.t);
                }
                let text = self.string();
                let ty = self.tables.ty(Type::Tuple(vec![text; ops.len()].into()));
                let made = self.make(at, ty, MakeKind::Tuple, ops, |_, _| {});
                Ok(self.render(at, made, RenderKind::Display, false))
            }
            Type::Record(fields) => {
                let held = v;
                let (mut ops, mut names, mut types) = (Vec::new(), Vec::new(), Vec::new());
                let text = self.string();
                for (name, part) in fields.iter() {
                    let item = self.field(at, held, name, *part);
                    ops.push(self.display(at, item)?.t);
                    names.push(self.pool.str(name));
                    types.push((name.clone(), text));
                }
                let ty = self.tables.ty(Type::Record(types.into()));
                let made = self.make(at, ty, MakeKind::Record, ops, |_, m| m.names = ids(names));
                Ok(self.render(at, made, RenderKind::Display, false))
            }
            Type::List(_) | Type::Map(..) | Type::Vector(_) if self.scalar_inside(v.ty) => {
                Ok(self.render(at, v, RenderKind::Display, false))
            }
            Type::Never => Ok(v),
            _ => match self.shown_by(at, v, "Display", "to_string")? {
                Some(text) => Ok(text),
                None => self.by_parts(at, v, RenderKind::Display),
            },
        }
    }

    /// `v` as the machine shows it by its parts, with the impls of those
    /// that have one.
    fn by_parts(&mut self, at: Point, v: Val, kind: RenderKind) -> Result<Val> {
        let mut impls = Vec::new();
        let held = self.part_impls(v.ty, kind, true, &mut Vec::new(), &mut impls)?;
        let text = self.render(at, v, kind, false);
        if held {
            self.frame().shows.push((text.t, v.ty));
        }
        if let Some(Instr::Render(r)) = self.here().instrs.last_mut() {
            r.impls = ids(impls);
        }
        Ok(text)
    }

    /// The impls that show the parts of a `ty` as `Debug` does, with those of
    /// every type held so far as an interface it holds.
    pub(super) fn impls_inside(&mut self, ty: Ty) -> Vec<PartImpl> {
        let mut out = Vec::new();
        // One with a part no impl shows was refused where it is shown.
        let _ = self.part_impls(ty, RenderKind::Debug, true, &mut Vec::new(), &mut out);
        out
    }

    /// Adds the impls that show the parts of a `ty`, itself one unless it is
    /// `whole`, and answers whether some are of values held as interfaces.
    fn part_impls(
        &mut self,
        ty: Ty,
        kind: RenderKind,
        whole: bool,
        seen: &mut Vec<Ty>,
        out: &mut Vec<PartImpl>,
    ) -> Result<bool> {
        if seen.contains(&ty) {
            return Ok(false);
        }
        if !whole && kind == RenderKind::Debug && self.scalar_inside(ty) {
            return Ok(false);
        }
        let mut held = false;
        let t = self.tables;
        let (module, interface, method) = match kind {
            RenderKind::Debug => ("std/debug", "Debug", "inspect"),
            _ => ("std/display", "Display", "to_string"),
        };
        let parts: Vec<Ty> = match &*t.kind(ty) {
            Type::List(t) | Type::Set(t) | Type::Vector(t) => vec![*t],
            Type::Map(k, v) => vec![*k, *v],
            Type::Tuple(parts) => parts.to_vec(),
            Type::Record(fields) => fields.iter().map(|f| f.1).collect(),
            Type::Dyn(..) | Type::Both(_) if kind == RenderKind::Debug => {
                seen.push(ty);
                held = true;
                self.holders(ty)
            }
            Type::Seq(item) if kind == RenderKind::Debug => {
                seen.push(ty);
                held = true;
                let mut all = self.holders(ty);
                all.push(*item);
                all
            }
            Type::Seq(item) => vec![*item],
            Type::Named(..) | Type::Range(_) => {
                let own = match whole {
                    true => None,
                    false => self.checker.shown(interface, &[], method, ty)?,
                };
                if let Some(of) = own {
                    seen.push(ty);
                    // The host's function has no body for the machine to run,
                    // so it runs one that calls it, as for a type that is held
                    // as the interface.
                    let func = match t.func(of.func).host {
                        true => {
                            let of = self.of_interface((module, interface), method, ty)?;
                            self.held_symbol(of, self.file)
                        }
                        false => self.callee(of),
                    };
                    let (name, inst) = self.instance_key(ty);
                    let (ty, inst) = (self.pool.str(&name), self.pool.str(&inst));
                    out.push(PartImpl { ty, inst, func });
                    return Ok(false);
                }
                let Type::Named(decl, args) = &*t.kind(ty) else {
                    return gap("the parts of a range");
                };
                seen.push(ty);
                let inside = t.args_of(*decl, args);
                let of: Vec<Ty> = match &t.decl(*decl).shape {
                    Shape::Struct(fields) => fields.iter().map(|f| f.ty).collect(),
                    Shape::Enum(all) => {
                        let mut of = Vec::new();
                        for v in all {
                            match &v.payload {
                                Payload::None => {}
                                Payload::Value { ty, .. } | Payload::Embedded(ty) => of.push(*ty),
                                Payload::Fields(fields) => of.extend(fields.iter().map(|f| f.ty)),
                            }
                        }
                        of
                    }
                    Shape::Wrapper { inner, .. } => inner.iter().copied().collect(),
                    _ => Vec::new(),
                };
                of.into_iter()
                    .map(|p| t.plain(t.substitute(p, &inside)))
                    .collect()
            }
            _ => Vec::new(),
        };
        for part in parts {
            held |= self.part_impls(part, kind, false, seen, out)?;
        }
        Ok(held)
    }

    /// Whether the machine shows a `ty` as `Display` does by its shape alone.
    fn simple(&self, ty: Ty) -> bool {
        match &*self.tables.kind(ty) {
            Type::Bool | Type::Int | Type::Float | Type::String => true,
            Type::List(t) | Type::Vector(t) => self.simple(*t),
            Type::Map(k, v) => self.simple(*k) && self.simple(*v),
            Type::Tuple(parts) => parts.iter().all(|&t| self.simple(t)),
            Type::Record(fields) => fields.iter().all(|&(_, t)| self.simple(t)),
            _ => false,
        }
    }

    /// Whether the machine shows a `ty` as `Debug` does with no impl to call.
    pub(super) fn scalar_inside(&self, ty: Ty) -> bool {
        match &*self.tables.kind(ty) {
            Type::Unit | Type::Bool | Type::Int | Type::Float | Type::String | Type::Decimal => {
                true
            }
            Type::Byte | Type::Bytes | Type::Never => true,
            Type::List(t) | Type::Set(t) | Type::Vector(t) => self.scalar_inside(*t),
            Type::Map(k, v) => self.scalar_inside(*k) && self.scalar_inside(*v),
            Type::Tuple(parts) => parts.iter().all(|&t| self.scalar_inside(t)),
            Type::Record(fields) => fields.iter().all(|&(_, t)| self.scalar_inside(t)),
            Type::Named(decl, args) => match &*self.tables.decl(*decl).module {
                "std/option" | "std/results" => args.iter().all(|&t| self.scalar_inside(t)),
                module => matches!(module, "std/dynamic" | "std/type"),
            },
            _ => false,
        }
    }

    /// `v` as `Debug` shows it.
    pub(super) fn debug(&mut self, at: Point, v: Val) -> Result<Val> {
        if let Type::Func(..) = &*self.tables.kind(v.ty) {
            let pos = self.pos(at);
            return Ok(self.text_const(pos, "<function>"));
        }
        if let Some(out) = self.through_bound(("std/debug", "Debug"), "inspect", v.ty)? {
            let ty = self.string();
            return Ok(self.emit_call(at, out, vec![v.t], ty));
        }
        match self.scalar_inside(v.ty) {
            true => Ok(self.render(at, v, RenderKind::Debug, false)),
            false => {
                let own = match &*self.tables.kind(v.ty) {
                    Type::Named(..) | Type::Range(_) => self.shown_by(at, v, "Debug", "inspect")?,
                    _ => None,
                };
                match own {
                    Some(text) => Ok(text),
                    None => self.by_parts(at, v, RenderKind::Debug),
                }
            }
        }
    }

    fn dbg(&mut self, at: Point, v: Val, text: &str) -> Result<Val> {
        let pos = self.pos(at);
        let text = self.text_const(pos, text);
        let shown = self.debug(at, v)?;
        let unit = self.unit();
        self.host(at, "dbg", vec![text.t, shown.t], unit);
        Ok(v)
    }
}

/// Whether matching `p` reads the parts of a tuple and never the tuple.
fn takes_apart(p: &Pattern) -> bool {
    match &p.kind {
        PatternKind::Any | PatternKind::Name(None) | PatternKind::Tuple(_) => true,
        PatternKind::Or(choices) => choices.iter().all(takes_apart),
        _ => false,
    }
}

/// What the field or the key that an update writes held.
#[derive(Clone, Copy)]
pub(super) enum Old {
    Is(Val),
    /// The map has no such key, or what the field is of was not there.
    None(Ty),
}

/// Whether `old` is read in `e`, outside any update inside it.
pub(super) fn reads_old(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Old => true,
        ExprKind::Update(u) => reads_old(&u.base),
        ExprKind::Lambda(l) => super::exits::values(&l.block).into_iter().any(reads_old),
        _ => super::exits::parts(e).into_iter().any(reads_old),
    }
}
