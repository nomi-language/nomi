//! What a struct with no name has of std's `ToJson`, `FromJson` and
//! `ParseFields`. No impl can be written for one, so its fields answer, in
//! the order of their names: as a derived impl does for JSON, and one text
//! for each field in a list of them.

use nomi_image::*;

use super::pattern::VariantOf;
use super::{Builder, Val};
use crate::input::{gap, Instance, Point, Result, Str, Ty, Type};
use crate::valtype::spelled;

/// How a read that fails leaves it: with the error, an `error`, in `slot`.
struct Exit {
    slot: Val,
    error: Ty,
    done: BlockId,
}

impl Builder<'_> {
    /// What `method` of the three is for `ty`, given `args`.
    pub(super) fn of_record(
        &mut self,
        at: Point,
        method: &str,
        ty: Ty,
        args: &[Val],
        returns: Ty,
    ) -> Result<Val> {
        let Type::Record(fields) = &*self.tables.kind(ty) else {
            return gap(format!("a structural call of {method}"));
        };
        match (method, args) {
            ("to_json", &[v]) => self.record_to_json(at, v, fields, returns, ""),
            ("to_json_field", &[v]) => {
                let (_, json) = self.variant(returns, "Some")?;
                let made = self.record_to_json(at, v, fields, json, "")?;
                self.variant_of_value(at, returns, "Some", &[made])
            }
            ("from_json", &[json]) => self.record_from_json(at, json, fields, returns, ""),
            ("from_missing", []) => self.variant_of_value(at, returns, "None", &[]),
            ("field_names", []) => {
                let names = fields.iter().map(|(n, _)| self.text_at(at, n));
                let names = names.collect();
                Ok(self.make(at, returns, MakeKind::List, names, |_, _| {}))
            }
            ("field_texts", &[v]) => {
                let mut texts = Vec::new();
                for (name, ty) in fields.iter() {
                    let part = self.field(at, v, name, *ty);
                    texts.push(self.display(at, part)?.t);
                }
                Ok(self.make(at, returns, MakeKind::List, texts, |_, _| {}))
            }
            ("parse_fields", &[texts]) => self.record_from_texts(at, texts, fields, returns),
            _ => gap(format!("a structural call of {method}")),
        }
    }

    fn record_from_texts(
        &mut self,
        at: Point,
        texts: Val,
        fields: &[(Str, Ty)],
        returns: Ty,
    ) -> Result<Val> {
        let slot = self.slot(at, returns);
        let done = self.block(at, "fields read");
        let failed = self.block(at, "a field does not parse");
        let text = self.string();
        let mut parts = Vec::new();
        for (i, &(_, ty)) in fields.iter().enumerate() {
            let v = self.proj(at, texts, text, ProjKind::Elem, |_, p| p.idx = i as i64);
            let name = format!("%parse{}.{}.{i}", at.line, at.col);
            let read = self.by_type(at, "Parse", "parse", ty, &name, v)?;
            let (ok, _) = self.variant(read.ty, "Ok")?;
            let test = self.variant_test(at, read, &ok)?;
            let parsed = self.block(at, "field parsed");
            self.branch(at, test, parsed, failed);
            self.enter(parsed);
            let value = self.success(at, read, &ok)?;
            let rules = self.tables.rules(ty);
            for (n, rule) in rules.iter().enumerate() {
                let holds = self.has_rules(at, i * rules.len() + n, *rule, value)?;
                let next = self.block(at, "field's rule holds");
                self.branch(at, holds, next, failed);
                self.enter(next);
            }
            parts.push(value.t);
        }
        let (_, ty) = self.variant(returns, "Some")?;
        let made = self.record_of(at, ty, fields, parts);
        let made = self.variant_of_value(at, returns, "Some", &[made])?;
        self.copy_to(at, slot, made.t);
        self.jump(at, done);
        self.enter(failed);
        let none = self.variant_of_value(at, returns, "None", &[])?;
        self.copy_to(at, slot, none.t);
        self.jump(at, done);
        self.enter(done);
        Ok(Val {
            t: slot,
            ty: returns,
        })
    }

    /// The JSON object of the fields of `v`. A field whose type may leave its
    /// key out is asked whether it does. `path` tells the names of a record
    /// inside another from the outer one's.
    fn record_to_json(
        &mut self,
        at: Point,
        v: Val,
        fields: &[(Str, Ty)],
        json: Ty,
        path: &str,
    ) -> Result<Val> {
        let mut entries = Vec::new();
        for (i, &(ref name, ty)) in fields.iter().enumerate() {
            let part = self.field(at, v, name, ty);
            let path = format!("{path}.{i}");
            let named = format!("%json{}.{}{path}", at.line, at.col);
            let of = |b: &Self, ty: Ty, method| b.checker.shown("ToJson", &[], method, ty);
            let (value, asked) = match &*self.tables.kind(ty) {
                Type::Record(inner) => (self.record_to_json(at, part, inner, json, &path)?, false),
                // A `None` of no known type.
                Type::Named(_, args) if self.is_option(ty) && args[0] == self.unit() => {
                    (self.variant_of_value(at, json, "Null", &[])?, false)
                }
                Type::Named(..)
                | Type::Decimal
                | Type::Byte
                | Type::Bytes
                | Type::Set(_)
                | Type::Vector(_)
                | Type::Range(_)
                    if !self.is_option(ty) && of(self, ty, "to_json_field").is_ok() =>
                {
                    let v = self.by_type(at, "ToJson", "to_json_field", ty, &named, part)?;
                    (v, true)
                }
                _ => {
                    let v = self.by_type(at, "ToJson", "to_json", ty, &named, part)?;
                    (v, false)
                }
            };
            entries.push((name, value, asked));
        }
        let (_, map) = self.variant(json, "Obj")?;
        let first = entries.iter().position(|e| e.2);
        let rest = entries.split_off(first.unwrap_or(entries.len()));
        let mut ops = Vec::new();
        for (name, value, _) in entries {
            ops.extend([self.text_at(at, name), value.t]);
        }
        let mut object = self.make(at, map, MakeKind::Map, ops, |_, _| {});
        if !rest.is_empty() {
            let made = std::mem::replace(&mut object.t, self.slot(at, map));
            self.copy_to(at, object.t, made);
        }
        for (name, mut value, asked) in rest {
            let mut next = None;
            if asked {
                let (some, _) = self.variant(value.ty, "Some")?;
                let present = self.block(at, "field written");
                let absent = self.block(at, "field done");
                let test = self.variant_test(at, value, &some)?;
                self.branch(at, test, present, absent);
                self.enter(present);
                value = self.success(at, value, &some)?;
                next = Some(absent);
            }
            let key = self.text_at(at, name);
            let put = self.host(at, "Map.put", vec![object.t, key, value.t], map);
            self.copy_to(at, object.t, put.t);
            if let Some(next) = next {
                self.jump(at, next);
                self.enter(next);
            }
        }
        self.variant_of_value(at, json, "Obj", &[object])
    }

    /// The record whose fields are read from the object `json` is, as a
    /// `Result`. A field that does not read fails with its error, and its
    /// name before the error's path.
    fn record_from_json(
        &mut self,
        at: Point,
        json: Val,
        fields: &[(Str, Ty)],
        returns: Ty,
        path: &str,
    ) -> Result<Val> {
        let (_, map) = self.variant(json.ty, "Obj")?;
        let ((good, record), (bad, error)) =
            (self.variant(returns, "Ok")?, self.variant(returns, "Err")?);
        let name = format!("%json{}.{}{path}.obj", at.line, at.col);
        let read = self.by_type(at, "FromJson", "from_json", map, &name, json)?;
        let slot = self.slot(at, returns);
        let slot = Val {
            t: slot,
            ty: returns,
        };
        let done = self.block(at, "record read");
        let exit = Exit { slot, error, done };
        let failed = self.block(at, "record not read");
        let test = self.variant_test(at, read, &good)?;
        let object = self.block(at, "object");
        self.branch(at, test, object, failed);

        // Its error names a map, so what it got is kept and the record is
        // what was expected.
        self.enter(failed);
        let why = self.success(at, read, &bad)?;
        let text = self.string();
        let got = self.field(at, why, "got", text);
        let expected = spelled(self.tables, record, true);
        let expected = self.text_at(at, &expected);
        self.fail_read(at, &exit, &[], expected, got.t)?;

        self.enter(object);
        let object = self.success(at, read, &good)?;
        let missing = self.checker.std_function("std/json", "missing_value")?;
        let of = |ty| Instance {
            func: missing,
            args: vec![("T".into(), ty)],
            via: None,
        };
        let option = self.instance_type(self.tables.func(missing).result, &of(json.ty));
        let mut parts = Vec::new();
        for (i, &(ref name, full)) in fields.iter().enumerate() {
            let ty = self.tables.plain(full);
            let key = self.text_at(at, name);
            let found = self.host(at, "Map.get", vec![object.t, key], option);
            let (some, _) = self.variant(option, "Some")?;
            let part = self.slot(at, ty);
            let next = self.block(at, "field read");
            let present = self.block(at, "field present");
            let missing = self.block(at, "field missing");
            let test = self.variant_test(at, found, &some)?;
            self.branch(at, test, present, missing);

            self.enter(missing);
            let given = Val { t: part, ty };
            self.missing_field(at, &exit, name, given, of(full), next)?;

            self.enter(present);
            let v = self.success(at, found, &some)?;
            let path = format!("{path}.{i}");
            let read = match &*self.tables.kind(self.tables.base(full)) {
                Type::Record(inner) => {
                    let of = self.result_of(returns, ty)?;
                    self.record_from_json(at, v, inner, of, &path)?
                }
                _ => {
                    let name = format!("%json{}.{}{path}", at.line, at.col);
                    let read = self.by_type(at, "FromJson", "from_json", full, &name, v)?;
                    self.narrow(Point { col: 0, ..at }, full, read)?
                }
            };
            let test = self.variant_test(at, read, &good)?;
            let whole = self.block(at, "field value read");
            let broken = self.block(at, "field value not read");
            self.branch(at, test, whole, broken);
            self.enter(broken);
            let why = self.success(at, read, &bad)?;
            self.fail_field(at, &exit, name, why)?;
            self.enter(whole);
            let v = self.success(at, read, &good)?;
            self.copy_to(at, part, v.t);
            self.jump(at, next);
            self.enter(next);
            parts.push(part);
        }
        let made = self.record_of(at, record, fields, parts);
        let made = self.variant_of_value(at, returns, "Ok", &[made])?;
        self.copy_to(at, slot.t, made.t);
        self.jump(at, done);
        self.enter(done);
        Ok(slot)
    }

    /// What a field with no key reads as, which a call of `value` answers, and
    /// else the error that names it.
    fn missing_field(
        &mut self,
        at: Point,
        exit: &Exit,
        name: &str,
        part: Val,
        value: Instance,
        next: BlockId,
    ) -> Result<()> {
        if self.is_option(part.ty) {
            let none = self.variant_of_value(at, part.ty, "None", &[])?;
            self.copy_to(at, part.t, none.t);
            self.jump(at, next);
            return Ok(());
        }
        if !matches!(&*self.tables.kind(part.ty), Type::Record(_)) {
            let given = self.call_instance(at, value, &[]);
            let (some, _) = self.variant(given.ty, "Some")?;
            let test = self.variant_test(at, given, &some)?;
            let present = self.block(at, "field missing, given");
            let absent = self.block(at, "field missing, refused");
            self.branch(at, test, present, absent);
            self.enter(present);
            let v = self.success(at, given, &some)?;
            self.copy_to(at, part.t, v.t);
            self.jump(at, next);
            self.enter(absent);
        }
        let name = self.text_at(at, name);
        let expected = spelled(self.tables, part.ty, true);
        let expected = self.text_at(at, &expected);
        let got = self.text_at(at, "missing");
        self.fail_read(at, exit, &[name], expected, got)
    }

    /// Leaves with the error `why` of the field `name`.
    fn fail_field(&mut self, at: Point, exit: &Exit, name: &str, why: Val) -> Result<()> {
        let text = self.string();
        let list = self.tables.ty(Type::List(text));
        let path = self.field(at, why, "path", list);
        let expected = self.field(at, why, "expected", text);
        let got = self.field(at, why, "got", text);
        let name = self.text_at(at, name);
        let head = self.make(at, list, MakeKind::List, vec![name], |_, _| {});
        let path = self.host(at, "List.concat", vec![head.t, path.t], list);
        self.fail_with(at, exit, [path.t, expected.t, got.t])
    }

    fn fail_read(
        &mut self,
        at: Point,
        exit: &Exit,
        path: &[Temp],
        expected: Temp,
        got: Temp,
    ) -> Result<()> {
        let list = self.tables.ty(Type::List(self.string()));
        let path = self.make(at, list, MakeKind::List, path.to_vec(), |_, _| {});
        self.fail_with(at, exit, [path.t, expected, got])
    }

    /// Leaves with a `Json.ShapeError` of its three fields.
    fn fail_with(&mut self, at: Point, exit: &Exit, parts: [Temp; 3]) -> Result<()> {
        let Type::Named(decl, _) = *self.tables.kind(exit.error) else {
            return gap("a read of JSON with another error");
        };
        let why = self.make(at, exit.error, MakeKind::Struct, parts.to_vec(), |b, m| {
            m.typ = Some(b.type_sym(decl));
            let names = ["path", "expected", "got"].map(|n| b.pool.str(n));
            m.names = List::from(names.to_vec());
        });
        let made = self.variant_of_value(at, exit.slot.ty, "Err", &[why])?;
        self.copy_to(at, exit.slot.t, made.t);
        self.jump(at, exit.done);
        Ok(())
    }

    /// Leaves with what a read that fails answers, in `slot`, where `value`
    /// breaks a rule of the subtype `ty`: None, or the error that says so.
    pub(super) fn not_read(
        &mut self,
        at: Point,
        slot: Val,
        ty: Ty,
        value: Val,
        done: BlockId,
    ) -> Result<()> {
        if self.is_option(slot.ty) {
            let none = self.variant_of_value(at, slot.ty, "None", &[])?;
            self.copy_to(at, slot.t, none.t);
            self.jump(at, done);
            return Ok(());
        }
        let value = self.held(at, &format!("%subtypegot{}.{}", at.line, at.col), value);
        let got = self.debug(Point { col: 0, ..at }, value)?;
        let expected = spelled(self.tables, ty, true);
        let expected = self.text_at(at, &expected);
        let (_, error) = self.variant(slot.ty, "Err")?;
        self.fail_read(at, &Exit { slot, error, done }, &[], expected, got.t)
    }

    /// The call of what `ty`'s impl of `interface` has for `method`, on the
    /// value `v` a debugger shows as `name`.
    fn by_type(
        &mut self,
        at: Point,
        interface: &str,
        method: &str,
        ty: Ty,
        name: &str,
        v: Val,
    ) -> Result<Val> {
        let base = self.tables.base(ty);
        let Some(of) = self.checker.shown(interface, &[], method, base)? else {
            return gap(format!("{interface}.{method} by the parts of a type"));
        };
        let of = self.by_rules(of, ty);
        let v = self.held(at, name, v);
        Ok(self.call_instance(Point { col: 0, ..at }, of, &[v]))
    }

    fn record_of(&mut self, at: Point, ty: Ty, fields: &[(Str, Ty)], parts: Vec<Temp>) -> Val {
        self.make(at, ty, MakeKind::Record, parts, |b, m| {
            let names: Vec<_> = fields.iter().map(|(n, _)| b.pool.str(n)).collect();
            m.names = List::from(names);
        })
    }

    fn text_at(&mut self, at: Point, text: &str) -> Temp {
        let at = self.pos(at);
        self.text_const(at, text).t
    }

    /// The variant `name` of the enum `ty`, and the type of the one value it
    /// holds.
    fn variant(&self, ty: Ty, name: &str) -> Result<(VariantOf, Ty)> {
        let Type::Named(decl, _) = *self.tables.kind(ty) else {
            return gap(format!("{name} of no enum"));
        };
        let of = self.variant_of(decl, name)?;
        let held = self.success_type(ty, &of)?;
        Ok((of, held))
    }

    fn variant_of_value(&mut self, at: Point, ty: Ty, name: &str, held: &[Val]) -> Result<Val> {
        match *self.tables.kind(ty) {
            Type::Named(decl, _) => Ok(self.variant_make(at, ty, decl, name, held.to_vec())),
            _ => gap(format!("{name} of no enum")),
        }
    }

    fn is_option(&self, ty: Ty) -> bool {
        match &*self.tables.kind(ty) {
            Type::Named(id, _) => &*self.tables.decl(*id).module == "std/option",
            _ => false,
        }
    }

    /// `result`, a `Result`, with its value a `ty`.
    fn result_of(&self, result: Ty, ty: Ty) -> Result<Ty> {
        match &*self.tables.kind(result) {
            Type::Named(id, args) if args.len() == 2 => {
                Ok(self.tables.ty(Type::Named(*id, [ty, args[1]].into())))
            }
            _ => gap("a read that answers no Result"),
        }
    }
}
