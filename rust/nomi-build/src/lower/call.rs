//! Calls: to a function, to the host, through a value and through an impl.

use nomi_image::*;

use super::routes::Route;
use super::{Builder, Def, Instance, Item, Val};
use crate::body::{self, *};
use crate::input::{gap, FnDecl, FnId, Home, Point, Reached, Result, Str, Ty, Type, TypeDecl};
use crate::names;

/// The functions of the other types the host knows without their module.
const BARE_FUNCTIONS: &[(&str, &[&str])] = &[
    (
        "String",
        &[
            "camel_case",
            "capitalize",
            "capitalize_in",
            "fold_case",
            "kebab_case",
            "lowercase_in",
            "pascal_case",
            "snake_case",
            "uppercase_in",
        ],
    ),
    ("Slot", &["run"]),
    ("ConcurrentScope", &["start_serving?"]),
];

/// The types whose host functions are known by the type alone.
const BARE: &[&str] = &[
    "Option",
    "Result",
    "List",
    "Map",
    "Set",
    "Vector",
    "Range",
    "Task",
    "Regex",
    "Date",
    "Time",
    "DateTime",
    "NaiveDateTime",
    "OffsetDateTime",
];

/// The last parameter a call gives a value.
pub(super) fn last_given(c: &body::Call) -> usize {
    c.order.iter().copied().max().unwrap_or(0)
}

/// What a callee is for one instance.
pub(super) enum Target {
    Fn(Instance),
    /// An interface's function, and the parameter whose value has the impl.
    Dispatched(Instance, usize),
    Structural(FnId, Ty),
}

/// A call before it is made.
pub(super) struct Out {
    form: CalleeForm,
    callee: Option<SymbolId>,
    func: Temp,
    key_at: i64,
    tail: bool,
    crosses: bool,
}

impl Out {
    /// A call of the function `func` holds.
    pub(super) fn value(func: Temp) -> Out {
        Out {
            form: CalleeForm::Indirect,
            callee: None,
            func,
            key_at: -1,
            tail: false,
            crosses: false,
        }
    }

    pub(super) fn direct(callee: SymbolId, tail: bool) -> Out {
        Out {
            form: CalleeForm::Direct,
            callee: Some(callee),
            func: Temp::NONE,
            key_at: -1,
            tail,
            crosses: false,
        }
    }
}

