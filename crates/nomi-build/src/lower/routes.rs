//! The functions of std that a call does not reach: an operation of the
//! machine's or a function of the host's answers in their place.
//!
//! They are std functions like any other to the checker, and std gives most
//! of them a body in Nomi. This is the one list of those the machine knows.

use nomi_image::*;

use super::{Builder, Val};
use crate::body::{self, Arg, Callee, Expr, ExprKind};
use crate::input::{gap, FnDecl, Home, Point, Result, Str, Ty, Type};
use crate::names;

/// The functions of collections the host has, by the type and the name.
const HOST: &[(&str, &[&str])] = &[
    (
        "List",
        &["concat", "contains?", "first", "remove_at", "tail"],
    ),
    (
        "Map",
        &[
            "contains?",
            "get",
            "keys",
            "map_keys",
            "map_next",
            "map_values",
            "merge",
            "put",
            "remove",
            "size",
            "values",
        ],
    ),
    (
        "Set",
        &[
            "contains?",
            "difference",
            "insert",
            "intersection",
            "remove",
            "size",
            "subset_of?",
            "union",
        ],
    ),
    (
        "Vector",
        &[
            "concat",
            "contains?",
            "get",
            "length",
            "next_item",
            "push",
            "set",
            "slice",
        ],
    ),
    ("Option", &["to_result", "with_default"]),
    ("Result", &["map_err", "with_default"]),
    ("Range", &["bounded?", "inclusive?", "start", "stop"]),
];

/// The machine's hash of a value of any type.
pub(super) const HASH: &str = "vm.hash_value";

/// The variant whose test each predicate is.
const TESTS: &[(&str, &str, &str)] = &[
    ("Option", "some?", "Some"),
    ("Option", "none?", "None"),
    ("Result", "ok?", "Ok"),
    ("Result", "err?", "Err"),
];

const ARITH: &[(&str, ArithOp)] = &[
    ("add", ArithOp::Add),
    ("subtract", ArithOp::Sub),
    ("multiply", ArithOp::Mul),
    ("divide", ArithOp::Div),
    ("remainder", ArithOp::Rem),
    ("bitwise_and", ArithOp::And),
    ("bitwise_or", ArithOp::Or),
    ("bitwise_xor", ArithOp::Xor),
    ("bitwise_not", ArithOp::Not),
    ("shift_left", ArithOp::Shl),
    ("shift_right", ArithOp::Shr),
];

/// The interface that orders two values, by its module.
const COMPARABLE: (&str, &str) = ("std/comparable", "Comparable");

/// What answers a call of a std function in place of its body.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Route {
    Arith(ArithOp, Domain),
    /// A host function of this name, taking the same values.
    Host(String),
    /// Two Strings as one.
    Concat,
    /// The host's order of two lists, given the order of their elements.
    Order(String),
    /// Whether a value is this variant.
    Test(&'static str),
    Hash,
    Equal,
    /// The text `Display` and `Debug` show.
    Display,
    Debug,
    /// A sequence's own function.
    Iter,
    /// The groups of a regex, as the value its type says they are.
    Captures,
    Graphemes,
    Join,
    /// An unbounded range.
    From,
    /// A range's `contains?`, given the order of its elements.
    Within,
    /// A range's `step_by`, given their order and what adds a step.
    Step,
}

