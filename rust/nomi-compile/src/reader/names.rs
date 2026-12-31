//! What a name means, and a function, a variant or a type named as a value.

use nomi_build::input::Home;
use nomi_check::elaborate::{self as recorded, Fill};
use nomi_check::known::Item;
use nomi_check::program::{DeclKind, Means, Shape as Declared};

use super::*;

/// A name as it is written.
#[derive(Clone, Copy)]
pub(super) struct Name<'a> {
    pub pos: Pos,
    pub text: &'a str,
}

/// The name that says what `node`, a name or a path to one, is.
pub(super) fn name_of(node: &Node) -> Option<Name<'_>> {
    let pos = node.head.pos;
    Some(match &node.kind {
        NodeKind::Ident(x) => Name { pos, text: &x.name },
        NodeKind::TypeIdent(x) => Name { pos, text: &x.name },
        NodeKind::FieldAccess(x) => Name {
            pos: x.field.head.pos,
            text: &x.field.kind.name,
        },
        _ => return None,
    })
}

/// A name as the text has it, with what qualifies it.
fn spelled(node: &Node) -> String {
    match &node.kind {
        NodeKind::FieldAccess(x) => format!("{}.{}", spelled(&x.object), x.field.kind.name),
        _ => name_of(node).map_or("", |x| x.text).into(),
    }
}

/// `testing.check` of `value`, which a report shows as `text`.
pub(super) fn checked(pos: Point, text: Str, value: Expr) -> ExprKind {
    ExprKind::Assert(Box::new(Assertion {
        keyword: Keyword::Check,
        pos,
        text,
        value,
        defined: None,
        stages: Vec::new(),
    }))
}

