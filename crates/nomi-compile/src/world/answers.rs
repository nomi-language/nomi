//! The answers of [`Checker`].

use super::*;

/// What a type has for an interface's function.
enum Found {
    Fn(Instance),
    /// Nothing declares it: the language does it by the type's parts.
    ByParts,
    /// What the interface value holds has it.
    Held,
    None,
}

impl<'a> World<'a> {
    /// The type parameters an instance of `decl` says, in one order: those of
    /// its impl as the receiver names them, or an interface's `self` and its
    /// own, and then the function's.
    pub fn instance_params(&self, p: &Program, decl: DeclId) -> Vec<ParamId> {
        let of = &p.decls[decl];
        let mut out: Vec<ParamId> = Vec::new();
        if let Some(head) = of.holder.and_then(|x| p.head(x)) {
            let id = of.holder.and_then(|x| self.index.impls.get(&x));
            let named = id.map(|&x| self.tables.implementation(x).type_params.clone());
            for name in named.iter().flatten() {
                let mut all = head.params.iter();
                out.extend(all.find(|&&x| *self.param(p, x) == **name));
            }
            let left = head.params.iter().filter(|x| !out.contains(x)).copied();
            let left: Vec<ParamId> = left.collect();
            out.extend(left);
        }
        if let Some(of) = of.parent.and_then(|x| p.type_decl(x)) {
            if let checked::Shape::Interface { self_param, .. } = of.shape {
                out.push(self_param);
                out.extend(&of.params);
            }
        }
        // One of its own hides one of that name around it.
        let own = declare::own_params(p, decl);
        out.retain(|&x| own.iter().all(|&y| *self.param(p, x) != *self.param(p, y)));
        out.extend(own);
        out
    }

    /// What `member`, an interface's function, is for a value of `ty`, where
    /// the interface's first parameters are `args`.
    fn runs(&self, member: DeclId, args: &[Ty], ty: Ty) -> Result<Found> {
        let p = &mut *self.program.borrow_mut();
        let args = args.iter().map(|&x| self.back(p, x));
        let args = args.collect::<Result<Vec<_>>>()?;
        let ty = self.back(p, ty)?;
        match p.answer(member, &args, ty) {
            None => Ok(Found::None),
            Some(of) => self.found(p, member, of),
        }
    }

    /// What `of` is here, the answer for `member`.
    fn found(&self, p: &Program, member: DeclId, of: Runs) -> Result<Found> {
        let (by, decl, instance) = match of {
            Runs::Held => return Ok(Found::Held),
            Runs::Structure => return Ok(Found::ByParts),
            Runs::Function { by, decl, instance } => (by, decl, instance),
        };
        let own = |x: &checked::Member| x.has_default || x.host;
        if decl == member && !p.member(member).is_some_and(own) {
            return Ok(Found::ByParts);
        }
        let find = |x: ParamId| instance.iter().find(|y| y.0 == x);
        let args = self.instance_params(p, decl).into_iter();
        let args = args.filter_map(|x| Some((self.param(p, x), self.ty(p, find(x)?.1))));
        Ok(Found::Fn(Instance {
            func: self.function(decl)?,
            args: args.collect(),
            via: match decl == member {
                true => self.index.impls.get(&by).copied(),
                false => None,
            },
        }))
    }

    /// The impl's function's own type parameters, each with what the
    /// interface's function has in its place.
    fn own_args(
        &self,
        p: &Program,
        member: DeclId,
        func: FnId,
        args: &[(Str, Ty)],
    ) -> Vec<(Str, Ty)> {
        let decl = self.fn_decl(func);
        let theirs = declare::own_params(p, member);
        let of = &p.decls[decl];
        let table = of.node.and_then(|x| {
            let table = &p.elaboration.implements;
            table.get(&(of.file, x))
        });
        let value = |x: ParamId| {
            let name = self.param(p, x);
            args.iter().find(|(n, _)| *n == name).map(|x| x.1)
        };
        let ours = declare::own_params(p, decl);
        let pair = |(i, x): (usize, &ParamId)| {
            let from = match table {
                Some(table) => table.params.iter().find(|y| y.1 == *x).map(|y| y.0),
                None => None,
            };
            let from = from.or(theirs.get(i).copied())?;
            Some((self.param(p, *x), value(from)?))
        };
        ours.iter().enumerate().filter_map(pair).collect()
    }