impl Builder<'_> {
    /// The type `decl` is one of the functions of, `""` for a function of a
    /// module.
    pub(super) fn owner(&self, decl: &FnDecl) -> &'static str {
        let ty = match decl.home {
            Home::Impl(id) => self.tables.implementation(id).receiver,
            Home::Interface(id) => match &*self.tables.decl(id).name {
                "Iter" => return "Iter",
                _ => return "",
            },
            _ => return "",
        };
        match &*self.tables.kind(ty) {
            Type::Unit => "Unit",
            Type::Bool => "Bool",
            Type::Int => "Int",
            Type::Float => "Float",
            Type::Byte => "Byte",
            Type::String => "String",
            Type::Bytes => "Bytes",
            Type::Decimal => "Decimal",
            Type::List(_) => "List",
            Type::Map(..) => "Map",
            Type::Set(_) => "Set",
            Type::Vector(_) => "Vector",
            Type::Range(_) => "Range",
            Type::Seq(_) => "Iter",
            Type::Named(id, _) => {
                match (&*self.tables.decl(*id).module, &*self.tables.decl(*id).name) {
                    ("std/option", "Option") => "Option",
                    ("std/results", "Result") => "Result",
                    ("std/dynamic", "Dynamic") => "Dynamic",
                    ("std/tasks", "Task") => "Task",
                    ("std/type", "Type") => "Type",
                    _ => "",
                }
            }
            _ => "",
        }
    }

    pub(super) fn route(&self, decl: &FnDecl) -> Option<Route> {
        let module = &self.tables.file(decl.file).module;
        if !names::shared(module) && &**module != "std/dynamic" {
            return None;
        }
        let owner = self.owner(decl);
        let name = &*decl.name;
        if decl.host && name == "capture_shape" {
            return Some(Route::Captures);
        }
        let interface = match decl.home {
            Home::Impl(id) => self.tables.implementation(id).interface.clone(),
            _ => None,
        };
        let interface = interface.as_deref().unwrap_or("");
        let collection = matches!(owner, "List" | "Map" | "Set" | "Vector");
        match (owner, interface, name) {
            ("", ..) => return None,
            ("Int" | "Float" | "Decimal", "", _) => {}
            ("Int" | "Float" | "Decimal", _, _) => {
                let dom = match owner {
                    "Int" => Domain::Int,
                    "Float" => Domain::Float,
                    _ => Domain::Decimal,
                };
                if let Some(&(_, op)) = ARITH.iter().find(|(n, _)| *n == name) {
                    return Some(Route::Arith(op, dom));
                }
            }
            ("String", "Add", "add") => return Some(Route::Concat),
            ("List", "Add", "add") => return Some(Route::Host("List.concat".into())),
            ("Iter", _, _) => return super::iter::known(name).then_some(Route::Iter),
            (_, "Equatable", "equal?") if collection => return Some(Route::Equal),
            (_, "Iter", "each_while?" | "known_count") if collection => return Some(Route::Iter),
            ("Bytes", _, "each_while?") => return Some(Route::Iter),
            ("String", "", "graphemes") => return Some(Route::Graphemes),
            ("String", "", "join") => return Some(Route::Join),
            ("Range", _, "from" | "naturals") => return Some(Route::From),
            ("Range", "", "contains?") => return Some(Route::Within),
            ("Range", "", "step_by") => return Some(Route::Step),
            ("Range", _, "known_count" | "infinite?" | "each_while?") => return Some(Route::Iter),
            ("Range", _, "to_string") => return Some(Route::Debug),
            _ => {}
        }
        match (interface, name) {
            ("Hashable", "hash") if collection => return Some(Route::Hash),
            ("Comparable", "compare") if matches!(owner, "List" | "Vector") => {
                return Some(Route::Order(format!("{owner}.compare")))
            }
            ("Debug", "inspect") if !matches!(owner, "Option" | "Result") => {
                return Some(Route::Debug)
            }
            ("Display", "to_string") if owner == "Decimal" && !self.std_file(self.file) => {
                return Some(Route::Host(self.host_name(decl)))
            }
            ("Display", "to_string") if matches!(owner, "Int" | "Float" | "String" | "Decimal") => {
                return Some(Route::Display)
            }
            _ => {}
        }
        if let Some(test) = TESTS.iter().find(|t| (t.0, t.1) == (owner, name)) {
            return Some(Route::Test(test.2));
        }
        let host = HOST.iter().find(|h| h.0 == owner)?.1;
        host.contains(&name)
            .then(|| Route::Host(format!("{owner}.{name}")))
    }

    /// The function of the host's that a call of `decl` is made to. None when
    /// `decl` has a body that is called, or when an operation of the machine's
    /// stands for the call.
    pub fn host_function(&self, decl: &FnDecl) -> Option<String> {
        match self.route(decl) {
            Some(Route::Host(name) | Route::Order(name)) => Some(name),
            Some(Route::Hash) => Some(HASH.to_string()),
            Some(_) => None,
            None => decl.host.then(|| self.host_name(decl)),
        }
    }

    /// How `Range.contains?` is lowered, if `decl` is it.
    pub(super) fn within(&self, decl: &FnDecl) -> Option<Route> {
        let shared = names::shared(&self.tables.file(decl.file).module);
        (shared && self.owner(decl) == "Range").then_some(Route::Within)
    }

    /// The written arguments of `c`, by parameter.
    pub(super) fn raw_arguments(&mut self, c: &body::Call) -> Result<Vec<Option<Val>>> {
        let mut out = vec![None; c.args.len()];
        for &i in &c.order {
            let Some(Arg::Value(value)) = c.args.get(i) else {
                return gap("an argument with no parameter");
            };
            out[i] = Some(self.lower(value)?);
        }
        Ok(out)
    }

    pub(super) fn routed(
        &mut self,
        e: &Expr,
        c: &body::Call,
        route: Route,
        decl: &FnDecl,
        types: &[Ty],
        result: Ty,
    ) -> Result<Val> {
        if route == Route::Iter {
            return self.iterate(e, c, &decl.name, types, result);
        }
        let at = e.pos;
        let raw = self.raw_arguments(c)?;
        if route == Route::Join {
            return self.join_texts(e, c, &raw, result);
        }
        let mut vals = Vec::new();
        for (i, v) in raw.into_iter().enumerate() {
            let (Some(v), Some(Arg::Value(value))) = (v, c.args.get(i)) else {
                return gap("a parameter's default value");
            };
            vals.push((value, v));
        }
        let one = vals.first().map(|&(value, v)| (value.pos, v));
        let convert = |b: &mut Self| -> Result<Vec<Temp>> {
            let all = vals.iter().zip(types);
            all.map(|(&(value, v), &ty)| Ok(b.convert(value, v, ty)?.t))
                .collect()
        };
        match (route, one) {
            (Route::Arith(op, dom), Some((_, lhs))) => {
                let rhs = vals.get(1).map_or(Temp::NONE, |(_, v)| v.t);
                Ok(self.compute(at, op, dom, false, lhs, rhs))
            }
            (Route::Host(name), _) => {
                if name.ends_with(".with_default") && self.is(result, &Type::Unit) {
                    return Ok(self.unit_const(at));
                }
                let args = convert(self)?;
                Ok(self.host_call(at, &name, args, result, self.is_tail(c)))
            }
            (Route::Order(name), _) => {
                let mut args = convert(self)?;
                let Some(elem) = types.first().and_then(|&t| self.elem(t)) else {
                    return gap("the order of a collection of nothing");
                };
                args.push(self.comparator(at, elem)?);
                Ok(self.host_call(at, &name, args, result, self.is_tail(c)))
            }
            (Route::Concat, Some((_, l))) if vals.len() == 2 => {
                let pos = self.pos(at);
                Ok(self.concat(pos, vec![l.t, vals[1].1.t]))
            }
            (Route::Test(name), Some((_, v))) => self.is_variant(at, v, name),
            (Route::Equal, Some((_, l))) if vals.len() == 2 => {
                self.compared(at, body::CompareOp::Eq, l, vals[1].1)
            }
            (Route::Hash, Some((_, v))) => {
                Ok(self.host_call(at, HASH, vec![v.t], result, self.is_tail(c)))
            }
            (Route::Display, Some((pos, v))) => self.display(pos, v),
            (Route::Debug, Some((_, v))) => {
                let v = self.debug(at, v)?;
                let tail = self.is_tail(c);
                if let Some(Instr::Call(call)) = self.here().instrs.last_mut() {
                    call.tail = tail;
                }
                Ok(v)
            }
            (Route::Graphemes, Some((_, v))) => Ok(self.iter(
                at,
                IterOp::Graphemes,
                IterDomain::Nothing,
                vec![v.t],
                result,
            )),
            (Route::From, from) => {
                let from = from.map_or(Temp::NONE, |(_, v)| v.t);
                Ok(self.make(
                    at,
                    result,
                    MakeKind::Range,
                    vec![from, Temp::NONE],
                    |_, _| {},
                ))
            }
            (Route::Captures, Some((_, re))) if vals.len() == 2 => {
                let Some(shape) = self.capture_shape(result) else {
                    return gap("the groups of a regex as a type they are not");
                };
                let pos = self.pos(at);
                let shape = self.text_const(pos, &shape).t;
                let args = vec![vals[1].1.t, shape, re.t];
                Ok(self.host_call(at, "strings.capture_shape", args, result, self.is_tail(c)))
            }
            (Route::Step, _) => {
                let mut args = convert(self)?;
                let Some(elem) = types.first().and_then(|&t| self.elem(t)) else {
                    return gap("a range of nothing");
                };
                args.push(self.comparator(at, elem)?);
                let of = self.wanted("Steppable", &[], "step_by", elem)?;
                let step = types.get(1).copied().unwrap_or(elem);
                let next = self.plain(self.tables.func(of.func).result);
                let ty = self.tables.ty(Type::Func([elem, step].into(), next));
                let sym = self.callee(of);
                args.push(self.reference_to(at, RefKind::Func, sym, ty));
                Ok(self.host_call(at, "Range.step_by", args, result, self.is_tail(c)))
            }
            (Route::Within, _) => {
                let mut args = convert(self)?;
                let Some(elem) = types.first().and_then(|&t| self.elem(t)) else {
                    return gap("a range of nothing");
                };
                let name = match self.is(elem, &Type::Float) {
                    true => "Range.containsFloat",
                    false => {
                        args.push(self.comparator(at, elem)?);
                        "Range.contains?"
                    }
                };
                Ok(self.host_call(at, name, args, result, self.is_tail(c)))
            }
            _ => gap("a call of one of std's own with no value"),
        }
    }

    fn is_variant(&mut self, at: Point, v: Val, name: &str) -> Result<Val> {
        let decl = match &*self.tables.kind(v.ty) {
            Type::Named(decl, _) => *decl,
            _ => return gap("a test of a value of no enum"),
        };
        let of = self.variant_of(decl, name)?;
        let t = self.variant_test(at, v, &of)?;
        Ok(Val { t, ty: self.bool() })
    }

    /// What a collection holds.
    pub(super) fn elem(&self, ty: Ty) -> Option<Ty> {
        match &*self.tables.kind(ty) {
            Type::List(t) | Type::Set(t) | Type::Vector(t) | Type::Range(t) | Type::Seq(t) => {
                Some(*t)
            }
            _ => None,
        }
    }

    /// The function that orders two values of `ty`.
    pub(super) fn comparator(&mut self, at: Point, ty: Ty) -> Result<Temp> {
        if let Type::Tuple(_) = &*self.tables.kind(ty) {
            return self.tuple_comparator(at, ty);
        }
        let of = self.wanted("Comparable", &[], "compare", ty)?;
        let decl = self.tables.func(of.func);
        let ordering = self.plain(decl.result);
        let fn_ty = self.tables.ty(Type::Func([ty, ty].into(), ordering));
        if decl.host {
            let name = self.host_name(&decl);
            let out = self.host_out(&name, false);
            let made = self.forward(at, out, (&name, true), fn_ty)?;
            if let Some(Instr::FuncValue(f)) = self.here().instrs.last_mut() {
                f.keeps = false;
            }
            return Ok(made);
        }
        let sym = self.callee(of);
        Ok(self.reference_to(at, RefKind::Func, sym, fn_ty))
    }

    /// A function that orders two tuples.
    fn tuple_comparator(&mut self, at: Point, ty: Ty) -> Result<Temp> {
        self.open(at, "entry", ty);
        let mut param = |name: &str| Val {
            t: self.param(name, ty).1,
            ty,
        };
        let (a, b) = (param("a"), param("b"));
        let made = self.tuple_order(at, a, b)?;
        self.give_back(at, Some(made.t), Ctl::None);
        let body = self.made_function("tuple compare")?;
        let ty = self.tables.ty(Type::Func([ty, ty].into(), made.ty));
        Ok(self.func_of(at, body, ty, Vec::new(), false).t)
    }

    /// The order of two values of one type, by its `Comparable`.
    pub(super) fn order(&mut self, at: Point, l: Val, r: Val) -> Result<Val> {
        if let Type::Tuple(_) = &*self.tables.kind(l.ty) {
            return self.tuple_order(at, l, r);
        }
        if let Some(out) = self.through_bound(COMPARABLE, "compare", l.ty)? {
            let ordering = self.checker.std_type(COMPARABLE.0, "Ordering")?;
            let ty = self.tables.ty(Type::Named(ordering, [].into()));
            return Ok(self.emit_call(at, out, vec![l.t, r.t], ty));
        }
        let of = self.wanted("Comparable", &[], "compare", l.ty)?;
        let decl = self.tables.func(of.func);
        let result = self.plain(decl.result);
        let mut args = vec![l.t, r.t];
        if let Some(Route::Order(name)) = self.route(&decl) {
            let Some(elem) = self.elem(l.ty) else {
                return gap("the order of a collection of nothing");
            };
            // The host is given the function that orders two elements. There
            // is none for a type parameter, so std's own body is called.
            if self.open && self.dynamic(elem) {
                return Ok(self.call_instance(at, of, &[l, r]));
            }
            args.push(self.comparator(at, elem)?);
            return Ok(self.host(at, &name, args, result));
        }
        Ok(match decl.host {
            true => {
                let name = self.host_name(&decl);
                self.host(at, &name, args, result)
            }
            false => {
                let sym = self.callee(of);
                self.emit_call(at, super::call::Out::direct(sym, false), args, result)
            }
        })
    }

    /// The order of two tuples: that of their first items that differ. An
    /// item after them is not compared.
    fn tuple_order(&mut self, at: Point, l: Val, r: Val) -> Result<Val> {
        let kind = self.tables.kind(l.ty);
        let Type::Tuple(parts) = &*kind else {
            return gap("the order of no tuple");
        };
        let done = self.block(at, "tuple compare done");
        let mut dst = None;
        for (i, &part) in parts.iter().enumerate() {
            let (a, b) = (self.item(at, l, i, part), self.item(at, r, i, part));
            let c = self.order(at, a, b)?;
            let dst = *dst.get_or_insert_with(|| self.temp(c.ty));
            if i + 1 == parts.len() {
                self.copy_to(at, dst, c.t);
                self.jump(at, done);
                self.enter(done);
                return Ok(Val { t: dst, ty: c.ty });
            }
            let decided = self.block(at, "tuple compare decided");
            let not_less = self.block(at, "tuple compare not less");
            let next = self.block(at, "tuple compare next");
            let rank =
                |b: &mut Self, op| b.compare(at, op, ValShape::Variant, c.t, Temp::NONE, true);
            let less = rank(self, body::CompareOp::Lt);
            self.branch(at, less.t, decided, not_less);
            self.enter(decided);
            self.copy_to(at, dst, c.t);
            self.jump(at, done);
            self.enter(not_less);
            let more = rank(self, body::CompareOp::Gt);
            self.branch(at, more.t, decided, next);
            self.enter(next);
        }
        gap("the order of an empty tuple")
    }

    /// The function of an impl the machine is given to call.
    pub(super) fn wanted(
        &self,
        interface: &str,
        of: &[Ty],
        method: &str,
        ty: Ty,
    ) -> Result<super::Instance> {
        match self.checker.shown(interface, of, method, ty)? {
            Some(found) => Ok(found),
            None => gap(format!("{interface} by the parts of a type, as a function")),
        }
    }

    /// A function's name as a value, when the host has the function.
    pub(super) fn host_forwarder(&mut self, e: &Expr, f: &body::Forward) -> Result<Option<Val>> {
        let ExprKind::Call(c) = &f.value.kind else {
            return Ok(None);
        };
        let Callee::Fn(func, given) = &c.callee else {
            return Ok(None);
        };
        let decl = self.tables.func(*func);
        let shared = crate::names::shared(&self.tables.file(decl.file).module);
        let shows = decl.home == Home::Module
            && matches!(
                &*decl.name,
                "print" | "eprint" | "write" | "ewrite" | "inspect"
            );
        if shows
            || !decl.host
            || decl.file == self.file
            || !shared
            || !f.bare
            || !given.is_empty() && decl.home != Home::Module
            || c.order.len() != c.args.len()
            || matches!(self.route(&decl), Some(r) if !matches!(r, Route::Host(_) | Route::Display))
        {
            return Ok(None);
        }
        let mut params = Vec::new();
        for a in &c.args {
            if let Arg::Value(v) = a {
                params.push(self.plain(v.ty));
            }
        }
        let result = self.plain(f.result);
        let ty = self.tables.ty(Type::Func(params.clone().into(), result));
        let name = self.host_name(&decl);
        let of_type = decl.home != Home::Module;
        let out = self.host_out(&name, false);
        let t = self.forward(e.pos, out, (&name, of_type), ty)?;
        Ok(Some(Val { t, ty }))
    }

    /// A function of the type `ty` that only makes the call `out`, shown as
    /// `label`. `of_type`: what it calls is one of a type's.
    pub(super) fn forward(
        &mut self,
        at: Point,
        out: super::call::Out,
        (label, of_type): (&str, bool),
        ty: Ty,
    ) -> Result<Temp> {
        let kind = self.tables.kind(ty);
        let Type::Func(params, result) = &*kind else {
            return gap("a function given as no function");
        };
        self.open(at, "entry", *result);
        let label = self.pool.str(label);
        let mut args = Vec::new();
        for (i, &ty) in params.iter().enumerate() {
            let param = match (of_type, params.len()) {
                (true, _) => "arg".to_string(),
                (false, 1) => "value".to_string(),
                (false, _) => format!("value{i}"),
            };
            args.push(self.param(&param, ty).1);
        }
        let v = self.emit_call(at, out, args, *result);
        self.give_back(at, Some(v.t), Ctl::None);
        let func = self.close();
        let body = self.built(Func {
            label,
            name: label,
            ..func
        })?;
        Ok(self.closure(at, body, ty, Vec::new(), false).t)
    }

    /// The type the groups of a regex are to be, as the machine reads it:
    /// `L` a List, `U` Unit, `S` a String and `M` an Option of one, `T` and
    /// `R` the parts of a tuple and the fields of a record.
    fn capture_shape(&self, ty: Ty) -> Option<String> {
        let one = |ty: Ty| match &*self.tables.kind(ty) {
            Type::String => Some("S"),
            Type::Named(_, of) => matches!(&**of, &[t] if self.is(t, &Type::String)).then_some("M"),
            _ => None,
        };
        Some(match &*self.tables.kind(ty) {
            Type::List(_) => "L".to_string(),
            Type::Unit => "U".to_string(),
            Type::Tuple(parts) => {
                let parts: Option<String> = parts.iter().map(|&p| one(p)).collect();
                format!("T{}", parts?)
            }
            Type::Record(fields) => {
                let field = |(name, ty): &(Str, Ty)| Some(format!("{name}:{}", one(*ty)?));
                let fields: Option<Vec<String>> = fields.iter().map(field).collect();
                format!("R{}", fields?.join(","))
            }
            _ => one(ty)?.to_string(),
        })
    }
}
