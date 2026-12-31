//! Holds a value of a type parameter, of an interface, and a default body's
//! `self` to what its type says it implements.
//!
//! A generic body runs for every type a caller passes, and a value of an
//! interface may hold any type that implements it. So what a body asks of
//! either is what a bound or the interface itself says, and an interface's
//! function runs on a value of the interface only when nothing but its one
//! `self` parameter needs the type the value holds.

use nomi_syntax::ast::{self, Node, NodeId, NodeKind};
use nomi_syntax::shape::{cast, walk, Field};
use nomi_syntax::token::Pos;

use crate::arena::{DeclId, ParamId, TypeId};
use crate::declare::Part;
use crate::known::Item;
use crate::lack::Lack;
use crate::print::spelled;
use crate::program::{DeclKind, Meaning, Shape};
use crate::source::{starts_at, Extent};
use crate::types::TypeKind;
use crate::unguaranteed::{By, Subject, Unguaranteed, Unknowable, Whose};

use super::call::Callee;
use super::syntax::{argument, path_text, pattern_text};
use super::Checker;

/// A value that a use asks something of.
struct Asked {
    ty: TypeId,
    start: Pos,
    /// Its path, when it is a name or a field of one.
    path: Option<String>,
    /// Whether it is a name alone.
    is_name: bool,
}

/// A use of an interface.
#[derive(Clone, Copy)]
pub(super) struct Use {
    pub node: NodeId,
    /// Whether it shows the value that the node is.
    pub shows: bool,
}

/// What writes the bounds of a type parameter.
pub(super) struct Bounder {
    name: String,
    /// Its text up to the `where`.
    head: String,
    /// What the hint says to do with it.
    place: &'static str,
    /// Its other parameters that have bounds.
    others: Vec<ParamId>,
}