    /// What the program's impls have of their interfaces' own functions,
    /// where no type parameter is open.
    fn passed_down(&self) -> Vec<Instance> {
        let p = self.program.borrow();
        let mut out = Vec::new();
        for (n, &id) in self.index.impl_ids.iter().enumerate() {
            let of = &p.impls[id];
            let imp = self.tables.implementation(ImplId(n as u32));
            let Some(interface) = of.interface.filter(|_| imp.type_params.is_empty()) else {
                continue;
            };
            let std = |x: arena::FileId| &*self.sources[x].package == "std";
            if std(of.file) || std(p.decls[interface].file) || !self.is_own(of.file) {
                continue;
            }
            let Some(checked::Shape::Interface { members, .. }) =
                p.type_decl(interface).map(|x| &x.shape)
            else {
                continue;
            };
            for &member in members {
                let has = p.member(member);
                let has = has.is_some_and(|x| x.has_default && x.type_params.is_empty());
                if !has || p.runs(id, member) != member {
                    continue;
                }
                let (Some(&func), Some(&owner)) = (
                    self.index.fns.get(&member),
                    self.index.types.get(&interface),
                ) else {
                    continue;
                };
                let mut args = vec![("self".into(), imp.receiver)];
                args.extend(self.tables.args_of(owner, &imp.args));
                out.push(Instance {
                    func,
                    args,
                    via: Some(ImplId(n as u32)),
                });
            }
        }
        out
    }

    /// The program's generic functions among those that `is_asked`, each with
    /// every type parameter held as its bounds ([`Program::at_bounds`]).
    pub fn open(&self, is_asked: &dyn Fn(arena::FileId, Pos) -> bool) -> Vec<Instance> {
        let p = &mut *self.program.borrow_mut();
        let mut out = Vec::new();
        for (n, &decl) in self.index.fn_decls.iter().enumerate() {
            let (func, of) = (FnId(n as u32), &p.decls[decl]);
            let is_member = matches!(self.tables.func(func).home, Home::Interface(_));
            if is_member || !self.is_own(of.file) || !is_asked(of.file, of.pos) {
                continue;
            }
            let params = self.instance_params(p, decl);
            let Some(held) = p.at_bounds(Some(decl), &params, &[]) else {
                continue;
            };
            if params.is_empty() {
                continue;
            }
            let args = params.iter().zip(held);
            let args = args.map(|(x, ty)| (self.param(p, *x), self.ty(p, ty)));
            out.push(Instance {
                func,
                args: args.collect(),
                via: None,
            });
        }
        out
    }

    /// What the program's impls have for their interfaces' functions, where a
    /// type parameter is around it: of the impl, or of the function. Each is
    /// held as its bounds.
    pub fn implementations(&self) -> Result<Vec<Instance>> {
        let mut out = Vec::new();
        for &id in &self.index.impl_ids {
            let members = {
                let p = self.program.borrow();
                let interface = p.impls[id].interface;
                interface.map_or(Vec::new(), |x| self.members(x))
            };
            for member in members {
                let is_generic = {
                    let p = self.program.borrow();
                    let of_impl = p.head(id).is_some_and(|x| !x.params.is_empty());
                    of_impl || !declare::own_params(&p, member).is_empty()
                };
                if is_generic {
                    let found = self.implementor(id, member, None)?;
                    out.extend(found.map(|x| x.1));
                }
            }
        }
        Ok(out)
    }

    /// What the impl `by` has for `member`, and a type that it is for, where
    /// `args` say the interface's parameters and the function's own. What they
    /// do not say, or all of it without them, is held as its bounds. None when
    /// the impl is none of the program's own, or has no function for it there.
    fn implementor(
        &self,
        by: arena::ImplId,
        member: DeclId,
        args: Option<&[(Str, Ty)]>,
    ) -> Result<Option<(Ty, Instance)>> {
        let p = &mut *self.program.borrow_mut();
        if !self.is_own(p.impls[by].file) {
            return Ok(None);
        }
        let mut of = Vec::new();
        if let (Some(args), Some(interface)) = (args, p.decls[member].parent) {
            let params = p.type_decl(interface).map(|x| x.params.clone());
            for param in params.unwrap_or_default() {
                let name = self.param(p, param);
                let Some(x) = args.iter().find(|x| x.0 == name) else {
                    break;
                };
                of.push(self.back(p, x.1)?);
            }
        }
        let Some((around, runs)) = p.answer_by(by, member, &of) else {
            return Ok(None);
        };
        let Found::Fn(mut found) = self.found(p, member, runs)? else {
            return Ok(None);
        };
        let own = match args {
            Some(args) => self.own_args(p, member, found.func, args),
            None => {
                let own = declare::own_params(p, member);
                let Some(held) = p.at_bounds(Some(member), &own, &around) else {
                    return Ok(None);
                };
                let held = own.iter().zip(held);
                let held: Vec<_> = held
                    .map(|(x, ty)| (self.param(p, *x), self.ty(p, ty)))
                    .collect();
                self.own_args(p, member, found.func, &held)
            }
        };
        found.args.extend(own);
        let ty = around.first().map(|x| self.ty(p, x.1));
        Ok(ty.map(|ty| (self.tables.plain(ty), found)))
    }

