//! Calls: to a function, to the host, through a value and through an impl.

use nomi_image::*;

use super::{Builder, Def, Instance, Val};
use crate::body::{self, *};
use crate::input::{gap, FnDecl, Home, Point, Result, Str, Ty, Type};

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
    fn direct(callee: SymbolId, tail: bool) -> Out {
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

    /// Calls a function of the host's by the name it has there.
    pub(super) fn host(&mut self, at: Point, name: &str, args: Vec<Temp>, ty: Ty) -> Val {
        let sym = self.pool.plain("host", name);
        self.emit_call(
            at,
            Out {
                crosses: true,
                ..Out::direct(sym, false)
            },
            args,
            ty,
        )
    }

    /// The name the host knows a declared function by.
    fn host_name(&self, decl: &FnDecl) -> String {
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
        match BARE.contains(&owner.as_str()) {
            true => format!("{owner}.{}", decl.name),
            false => format!("{module}.{owner}.{}", decl.name),
        }
    }

    pub(super) fn impl_func(
        &self,
        decl: &FnDecl,
        _args: &[(Str, Ty)],
    ) -> Option<[&'static str; 3]> {
        let _ = decl;
        None
    }

    /// The function `callee` names for this instance.
    fn target(&mut self, callee: &Callee) -> Result<Instance> {
        match callee {
            Callee::Fn(func, args) => {
                let args = args
                    .iter()
                    .map(|(name, ty)| (name.clone(), self.plain(*ty)))
                    .collect();
                Ok(Instance { func: *func, args })
            }
            Callee::Method {
                interface,
                args,
                method,
                ty,
                by,
            } => {
                let ty = self.plain(*ty);
                if by.is_some() && matches!(&*self.tables.kind(ty), Type::Dyn(..) | Type::Both(_)) {
                    return gap("a call dispatched on a value's own type");
                }
                let args: Vec<Ty> = args.iter().map(|&t| self.plain(t)).collect();
                let (func, args) = self.checker.reached(*interface, &args, method, ty)?;
                Ok(Instance { func, args })
            }
            Callee::Value(_) => gap("a function value where a function is wanted"),
        }
    }

    pub(super) fn call(&mut self, e: &Expr, c: &body::Call) -> Result<Val> {
        if let Callee::Value(func) = &c.callee {
            return self.indirect(e, c, &func.0);
        }
        let target = self.target(&c.callee)?;
        let decl = self.tables.func(target.func);
        if let Some(v) = self.output(e, c, &decl)? {
            return Ok(v);
        }
        if &*self.tables.file(decl.file).module == "std/iter" {
            return gap("a call to a function of `Iter`");
        }
        let types: Vec<Ty> = decl
            .params
            .iter()
            .map(|p| self.instance_type(p.ty, &target))
            .collect();
        let result = self.instance_type(decl.result, &target);
        // What an argument names could be changed by one after it when the
        // call is one of a type's.
        let settle = !matches!(decl.home, Home::Module | Home::Body);
        let args = self.arguments(c, &types, settle)?;
        if decl.host {
            let name = self.host_name(&decl);
            let sym = self.pool.plain("host", &name);
            let out = Out {
                crosses: true,
                ..Out::direct(sym, c.tail)
            };
            return Ok(self.emit_call(e.pos, out, args, result));
        }
        let sym = self.callee(target);
        Ok(self.emit_call(e.pos, Out::direct(sym, c.tail), args, result))
    }

    fn instance_type(&self, ty: Ty, of: &Instance) -> Ty {
        self.tables.plain(self.tables.substitute(ty, &of.args))
    }

    fn arguments(&mut self, c: &body::Call, types: &[Ty], settle: bool) -> Result<Vec<Temp>> {
        let mut out = vec![Temp::NONE; c.args.len()];
        for (n, &i) in c.order.iter().enumerate() {
            let (Some(Arg::Value(value)), Some(&ty)) = (c.args.get(i), types.get(i)) else {
                return gap("an argument with no parameter");
            };
            let mut v = self.want(value, ty)?;
            if settle && n + 1 != c.order.len() {
                v = self.settled(value.pos, v);
            }
            out[i] = v.t;
        }
        match out.contains(&Temp::NONE) {
            true => gap("a parameter's default value"),
            false => Ok(out),
        }
    }

    fn indirect(&mut self, e: &Expr, c: &body::Call, func: &Expr) -> Result<Val> {
        let mut f = self.lower(func)?;
        if let Some((_, inner)) = self.inner_type(f.ty) {
            f = self.inner(func.pos, f, inner);
        }
        let kind = self.tables.kind(f.ty);
        let Type::Func(params, result) = &*kind else {
            return gap("a call of a value that is no function");
        };
        let args = self.arguments(c, params, false)?;
        let out = Out {
            form: CalleeForm::Indirect,
            callee: None,
            func: f.t,
            key_at: -1,
            tail: c.tail,
            crosses: false,
        };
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

    /// The text the impl of a rendering interface makes of `v`.
    pub(super) fn shown_by(
        &mut self,
        at: Point,
        v: Val,
        interface: &str,
        method: &str,
    ) -> Result<Val> {
        let (func, args) = self.checker.shown(interface, method, v.ty)?;
        let decl = self.tables.func(func);
        let text = self.string();
        if decl.host {
            let name = self.host_name(&decl);
            return Ok(self.host(at, &name, vec![v.t], text));
        }
        let sym = self.callee(Instance { func, args });
        Ok(self.emit_call(at, Out::direct(sym, false), vec![v.t], text))
    }

    pub(super) fn func_ref(&mut self, e: &Expr, callee: &Callee) -> Result<Val> {
        let target = self.target(callee)?;
        let decl = self.tables.func(target.func);
        if decl.host || &*self.tables.file(decl.file).module == "std/iter" {
            return gap("a host function used as a value");
        }
        if decl.params.iter().any(|p| p.default) {
            return gap("a function with defaults used as a value");
        }
        let params = decl
            .params
            .iter()
            .map(|p| self.instance_type(p.ty, &target))
            .collect();
        let result = self.instance_type(decl.result, &target);
        let ty = self.tables.ty(Type::Func(params, result));
        let sym = self.callee(target);
        let dst = self.temp(ty, Def::Other);
        let pos = self.pos(e.pos);
        self.emit(Instr::Ref(Ref {
            pos,
            dst,
            kind: RefKind::Func,
            sym,
            keeps: true,
        }));
        Ok(Val {
            t: dst,
            ty,
            steady: true,
        })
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
        let target = self.target(callee)?;
        let decl = self.tables.func(target.func);
        let types: Vec<Ty> = decl
            .params
            .iter()
            .map(|p| self.instance_type(p.ty, &target))
            .collect();
        let [lt, rt] = types.as_slice() else {
            return gap("an operator's function that takes no two values");
        };
        let lhs = self.want(l, *lt)?;
        let lhs = self.settled(l.pos, lhs);
        let rhs = self.want(r, *rt)?;
        let result = self.instance_type(decl.result, &target);
        let out = match decl.host {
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
                self.compare(e.pos, op, ValShape::Unknown, v.t, Temp::NONE, true)
            }
        })
    }
}
