//! Calls, and the values that a type's or a variant's name makes.

use nomi_check::elaborate::{self as recorded, Fill};
use nomi_check::program::DeclKind;

use super::names::{name_of, Name};
use super::stmts::pipe_texts;
use super::*;

/// What a call is written with.
pub(super) struct Written<'a> {
    /// What names what is called. `in` has none.
    pub func: Option<&'a Node>,
    pub args: Vec<&'a Node>,
    pub pos: Point,
}

impl<'a> Reader<'_, 'a> {
    /// The call that is recorded at `at`, a `ty`. `piped` is the value a pipe
    /// passes it.
    pub(super) fn call(
        &mut self,
        at: &'a Node,
        written: Written<'a>,
        ty: Ty,
        mut piped: Option<Expr>,
    ) -> Result<ExprKind> {
        let Some(call) = self.p.elaboration.calls.get(&self.key(at)).cloned() else {
            return gap("a call the checker did not record");
        };
        if self.is_check(at.head.id) {
            return self.check(&written, piped);
        }
        // A function in a body is a value, which has its own defaults.
        let inside = |x: DeclId| self.functions.contains_key(&x);
        let own = call.decl.is_none_or(inside) && call.copies.is_none_or(inside);
        let mut args = Vec::new();
        // The arguments are worked out as they are written.
        let mut order = Vec::new();
        for (i, fill) in call.slots.iter().enumerate() {
            args.push(match *fill {
                Fill::Argument(n) => {
                    let Some(arg) = written.args.get(n) else {
                        return gap("a call's argument that is not written");
                    };
                    order.push((n + 1, i));
                    Arg::Value(self.expr(arg)?)
                }
                Fill::Piped => match piped.take() {
                    Some(value) => {
                        order.push((0, i));
                        Arg::Value(value)
                    }
                    None => return gap("a call with a piped value and no pipe"),
                },
                Fill::Default(Some(from)) if !own => Arg::Default(self.world.function(from)?),
                Fill::Default(_) => Arg::Own,
                Fill::Nothing => Arg::Nothing,
            });
        }
        order.sort_unstable();
        let order: Vec<usize> = order.into_iter().map(|x| x.1).collect();
        // Another name for one is called with them as the function is.
        let filled = args.iter().any(|x| matches!(x, Arg::Own));
        let copied = call.copies.filter(|_| own && filled);
        let callee = match (call.decl.or(copied), written.func) {
            (Some(decl), func) => match (self.p.decls[decl].kind, func) {
                (DeclKind::Variant, _) => {
                    let name: Str = self.decl_text(decl).into();
                    return self.made_variant(name, ty, values(args)?);
                }
                (DeclKind::Function | DeclKind::HostFunction | DeclKind::Member, func) => {
                    match (self.inner(decl, &call), func) {
                        (Some(kind), Some(func)) => {
                            let place = place(&func.head);
                            value(Expr {
                                span: place.span,
                                ..bare(place.pos, self.ty(func.head.id), kind)
                            })
                        }
                        _ => self.callee(decl, &call)?,
                    }
                }
                _ => return self.made(ty, values(args)?),
            },
            // `self(x)`
            (None, _) if call.through.is_some() => return self.made(ty, values(args)?),
            (None, Some(func)) => match call.copies {
                Some(of) if args.iter().any(|x| matches!(x, Arg::Default(_))) => {
                    return self.call_copy(func, of, &call, args);
                }
                _ => value(self.expr(func)?),
            },
            (None, None) => return gap("a call of nothing"),
        };
        let owner = match written.func.map(|x| &x.kind) {
            Some(NodeKind::FieldAccess(x)) => Some(&*x.object),
            _ => None,
        };
        let interface = owner
            .and_then(name_of)
            .and_then(|x| self.interface_named(x.pos));
        Ok(ExprKind::Call(Box::new(Call {
            callee,
            args,
            order,
            never: call.never_returns,
            by_name: written
                .args
                .iter()
                .any(|x| matches!(x.kind, NodeKind::NamedArg(_))),
            member: false,
            through: match interface {
                Some(true) => Through::Interface,
                Some(false) => Through::Type,
                None => Through::Name,
            },
            of_module: owner.is_some_and(|x| matches!(x.kind, NodeKind::Ident(_))),
        })))
    }

    /// `testing.check`, by whatever name.
    fn check(&mut self, written: &Written<'a>, piped: Option<Expr>) -> Result<ExprKind> {
        let pos = match written.func.map(|x| &x.kind) {
            Some(NodeKind::FieldAccess(x)) => place(&x.field.head).pos,
            _ => written.pos,
        };
        match (&written.args[..], piped) {
            (&[value], None) => self.assertion(Keyword::Check, pos, value, pipe_texts(value)),
            ([], Some(value)) => {
                let ExprKind::Piped(_, text, _) = &value.kind else {
                    return gap("a `check` of a stage with no text");
                };
                Ok(ExprKind::Assert(Box::new(Assertion {
                    keyword: Keyword::Check,
                    pos,
                    text: text.clone(),
                    value,
                    defined: None,
                    stages: Vec::new(),
                })))
            }
            _ => gap("a `check` of no one value"),
        }
    }

    /// A call of `func`, a value that is `of` by another name, where
    /// defaults of `of` fill some parameters: the function of the others,
    /// called with them.
    fn call_copy(
        &mut self,
        func: &'a Node,
        of: DeclId,
        call: &recorded::Call,
        mut args: Vec<Arg>,
    ) -> Result<ExprKind> {
        args.retain(|x| matches!(x, Arg::Value(_)));
        let Type::Func(types, result) = &*self.kind(self.ty(func.head.id)) else {
            return gap("a call of a name for no function");
        };
        let given = types.iter().take(args.len()).copied().collect();
        let ty = self.tables().ty(Type::Func(given, *result));
        let name = Name {
            pos: func.head.pos,
            text: "",
        };
        let id = self.world.function(of)?;
        let callee = self.callee(of, call)?;
        let kind = self.function_value(func, name, ty, (id, callee), &call.slots)?;
        Ok(ExprKind::Call(Box::new(Call {
            callee: value(bare(place(&func.head).pos, ty, kind)),
            order: (0..args.len()).collect(),
            args,
            never: call.never_returns,
            by_name: false,
            of_module: false,
            member: false,
            through: Through::Name,
        })))
    }

    fn made_variant(&mut self, name: Str, ty: Ty, mut values: Vec<Expr>) -> Result<ExprKind> {
        let Type::Named(decl, _) = &*self.kind(ty) else {
            return gap("a variant of no enum");
        };
        let payload = match &self.tables().decl(*decl).shape {
            Shape::Enum(all) => all
                .iter()
                .find(|x| x.name == name)
                .map(|x| x.payload.clone()),
            _ => None,
        };
        if values.len() == 1 {
            match payload {
                Some(Payload::Fields(all)) => {
                    let all: Vec<Str> = all.iter().map(|x| x.name.clone()).collect();
                    let make = |fields, left| Make::VariantFields(*decl, name, fields, left);
                    return self.of_record(values.remove(0), &all, make);
                }
                // A record is made the struct the variant is.
                Some(Payload::Embedded(of))
                    if matches!(&*self.kind(values[0].ty), Type::Record(_)) =>
                {
                    let pos = values[0].pos;
                    values = vec![bare(pos, of, self.made(of, values)?)];
                }
                _ => {}
            }
        }
        Ok(ExprKind::Make(Box::new(Make::Variant(*decl, name, values))))
    }

    /// The value of the declared type `ty` its name makes of `values`.
    pub(super) fn made(&mut self, ty: Ty, mut values: Vec<Expr>) -> Result<ExprKind> {
        let kind = self.tables().kind(ty);
        let wrapper = |values| Ok(ExprKind::Make(Box::new(Make::Wrapper(values))));
        let decl = match &*kind {
            Type::Named(decl, _) => decl,
            // `self(n)`, in an interface whose types are all `type`s.
            Type::Param(_) => return wrapper(values),
            _ => return gap("a value made by the name of no type"),
        };
        let shape = self.tables().decl(*decl).shape.clone();
        match &shape {
            Shape::Wrapper { .. } => wrapper(values),
            // It is a value of the base, which the name may be of itself:
            // `Id(4)` where a subtype of `Id` is wanted.
            Shape::Subtype(_) => match (values.len(), &*self.kind(ty)) {
                (1, Type::Named(base, _))
                    if matches!(self.tables().decl(*base).shape, Shape::Wrapper { .. })
                        && !matches!(&*self.kind(values[0].ty), Type::Named(x, _) if x == base) =>
                {
                    wrapper(values)
                }
                (1, _) => Ok(ExprKind::Group(Box::new(values.remove(0)))),
                (_, Type::Named(..)) => wrapper(values),
                _ => Ok(ExprKind::Tuple(values)),
            },
            Shape::Struct(all) if values.len() == 1 => {
                let all: Vec<Str> = all.iter().map(|x| x.name.clone()).collect();
                let make = |fields, left| Make::Struct(*decl, fields, left);
                self.of_record(values.remove(0), &all, make)
            }
            _ if values.len() == 1 => Ok(ExprKind::Group(Box::new(values.remove(0)))),
            _ => gap("a struct made by its name"),
        }
    }

    /// The value `make` makes of the fields of the record `value`, which has
    /// some of `all`: it is held, and read once for each.
    fn of_record(
        &mut self,
        value: Expr,
        all: &[Str],
        make: impl FnOnce(Vec<(Str, Expr)>, Vec<Str>) -> Make,
    ) -> Result<ExprKind> {
        let Type::Record(has) = &*self.kind(value.ty) else {
            return Ok(ExprKind::Group(Box::new(value)));
        };
        // One written there has its fields as written.
        let value = match value.kind {
            ExprKind::Piped(of, ..) if matches!(of.kind, ExprKind::Record(_)) => *of,
            kind => Expr { kind, ..value },
        };
        let value = match value.kind {
            ExprKind::Record(fields) => {
                let left = all.iter().filter(|x| fields.iter().all(|(n, _)| n != *x));
                let left = left.cloned().collect();
                return Ok(ExprKind::Make(Box::new(make(fields, left))));
            }
            kind => Expr { kind, ..value },
        };
        let pos = value.pos;
        let name = match pos.made {
            true => "%record~".into(),
            false => format!("%record{}.{}", pos.line, pos.col),
        };
        let id = self.local(&name, value.ty, pos);
        let read = |(name, ty): &(Str, Ty)| {
            let whole = Box::new(bare(pos, value.ty, ExprKind::Local(id)));
            let read = FieldRead::Record(name.clone());
            (name.clone(), bare(pos, *ty, ExprKind::Field(whole, read)))
        };
        let fields = has.iter().map(read).collect();
        let left = all.iter().filter(|x| has.iter().all(|(n, _)| n != *x));
        let made = Box::new(make(fields, left.cloned().collect()));
        Ok(ExprKind::Held(id, Box::new(value), made))
    }

    /// What a call of `callee` answers.
    pub(super) fn answers(&self, callee: &Callee) -> Option<Ty> {
        let t = self.tables();
        match callee {
            Callee::Fn(func, args) => Some(t.substitute(t.func(*func).result, args)),
            Callee::Method {
                method, args, ty, ..
            } => {
                let mut args = args.clone();
                args.push(("self".into(), *ty));
                Some(t.substitute(t.func(*method).result, &args))
            }
            Callee::Value(func) => match &*t.kind(func.0.ty) {
                Type::Func(_, result) => Some(*result),
                _ => None,
            },
        }
    }
}

pub(super) fn value(func: Expr) -> Callee {
    Callee::Value(Rc::new(ExprBox(func)))
}

fn values(args: Vec<Arg>) -> Result<Vec<Expr>> {
    let value = |x| match x {
        Arg::Value(x) => Ok(x),
        _ => gap("a value made with a default"),
    };
    args.into_iter().map(value).collect()
}