    /// The type a check of the rules of `ty` reads.
    pub fn checked(&self, ty: Ty) -> Result<Ty> {
        let kind = self.tables.kind(ty);
        let Type::Named(id, args) = &*kind else {
            return gap("a rule of a type of the language");
        };
        let func = self.tables.func(self.option_from(*id)?);
        let args = self.tables.args_of(*id, args);
        match func.params.first() {
            Some(value) => Ok(self.tables.substitute(value.ty, &args)),
            None => gap("a rule of no value"),
        }
    }

    pub fn std_decl(&self, module: &str, name: &str) -> Result<DeclId> {
        let p = self.program.borrow();
        let decl = self.sources.find(module).and_then(|file| {
            let name = p.names.find(name)?;
            p.module_scope(file).names.get(&name)?.target.decl()
        });
        match decl {
            Some(decl) => Ok(decl),
            None => gap(format!("no {module}.{name} in std")),
        }
    }

    fn members(&self, interface: DeclId) -> Vec<DeclId> {
        let p = self.program.borrow();
        match p.type_decl(interface).map(|x| &x.shape) {
            Some(checked::Shape::Interface { members, .. }) => members.clone(),
            _ => Vec::new(),
        }
    }

    pub fn member_named(&self, interface: DeclId, name: &str) -> Option<DeclId> {
        let p = self.program.borrow();
        let name = p.names.find(name)?;
        p.members.get(&(interface, name)).copied()
    }
}

impl World<'_> {
    /// Whether `ty` is `interface`, or several that it is one of.
    fn is_held_as(&self, ty: Ty, interface: TypeId) -> bool {
        match &*self.tables.kind(ty) {
            Type::Dyn(of, _) => *of == interface,
            Type::Both(all) => all.iter().any(|&x| self.is_held_as(x, interface)),
            _ => false,
        }
    }
}