impl Builder<'_> {
    pub(super) fn emit_call(&mut self, at: Point, out: Out, args: Vec<Temp>, ty: Ty) -> Val {
        let dst = self.temp(ty, Def::Call);
        let pos = self.pos(at);
        self.emit(Instr::Call(nomi_image::Call {
            pos,
            dst,
            form: out.form,
            callee: out.callee,
            func: out.func,
            key_at: out.key_at,
            args: match args.is_empty() {
                true => List::NIL,
                false => List::from(args),
            },
            tail: out.tail,
            crosses: out.crosses,
        }));
        Val {
            t: dst,
            ty,
            steady: false,
        }
    }

    /// Calls `callee` with values that are worked out already.
    pub(super) fn call_with(&mut self, at: Point, callee: &Callee, vals: Vec<Val>) -> Result<Val> {
        let Target::Fn(of) = self.target(callee)? else {
            return gap("a function no text calls, chosen when it runs");
        };
        let decl = self.tables.func(of.func);
        let result = self.instance_type(decl.result, &of);
        let args = vals.iter().map(|v| v.t).collect();
        if decl.host {
            let name = self.host_name(&decl);
            return Ok(self.host(at, &name, args, result));
        }
        let sym = self.callee(of);
        Ok(self.emit_call(at, Out::direct(sym, false), args, result))
    }

    /// Calls a function of the host's by the name it has there.
    pub(super) fn host(&mut self, at: Point, name: &str, args: Vec<Temp>, ty: Ty) -> Val {
        self.host_call(at, name, args, ty, false)
    }

    pub(super) fn host_call(
        &mut self,
        at: Point,
        name: &str,
        args: Vec<Temp>,
        ty: Ty,
        tail: bool,
    ) -> Val {
        let sym = self.pool.plain("host", name);
        let out = Out {
            crosses: true,
            ..Out::direct(sym, tail)
        };
        self.emit_call(at, out, args, ty)
    }

    /// The name the host knows a declared function by.
    pub(super) fn host_name(&self, decl: &FnDecl) -> String {
        let module = &self.tables.file(decl.file).module;
        let module = module.strip_prefix("std/").unwrap_or(module);
        let owner = match decl.home {
            Home::Impl(id) => match &*self.tables.kind(self.tables.implementation(id).receiver) {
                Type::Named(decl, _) => self.tables.decl(*decl).name.to_string(),
                Type::List(_) => "List".into(),
                Type::Map(..) => "Map".into(),
                Type::Set(_) => "Set".into(),
                Type::Vector(_) => "Vector".into(),
                Type::Range(_) => "Range".into(),
                kind => format!("{kind:?}"),
            },
            _ => return format!("{module}.{}", decl.name),
        };
        let bare = BARE.contains(&owner.as_str())
            || BARE_FUNCTIONS
                .iter()
                .any(|(of, names)| *of == owner && names.contains(&&*decl.name));
        match bare {
            true => format!("{owner}.{}", decl.name),
            false => format!("{module}.{owner}.{}", decl.name),
        }
    }

    /// The function `callee` names for this instance.
    pub(super) fn target(&mut self, callee: &Callee) -> Result<Target> {
        let plain = |b: &Self, args: &[(Str, Ty)]| -> Vec<(Str, Ty)> {
            let one = |(name, ty): &(Str, Ty)| (name.clone(), b.plain(*ty));
            args.iter().map(one).collect()
        };
        match callee {
            Callee::Fn(func, args) => Ok(Target::Fn(Instance {
                func: *func,
                args: plain(self, args),
                via: None,
            })),
            Callee::Method {
                method,
                args,
                ty,
                by,
            } => {
                let ty = self.plain(*ty);
                let mut args = plain(self, args);
                Ok(match self.checker.reached(*method, &args, ty)? {
                    Reached::Fn(of) => Target::Fn(of),
                    Reached::Structural => Target::Structural(*method, ty),
                    Reached::Dispatched => {
                        args.insert(0, ("self".into(), ty));
                        let method = Instance {
                            func: *method,
                            args,
                            via: None,
                        };
                        match by {
                            Some(by) => Target::Dispatched(method, *by),
                            None => return gap("a call dispatched on no value"),
                        }
                    }
                })
            }
            Callee::Value(_) => gap("a function value where a function is wanted"),
        }
    }

    pub(super) fn call(&mut self, e: &Expr, c: &body::Call) -> Result<Val> {
        let piped = |a: &Arg| matches!(a, Arg::Value(e) if matches!(e.kind, ExprKind::Piped(..)));
        // One that leaves a default out before what it gives shows its value.
        let left = c.args.iter().position(|a| matches!(a, Arg::Default(_)));
        let gap = left.is_some_and(|n| n < last_given(c));
        let shows = self.watching() && !gap && !c.args.iter().any(piped);
        // One of the program's records its arguments before it is made.
        let before = match &c.callee {
            Callee::Value(_) => true,
            Callee::Fn(f, _) => {
                let decl = self.tables.func(*f);
                !decl.host
                    && matches!(decl.home, Home::Module | Home::Body)
                    && !names::shared(&self.tables.file(decl.file).module)
            }
            Callee::Method { .. } => false,
        };
        self.frame().early = shows && before;
        let v = self.call_of(e, c)?;
        if shows && !before {
            self.record_arguments(c, v.ty);
        }
        Ok(v)
    }

    /// Records the arguments of a call that is about to be made, when they
    /// are to be before it.
    fn record_early(&mut self, c: &body::Call, early: bool, result: Ty) {
        if early {
            self.record_arguments(c, result);
        }
    }

    fn call_of(&mut self, e: &Expr, c: &body::Call) -> Result<Val> {
        let early = std::mem::take(&mut self.frame().early);
        if let Callee::Value(func) = &c.callee {
            return self.indirect(e, c, &func.0, early);
        }
        let of_sequence = |b: &Self, method| {
            let decl = b.tables.func(method);
            match decl.home {
                Home::Interface(id) => &*b.tables.decl(id).name == "Iter",
                _ => false,
            }
        };
        let (target, by) = match self.target(&c.callee)? {
            Target::Structural(method, ty) if of_sequence(self, method) => {
                let decl = self.tables.func(method);
                let Callee::Method { args, .. } = &c.callee else {
                    return gap("a sequence's function by another name");
                };
                let mut args: Vec<_> = args
                    .iter()
                    .map(|(n, t)| (n.clone(), self.plain(*t)))
                    .collect();
                args.push(("self".into(), ty));
                let of = |t: Ty| self.tables.plain(self.tables.substitute(t, &args));
                let types: Vec<Ty> = decl.params.iter().map(|p| of(p.ty)).collect();
                return self.iterate(e, c, &decl.name, &types, of(decl.result));
            }
            Target::Fn(target) => (target, None),
            Target::Dispatched(target, by) => (target, Some(by)),
            Target::Structural(method, _) => return self.structural(e, c, method),
        };
        let decl = self.tables.func(target.func);
        if let Some(v) = self.output(e, c, &decl)? {
            return Ok(v);
        }
        let types: Vec<Ty> = decl
            .params
            .iter()
            .map(|p| self.instance_type(p.ty, &target))
            .collect();
        let result = self.instance_type(decl.result, &target);
        let route = self.route(&decl);
        // A walk of the program's own values, which the machine makes.
        if let (Home::Impl(id), "each_while?", true) =
            (&decl.home, &*decl.name, c.through == Through::Interface)
        {
            let interface = self.tables.implementation(*id).interface.clone();
            if interface.as_deref() == Some("Iter")
                && !names::shared(&self.tables.file(decl.file).module)
            {
                return self.iterate(e, c, &decl.name, &types, result);
            }
        }
        // What an interface's function reaches is called as any other is, and
        // the same one written with its type's name, `Range.contains?`, is
        // the host's.
        let route = match (c.through == Through::Type, &decl.home, &*decl.name) {
            // Of a value the machine compares by itself.
            (true, Home::Impl(_), "equal?")
                if names::shared(&self.tables.file(decl.file).module)
                    && matches!(
                        self.tables.kind(types[0]).as_ref(),
                        Type::Int
                            | Type::Float
                            | Type::Decimal
                            | Type::String
                            | Type::Bool
                            | Type::Byte
                    ) =>
            {
                Some(Route::Equal)
            }
            (true, Home::Impl(_), "contains?") => route.or_else(|| self.within(&decl)),
            (false, Home::Impl(_), "compare" | "to_string") => {
                route.filter(|r| !matches!(r, Route::Order(_) | Route::Debug))
            }
            _ => route,
        };
        if let Some(route) = route.filter(|_| by.is_none()) {
            return self.routed(e, c, route, &decl, &types, result);
        }
        let mut vals = match by.is_some() || self.settles(c, &decl, &target) {
            true => {
                let mut vals = self.raw_arguments(c)?;
                let module = &self.tables.file(decl.file).module;
                if by.is_none() && names::shared(module) && !target.args.is_empty() {
                    self.fill(e.pos, c, &target, None, &types, &mut vals)?;
                }
                let interface = match decl.home {
                    Home::Impl(id) => self.tables.implementation(id).interface.clone(),
                    _ => None,
                };
                let last = match c.args.get(last_given(c)) {
                    Some(Arg::Value(last)) => last,
                    _ => e,
                };
                for ((arg, v), &ty) in c.args.iter().zip(&mut vals).zip(&types) {
                    if let (Arg::Value(value), Some(own)) = (arg, *v) {
                        let made = self.convert(value, own, ty)?;
                        *v = Some(
                            match by.is_none()
                                && interface.is_none()
                                && made.t != own.t
                                && std::ptr::eq(value, last)
                            {
                                true if self.watching() => self.held(value.pos, made),
                                _ => made,
                            },
                        );
                    }
                }
                vals
            }
            false => {
                // The Go builder evaluates these once more than it uses them.
                let shared = names::shared(&self.tables.file(decl.file).module);
                let generic = !decl.type_params.is_empty() && shared && !decl.host;
                if generic && c.of_module && !c.by_name && decl.home == Home::Module {
                    self.raw_arguments(c)?;
                }
                let mut vals = self.arguments(c, &types)?;
                if let Some(Arg::Value(last)) = c.args.get(last_given(c)) {
                    let v = &mut vals[last_given(c)];
                    let piped = c.args.iter().any(
                        |a| matches!(a, Arg::Value(e) if matches!(e.kind, ExprKind::Piped(..))),
                    ) && !names::shared(&self.tables.file(decl.file).module);
                    let held = self.watching() && !early && !c.by_name && !piped;
                    if let Some(own) = v.filter(|_| held) {
                        *v = Some(self.held(last.pos, own));
                    }
                }
                vals
            }
        };
        let out = match by {
            Some(by) => {
                self.fill(e.pos, c, &target, Some(by), &types, &mut vals)?;
                self.dispatched(&target, None, by, c.tail)?
            }
            None => {
                self.fill(e.pos, c, &target, None, &types, &mut vals)?;
                match decl.host {
                    true => {
                        let name = match c.unread {
                            true => "vm.task_start".into(),
                            false => self.host_name(&decl),
                        };
                        Out {
                            crosses: true,
                            ..Out::direct(self.pool.plain("host", &name), c.tail)
                        }
                    }
                    false => Out::direct(self.callee(target), c.tail),
                }
            }
        };
        self.record_early(c, early, result);
        let args = vals.iter().flatten().map(|v| v.t).collect();
        Ok(self.emit_call(e.pos, out, args, result))
    }

    /// A call of an interface's function that the value at `by` chooses, or
    /// of the default its parameter `slot` has for that value.
    pub(super) fn dispatched(
        &mut self,
        target: &Instance,
        slot: Option<usize>,
        by: usize,
        tail: bool,
    ) -> Result<Out> {
        let decl = self.tables.func(target.func);
        let Home::Interface(id) = decl.home else {
            return gap("a dispatched call of no interface");
        };
        let interface = self.tables.decl(id);
        if slot.is_some() || !decl.type_params.is_empty() {
            self.ask(id, target, slot);
        }
        let find = |p: &Str| target.args.iter().find(|(n, _)| n == p).map(|x| x.1);
        let of: Vec<Ty> = interface.params.iter().filter_map(find).collect();
        let own: Vec<Ty> = decl.type_params.iter().filter_map(find).collect();
        let sym = self.method(&interface, &decl, &of, &own, slot);
        Ok(Out {
            form: CalleeForm::Dispatched,
            key_at: by as i64,
            ..Out::direct(sym, tail)
        })
    }

    /// The symbol a call of an interface's function dispatches on: `of` is
    /// what the interface's parameters are, and `own` the function's. A
    /// `slot` is that of a parameter whose default it is.
    fn method(
        &mut self,
        of: &TypeDecl,
        decl: &FnDecl,
        args: &[Ty],
        own: &[Ty],
        slot: Option<usize>,
    ) -> SymbolId {
        let listed = |types: &[Ty]| match types.is_empty() {
            true => String::new(),
            false => format!("<{}>", names::keys(self.tables, types)),
        };
        let (args, own) = (listed(args), listed(own));
        let slot = slot.map_or(String::new(), |n| format!(" default {}", n + 1));
        let link = format!("{}.{}{args}.{}{own}{slot}", of.module, of.path, decl.name);
        let name = format!("{}.{}{slot}", of.name, decl.name);
        self.pool.linked(&name, &link, None)
    }

    /// The dispatch row of a function an impl has for its interface's: a
    /// call of the interface's on a value of the impl's type reaches it.
    pub fn dispatch_row(&mut self, item: &Item) -> Result<Option<Impl>> {
        let (of, slot) = match item {
            Item::Held(of) => return self.held_row(item, of, None).map(Some),
            Item::Function(of) => (of, None),
            Item::Default(of, slot) => (of, Some(*slot)),
            _ => return Ok(None),
        };
        let decl = self.tables.func(of.func);
        if let (Some(_), Home::Interface(_)) = (slot, &decl.home) {
            return self.held_row(item, of, slot).map(Some);
        }
        let id = match (of.via, &decl.home) {
            (Some(id), _) | (None, &Home::Impl(id)) => id,
            _ => return Ok(None),
        };
        let imp = self.tables.implementation(id);
        let Some(method) = self.checker.implements(id, &decl.name)? else {
            return Ok(None);
        };
        let declared = self.tables.func(method);
        let Home::Interface(interface) = declared.home else {
            return gap("an impl of no interface");
        };
        let interface = self.tables.decl(interface);
        let find = |p: &Str| of.args.iter().find(|(n, _)| n == p).map(|x| x.1);
        // The interface's own function says what `self` and the interface's
        // parameters stand for, an impl's what the impl's do.
        let (ty, args): (Ty, Vec<Ty>) = match of.via {
            Some(_) => (
                of.holder(),
                interface.params.iter().filter_map(find).collect(),
            ),
            None => (
                self.tables.substitute(imp.receiver, &of.args),
                imp.args
                    .iter()
                    .map(|&t| self.instance_type(t, of))
                    .collect(),
            ),
        };
        let own: Vec<Ty> = decl.type_params.iter().filter_map(find).collect();
        let method = self.row_method(&interface, &declared, &args, &own, slot);
        let ty = self.row_type(ty);
        let func = match decl.host {
            true => self.pool.plain("host", &self.host_name(&decl)),
            false => self.symbol(item.clone()),
        };
        Ok(Some(Impl { method, ty, func }))
    }

    /// The method a row is of. The machine asks for those of three interfaces
    /// by their short names.
    fn row_method(
        &mut self,
        interface: &TypeDecl,
        declared: &FnDecl,
        args: &[Ty],
        own: &[Ty],
        slot: Option<usize>,
    ) -> SymbolId {
        match &*interface.name {
            "Debug" | "Display" | "Comparable" if names::shared(&interface.module) => {
                let name = format!("{}.{}", interface.name, declared.name);
                self.pool.plain("dispatch", &name)
            }
            _ => self.method(interface, declared, args, own, slot),
        }
    }

    /// The type a row is for.
    fn row_type(&mut self, ty: Ty) -> SymbolId {
        let ty = match &*self.tables.kind(ty) {
            Type::Named(_, args) if args.is_empty() => self.instance_key(ty).0,
            _ => {
                let ty = self.val(ty);
                crate::text::val_type(&self.pool.image, Some(ty))
            }
        };
        self.pool.plain("dispatch", &ty)
    }

    /// The row of `item`, which is what the interface's function `of`, or the
    /// default of its parameter `slot`, is for the type `self` stands for.
    fn held_row(&mut self, item: &Item, of: &Instance, slot: Option<usize>) -> Result<Impl> {
        let declared = self.tables.func(of.func);
        let Home::Interface(id) = declared.home else {
            return gap("a function held of no interface");
        };
        let interface = self.tables.decl(id);
        let find = |p: &Str| of.args.iter().find(|(n, _)| n == p).map(|x| x.1);
        let args: Vec<Ty> = interface.params.iter().filter_map(find).collect();
        let own: Vec<Ty> = declared.type_params.iter().filter_map(find).collect();
        Ok(Impl {
            method: self.row_method(&interface, &declared, &args, &own, slot),
            ty: self.row_type(of.holder()),
            func: self.symbol(item.clone()),
        })
    }

    /// The table of the machine's own a row belongs in as well, for a value
    /// inside another. A function that is derived, or stands in for a type's
    /// own, asks the machine, so only one that shows a value has such a row.
    /// A report shows a value of a generic type by its parts.
    pub fn answers(&mut self, item: &Item, row: &Impl) -> Option<(usize, DisplayImpl)> {
        let (func, held) = match item {
            Item::Function(of) => (self.tables.func(of.func), false),
            Item::Held(of) => (self.tables.func(of.func), true),
            _ => return None,
        };
        let (interface, generic) = match func.home {
            Home::Impl(id) => {
                let imp = self.tables.implementation(id);
                let generic = match &*self.tables.kind(imp.receiver) {
                    Type::Named(id, args) => {
                        !args.is_empty() && !names::phantom(&self.tables.decl(*id))
                    }
                    _ => false,
                };
                (imp.interface.clone()?, generic)
            }
            Home::Interface(id) => (self.tables.decl(id).name.clone(), false),
            _ => return None,
        };
        let written = !held && !func.pos.made;
        let is = |(of, name): &(&str, &str)| **of == *interface && **name == *func.name;
        let table = match super::item::ANSWERED.iter().position(is)? {
            0 => 0,
            1 if written && !generic => 1,
            n if n > 1 && written => n,
            _ => return None,
        };
        // It asks for these by the names of their declarations.
        let ty = match &self.pool.image[self.pool.image[row.ty].name] {
            b"Bytes" => self.pool.plain("dispatch", "bytes.Bytes"),
            b"Byte" => self.pool.plain("dispatch", "bytes.Byte"),
            _ => row.ty,
        };
        let func = row.func;
        Some((table, DisplayImpl { ty, func }))
    }

    /// A call the language answers by the parts of the type.
    fn structural(&mut self, e: &Expr, c: &body::Call, method: FnId) -> Result<Val> {
        let name = self.tables.func(method).name.clone();
        if let ("update", [Arg::Value(base), Arg::Value(with)]) = (&*name, c.args.as_slice()) {
            let ExprKind::Record(fields) = &with.kind else {
                return gap("a struct updated with a record made elsewhere");
            };
            let base = self.lower(base)?;
            return self.merge(e.pos, base, fields);
        }
        let raw = self.raw_held(c, &*name != "equal?")?;
        match (&*name, raw.as_slice()) {
            ("to_string", &[Some(v)]) => match c.args.first() {
                Some(Arg::Value(value)) => {
                    let shown = self.display(value.pos, v)?;
                    // A String is its own text, which the call answers.
                    if shown.t == v.t {
                        self.redefine(shown.t, Def::Other);
                        return Ok(Val {
                            steady: false,
                            ..shown
                        });
                    }
                    Ok(shown)
                }
                _ => gap("a text of no value"),
            },
            ("inspect", &[Some(v)]) => self.debug(e.pos, v),
            ("equal?", &[Some(l), Some(r)]) => self.compared(e.pos, body::CompareOp::Eq, l, r),
            ("hash", &[Some(v)]) => {
                let int = self.tables.ty(Type::Int);
                Ok(self.host_call(e.pos, "vm.hash_value", vec![v.t], int, c.tail))
            }
            _ => gap(format!("a structural call of {name}")),
        }
    }

    /// Whether every argument is evaluated, and what a later one could change
    /// copied, before any is converted. Only the functions of a module,
    /// std's generic ones and a call that names an argument take each as it
    /// comes.
    fn settles(&self, c: &body::Call, decl: &FnDecl, target: &Instance) -> bool {
        let module = &self.tables.file(decl.file).module;
        let shared = names::shared(module);
        let left = c.args.iter().any(|a| matches!(a, Arg::Default(_)));
        if c.by_name {
            return shared && !target.args.is_empty() && !decl.host;
        }
        match decl.home {
            Home::Module => (shared || decl.host) && decl.type_params.is_empty() && !left,
            Home::Interface(_) => true,
            Home::Impl(_) if names::unsolved(self.tables, &target.args) => false,
            Home::Impl(_)
                if shared
                    && target.args.is_empty()
                    && (left || names::anew(module, &decl.path)) =>
            {
                false
            }
            Home::Impl(_) => {
                let collection = matches!(self.owner(decl), "List" | "Map" | "Set" | "Vector");
                !shared || target.args.is_empty() || collection || decl.host
            }
            Home::Body | Home::Test => false,
        }
    }

    fn instance_type(&self, ty: Ty, of: &Instance) -> Ty {
        self.tables.plain(self.tables.substitute(ty, &of.args))
    }

    fn arguments(&mut self, c: &body::Call, types: &[Ty]) -> Result<Vec<Option<Val>>> {
        let mut out = vec![None; c.args.len()];
        for &i in &c.order {
            let (Some(Arg::Value(value)), Some(&ty)) = (c.args.get(i), types.get(i)) else {
                return gap("an argument with no parameter");
            };
            out[i] = Some(self.want(value, ty)?);
        }
        Ok(out)
    }

    fn indirect(&mut self, e: &Expr, c: &body::Call, func: &Expr, early: bool) -> Result<Val> {
        let mut f = self.lower(func)?;
        if let Some((_, inner)) = self.inner_type(f.ty) {
            f = self.inner(func.pos, f, inner);
        }
        let kind = self.tables.kind(f.ty);
        let Type::Func(params, result) = &*kind else {
            return gap("a call of a value that is no function");
        };
        let out = |func: Temp, tail| Out {
            form: CalleeForm::Indirect,
            callee: None,
            func,
            key_at: -1,
            tail,
            crosses: false,
        };
        let mut args = self.arguments(c, params)?;
        for (i, arg) in c.args.iter().enumerate() {
            let (Arg::Own, Some(&ty)) = (arg, params.get(i)) else {
                continue;
            };
            let all = self.frame_ref().supplied.get(&f.t);
            let Some(made) = all.and_then(|all| all.get(i).copied().flatten()) else {
                return gap("a default of a lambda made elsewhere");
            };
            let before = args.iter().take(i).flatten().map(|v| v.t).collect();
            args[i] = Some(self.emit_call(e.pos, out(made, false), before, ty));
        }
        self.record_early(c, early, *result);
        let args = args.iter().flatten().map(|v| v.t).collect();
        let out = out(f.t, c.tail);
        Ok(self.emit_call(e.pos, out, args, *result))
    }

    /// `io.print` and its like, which take any value and write its text.
    fn output(&mut self, e: &Expr, c: &body::Call, decl: &FnDecl) -> Result<Option<Val>> {
        let module = self.tables.file(decl.file).module.clone();
        let [Arg::Value(arg)] = c.args.as_slice() else {
            return Ok(None);
        };
        let inspect = &*decl.name == "inspect";
        let known = matches!(&*decl.name, "print" | "eprint" | "write" | "ewrite");
        if &*module != "std/io" || decl.home != Home::Module || !(inspect || known) {
            return Ok(None);
        }
        let mut arg = arg;
        while let (true, ExprKind::Group(inner)) = (arg.steps.is_empty(), &arg.kind) {
            arg = inner;
        }
        let v = self.lower(arg)?;
        let text = match inspect {
            true => self.debug(e.pos, v)?,
            false => self.display(arg.pos, v)?,
        };
        let unit = self.unit();
        let sym = self.pool.plain("host", &format!("io.{}", decl.name));
        let out = Out {
            crosses: true,
            ..Out::direct(sym, c.tail)
        };
        Ok(Some(self.emit_call(e.pos, out, vec![text.t], unit)))
    }

    /// The text the impl of a rendering interface makes of `v`, when it has
    /// one of its own.
    pub(super) fn shown_by(
        &mut self,
        at: Point,
        v: Val,
        interface: &str,
        method: &str,
    ) -> Result<Option<Val>> {
        let Some(of) = self.checker.shown(interface, &[], method, v.ty)? else {
            return Ok(None);
        };
        let decl = self.tables.func(of.func);
        let text = self.string();
        if decl.host {
            let name = self.host_name(&decl);
            return Ok(Some(self.host(at, &name, vec![v.t], text)));
        }
        let sym = self.callee(of);
        let text = self.emit_call(at, Out::direct(sym, false), vec![v.t], text);
        Ok(Some(text))
    }

    pub(super) fn func_ref(&mut self, e: &Expr, callee: &Callee) -> Result<Val> {
        let Target::Fn(target) = self.target(callee)? else {
            return gap("an interface's function used as a value");
        };
        let decl = self.tables.func(target.func);
        let params = decl
            .params
            .iter()
            .map(|p| self.instance_type(p.ty, &target))
            .collect();
        let result = self.instance_type(decl.result, &target);
        let ty = self.tables.ty(Type::Func(params, result));
        let sym = self.callee(target);
        Ok(self.func_value(e.pos, sym, ty))
    }

    /// A declared function as a value.
    pub(super) fn func_value(&mut self, at: Point, sym: SymbolId, ty: Ty) -> Val {
        let dst = self.temp(ty, Def::Other);
        let pos = self.pos(at);
        self.emit(Instr::Ref(Ref {
            pos,
            dst,
            kind: RefKind::Func,
            sym,
            keeps: true,
        }));
        Val {
            t: dst,
            ty,
            steady: true,
        }
    }

    /// An operator whose impl for this instance's type is the machine's own.
    fn machine_operator(
        &mut self,
        e: &Expr,
        using: OperatorUse,
        decl: &FnDecl,
        l: &Expr,
        r: &Expr,
    ) -> Result<Option<Val>> {
        if matches!(&*self.tables.kind(self.plain(l.ty)), Type::Named(..)) {
            return Ok(None);
        }
        let route = self.route(decl);
        let joins = match &route {
            Some(Route::Concat) => true,
            Some(Route::Host(name)) => &**name == "List.concat",
            _ => false,
        };
        if using == OperatorUse::Value && joins {
            return self.join(e.pos, l, r).map(Some);
        }
        let op = match using {
            OperatorUse::Equal(op) | OperatorUse::Rank(op) => Some(op),
            OperatorUse::Value if matches!(route, Some(Route::Arith(..))) => None,
            OperatorUse::Value => return Ok(None),
        };
        let (lhs, rhs) = self.operands(l, r, None, op.is_some())?;
        match (op, route) {
            (Some(op), _) => self.compared(e.pos, op, lhs, rhs).map(Some),
            (_, Some(Route::Arith(op, dom))) => {
                Ok(Some(self.compute(e.pos, op, dom, false, lhs, rhs.t)))
            }
            _ => Ok(None),
        }
    }

    /// An operator that calls an impl's function.
    pub(super) fn operator(
        &mut self,
        e: &Expr,
        using: OperatorUse,
        callee: &Callee,
        l: &Expr,
        r: &Expr,
    ) -> Result<Val> {
        let (target, by) = match self.target(callee)? {
            Target::Fn(target) => (target, None),
            Target::Dispatched(target, by) => (target, Some(by)),
            Target::Structural(..) => {
                let (lhs, rhs) = self.operands(l, r, None, true)?;
                return match using {
                    OperatorUse::Equal(op) => self.compared(e.pos, op, lhs, rhs),
                    _ => gap("an order the language makes of a type's parts"),
                };
            }
        };
        let decl = self.tables.func(target.func);
        if let Some(v) = self.machine_operator(e, using, &decl, l, r)? {
            return Ok(v);
        }
        let types: Vec<Ty> = decl
            .params
            .iter()
            .map(|p| self.instance_type(p.ty, &target))
            .collect();
        let [lt, rt] = types.as_slice() else {
            return gap("an operator's function that takes no two values");
        };
        let compared = using != OperatorUse::Value;
        let (lhs, rhs) = self.operands(l, r, Some((*lt, *rt)), compared)?;
        let result = self.instance_type(decl.result, &target);
        let out = match decl.host {
            _ if by.is_some() => self.dispatched(&target, None, by.unwrap_or(0), false)?,
            true => {
                let name = self.host_name(&decl);
                let sym = self.pool.plain("host", &name);
                Out {
                    crosses: true,
                    ..Out::direct(sym, false)
                }
            }
            false => Out::direct(self.callee(target), false),
        };
        let v = self.emit_call(e.pos, out, vec![lhs.t, rhs.t], result);
        Ok(match using {
            OperatorUse::Value | OperatorUse::Equal(body::CompareOp::Eq) => v,
            OperatorUse::Equal(_) => self.not(e.pos, v),
            OperatorUse::Rank(op) => {
                self.compare(e.pos, op, ValShape::Variant, v.t, Temp::NONE, true)
            }
        })
    }
}