impl<'a> Checker<'_, 'a> {
    /// Whether `ty`, which is no type of its own, is said to implement
    /// `interface`. None when `ty` is one that this body can say nothing of.
    /// `bounds` is whether a type parameter with that bound is what asks: its
    /// function may call any function of the interface.
    pub(super) fn guaranteed(&self, ty: TypeId, interface: DeclId, bounds: bool) -> Option<bool> {
        let program = &self.declared.program;
        let own = program.members_of(ty);
        if let &TypeKind::Param(param) = program.types.kind(ty) {
            let mut params = self.body.env.params.iter();
            return params
                .any(|x| x.1 == param)
                .then(|| own.contains(&interface));
        }
        if own.is_empty() {
            return None;
        }
        let item = program.known.item(interface);
        let is_iter = |x: &DeclId| program.known.is(*x, Item::Iter);
        let every = match item {
            Some(Item::Debug) => true,
            Some(Item::Equatable | Item::Hashable) => !own.iter().any(is_iter),
            _ => false,
        };
        let held = own.contains(&interface);
        Some(every || held && !(bounds && program.unknowable(interface).is_some()))
    }

    /// The values that the use at `at` is about, in order: the operands or
    /// the arguments, or the value itself when the use is to show it.
    fn asked_at(&mut self, Use { node: at, shows }: Use) -> Vec<Asked> {
        let file = self.file();
        if shows {
            let ty = self.program().values.get(&(file, at)).copied();
            let found = self.syntax_of(at).zip(self.starts_of(at)).zip(ty);
            return found.map_or(Vec::new(), |(((_, shape), start), ty)| {
                let name = cast::<ast::Ident>(shape).map(|x| x.name.to_string());
                let field = cast::<ast::FieldAccess>(shape).and_then(|x| {
                    let of = path_text(&x.object)?;
                    Some(format!("{of}.{}", x.field.kind.name))
                });
                vec![Asked {
                    ty,
                    start,
                    is_name: name.is_some(),
                    path: name.or(field),
                }]
            });
        }
        let sources = self.declared.sources;
        let mut nodes = Vec::new();
        walk(sources[file].tree.view(), &mut |head, shape| {
            let binary = cast::<ast::Binary>(shape);
            let is = head.is_some_and(|x| x.id == at);
            if let Some(x) = binary.filter(|x| x.op.0 == "|>" && x.right.head.id == at) {
                nodes.push(&*x.left);
            }
            if let (Some(x), true) = (cast::<ast::Call>(shape), is) {
                nodes.extend(x.args.iter().map(argument));
            } else if let (Some(x), true) = (binary, is) {
                nodes.extend([&*x.left, &*x.right]);
            }
            true
        });
        let mut out = Vec::new();
        for node in nodes {
            if let Some(&ty) = self.program().values.get(&(file, node.head.id)) {
                out.push(Asked {
                    ty,
                    start: starts_at(node),
                    path: path_text(node),
                    is_name: matches!(node.kind, NodeKind::Ident(_)),
                });
            }
        }
        out
    }

    /// The value that a use asks `ty`'s interface of, among those it is
    /// about, and where it starts.
    fn subject(&mut self, asked: &[Asked], ty: TypeId) -> (Option<Pos>, Subject, bool, bool) {
        let types = &self.declared.program.types;
        let is = |x: &&Asked| x.ty == ty;
        let has = |x: &&Asked| {
            let mut found = false;
            types.walk(x.ty, &mut |kind| found |= kind == types.kind(ty));
            found
        };
        let whole = asked.iter().find(is);
        let Some(of) = whole.or_else(|| asked.iter().find(has)) else {
            return (None, Subject::Value, false, false);
        };
        let path = of.path.as_ref();
        let subject = path.map_or(Subject::Value, |x| Subject::Named(x.as_str().into()));
        (Some(of.start), subject, whole.is_none(), of.is_name)
    }

    /// What is said of `ty`, one that [`Checker::guaranteed`] says does not
    /// implement `interface`, which the use at `at` or a `derive` asks of it.
    pub(super) fn unguaranteed(
        &mut self,
        (ty, interface): (TypeId, DeclId),
        (at, pos): (Option<Use>, Pos),
        field: Option<Subject>,
        orders: bool,
    ) -> (Pos, Lack) {
        if let Some(blocked) = self.blocked(ty, interface) {
            return (pos, Lack::Unknowable(Box::new(blocked)));
        }
        let asked = at.map_or(Vec::new(), |x| self.asked_at(x));
        let (start, subject, holds, is_name) = match field {
            Some(field) => (None, field, true, false),
            None => self.subject(&asked, ty),
        };
        let name = match &subject {
            Subject::Named(x) if is_name && !holds => Some(x.clone()),
            _ => None,
        };
        let program = &self.declared.program;
        let asks = program.display_beside(interface, &program.members_of(ty));
        let (whose, help) = match program.types.kind(ty) {
            &TypeKind::Param(param) => match self.body.interface {
                Some((of, this)) if this == param => {
                    let asks = program.display_beside(interface, &[of]);
                    let help = self.default_with(&asks);
                    (Whose::Implementor(of), help)
                }
                _ => {
                    let owner = self.bounder(param);
                    let help = self.with_bound(&owner, param, &asks);
                    (Whose::Param(owner.name.into()), help)
                }
            },
            _ => {
                let order = orders || program.known.is(interface, Item::Comparable);
                let field = matches!(subject, Subject::Field { .. });
                let help = match (&subject, field) {
                    (Subject::Field { ty: of, .. }, true) => {
                        let of = program.text(*of);
                        let by_hand = format!("write an `impl {asks} for {of}` by hand");
                        match program.known.is(interface, Item::Comparable) {
                            true => by_hand,
                            false => format!(
                                "type the field with `{asks}` in place of `{}`, or {by_hand}",
                                program.display(ty)
                            ),
                        }
                    }
                    _ => self.with_param(ty, &asks, name.as_deref(), order),
                };
                (Whose::Interface, help)
            }
        };
        let lack = Unguaranteed {
            subject,
            holds,
            ty,
            interface,
            asks: asks.into(),
            whose,
            help: help.into(),
        };
        (start.unwrap_or(pos), Lack::Unguaranteed(Box::new(lack)))
    }

    /// Why `ty`, an interface's type, does not meet a bound of `interface`,
    /// which it has.
    fn blocked(&mut self, ty: TypeId, interface: DeclId) -> Option<Unknowable> {
        let program = &self.declared.program;
        if let TypeKind::Param(_) = program.types.kind(ty) {
            return None;
        }
        let mut members = program.interfaces_of(ty)?.into_iter();
        let bound = members.find(|x| program.as_interface(*x).is_some_and(|x| x.0 == interface))?;
        let (function, needs) = program.unknowable(interface)?;
        let help = match program.known.is(interface, Item::Comparable) {
            true => {
                "order values of one type: take their own type, or a type parameter bounded by \
                 Comparable, or order values of different types by a key of one type with \
                 `Iter.sort_by`"
                    .to_string()
            }
            false => format!(
                "take the values' own type, or a type parameter bounded by {}, so the implementor \
                 is known",
                program.text(program.decls[interface].name)
            ),
        };
        Some(Unknowable {
            ty,
            interface,
            function,
            needs,
            by: By::Bound(bound),
            help: help.into(),
        })
    }

    /// Reports a call of `member`, a function of `interface`, or the operator
    /// `op` that is one, for a value of the interface that cannot say what
    /// the function needs.
    pub(super) fn asks_implementor(
        &mut self,
        at: NodeId,
        (ty, interface, member): (TypeId, DeclId, DeclId),
        pos: Pos,
        op: Option<Box<str>>,
    ) -> bool {
        let program = &self.declared.program;
        let is_param = matches!(program.types.kind(ty), TypeKind::Param(_));
        if op.is_none() && !is_param && self.unnamed(at, interface, member) {
            return true;
        }
        let program = &self.declared.program;
        if is_param || !program.members_of(ty).contains(&interface) {
            return false;
        }
        let of = program.type_decl(interface).map(|x| &x.shape);
        let Some(&Shape::Interface { self_param, .. }) = of else {
            return false;
        };
        let Some(needs) = program.needs_implementor(member, self_param) else {
            return false;
        };
        let function = program.decls[member].name;
        let asked = self.asked_at(Use {
            node: at,
            shows: false,
        });
        let first = asked.iter().find(|x| x.ty == ty);
        let subject = match first.and_then(|x| x.path.as_deref()) {
            Some(path) => Subject::Named(path.into()),
            None => Subject::Value,
        };
        let name = first.filter(|x| x.is_name).and_then(|x| x.path.clone());
        let start = first.map_or(pos, |x| x.start);
        let program = &self.declared.program;
        let bound = program.display(ty);
        let held = match program.types.as_named(ty) {
            Some((decl, _)) => program.text(program.decls[decl].name).to_string(),
            None => bound.clone(),
        };
        let several = matches!(needs, crate::unguaranteed::Needs::Several(_));
        let signature = name.and_then(|x| self.signature_with(ty, &x, several));
        let shown = match signature {
            Some(signature) => format!("{signature} where T: {held}"),
            None => format!("where T: {bound}"),
        };
        let help = format!(
            "take a type parameter bounded by {held} instead, so the implementor is known: \
             `{shown}`"
        );
        let by = match op {
            Some(op) => By::Operator(subject, op),
            None => By::Call(subject),
        };
        let lack = Unknowable {
            ty,
            interface,
            function,
            needs,
            by,
            help: help.into(),
        };
        self.lack(start, Lack::Unknowable(Box::new(lack)));
        true
    }

    /// Reports a call of `member`, a function of `interface`, that names no
    /// implementor and takes no value of one.
    pub(super) fn unnamed(&mut self, at: NodeId, interface: DeclId, member: DeclId) -> bool {
        let program = &self.declared.program;
        let of = program.type_decl(interface).map(|x| &x.shape);
        let (Some(&Shape::Interface { self_param, .. }), Meaning::Member(of)) =
            (of, program.meaning(member))
        else {
            return false;
        };
        let is_self = |x: &TypeId| *program.types.kind(*x) == TypeKind::Param(self_param);
        if of.params.iter().any(is_self) {
            return false;
        }
        let function = program.decls[member].name;
        if let Some(site) = self.site(at) {
            let lack = Lack::Unnamed {
                interface,
                function,
            };
            self.lack(site.whole, lack);
        }
        true
    }

    /// Reports a call of a function of an impl for a generic type, by the name
    /// of the type, that does not say what the type is of, as `Wrap.symbol()`
    /// does for `impl Unit2 for Wrap<T>`. A signature that has the type takes
    /// that from there, and an impl for one instance is that instance's.
    pub(super) fn unnamed_instance(&mut self, callee: &Callee<'a>) {
        let program = &self.declared.program;
        // One named alone is the impl's own, called for the same type.
        let qualified = |x: &&Node| matches!(x.kind, NodeKind::FieldAccess(_));
        let (Some(decl), Some(func)) = (callee.decl, callee.func.filter(qualified)) else {
            return;
        };
        let of = program.decls[decl].holder.and_then(|id| {
            let of = &program.impls[id];
            let is_generic = !program.head(id)?.params.is_empty();
            Some((of.receiver?, of.interface?)).filter(|_| is_generic)
        });
        let (Some((owner, interface)), Meaning::Function(own)) = (of, program.meaning(decl)) else {
            return;
        };
        let mut named = false;
        program.types.walk(own.ty, &mut |kind| {
            named |= matches!(kind, TypeKind::Named(x, _) if *x == owner);
        });
        if named {
            return;
        }
        let lack = Lack::UnnamedInstance {
            owner,
            interface,
            function: program.decls[decl].name,
            takes: !callee.ty.params.is_empty(),
        };
        self.lack(Extent::from(func), lack);
    }

    // What to write instead.

    /// A default's signature with one more interface asked of `self`.
    fn default_with(&self, asks: &str) -> String {
        let program = &self.declared.program;
        let shown = self.body.member.map(|member| {
            let name = program.text(program.decls[member].name);
            let Meaning::Member(of) = program.meaning(member) else {
                return format!("fn {name}(...) where self: {asks}");
            };
            let params = of.params.iter().zip(&of.param_names);
            let params = params.map(|(ty, name)| match name {
                Some(name) => format!("{}: {}", program.text(*name), program.display(*ty)),
                None => program.display(*ty),
            });
            let params: Vec<String> = params.collect();
            let mut bounds: Vec<String> =
                of.self_bounds.iter().map(|x| program.display(*x)).collect();
            bounds.push(asks.into());
            format!(
                "fn {name}({}){} where self: {}",
                params.join(", "),
                self.returns(of.ret),
                bounds.join(" and ")
            )
        });
        format!(
            "require it for this default only, so an implementor without {asks} writes the \
             function itself: `{}`",
            shown.unwrap_or_default()
        )
    }

    fn returns(&self, ret: Option<TypeId>) -> String {
        let program = &self.declared.program;
        let ret = ret.filter(|x| !program.is_item(*x, Item::Unit));
        ret.map_or(String::new(), |x| format!(" -> {}", program.display(x)))
    }

    /// The type parameters that `decl` itself declares, by name.
    fn own_type_params(&self, decl: DeclId) -> &'a [ast::TypeParam] {
        match self.declared.part(decl) {
            Some(Part::Node(node)) => match &node.kind {
                NodeKind::FuncDef(x) => &x.type_params,
                _ => &[],
            },
            _ => &[],
        }
    }

    /// What bounds `param` in this body.
    pub(super) fn bounder(&self, param: ParamId) -> Bounder {
        let program = &self.declared.program;
        let bounded = |x: &ParamId| *x != param && !program.types.params[*x].bounds.is_empty();
        let mut others: Vec<ParamId> = self.body.env.params.iter().map(|x| x.1).collect();
        others.retain(bounded);
        let text = |x: ParamId| program.text(program.types.params[x].name);
        others.sort_by_key(|x| text(*x));
        let named = |x: &ast::TypeParam| *x.name == *text(param);
        if let Some(derive) = &self.body.derive {
            return Bounder {
                name: "the derive".into(),
                head: derive.clone(),
                place: "on the derive",
                others: Vec::new(),
            };
        }
        if let (Some((interface, this)), Some(member)) = (self.body.interface, self.body.member) {
            others.retain(|x| *x != this);
            let name = program.text(program.decls[member].name);
            let interface = program.text(program.decls[interface].name);
            let head = match program.meaning(member) {
                Meaning::Member(x) => {
                    let names = x.param_names.iter();
                    let names = names.map(|x| x.map_or("_", |x| program.text(x)).to_string());
                    let names: Vec<String> = names.collect();
                    self.signature_text(&format!("fn {name}"), &names, (&x.params, x.ret))
                }
                _ => String::new(),
            };
            return Bounder {
                name: format!("`{interface}.{name}`"),
                head,
                place: "in the signature",
                others,
            };
        }
        let Some(function) = self.body.function else {
            return Bounder {
                name: "this function".into(),
                head: String::new(),
                place: "",
                others: Vec::new(),
            };
        };
        let of = &program.decls[function];
        let holder = of.holder.map(|x| &program.impls[x]);
        let own = self.own_type_params(function);
        let inherent = holder.is_some_and(|x| x.interface.is_none());
        let name = program.text(of.name);
        if let (Some(block), false, false) = (holder, inherent, own.iter().any(named)) {
            let sources = self.declared.sources;
            let mut tree = sources[block.file].tree.iter();
            let node = tree.find(|x| x.head.id == block.node);
            if let Some(NodeKind::ImplBlock(x)) = node.map(|x| &x.kind) {
                let shown = |x: Option<&ast::TypeExpr>| x.map(spelled).unwrap_or_default();
                let (interface, receiver) = (x.interface.as_deref(), x.receiver.as_deref());
                let head = format!("impl {} for {}", shown(interface), shown(receiver));
                return Bounder {
                    name: format!("`{head}`"),
                    head,
                    place: "on the impl block",
                    others: Vec::new(),
                };
            }
        }
        others.retain(|x| inherent || own.iter().any(|y| *y.name == *text(*x)));
        let owner = holder.and_then(|x| x.receiver);
        let shown = match owner {
            Some(owner) => format!("`{}.{name}`", program.text(program.decls[owner].name)),
            None => format!("`{name}`"),
        };
        let mut head = format!("fn {name}");
        if !own.is_empty() {
            let own: Vec<&str> = own.iter().map(|x| &*x.name).collect();
            head.push_str(&format!("<{}>", own.join(", ")));
        }
        if let Meaning::Function(x) = program.meaning(function) {
            if let Some(ty) = program.types.as_func(x.ty) {
                head = self.signature_text(
                    &head,
                    &self.param_heads(function),
                    (&ty.params, Some(ty.ret)),
                );
            }
        }
        Bounder {
            name: shown,
            head,
            place: "in the signature",
            others,
        }
    }

    /// The parameters of `function` as it writes them, without their types.
    fn param_heads(&self, function: DeclId) -> Vec<String> {
        let params = self.written_params(function).unwrap_or_default().iter();
        let heads = params.map(|x| match &x.destructure {
            Some(pattern) => pattern_text(pattern),
            None => x.name.to_string(),
        });
        heads.collect()
    }

    fn signature_text(
        &self,
        head: &str,
        names: &[String],
        (params, ret): (&[TypeId], Option<TypeId>),
    ) -> String {
        let program = &self.declared.program;
        let params = params.iter().enumerate().map(|(i, ty)| {
            let name = names.get(i).map_or("_", String::as_str);
            format!("{name}: {}", program.display(*ty))
        });
        let params: Vec<String> = params.collect();
        format!("{head}({}){}", params.join(", "), self.returns(ret))
    }

    /// `T: A and B`, with `more` after them.
    fn bounds_text(&self, param: ParamId, more: Option<&str>) -> String {
        let program = &self.declared.program;
        let of = &program.types.params[param];
        let mut bounds: Vec<String> = Vec::new();
        for bound in &of.bounds {
            let bound = program.display(*bound);
            if !bounds.contains(&bound) {
                bounds.push(bound);
            }
        }
        bounds.extend(more.map(str::to_string));
        format!("{}: {}", program.text(of.name), bounds.join(" and "))
    }

    pub(super) fn with_bound(&self, of: &Bounder, param: ParamId, asks: &str) -> String {
        let name = self.declared.program.types.params[param].name;
        if of.head.is_empty() {
            let name = self.declared.program.text(name);
            return format!("require it: `where {name}: {asks}`");
        }
        let others = of.others.iter().map(|x| self.bounds_text(*x, None));
        let mut clauses: Vec<String> = others.collect();
        clauses.push(self.bounds_text(param, Some(asks)));
        let clauses = clauses.join(", ");
        format!("require it {}: `{} where {clauses}`", of.place, of.head)
    }

    /// A type parameter with both interfaces, in place of the interface `ty`.
    fn with_param(&self, ty: TypeId, asks: &str, name: Option<&str>, order: bool) -> String {
        let shown = self.declared.program.display(ty);
        let signature = name.and_then(|x| self.signature_with(ty, x, order));
        match signature {
            Some(signature) => format!(
                "take a type parameter bounded by both: `{signature} where T: {shown} and {asks}`"
            ),
            None => format!(
                "take a type parameter bounded by both instead of `{shown}`: `where T: {shown} \
                 and {asks}`"
            ),
        }
    }

    /// The signature of this body's function with a type parameter `T` for
    /// the type of its parameter `name`, which is `ty`, an interface without
    /// arguments. `all` is whether every parameter of the type becomes one.
    fn signature_with(&self, ty: TypeId, name: &str, all: bool) -> Option<String> {
        let program = &self.declared.program;
        if self.body.interface.is_some() {
            return None;
        }
        let function = self.body.function?;
        if program.decls[function].kind != DeclKind::Function {
            return None;
        }
        let written = self.written_params(function)?;
        let at = written.iter().rposition(|x| &*x.name == name)?;
        let Meaning::Function(of) = program.meaning(function) else {
            return None;
        };
        let of = program.types.as_func(of.ty)?;
        let has_args = program.types.as_named(ty).is_some_and(|x| !x.1.is_empty());
        if *of.params.get(at)? != ty || has_args {
            return None;
        }
        let mut own: Vec<&str> = Vec::new();
        for param in self.own_type_params(function) {
            if &*param.name == "T" {
                return None;
            }
            own.push(&param.name);
        }
        own.push("T");
        let heads = self.param_heads(function);
        let params = heads.iter().zip(&of.params).enumerate();
        let params = params.map(|(i, (head, have))| match i == at || all && *have == ty {
            true => format!("{head}: T"),
            false => format!("{head}: {}", program.display(*have)),
        });
        let params: Vec<String> = params.collect();
        Some(format!(
            "fn {}<{}>({}){}",
            program.text(program.decls[function].name),
            own.join(", "),
            params.join(", "),
            self.returns(Some(of.ret))
        ))
    }
}