impl Checker for World<'_> {
    fn tables(&self) -> &Tables {
        &self.tables
    }

    fn is_stopped(&self) -> bool {
        self.sources.stop.as_ref().is_some_and(|x| x())
    }

    fn entry(&self) -> &str {
        &self.sources[self.entry].module
    }

    fn root(&self) -> &str {
        &self.root
    }

    fn declared(&self) -> Result<Declared> {
        let p = self.program.borrow();
        let once = |x: &(usize, &DeclId)| self.is_own(p.decls[*x.1].file);
        let onces = self.index.once_decls.iter().enumerate().filter(once);
        let onces = onces.map(|x| OnceId(x.0 as u32)).collect();
        let mut functions = Vec::new();
        for (n, &decl) in self.index.fn_decls.iter().enumerate() {
            if !self.is_own(p.decls[decl].file) {
                continue;
            }
            let func = FnId(n as u32);
            let of = self.tables.func(func);
            let holder = match of.home {
                Home::Impl(id) => self.tables.implementation(id).type_params.len(),
                Home::Interface(_) => 1,
                _ => 0,
            };
            if holder + of.type_params.len() == 0 {
                functions.push(Instance {
                    func,
                    args: Vec::new(),
                    via: None,
                });
            }
        }
        functions.extend(self.passed_down());
        Ok(Declared { onces, functions })
    }

    fn tests(&self) -> Result<Vec<TestHead>> {
        self.tests.iter().map(|x| x.head(self)).collect()
    }

    fn startups(&self) -> u32 {
        self.startups.len() as u32
    }

    fn body(&self, code: &Code) -> Result<Rc<Body>> {
        let decl = match code {
            Code::Function(id) | Code::Default(id, _) => Some(self.fn_decl(*id)),
            Code::FieldDefault(id, ..) | Code::Rule(id) => Some(self.type_decl(*id)),
            Code::Once(id) => Some(self.once_decl(*id)),
            Code::Test(_) | Code::Startup(_) => None,
        };
        let place = match code {
            Code::Test(n) => Some((self.entry, self.case(*n)?.at.line)),
            _ => decl.map(|x| {
                let of = &self.program.borrow().decls[x];
                (of.file, of.pos.line)
            }),
        };
        if place.is_some_and(|(file, line)| self.is_left_out(file, line)) {
            return gap("it has an error");
        }
        if let Some(decl) = decl {
            self.have_checked(decl);
        }
        reader::body(self, code).map(Rc::new)
    }

    fn sites(&self) -> u32 {
        self.sites.in_image as u32
    }

    fn site(&self, n: u32) -> Result<Site> {
        match self.sites.all.get(n as usize) {
            Some(of) => sites::read(self, of),
            None => gap("a check the program has none of"),
        }
    }

    fn reached(&self, method: FnId, args: &[(Str, Ty)], ty: Ty) -> Result<Reached> {
        let decl = self.tables.func(method);
        let Home::Interface(id) = decl.home else {
            return gap("a function of no interface");
        };
        let interface = self.tables.decl(id);
        let member = self.fn_decl(method);
        let find = |p: &Str| args.iter().find(|(n, _)| n == p).map(|x| x.1);
        let of: Vec<Ty> = interface.params.iter().map_while(find).collect();
        let std = interface.module.starts_with("std/");
        let known = if std { &*interface.name } else { "" };
        let kind = self.tables.kind(ty);
        let held = match known {
            "Debug" | "Display" | "Equatable" => Reached::Structural,
            // One held as some other interface may have no impl of it, so its
            // hash is what agrees with `==`.
            "Hashable" if !self.is_held_as(ty, id) => Reached::Structural,
            _ => Reached::Dispatched,
        };
        match (&*kind, known) {
            (Type::Dyn(..) | Type::Both(_), _) => return Ok(held),
            (Type::Seq(_), "Iter") => return Ok(Reached::Structural),
            _ => {}
        }
        match self.runs(member, &of, ty)? {
            Found::Fn(mut found) => {
                let p = self.program.borrow();
                found
                    .args
                    .extend(self.own_args(&p, member, found.func, args));
                return Ok(Reached::Fn(found));
            }
            Found::Held => return Ok(held),
            Found::ByParts if known != "Comparable" => return Ok(Reached::Structural),
            _ => {}
        }
        let default = |x: &checked::Member| x.has_default;
        let default = self.program.borrow().member(member).is_some_and(default);
        match known {
            // One the interface has for every type.
            "Comparable" if default => {
                let mut all = vec![("self".into(), ty)];
                all.extend(args.iter().filter(|(n, _)| &**n != "self").cloned());
                Ok(Reached::Fn(Instance {
                    func: method,
                    args: all,
                    via: None,
                }))
            }
            "Debug" | "Equatable" | "Hashable" | "Comparable" | "Display" => {
                Ok(Reached::Structural)
            }
            "ToJson" | "FromJson" | "ParseFields" if matches!(&*kind, Type::Record(_)) => {
                Ok(Reached::Structural)
            }
            "Struct" => Ok(Reached::Structural),
            _ => gap(format!("no impl of {} found", interface.name)),
        }
    }

    fn implementors(&self, method: FnId, args: &[(Str, Ty)]) -> Result<Vec<(Ty, Instance)>> {
        let member = self.fn_decl(method);
        let mut out = Vec::new();
        for &id in &self.index.impl_ids {
            let is_of = {
                let p = self.program.borrow();
                p.impls[id].interface.is_some() && p.impls[id].interface == p.decls[member].parent
            };
            if is_of {
                out.extend(self.implementor(id, member, Some(args))?);
            }
        }
        Ok(out)
    }

    fn implements(&self, id: ImplId, name: &str) -> Result<Option<FnId>> {
        let of = self.index.impl_ids[id.0 as usize];
        let interface = self.program.borrow().impls[of].interface;
        let Some(interface) = interface else {
            return Ok(None);
        };
        match self.member_named(interface, name) {
            Some(member) => self.function(member).map(Some),
            None => gap("an interface's function with no tree"),
        }
    }

    fn std_function(&self, module: &str, name: &str) -> Result<FnId> {
        self.function(self.std_decl(module, name)?)
    }

    fn std_type(&self, module: &str, name: &str) -> Result<TypeId> {
        self.type_id(self.std_decl(module, name)?)
    }

    fn option_from(&self, ty: TypeId) -> Result<FnId> {
        let p = self.program.borrow();
        let decl = self.index.type_decls[ty.0 as usize];
        let is = |x: ImplOrigin| matches!(x, ImplOrigin::OwnOptionFrom | ImplOrigin::OptionFrom);
        let mut all = p.impls.iter().map(|x| x.1);
        let found = all.find(|x| x.receiver == Some(decl) && is(x.origin));
        match found.and_then(|x| x.items.first()) {
            Some(&item) => self.function(item),
            None => gap("a type's rule nothing tests"),
        }
    }

    fn methods(&self, interface: TypeId) -> Result<Vec<FnId>> {
        let members = self.members(self.index.type_decls[interface.0 as usize]);
        members.into_iter().map(|x| self.function(x)).collect()
    }

    fn shown(&self, interface: &str, of: &[Ty], method: &str, ty: Ty) -> Result<Option<Instance>> {
        let decl = self.index.interfaces.get(interface);
        let Some(member) = decl.and_then(|&x| self.member_named(x, method)) else {
            return gap(format!("no interface {interface} in std"));
        };
        match self.runs(member, of, ty)? {
            Found::Fn(found) => Ok(Some(found)),
            Found::ByParts => Ok(None),
            _ if interface == "Debug" => Ok(None),
            _ => gap(format!("no impl of {interface} found")),
        }
    }
}
