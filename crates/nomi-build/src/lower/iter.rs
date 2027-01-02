//! The functions of `Iter`: each an instruction over a sequence, but for
//! those std writes with the others.

use nomi_image::*;

use super::exits;
use super::{Builder, Instance, Signal, Val};
use crate::body::{self, Arg, Expr, ExprKind};
use crate::input::{gap, Code, Home, Point, Result, Ty, Type};
use crate::names;

/// Each function, what it is, and whether its callback can stop it.
const OPS: &[(&str, IterOp, bool)] = &[
    ("all_match?", IterOp::All, true),
    ("any_match?", IterOp::Any, true),
    ("chunk_by", IterOp::ChunkBy, false),
    ("chunks", IterOp::Chunks, false),
    ("concat", IterOp::Concat, false),
    ("count", IterOp::Count, false),
    ("cycle", IterOp::Cycle, false),
    ("drop", IterOp::Drop, false),
    ("drop_while", IterOp::DropWhile, true),
    ("each", IterOp::Each, true),
    ("each_while?", IterOp::EachWhile, false),
    ("empty?", IterOp::Empty, false),
    ("filter", IterOp::Filter, true),
    ("find", IterOp::Find, true),
    ("first", IterOp::First, false),
    ("flat_map", IterOp::FlatMap, true),
    ("from", IterOp::From, false),
    ("get", IterOp::Get, false),
    ("group_by", IterOp::GroupBy, false),
    ("infinite?", IterOp::Infinite, false),
    ("iterate", IterOp::Iterate, true),
    ("known_count", IterOp::KnownCount, false),
    ("last", IterOp::Last, false),
    ("map", IterOp::Map, true),
    ("map_reduce", IterOp::MapReduce, true),
    ("partition", IterOp::Partition, false),
    ("reduce", IterOp::Reduce, true),
    ("repeat", IterOp::Repeat, false),
    ("reverse", IterOp::Reverse, false),
    ("scan", IterOp::Scan, true),
    ("sort", IterOp::Sort, false),
    ("sort_by", IterOp::SortBy, false),
    ("sort_with", IterOp::SortWith, false),
    ("take", IterOp::Take, false),
    ("take_while", IterOp::TakeWhile, true),
    ("to_list", IterOp::ToList, false),
    ("to_map", IterOp::ToMap, false),
    ("to_set", IterOp::ToSet, false),
    ("to_vector", IterOp::ToVector, false),
    ("windows", IterOp::Windows, false),
    ("with_index", IterOp::WithIndex, false),
    ("zip", IterOp::Zip, false),
];

/// Whether the function `name` of `Iter` is an operation of the machine's, or
/// `loop`. No call of one runs the body that std has for it.
pub fn known(name: &str) -> bool {
    name == "loop" || OPS.iter().any(|o| o.0 == name)
}

/// Whether a `break` or a `continue` in `e` is for the iteration that calls
/// it.
fn signals(e: &Expr) -> Option<&std::rc::Rc<body::Lambda>> {
    match &e.kind {
        ExprKind::Lambda(l) if exits::block_signals(&l.block) => Some(l),
        ExprKind::Group(inner) => signals(inner),
        _ => None,
    }
}

