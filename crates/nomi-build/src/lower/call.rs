//! Calls: to a function, to the host, through a value and through an impl.

use nomi_image::*;

use super::routes::{Route, HASH};
use super::value::reads_old;
use super::{Builder, Instance, Item, Val};
use crate::body::{self, *};
use crate::input::{
    gap, Code, FnDecl, FnId, Home, Point, Reached, Result, Shape, Str, Ty, Type, TypeDecl,
};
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
    /// An interface's function, and what chooses the impl.
    Dispatched(Instance, By),
    Structural(FnId, Ty),
}

/// What chooses the function of an interface's that a call runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum By {
    /// The value of this parameter, by its type.
    Value(usize),
    /// No value: it is one of whatever type a type parameter stands for. Only
    /// the effect walk reads such a call ([`Builder::open`]).
    Bound,
}

/// The interfaces of std's that read a subtype: by its base's impl, and then
/// by its rules.
const READERS: [&str; 2] = ["FromJson", "ParseFields"];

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

/// When an argument is made what its parameter takes.
enum Turn {
    /// Where it is worked out.
    Now,
    /// There, for a function of std's ([`Builder::given`]).
    Std,
    /// After every argument is worked out.
    Last,
}

impl Builder<'_> {
    pub(super) fn emit_call(&mut self, at: Point, out: Out, args: Vec<Temp>, ty: Ty) -> Val {
        let dst = self.temp(ty);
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
        Val { t: dst, ty }
    }

    /// Calls `callee` with values that are worked out already.
    pub(super) fn call_with(&mut self, at: Point, callee: &Callee, vals: Vec<Val>) -> Result<Val> {
        let Target::Fn(of) = self.target(callee)? else {
            return gap("a function no text calls, chosen when it runs");
        };
        Ok(self.call_instance(at, of, &vals))
    }

    /// The function that answers `Some` of a value that has the rules of the
    /// type `ty`.
    pub(super) fn option_from(&self, ty: Ty) -> Result<Instance> {
        let ty = self.tables.substitute(ty, &self.args);
        let Type::Named(id, args) = &*self.tables.kind(ty) else {
            return gap("the rules of a type of the language");
        };
        let args: Vec<Ty> = args.iter().map(|&a| self.tables.plain(a)).collect();
        Ok(Instance {
            func: self.checker.option_from(*id)?,
            args: self.tables.args_of(*id, &args),
            via: None,
        })
    }

    /// Whether `v` has the rules of the subtype `ty`, the check of the number
    /// `n` that is made here.
    pub(super) fn has_rules(&mut self, at: Point, n: usize, ty: Ty, v: Val) -> Result<Temp> {
        let rules = self.option_from(ty)?;
        let v = self.held(at, &format!("%subtype{}.{}.{n}", at.line, at.col), v);
        let answer = self.call_instance(Point { col: 0, ..at }, rules, &[v]);
        let (some, _) = self.outcomes(answer.ty)?;
        self.variant_test(at, answer, &some)
    }

    /// What a call that reads a value of the subtype `ty` answers, where the
    /// one for its base answers `v`: a value that breaks a rule is a read
    /// that fails.
    pub(super) fn narrow(&mut self, at: Point, ty: Ty, v: Val) -> Result<Val> {
        let rules = self.tables.rules(ty);
        if rules.is_empty() {
            return Ok(v);
        }
        let (good, _) = self.outcomes(v.ty)?;
        let slot = self.slot(at, v.ty);
        let done = self.block(at, "subtype read");
        let broken = self.block(at, "subtype rule broken");
        let test = self.variant_test(at, v, &good)?;
        let made = self.block(at, "subtype read made a value");
        let none = self.block(at, "subtype read made none");
        self.branch(at, test, made, none);
        self.enter(none);
        self.copy_to(at, slot, v.t);
        self.jump(at, done);

        self.enter(made);
        let value = self.success(at, v, &good)?;
        for (n, rule) in rules.into_iter().enumerate() {
            let holds = self.has_rules(at, n, rule, value)?;
            let next = self.block(at, "subtype rule holds");
            self.branch(at, holds, next, broken);
            self.enter(next);
        }
        self.copy_to(at, slot, v.t);
        self.jump(at, done);

        self.enter(broken);
        let slot = Val { t: slot, ty: v.ty };
        self.not_read(at, slot, ty, value, done)?;
        self.enter(done);
        Ok(slot)
    }

    /// `v`, by a `name` that a debugger shows.
    pub(super) fn held(&mut self, at: Point, name: &str, v: Val) -> Val {
        let v = self.bound(at, name, v);
        let decl = self.name_pos(name, at);
        self.show(name, v.t, v.ty, at, decl);
        v
    }

    /// Calls `of`, the host's or one with a body.
    pub(super) fn call_instance(&mut self, at: Point, of: Instance, vals: &[Val]) -> Val {
        let decl = self.tables.func(of.func);
        let result = self.instance_type(decl.result, &of);
        let args = vals.iter().map(|v| v.t).collect();
        if decl.host {
            let name = self.host_name(&decl);
            return self.host(at, &name, args, result);
        }
        let sym = self.callee(of);
        self.emit_call(at, Out::direct(sym, false), args, result)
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
        let out = self.host_out(name, tail);
        self.emit_call(at, out, args, ty)
    }

    /// A call of the host's function `name`.
    pub(super) fn host_out(&mut self, name: &str, tail: bool) -> Out {
        Out {
            crosses: true,
            ..Out::direct(self.pool.plain("host", name), tail)
        }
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
        // The machine hashes every collection itself.
        if matches!(&*owner, "List" | "Map" | "Set" | "Vector") && &*decl.name == "hash" {
            return HASH.into();
        }
        let bare = BARE.contains(&owner.as_str())
            || BARE_FUNCTIONS
                .iter()
                .any(|(of, names)| *of == owner && names.contains(&&*decl.name));
        match bare {
            true => format!("{owner}.{}", decl.name),
            false => format!("{module}.{owner}.{}", decl.name),
        }
    }

    /// What the parameters of `func` stand for in a call from here. A subtype
    /// is its base, but for a parameter whose values `func` reads, which
    /// have its rules.
    pub(super) fn standing(&self, func: FnId, args: &[(Str, Ty)]) -> Vec<(Str, Ty)> {
        let decl = self.tables.func(func);
        let one = |(name, ty): &(Str, Ty)| {
            let ty = match decl.reads.contains(name) {
                true => self.tables.substitute(*ty, &self.args),
                false => self.plain(*ty),
            };
            (name.clone(), ty)
        };
        args.iter().map(one).collect()
    }

    /// Whether `method`, an interface's function, reads values of its type
    /// by the rules of the subtypes in it.
    fn reads_rules(&self, method: FnId) -> bool {
        let decl = self.tables.func(method);
        matches!(decl.home, Home::Interface(id)
            if self.std_file(decl.file) && READERS.contains(&&*self.tables.decl(id).name))
    }

    /// `found`, the function that reads a `ty`. One of std's reads by the
    /// rules in it, and any other is for the type without them.
    pub(super) fn by_rules(&self, mut found: Instance, ty: Ty) -> Instance {
        let decl = self.tables.func(found.func);
        let std = self.std_file(decl.file);
        for (name, arg) in &mut found.args {
            match std {
                true if &**name == "self" => *arg = ty,
                true => {}
                false => *arg = self.tables.plain(*arg),
            }
        }
        found
    }

    /// The function `callee` names for this instance.
    pub(super) fn target(&mut self, callee: &Callee) -> Result<Target> {
        match callee {
            Callee::Fn(func, args) => Ok(Target::Fn(Instance {
                func: *func,
                args: self.standing(*func, args),
                via: None,
            })),
            Callee::Method {
                method,
                args,
                ty,
                by,
            } => {
                let full = match self.reads_rules(*method) {
                    true => self.tables.substitute(*ty, &self.args),
                    false => self.plain(*ty),
                };
                let ty = self.tables.base(full);
                let mut args = self.standing(*method, args);
                Ok(match self.checker.reached(*method, &args, ty)? {
                    Reached::Fn(of) => Target::Fn(self.by_rules(of, full)),
                    Reached::Structural => Target::Structural(*method, ty),
                    Reached::Dispatched => {
                        args.insert(0, ("self".into(), ty));
                        let method = Instance {
                            func: *method,
                            args,
                            via: None,
                        };
                        match by {
                            Some(by) => Target::Dispatched(method, By::Value(*by)),
                            None if self.open => Target::Dispatched(method, By::Bound),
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
        let of_std = match c.callee {
            Callee::Fn(f, _) | Callee::Method { method: f, .. } => {
                names::shared(&self.tables.file(self.tables.func(f).file).module)
            }
            Callee::Value(_) => false,
        };
        // One of std's with no type parameters that leaves a default out
        // before what it gives shows its value alone.
        let generic = match &c.callee {
            Callee::Fn(_, args) | Callee::Method { args, .. } => !args.is_empty(),
            Callee::Value(_) => false,
        };
        let left = c.args.iter().position(|a| matches!(a, Arg::Default(_)));
        let gap = of_std && !generic && left.is_some_and(|n| n < last_given(c));
        let shows = self.watching() && !gap && !c.args.iter().any(piped);
        // One of the program's records its arguments before it is made.
        let before = match &c.callee {
            Callee::Value(_) => true,
            Callee::Fn(f, _) => {
                let decl = self.tables.func(*f);
                !decl.host && matches!(decl.home, Home::Module | Home::Body) && !of_std
            }
            Callee::Method { .. } => false,
        };
        self.frame().early = shows && before;
        let mut v = self.call_of(e, c)?;
        if let Callee::Method { method, ty, .. } = &c.callee {
            if self.reads_rules(*method) {
                let ty = self.tables.substitute(*ty, &self.args);
                v = self.narrow(e.pos, ty, v)?;
            }
        }
        if shows && !before {
            self.record_arguments(c, v.ty, true);
        }
        Ok(v)
    }

    /// Records the arguments of a call that is about to be made, when they
    /// are to be before it.
    fn record_early(&mut self, c: &body::Call, early: bool, result: Ty) {
        if early {
            self.record_arguments(c, result, false);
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
        // No value of the type is ever there to call the function of.
        if let Callee::Method { ty, .. } = &c.callee {
            if self.is(self.plain(*ty), &Type::Never) {
                let given = self.raw_arguments(c)?.into_iter().flatten();
                let never: Vec<Val> = given.filter(|v| self.is(v.ty, &Type::Never)).collect();
                if let Some(&v) = never.first() {
                    return Ok(self.relabel(e.pos, v, self.plain(e.ty)));
                }
            }
        }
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
            Target::Structural(method, ty) => return self.structural(e, c, method, ty),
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
        // A collection given to a function called by its type's name is viewed
        // as a sequence after the others are there.
        let late = c.through == Through::Type;
        let std = self.std_file(decl.file);
        let shared = names::shared(&self.tables.file(decl.file).module);
        let mut vals = self.arguments(c, &types, |ty| match ty {
            Type::Seq(_) if late => Turn::Last,
            Type::Func(..) if shared => Turn::Last,
            Type::Func(..) if std && late => Turn::Std,
            _ => Turn::Now,
        })?;
        for ((val, arg), &ty) in vals.iter_mut().zip(&c.args).zip(&types) {
            if let (Some(v), Arg::Value(value)) = (&mut *val, arg) {
                *v = self.given(value, *v, ty, std)?;
            }
        }
        let out = match by {
            Some(by) => {
                self.fill(e.pos, c, &target, Some(by), &types, &mut vals)?;
                self.dispatched(&target, None, by, self.is_tail(c))?
            }
            None => {
                self.fill(e.pos, c, &target, None, &types, &mut vals)?;
                match decl.host {
                    true => {
                        let name = match self.starts_unread(&decl, c) {
                            true => "vm.task_start".into(),
                            false => self.host_name(&decl),
                        };
                        Out {
                            crosses: true,
                            ..Out::direct(self.pool.plain("host", &name), self.is_tail(c))
                        }
                    }
                    false => Out::direct(self.callee(target), self.is_tail(c)),
                }
            }
        };
        self.record_early(c, early, result);
        let args = vals.iter().flatten().map(|v| v.t).collect();
        Ok(self.emit_call(e.pos, out, args, result))
    }

    /// Whether `c` starts a task that answers nothing, and nothing reads the
    /// task.
    fn starts_unread(&self, decl: &FnDecl, c: &body::Call) -> bool {
        let unit = |e: &Expr| match &*self.tables.kind(e.ty) {
            Type::Func(_, result) => self.is(*result, &Type::Unit),
            _ => false,
        };
        self.unread == Some(std::ptr::from_ref(c))
            && &*self.tables.file(decl.file).module == "std/tasks"
            && self.host_name(decl) == "Task.spawn"
            && matches!(&c.args[..], [_, Arg::Value(work)] if unit(work))
    }

    /// A call of an interface's function that `by` chooses, or of the default
    /// its parameter `slot` has there.
    pub(super) fn dispatched(
        &mut self,
        target: &Instance,
        slot: Option<usize>,
        by: By,
        tail: bool,
    ) -> Result<Out> {
        let decl = self.tables.func(target.func);
        let Home::Interface(id) = decl.home else {
            return gap("a dispatched call of no interface");
        };
        let interface = self.tables.decl(id);
        let find = |p: &Str| target.args.iter().find(|(n, _)| n == p).map(|x| x.1);
        let of: Vec<Ty> = interface.params.iter().filter_map(find).collect();
        if self.open {
            // An impl's row says what the interface's parameters are in it.
            if of.iter().any(|&ty| self.mentions_dynamic(ty)) {
                return gap(format!("{} at a type parameter", interface.name));
            }
            // No row is made of one that std's interface has for every type.
            let default = Code::Function(target.func);
            if self.std_file(decl.file) && self.checker.body(&default).is_ok() {
                return gap(format!("the default {}.{}", interface.name, decl.name));
            }
        }
        self.ask(id, target, slot)?;
        let own: Vec<Ty> = decl.type_params.iter().filter_map(find).collect();
        let sym = self.row_method(&interface, &decl, &of, &own, slot);
        // One after `slot` is given to its default last.
        let last = slot.unwrap_or(usize::MAX);
        Ok(Out {
            form: CalleeForm::Dispatched,
            key_at: match by {
                By::Value(at) => at.min(last) as i64,
                By::Bound => -1,
            },
            ..Out::direct(sym, tail)
        })
    }

    /// The call of `method` of std's `interface` on values of `ty`, when that
    /// is an interface which stands for a type parameter: one of whatever
    /// implements it.
    pub(super) fn through_bound(
        &mut self,
        (module, interface): (&str, &str),
        method: &str,
        ty: Ty,
    ) -> Result<Option<Out>> {
        if !self.open || !self.dynamic(ty) {
            return Ok(None);
        }
        let of = self.of_interface((module, interface), method, ty)?;
        self.dispatched(&of, None, By::Bound, false).map(Some)
    }

    /// `method` of std's `interface`, as it is declared there, for a `ty`.
    pub(super) fn of_interface(
        &self,
        (module, interface): (&str, &str),
        method: &str,
        ty: Ty,
    ) -> Result<Instance> {
        let interface = self.checker.std_type(module, interface)?;
        let all = self.checker.methods(interface)?.into_iter();
        let mut all = all.filter(|&x| &*self.tables.func(x).name == method);
        let Some(func) = all.next() else {
            return gap("a function its interface does not declare");
        };
        Ok(Instance {
            func,
            args: vec![("self".into(), ty)],
            via: None,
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
        let ty = self.row_type(&interface, ty);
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

    /// The type a row is for: a value of a `type` of std's is held by the
    /// name of what it wraps too, but where the machine asks by itself.
    fn row_type(&mut self, interface: &TypeDecl, ty: Ty) -> SymbolId {
        let asks = matches!(&*interface.name, "Debug" | "Display" | "Comparable")
            && names::shared(&interface.module);
        let wraps = |decl: &TypeDecl| {
            matches!(decl.shape, Shape::Wrapper { .. }) && names::shared(&decl.module)
        };
        let ty = match &*self.tables.kind(ty) {
            Type::Named(decl, args)
                if args.is_empty() && (asks || !wraps(&self.tables.decl(*decl))) =>
            {
                self.instance_key(ty).0
            }
            _ => {
                let ty = self.val(ty);
                let image = &self.pool.image;
                let instance = crate::text::instance_key(image, ty);
                instance.unwrap_or_else(|| crate::text::val_type(image, Some(ty)))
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
            ty: self.row_type(&interface, of.holder()),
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
        let written = !held && !func.pos.made && !func.host;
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
    fn structural(&mut self, e: &Expr, c: &body::Call, method: FnId, ty: Ty) -> Result<Val> {
        let name = self.tables.func(method).name.clone();
        if let ("update", [Arg::Value(base), Arg::Value(with)]) = (&*name, c.args.as_slice()) {
            return self.struct_update(e, c, base, with, ty);
        }
        let mut raw: Vec<Val> = self.raw_arguments(c)?.into_iter().flatten().collect();
        if matches!(&*name, "equal?" | "compare") {
            for v in &mut raw {
                *v = self.converted(e.pos, *v, ty)?;
            }
        }
        let at = match c.args.first() {
            // It is where the value is shown.
            Some(Arg::Value(value)) if &*name == "to_string" => value.pos,
            _ => e.pos,
        };
        self.by_language(at, &name, ty, &raw, e.ty, self.is_tail(c))
    }

    /// A call of `Struct.update`, where `base` is the struct of type `ty` and
    /// `with` what changes in it.
    fn struct_update(
        &mut self,
        e: &Expr,
        c: &body::Call,
        base: &Expr,
        with: &Expr,
        ty: Ty,
    ) -> Result<Val> {
        let shown = self.watching() && with.shown.is_some();
        let first = c.order.first() == Some(&1);
        let written = match &with.kind {
            ExprKind::Record(fields) => Some(fields),
            _ => None,
        };
        if let Some(fields) = written {
            let is_kept = shown || first;
            if !is_kept {
                let base = self.lower(base)?;
                return self.merge(e.pos, base, fields);
            }
            if fields.iter().any(|(_, x)| reads_old(x)) {
                // A field that reads `old` waits for the base. The record of
                // what the fields became is what an assertion shows.
                let mut done = vec![None; fields.len()];
                for (done, (_, x)) in done.iter_mut().zip(fields).filter(|_| first) {
                    if !reads_old(x) {
                        *done = Some(self.lower(x)?);
                    }
                }
                let base = self.lower(base)?;
                let vals = self.updated(base, fields, &done)?;
                let out = self.make_update(e.pos, base, &vals);
                if shown {
                    let made = self.record_from(with.pos, vals);
                    self.saw(with, made);
                }
                return Ok(out);
            }
        }
        let &[Some(base), Some(new)] = &*self.raw_arguments(c)? else {
            return gap("an update of nothing");
        };
        let Type::Record(has) = &*self.tables.kind(new.ty) else {
            // One of the struct's own type has all of its fields.
            return self.convert(with, new, ty);
        };
        // Each field is read back, in the order written.
        let parts: Vec<(Str, Point)> = match written {
            Some(fields) => fields.iter().map(|(n, x)| (n.clone(), x.pos)).collect(),
            None => has.iter().map(|(n, _)| (n.clone(), with.pos)).collect(),
        };
        let mut vals = Vec::new();
        for (name, at) in parts {
            let held = self.field_type(new.ty, &name);
            let (Some(held), Some(want)) = (held, self.field_type(base.ty, &name)) else {
                return gap("an updated field its type does not declare");
            };
            let v = self.field(at, new, &name, held);
            vals.push((name, self.converted(at, v, want)?));
        }
        Ok(self.make_update(e.pos, base, &vals))
    }

    /// What the language has for an interface's function `method` at a `ty`
    /// with no impl of it.
    pub(super) fn by_language(
        &mut self,
        at: Point,
        method: &str,
        ty: Ty,
        args: &[Val],
        returns: Ty,
        tail: bool,
    ) -> Result<Val> {
        match (method, args) {
            ("to_string", &[v]) => self.display(at, v),
            ("inspect", &[v]) => self.debug(at, v),
            ("equal?", &[l, r]) => self.compared(at, body::CompareOp::Eq, l, r),
            ("compare", &[l, r]) => self.order(at, l, r),
            ("hash", &[v]) => Ok(self.host_call(at, HASH, vec![v.t], returns, tail)),
            _ => self.of_record(at, method, ty, args, self.plain(returns)),
        }
    }

    pub(super) fn instance_type(&self, ty: Ty, of: &Instance) -> Ty {
        self.tables.plain(self.tables.substitute(ty, &of.args))
    }

    /// The value `v` of `e`, given to a function that takes a `ty` there.
    /// std's take a function that is one of theirs as it is.
    fn given(&mut self, e: &Expr, v: Val, ty: Ty, std: bool) -> Result<Val> {
        let func = std && matches!(&*self.tables.kind(v.ty), Type::Func(..));
        match func && self.same_value(v.ty, ty)? {
            true => Ok(Val { ty, ..v }),
            false => self.convert(e, v, ty),
        }
    }

    /// The written arguments of `c`, each as what its parameter takes, when
    /// `turn` says so.
    fn arguments(
        &mut self,
        c: &body::Call,
        types: &[Ty],
        turn: impl Fn(&Type) -> Turn,
    ) -> Result<Vec<Option<Val>>> {
        let mut out = vec![None; c.args.len()];
        for &i in &c.order {
            let (Some(Arg::Value(value)), Some(&ty)) = (c.args.get(i), types.get(i)) else {
                return gap("an argument with no parameter");
            };
            out[i] = Some(match turn(&self.tables.kind(ty)) {
                Turn::Now => self.want(value, ty)?,
                Turn::Std => {
                    let v = self.typed(value, ty)?;
                    self.given(value, v, ty, true)?
                }
                Turn::Last => self.typed(value, ty)?,
            });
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
        let mut args = self.arguments(c, params, |_| Turn::Now)?;
        for (i, arg) in c.args.iter().enumerate() {
            let (Arg::Own, Some(&ty)) = (arg, params.get(i)) else {
                continue;
            };
            let all = self.frame_ref().supplied.get(&f.t);
            let Some(made) = all.and_then(|all| all.get(i).copied().flatten()) else {
                return gap("a default of a lambda made elsewhere");
            };
            let before = args.iter().take(i).flatten().map(|v| v.t).collect();
            args[i] = Some(self.emit_call(e.pos, out(made.t, false), before, ty));
        }
        self.record_early(c, early, *result);
        let args = args.iter().flatten().map(|v| v.t).collect();
        let out = out(f.t, self.is_tail(c));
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
            ..Out::direct(sym, self.is_tail(c))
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
        Ok(Some(self.call_instance(at, of, &[v])))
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
        // One of std's in its own module is given by a function that calls it.
        if decl.file == self.file && names::shared(&self.tables.file(decl.file).module) {
            let label = self.host_name(&decl);
            let out = Out::direct(sym, false);
            let t = self.forward(e.pos, out, (&label, false), ty)?;
            return Ok(Val { t, ty });
        }
        Ok(self.func_value(e.pos, sym, ty))
    }

    /// A declared function as a value.
    pub(super) fn func_value(&mut self, at: Point, sym: SymbolId, ty: Ty) -> Val {
        let dst = self.temp(ty);
        let pos = self.pos(at);
        self.emit(Instr::Ref(Ref {
            pos,
            dst,
            kind: RefKind::Func,
            sym,
            keeps: true,
        }));
        Val { t: dst, ty }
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
            Target::Structural(_, of) => {
                return match using {
                    OperatorUse::Equal(op) | OperatorUse::Rank(op) => {
                        self.by_value(e.pos, op, of, l, r)
                    }
                    OperatorUse::Value => gap("an operator the language makes of a type's parts"),
                };
            }
        };
        let decl = self.tables.func(target.func);
        if by.is_none() {
            if let Some(v) = self.machine_operator(e, using, &decl, l, r)? {
                return Ok(v);
            }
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
        let out = match (by, decl.host) {
            (Some(by), _) => self.dispatched(&target, None, by, false)?,
            (None, true) => {
                let name = self.host_name(&decl);
                let sym = self.pool.plain("host", &name);
                Out {
                    crosses: true,
                    ..Out::direct(sym, false)
                }
            }
            (None, false) => Out::direct(self.callee(target), false),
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
