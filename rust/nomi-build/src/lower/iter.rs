//! The functions of `Iter`: each an instruction over a sequence, but for
//! those std writes with the others.

use nomi_image::*;

use super::exits;
use super::{Builder, Def, Instance, Signal, Val};
use crate::body::{self, Arg, Expr, ExprKind};
use crate::input::{gap, Home, Point, Result, Ty, Type};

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

/// Whether `name` is an operation of the machine's, or `loop`.
pub(super) fn known(name: &str) -> bool {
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
    pub(super) fn iterate(
        &mut self,
        e: &Expr,
        c: &body::Call,
        name: &str,
        types: &[Ty],
        result: Ty,
    ) -> Result<Val> {
        let Some(&(_, op, stops)) = OPS.iter().find(|o| o.0 == name) else {
            return gap("`Iter.loop`");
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
            let mut v = match signals(value) {
                Some(l) if stops => {
                    sig = true;
                    self.lambda_with(l, Signal::Plain)?
                }
                _ => self.lower(value)?,
            };
            if i + 1 != c.args.len() {
                v = self.settled(value.pos, v);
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
            (IterOp::KnownCount, Some(IterDomain::IntRange)) => {}
            (IterOp::KnownCount, _) if matches!(&*self.tables.kind(src.ty), Type::Range(_)) => {
                return gap("the count of a range of a type of its own");
            }
            _ => {}
        }
        let (seq, elem) = self.own_view(first.pos, src)?;
        if let Some(&want) = types.first() {
            if let Some(want) = self.elem(want) {
                if want != elem && op != IterOp::Concat {
                    return gap("a sequence whose elements are converted");
                }
            }
        }
        vals[0].1 = seq;
        let mut op = op;
        match op {
            IterOp::Concat | IterOp::Zip => {
                let (value, right) = vals[1];
                let (right, own) = self.own_view(value.pos, right)?;
                if op == IterOp::Concat && own != elem {
                    return gap("a sequence whose elements are converted");
                }
                vals[1].1 = right;
            }
            IterOp::Sort => {
                let order = self.comparator(at, elem)?;
                let mut args = vec![seq.t, order];
                args.extend(direction);
                return Ok(self.iter(at, op, IterDomain::Seq, args, result));
            }
            IterOp::SortBy => {
                let (value, key) = vals[1];
                let key_ty = match &*self.tables.kind(key.ty) {
                    Type::Func(_, key) => *key,
                    _ => return gap("a key that is no function"),
                };
                let key = self.copy(value.pos, key);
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
                    _ => return gap("a `flat_map` whose parts are no List"),
                }
            }
            _ => {}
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
        let mut sig = false;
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
                let Some(ty) = first(self, f.ty) else {
                    return gap("a callback that is no function");
                };
                (self.want(from, ty)?, f)
            }
        };
        let (seq, _) = self.own_view(source.pos, src)?;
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
        let (seq, _) = self.own_view(first.pos, src)?;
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

    /// `v` as a sequence of the elements it has, and their type.
    pub(super) fn own_view(&mut self, at: Point, v: Val) -> Result<(Val, Ty)> {
        let elem = match &*self.tables.kind(v.ty) {
            Type::Seq(t) => return Ok((v, *t)),
            Type::List(t) | Type::Set(t) | Type::Vector(t) | Type::Range(t) => *t,
            Type::Bytes => self.tables.ty(Type::Byte),
            Type::Map(k, x) => self.tables.ty(Type::Tuple([*k, *x].into())),
            _ => return self.user_view(at, v),
        };
        let ty = self.tables.ty(Type::Seq(elem));
        let (over, args) = match self.domain(v.ty) {
            Some(over) => (over, vec![v.t]),
            None => {
                let order = self.comparator(at, elem)?;
                let option = self.checker.shown("Discrete", "next", elem)?;
                let decl = self.tables.func(option.0);
                let next = self.plain(decl.result);
                let ty = self.tables.ty(Type::Func([elem].into(), next));
                let next = self.reference(at, option, ty)?;
                (IterDomain::Range, vec![v.t, order, next])
            }
        };
        Ok((self.iter(at, IterOp::View, over, args, ty), elem))
    }

    /// A function an impl has, as a value.
    fn reference(
        &mut self,
        at: Point,
        of: (crate::input::FnId, Vec<(crate::input::Str, Ty)>),
        ty: Ty,
    ) -> Result<Temp> {
        let (func, args) = of;
        if self.tables.func(func).host {
            return gap("a host function used as a value");
        }
        let sym = self.callee(Instance { func, args });
        Ok(self.reference_to(at, sym, ty))
    }

    /// An impl's function the machine is given to call.
    pub(super) fn reference_to(&mut self, at: Point, sym: SymbolId, ty: Ty) -> Temp {
        let dst = self.temp(ty, Def::Other);
        let pos = self.pos(at);
        self.emit(Instr::Ref(Ref {
            pos,
            dst,
            kind: RefKind::Func,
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
        let (seq, elem) = self.own_view(at, v)?;
        if self.elem(ty) != Some(elem) {
            return gap("a spread whose elements are converted");
        }
        Ok(self.iter(at, op, IterDomain::Seq, vec![seq.t], ty))
    }

    /// `v` as the sequence its type's own `Iter` impl walks.
    fn user_view(&mut self, at: Point, v: Val) -> Result<(Val, Ty)> {
        let each = self.checker.shown("Iter", "each_while?", v.ty)?;
        let Home::Impl(id) = self.tables.func(each.0).home else {
            return gap("an `Iter` impl with no walk");
        };
        let Some(&elem) = self.tables.implementation(id).args.first() else {
            return gap("an `Iter` of nothing");
        };
        let elem = self.tables.plain(self.tables.substitute(elem, &each.1));
        let t = self.tables;
        let bool = self.bool();
        let yields = t.ty(Type::Func([elem].into(), bool));
        let each_ty = t.ty(Type::Func([v.ty, yields].into(), bool));
        let mut args = vec![v.t, self.reference(at, each, each_ty)?];
        let own = |b: &Self, name: &str| -> Option<_> {
            let found = b.checker.shown("Iter", name, v.ty).ok()?;
            matches!(b.tables.func(found.0).home, Home::Impl(_)).then_some(found)
        };
        if let Some(count) = own(self, "known_count") {
            let result = self.tables.plain(self.tables.func(count.0).result);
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
        Ok((
            self.iter(at, IterOp::View, IterDomain::UserImpl, args, ty),
            elem,
        ))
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
        let dst = self.temp(ty, Def::Other);
        let pos = self.pos(at);
        self.emit(Instr::Iter(Iter {
            pos,
            dst,
            op,
            over,
            sig,
            args: List::from(args),
        }));
        Val {
            t: dst,
            ty,
            steady: false,
        }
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