impl Builder<'_> {
    /// Whether `e` names a function of which that is so.
    pub(super) fn named_signals(&self, e: &Expr) -> Result<bool> {
        match &e.kind {
            ExprKind::Func(body::Callee::Fn(of, _)) if !self.tables.func(*of).host => {
                let body = self.code(&Code::Function(*of))?;
                Ok(exits::block_signals(&body.block))
            }
            ExprKind::Group(inner) | ExprKind::Outer(_, inner) => self.named_signals(inner),
            _ => Ok(false),
        }
    }

    pub(super) fn iterate(
        &mut self,
        e: &Expr,
        c: &body::Call,
        name: &str,
        types: &[Ty],
        result: Ty,
    ) -> Result<Val> {
        let Some(&(_, op, stops)) = OPS.iter().find(|o| o.0 == name) else {
            return self.iter_loop(e, c, result);
        };
        if matches!(op, IterOp::Reduce | IterOp::Scan | IterOp::MapReduce) {
            return self.seeded(e, c, op, result);
        }
        let mut vals: Vec<(&Expr, Val)> = Vec::new();
        let mut args = vec![None; c.args.len()];
        let mut sig = false;
        for &i in &c.order {
            let Some(Arg::Value(value)) = c.args.get(i) else {
                return gap("an argument with no parameter");
            };
            sig |= stops && self.named_signals(value)?;
            let mut v = match signals(value) {
                Some(l) if stops => {
                    sig = true;
                    self.lambda_with(l, Signal::Plain)?
                }
                _ => match &value.kind {
                    // The machine calls it, so no lambda around it holds it.
                    ExprKind::Outer(_, f) if i > 0 => self.lower(f)?,
                    _ => self.lower(value)?,
                },
            };
            // A function that takes or gives another type than the machine is
            // to call goes in one that does.
            let piped = matches!(c.args.first(), Some(Arg::Value(a)) if matches!(a.kind, ExprKind::Piped(..)));
            let lambda = matches!(value.kind, ExprKind::Lambda(_));
            let early = i > 0 && !(piped && lambda) && !self.std_file(self.file);
            if let (true, Some(&want), Type::Func(_, made)) =
                (early, types.get(i), &*self.tables.kind(v.ty))
            {
                // One that never answers gives nothing to convert, and the
                // machine takes a list from `flat_map`'s as it is.
                let list = matches!(&*self.tables.kind(*made), Type::List(_));
                if !(lambda && self.is(*made, &Type::Never) || op == IterOp::FlatMap && list) {
                    v = self.convert(value, v, want)?;
                }
            }
            args[i] = Some((value, v));
        }
        // Only the direction of a sort can be left out.
        let mut direction = Vec::new();
        for (i, a) in args.into_iter().enumerate() {
            match a {
                Some(a) if matches!(op, IterOp::Sort | IterOp::SortBy) && i == 1 => {
                    direction.push(a.1.t);
                }
                Some(a) => vals.push(a),
                None if matches!(op, IterOp::Sort | IterOp::SortBy) && i == 1 => {}
                None => return gap("a parameter's default value"),
            }
        }
        let at = e.pos;
        let operands = |vals: &[(&Expr, Val)]| vals.iter().map(|v| v.1.t).collect::<Vec<_>>();
        if matches!(op, IterOp::From | IterOp::Repeat | IterOp::Iterate) {
            let args = operands(&vals);
            return Ok(self.iter_with(at, op, IterDomain::Nothing, sig, args, result));
        }
        let Some(&(first, src)) = vals.first() else {
            return gap("a sequence's function with no sequence");
        };
        let over = self.domain(src.ty);
        let is_range = matches!(&*self.tables.kind(src.ty), Type::Range(_));
        match (op, over) {
            (IterOp::ToList, Some(IterDomain::List))
            | (IterOp::ToVector, Some(IterDomain::Vector)) => return Ok(src),
            (IterOp::Count, Some(IterDomain::List | IterDomain::Map))
            | (
                IterOp::KnownCount,
                Some(
                    IterDomain::List
                    | IterDomain::Seq
                    | IterDomain::Vector
                    | IterDomain::Map
                    | IterDomain::Set,
                ),
            ) => {
                let over = over.unwrap_or(IterDomain::Seq);
                return Ok(self.iter(at, op, over, vec![src.t], result));
            }
            (IterOp::KnownCount, _) if is_range && c.args.len() == 1 => {
                let own = self.element(src.ty)?;
                let at = first.pos;
                let steps = self.wanted("Discrete", &[], "steps_between", own)?;
                let decl = self.tables.func(steps.func);
                // A type of the program's that does not say how far apart two
                // values are has the interface's answer, and its ranges no
                // count: the sequence says so.
                let of_program = matches!(&*self.tables.kind(own), Type::Named(id, _)
                    if !names::shared(&self.tables.decl(*id).module));
                if !(of_program && matches!(decl.home, Home::Interface(_))) {
                    let order = self.comparator(at, own)?;
                    let answer = self.plain(decl.result);
                    let steps_ty = self.tables.ty(Type::Func([own, own].into(), answer));
                    let steps = self.reference(at, steps, steps_ty)?;
                    return Ok(self.host(
                        at,
                        "Range.known_count",
                        vec![src.t, order, steps],
                        result,
                    ));
                }
            }
            _ => {}
        }
        let own = self.element(src.ty)?;
        let elem = types.first().and_then(|&t| self.elem(t)).unwrap_or(own);
        let seq = self.view(first.pos, src, elem)?;
        vals[0].1 = seq;
        let mut op = op;
        match op {
            IterOp::Concat | IterOp::Zip => {
                let (value, right) = vals[1];
                let own = match types.get(1).and_then(|&t| self.elem(t)) {
                    Some(own) => own,
                    None => self.element(right.ty)?,
                };
                vals[1].1 = self.view(value.pos, right, own)?;
            }
            IterOp::Sort => {
                let order = self.comparator(at, elem)?;
                let mut args = vec![seq.t, order];
                args.extend(direction);
                return Ok(self.iter(at, op, IterDomain::Seq, args, result));
            }
            IterOp::SortBy => {
                let key = vals[1].1;
                let key_ty = match &*self.tables.kind(key.ty) {
                    Type::Func(_, key) => *key,
                    _ => return gap("a key that is no function"),
                };
                let order = self.comparator(at, key_ty)?;
                let mut args = vec![seq.t, key.t, order];
                args.extend(direction);
                return Ok(self.iter(at, op, IterDomain::Seq, args, result));
            }
            IterOp::FlatMap => {
                let made = match &*self.tables.kind(vals[1].1.ty) {
                    Type::Func(_, made) => *made,
                    _ => return gap("a callback that is no function"),
                };
                match &*self.tables.kind(made) {
                    Type::List(_) => op = IterOp::FlatMapList,
                    Type::Seq(_) => {}
                    // Each is mapped, then seen as the sequence it is.
                    _ => {
                        let own = self.element(made)?;
                        let parts = self.tables.ty(Type::Seq(own));
                        self.open(at, "view", parts);
                        let x = Val {
                            t: self.param("source", made).1,
                            ty: made,
                        };
                        let seen = self.own_view(at, x, own)?;
                        self.give_back(at, Some(seen.t), Ctl::None);
                        let body = self.made_function("view")?;
                        let ty = self.tables.ty(Type::Func([made].into(), parts));
                        let view = self.func_of(at, body, ty, Vec::new(), false);
                        let mapped = self.tables.ty(Type::Seq(made));
                        let args = operands(&vals);
                        let each =
                            self.iter_with(at, IterOp::Map, IterDomain::Seq, sig, args, mapped);
                        return Ok(self.iter(
                            at,
                            op,
                            IterDomain::Seq,
                            vec![each.t, view.t],
                            result,
                        ));
                    }
                }
            }
            _ => {}
        }
        for (i, (value, v)) in vals.iter_mut().enumerate().skip(1) {
            let Some(&want) = types.get(i) else {
                continue;
            };
            if let (Type::Func(takes, _), Type::Func(given, _)) =
                (&*self.tables.kind(v.ty), &*self.tables.kind(want))
            {
                if takes != given {
                    *v = self.convert(value, *v, want)?;
                }
            }
        }
        let args = operands(&vals);
        Ok(self.iter_with(at, op, IterDomain::Seq, sig, args, result))
    }

    /// `reduce` and its like: the source, where it starts and the callback.
    fn seeded(&mut self, e: &Expr, c: &body::Call, op: IterOp, result: Ty) -> Result<Val> {
        let [Arg::Value(source), Arg::Value(from), Arg::Value(callback)] = c.args.as_slice() else {
            return gap("a parameter's default value");
        };
        let src = self.lower(source)?;
        let first = |b: &Self, ty: Ty| match &*b.tables.kind(ty) {
            Type::Func(params, _) => params.first().copied(),
            _ => None,
        };
        let sig;
        let (seed, f) = match lambda(callback) {
            Some(l) => {
                let Some(&ty) = l.param_types.first() else {
                    return gap("a callback of no parameters");
                };
                let ty = self.plain(ty);
                let seed = self.want(from, ty)?;
                let signal = match signals(callback) {
                    None => Signal::None,
                    Some(_) if op == IterOp::Reduce => Signal::Reduce(Temp::NONE),
                    Some(_) => Signal::Plain,
                };
                sig = signal != Signal::None;
                (seed, self.lambda_with(l, signal)?)
            }
            None => {
                let f = self.lower(callback)?;
                sig = self.named_signals(callback)?;
                let Some(ty) = first(self, f.ty) else {
                    return gap("a callback that is no function");
                };
                (self.want(from, ty)?, f)
            }
        };
        let elem = self.element(src.ty)?;
        let seq = self.view(source.pos, src, elem)?;
        Ok(self.iter_with(
            e.pos,
            op,
            IterDomain::Seq,
            sig,
            vec![seq.t, seed.t, f.t],
            result,
        ))
    }

    /// `String.join`, whose separator is `""` when it is left out.
    pub(super) fn join_texts(
        &mut self,
        e: &Expr,
        c: &body::Call,
        args: &[Option<Val>],
        result: Ty,
    ) -> Result<Val> {
        let (Some(&Some(src)), Some(Arg::Value(first))) = (args.first(), c.args.first()) else {
            return gap("a join of nothing");
        };
        let sep = match args.get(1) {
            Some(&Some(sep)) => sep,
            _ => {
                let pos = self.pos(e.pos);
                self.text_const(pos, "")
            }
        };
        let string = self.string();
        let seq = self.view(first.pos, src, string)?;
        Ok(self.iter(
            e.pos,
            IterOp::Join,
            IterDomain::Seq,
            vec![seq.t, sep.t],
            result,
        ))
    }

    /// The kind of source a value of `ty` is, when it is one the machine
    /// walks.
    fn domain(&self, ty: Ty) -> Option<IterDomain> {
        Some(match &*self.tables.kind(ty) {
            Type::Seq(_) => IterDomain::Seq,
            Type::List(_) => IterDomain::List,
            Type::Set(_) => IterDomain::Set,
            Type::Vector(_) => IterDomain::Vector,
            Type::Bytes => IterDomain::Bytes,
            Type::Map(..) => IterDomain::Map,
            Type::Range(t) => match &*self.tables.kind(*t) {
                Type::Int => IterDomain::IntRange,
                Type::Named(decl, _) if &*self.tables.decl(*decl).name == "Codepoint" => {
                    IterDomain::CodepointRange
                }
                _ => return None,
            },
            _ => return None,
        })
    }

    /// What a sequence of the values of `ty` is one of.
    pub(super) fn element(&self, ty: Ty) -> Result<Ty> {
        Ok(match &*self.tables.kind(ty) {
            Type::Seq(t) | Type::List(t) | Type::Set(t) | Type::Vector(t) | Type::Range(t) => *t,
            Type::Bytes => self.tables.ty(Type::Byte),
            Type::Map(k, x) => self.tables.ty(Type::Tuple([*k, *x].into())),
            _ => {
                let each = self.wanted("Iter", &[], "each_while?", ty)?;
                let Home::Impl(id) = self.tables.func(each.func).home else {
                    return gap("an `Iter` impl with no walk");
                };
                let Some(&elem) = self.tables.implementation(id).args.first() else {
                    return gap("an `Iter` of nothing");
                };
                self.tables.plain(self.tables.substitute(elem, &each.args))
            }
        })
    }

    /// `v` as the sequence it is itself, of `elem`s: a value of what it holds
    /// is one as it is.
    pub(super) fn own_view(&mut self, at: Point, v: Val, elem: Ty) -> Result<Val> {
        if let Type::Seq(_) = &*self.tables.kind(v.ty) {
            return Ok(v);
        }
        let ty = self.tables.ty(Type::Seq(elem));
        // It is shown as what it is a sequence of.
        self.held_as(v.ty, ty);
        let (over, args) = match (self.domain(v.ty), &*self.tables.kind(v.ty)) {
            (Some(over), _) => (over, vec![v.t]),
            (None, Type::Range(own)) => {
                let order = self.comparator(at, *own)?;
                let step = self.wanted("Discrete", &[], "next", *own)?;
                let next = self.plain(self.tables.func(step.func).result);
                let next_ty = self.tables.ty(Type::Func([*own].into(), next));
                let next = self.reference(at, step, next_ty)?;
                (IterDomain::Range, vec![v.t, order, next])
            }
            _ => return self.user_view(at, v, elem, true),
        };
        Ok(self.iter(at, IterOp::View, over, args, ty))
    }

    /// A function an impl has, as a value.
    fn reference(&mut self, at: Point, of: Instance, ty: Ty) -> Result<Temp> {
        if self.tables.func(of.func).host {
            return gap("a host function used as a value");
        }
        let sym = self.callee(of);
        Ok(self.reference_to(at, RefKind::Func, sym, ty))
    }

    /// What `sym` names, a function the machine is given to call or a type.
    pub(super) fn reference_to(&mut self, at: Point, kind: RefKind, sym: SymbolId, ty: Ty) -> Temp {
        let dst = self.temp(ty);
        let pos = self.pos(at);
        self.emit(Instr::Ref(Ref {
            pos,
            dst,
            kind,
            sym,
            keeps: false,
        }));
        dst
    }

    /// `v` as a `ty`, by the function of `Iter` called `name`.
    pub(super) fn collected(&mut self, at: Point, v: Val, name: &str, ty: Ty) -> Result<Val> {
        let Some(&(_, op, _)) = OPS.iter().find(|o| o.0 == name) else {
            return gap("a collection nothing collects");
        };
        let Some(elem) = self.elem(ty) else {
            return gap("a collection of no elements");
        };
        let seq = self.view(at, v, elem)?;
        Ok(self.iter(at, op, IterDomain::Seq, vec![seq.t], ty))
    }

    /// `v` as the sequence its type's own `Iter` impl walks. `whole`: the
    /// machine may ask the impl how many it holds.
    pub(super) fn user_view(&mut self, at: Point, v: Val, elem: Ty, whole: bool) -> Result<Val> {
        let own = self.element(v.ty)?;
        let each = self.wanted("Iter", &[], "each_while?", v.ty)?;
        let t = self.tables;
        let bool = self.bool();
        let yields = t.ty(Type::Func([own].into(), bool));
        let each_ty = t.ty(Type::Func([v.ty, yields].into(), bool));
        let mut args = vec![v.t, self.reference(at, each, each_ty)?];
        let own = |b: &Self, name: &str| -> Option<_> {
            if !whole {
                return None;
            }
            let found = b.checker.shown("Iter", &[], name, v.ty).ok()??;
            matches!(b.tables.func(found.func).home, Home::Impl(_)).then_some(found)
        };
        if let Some(count) = own(self, "known_count") {
            let result = self.tables.plain(self.tables.func(count.func).result);
            let ty = t.ty(Type::Func([v.ty].into(), result));
            args.push(self.reference(at, count, ty)?);
        }
        if let Some(infinite) = own(self, "infinite?") {
            if args.len() == 2 {
                args.push(self.unit_const(at).t);
            }
            let ty = t.ty(Type::Func([v.ty].into(), bool));
            args.push(self.reference(at, infinite, ty)?);
        }
        let ty = t.ty(Type::Seq(elem));
        Ok(self.iter(at, IterOp::View, IterDomain::UserImpl, args, ty))
    }

    pub(super) fn iter(
        &mut self,
        at: Point,
        op: IterOp,
        over: IterDomain,
        args: Vec<Temp>,
        ty: Ty,
    ) -> Val {
        self.iter_with(at, op, over, false, args, ty)
    }

    fn iter_with(
        &mut self,
        at: Point,
        op: IterOp,
        over: IterDomain,
        sig: bool,
        args: Vec<Temp>,
        ty: Ty,
    ) -> Val {
        let dst = self.temp(ty);
        let pos = self.pos(at);
        self.emit(Instr::Iter(Iter {
            pos,
            dst,
            op,
            over,
            sig,
            args: List::from(args),
        }));
        Val { t: dst, ty }
    }
}

/// The function written in place, when `e` is one.
fn lambda(e: &Expr) -> Option<&std::rc::Rc<body::Lambda>> {
    match &e.kind {
        ExprKind::Lambda(l) => Some(l),
        ExprKind::Group(e) => lambda(e),
        _ => None,
    }
}