impl<'a> Reader<'_, 'a> {
    pub(super) fn key(&self, node: &Node) -> (arena::FileId, NodeId) {
        (self.file, node.head.id)
    }

    /// What the name at `pos` stands for.
    pub(super) fn means(&self, pos: Pos) -> Option<Means> {
        self.p.uses.get(&(self.file, pos)).map(|x| x.means)
    }

    pub(super) fn decl_at(&self, pos: Pos) -> Option<DeclId> {
        match self.means(pos)? {
            Means::Decl(decl) => Some(decl),
            _ => None,
        }
    }

    pub(super) fn decl_text(&self, decl: DeclId) -> &str {
        self.p.text(self.p.decls[decl].name)
    }

    /// Whether the call at `node` is of `testing.check`, by any name.
    pub(super) fn is_check(&self, node: NodeId) -> bool {
        let call = self.p.elaboration.calls.get(&(self.file, node));
        let decl = call.and_then(|x| x.decl);
        decl.is_some_and(|x| self.declares_check(x))
    }

    fn declares_check(&self, decl: DeclId) -> bool {
        let of = &self.p.decls[decl];
        let module = &*self.p.files[of.file].module;
        module == "std/testing" && of.holder.is_none() && self.decl_text(decl) == "check"
    }

    // --- locals ------------------------------------------------------------

    pub(super) fn local(&mut self, name: &str, ty: Ty, pos: Point) -> LocalId {
        let id = LocalId(self.locals.len() as u32);
        self.locals.push(Local {
            name: name.into(),
            ty,
            pos,
        });
        id
    }

    /// Binds the name that is written at `pos`.
    pub(super) fn bind(&mut self, pos: Pos, name: &str) -> LocalId {
        let theirs = self.world.local_at(self.file, pos);
        let had = self.shared.as_ref().and_then(|x| x.get(name)).copied();
        let id = had.unwrap_or_else(|| {
            let ty = theirs.and_then(|x| self.p.locals[x].ty);
            let ty = ty.map_or_else(|| self.tables().ty(Type::Open), |x| self.typed(x));
            self.local(name, ty, point(pos).unwrap_or(Point::MADE))
        });
        if let Some(theirs) = theirs {
            self.names.insert(theirs, id);
        }
        if let Some(shared) = &mut self.shared {
            shared.insert(name.to_string(), id);
        }
        id
    }

    /// The local that the name at `pos` reads.
    pub(super) fn local_read(&self, pos: Pos) -> Option<LocalId> {
        match self.means(pos)? {
            Means::Local(id) => self.names.get(&id).copied(),
            _ => None,
        }
    }

    // --- names as values ----------------------------------------------------

    /// The value `name` is, where `whole` is written and is a `ty`.
    pub(super) fn name(&mut self, whole: &'a Node, name: Name<'a>, ty: Ty) -> Result<ExprKind> {
        let decl = match self.means(name.pos) {
            Some(Means::Decl(decl)) => decl,
            Some(Means::Local(id)) => match self.names.get(&id) {
                Some(&id) => {
                    self.read.insert(id);
                    return Ok(ExprKind::Local(id));
                }
                None => return gap("a name bound outside the function"),
            },
            Some(Means::Old) => return Ok(ExprKind::Old),
            Some(Means::Param(_)) | None => {
                return match self.witness(ty) {
                    Some(of) => Ok(ExprKind::Witness(of)),
                    None => gap("a name the checker did not record"),
                };
            }
            Some(_) => return gap("a name of no value"),
        };
        match self.p.decls[decl].kind {
            DeclKind::Once => Ok(ExprKind::Once(self.world.once_id(decl)?)),
            DeclKind::Function | DeclKind::HostFunction | DeclKind::Member => {
                let key = self.key(whole);
                match self.p.elaboration.references.get(&key).cloned() {
                    Some(call) => self.reference(whole, name, ty, &call),
                    None => gap("a function's name the checker did not record"),
                }
            }
            DeclKind::Variant => {
                let variant: Str = self.decl_text(decl).into();
                let result = match &*self.tables().kind(ty) {
                    Type::Func(_, result) => self.kind(*result),
                    _ => return self.variant(&variant, ty),
                };
                match &*result {
                    Type::Named(decl, _) => self.forward(whole, name, ty, |_, values| {
                        let made = Make::Variant(*decl, variant, values);
                        Ok(ExprKind::Make(Box::new(made)))
                    }),
                    _ => gap("a variant used as a function to no enum"),
                }
            }
            _ => match (&*self.kind(ty), self.witness(ty)) {
                (Type::Unit, _) => Ok(ExprKind::Unit),
                // `True` and `False` are types too.
                (Type::Bool, _) => self.variant(self.decl_text(decl), ty),
                (Type::Func(_, result), _) => {
                    let result = *result;
                    self.forward(whole, name, ty, |r, values| r.made(result, values))
                }
                (_, Some(of)) => Ok(ExprKind::Witness(of)),
                (Type::Named(decl, _), _) => Ok(ExprKind::Marker(*decl)),
                _ => gap("a type's name as a value"),
            },
        }
    }

    /// The function that `call` says is named, as a value.
    fn reference(
        &mut self,
        whole: &'a Node,
        name: Name<'a>,
        ty: Ty,
        call: &recorded::Call,
    ) -> Result<ExprKind> {
        let Some(decl) = call.decl else {
            return gap("a function's name the checker did not record");
        };
        if let Some(kind) = self.inner(decl, call) {
            return Ok(kind);
        }
        if self.declares_check(decl) {
            let pos = point(name.pos).unwrap_or(Point::MADE);
            return self.forward(whole, name, ty, |_, values| {
                let mut values = values.into_iter();
                let (Some(value), None) = (values.next(), values.next()) else {
                    return gap("a `check` of no one value");
                };
                Ok(checked(pos, "value".into(), value))
            });
        }
        let func = self.world.function(decl)?;
        let callee = self.callee(decl, call)?;
        self.function_value(whole, name, ty, (func, callee), &call.slots)
    }

    /// The function `decl` of the body itself, for the types of `call`.
    pub(super) fn inner(&mut self, decl: DeclId, call: &recorded::Call) -> Option<ExprKind> {
        let id = *self.functions.get(&decl)?;
        self.read.insert(id);
        let args = self.instance(decl, call);
        Some(match args.is_empty() {
            true => ExprKind::Local(id),
            false => ExprKind::Instance(id, args),
        })
    }

    /// The types that the type parameters of `decl` stand for in `call`.
    fn instance(&self, decl: DeclId, call: &recorded::Call) -> Vec<(Str, Ty)> {
        let params = self.world.instance_params(&self.p, decl).into_iter();
        let args = params.map(|x| {
            let name = self.world.param(&self.p, x);
            let ty = call.instance.iter().find(|y| y.0 == x);
            let ty = ty.map(|y| self.typed(y.1));
            // One a function calls its own fellow with is the same there.
            let ty = ty.unwrap_or_else(|| self.tables().ty(Type::Param(name.clone())));
            (name, ty)
        });
        args.collect()
    }

    /// What `call` reaches, whose function is `decl`.
    pub(super) fn callee(&self, decl: DeclId, call: &recorded::Call) -> Result<Callee> {
        let own = || {
            let func = self.world.function(decl)?;
            Ok(Callee::Fn(func, self.instance(decl, call)))
        };
        let Some(through) = &call.through else {
            return own();
        };
        let read = self.p.known.item(through.interface) == Some(Item::FromJson);
        let rules = |x| !self.tables().rules(self.typed(x)).is_empty();
        let member = match self.p.decls[decl].kind {
            DeclKind::Member => Some(decl),
            // A subtype is read by the interface's function, which holds
            // what it reads to the rule.
            _ if read && rules(through.receiver) => self
                .world
                .member_named(through.interface, self.decl_text(decl)),
            _ => None,
        };
        let Some(member) = member else {
            return own();
        };
        let mut args = self.through_args(through);
        for (name, ty) in self.instance(member, call) {
            if &*name != "self" && args.iter().all(|x| x.0 != name) {
                args.push((name, ty));
            }
        }
        self.method(member, args, through)
    }

    /// The arguments of the interface of `through`, by its parameters' names.
    fn through_args(&self, through: &recorded::Through) -> Vec<(Str, Ty)> {
        let params = self.p.type_decl(through.interface);
        let params = params.map_or(&[][..], |x| &x.params).iter();
        let args = through.args.iter().map(|&x| self.typed(x));
        let params = params.map(|&x| self.world.param(&self.p, x));
        params.zip(args).collect()
    }

    /// The interface's function `member`, for the type that `through` says.
    fn method(
        &self,
        member: DeclId,
        args: Vec<(Str, Ty)>,
        through: &recorded::Through,
    ) -> Result<Callee> {
        let method = self.world.function(member)?;
        let t = self.tables();
        let decl = t.func(method);
        let me = |ty| matches!(&*t.kind(ty), Type::Param(name) if &**name == "self");
        Ok(Callee::Method {
            method,
            args,
            ty: self.typed(through.receiver),
            by: decl.params.iter().position(|x| me(x.ty)),
        })
    }

    /// The function `name` of the interface that `through` uses.
    pub(super) fn answer(&self, through: &recorded::Through, name: &str) -> Result<Callee> {
        match self.world.member_named(through.interface, name) {
            Some(member) => self.method(member, self.through_args(through), through),
            None => gap(format!("an interface with no {name}")),
        }
    }

    /// The function the name at `name` makes of the values it takes: `make`
    /// is what calls it with them.
    pub(super) fn forward(
        &mut self,
        whole: &'a Node,
        name: Name<'a>,
        ty: Ty,
        make: impl FnOnce(&mut Self, Vec<Expr>) -> Result<ExprKind>,
    ) -> Result<ExprKind> {
        let Type::Func(types, result) = &*self.tables().kind(ty) else {
            return gap("a function value of no function type");
        };
        let pos = point(name.pos).unwrap_or(Point::MADE);
        let (mut params, mut args) = (Vec::new(), Vec::new());
        for (i, &ty) in types.iter().enumerate() {
            let id = self.local(&format!("arg{i}"), ty, Point::MADE);
            params.push(id);
            args.push(bare(pos, ty, ExprKind::Local(id)));
        }
        let kind = make(self, args)?;
        let short = match &whole.kind {
            NodeKind::FieldAccess(x) => {
                matches!(x.object.kind, NodeKind::Ident(_) | NodeKind::TypeIdent(_))
            }
            _ => true,
        };
        Ok(ExprKind::Forward(Rc::new(Forward {
            name: spelled(whole).into(),
            bare: short,
            params,
            result: *result,
            value: bare(pos, *result, kind),
        })))
    }

    /// The function `func` as a value of the type `ty`, which `callee` calls.
    /// Defaults fill some of `slots`.
    pub(super) fn function_value(
        &mut self,
        whole: &'a Node,
        name: Name<'a>,
        ty: Ty,
        (func, callee): (FnId, Callee),
        slots: &[Fill],
    ) -> Result<ExprKind> {
        let decl = self.tables().func(func);
        let filled = slots.iter().any(|x| matches!(x, Fill::Default(_)));
        if !filled && !decl.host && matches!(decl.home, Home::Module | Home::Body) {
            return Ok(ExprKind::Func(callee));
        }
        self.forward(whole, name, ty, |r, given| {
            let mut given = given.into_iter();
            let mut args = Vec::new();
            for slot in slots {
                args.push(match slot {
                    Fill::Default(Some(from)) => Arg::Default(r.world.function(*from)?),
                    _ => match given.next() {
                        Some(value) => Arg::Value(value),
                        None => return gap("a function value with too few values"),
                    },
                });
            }
            let written = |i: &usize| matches!(args[*i], Arg::Value(_));
            let order = (0..args.len()).filter(written).collect();
            Ok(ExprKind::Call(Box::new(Call {
                callee,
                args,
                order,
                never: false,
                by_name: false,
                of_module: false,
                member: false,
                through: Through::Name,
            })))
        })
    }

    /// The type a `ty` is the name of, where it is a `Type<T>`.
    fn witness(&self, ty: Ty) -> Option<Ty> {
        match &*self.kind(ty) {
            Type::Named(decl, of) if &*self.tables().decl(*decl).module == "std/type" => {
                of.first().copied()
            }
            _ => None,
        }
    }

    pub(super) fn variant(&self, name: &str, ty: Ty) -> Result<ExprKind> {
        match &*self.kind(ty) {
            Type::Bool => Ok(ExprKind::Bool(name == "True")),
            Type::Named(decl, _) => Ok(ExprKind::Make(Box::new(Make::Bare(*decl, name.into())))),
            _ => gap("a variant of no enum"),
        }
    }

    /// Whether the name at `pos` is an interface's. None when it is no
    /// type's.
    pub(super) fn interface_named(&self, pos: Pos) -> Option<bool> {
        let of = self.p.type_decl(self.decl_at(pos)?)?;
        Some(matches!(of.shape, Declared::Interface { .. }))
    }
}
