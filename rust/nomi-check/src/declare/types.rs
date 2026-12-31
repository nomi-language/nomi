//! What each type declaration holds.

use nomi_syntax::ast::{
    EnumPattern, EnumVariant, NodeKind, SelfExpr, StructField, Syntax, TypeExpr,
    TypeKind as Written, VariantKind,
};

use nomi_syntax::parser::MAX_DEPTH;
use nomi_syntax::shape::{cast, walk};

use crate::arena::{DeclId, ParamId, TypeId};
use crate::diagnostic::Diagnostic;
use crate::diagnostic::Problem;
use crate::known::Item;
use crate::program::{DeclKind, Field, Meaning, Member, Shape, TypeDecl, Untyped, Variant};
use crate::rules::decls::Misdeclared;
use crate::types::{FuncType, TypeKind};

use super::annotation::{Bare, Env};
use super::{Declaring, Demand, Part};

/// Whether `ty` writes several values, `(Int, Int)` after a name.
fn is_parts(ty: &TypeExpr) -> bool {
    matches!(&ty.kind, Written::FuncType(x) if x.ret.is_none() && x.params.len() > 1)
}

impl<'a> Declaring<'a> {
    fn set_shape(&mut self, decl: DeclId, shape: Shape) {
        let params = self.own_params(decl).to_vec();
        let meaning = Meaning::Type(TypeDecl { params, shape });
        self.program.set_meaning(decl, meaning);
    }

    /// Works out an alias's target, or what a `type` or a subtype is over.
    /// Any other type is left for [`Declaring::type_body`].
    pub(super) fn demand(&mut self, decl: DeclId) {
        let kind = self.program.decls[decl].kind;
        if !matches!(kind, DeclKind::Alias | DeclKind::Distinct) {
            return;
        }
        if self.depth > MAX_DEPTH && self.asked.insert(Demand::Over(decl)) {
            self.cyclic.insert(decl);
            let of = &self.program.decls[decl];
            let (file, pos, name) = (of.file, of.pos, of.name);
            self.report(file, pos, 0, Problem::LongChain { name });
            return;
        }
        if !self.start(Demand::Over(decl)) {
            if kind == DeclKind::Alias {
                self.alias_cycle(&self.cycle(Demand::Over(decl)));
            }
            return;
        }
        let env = self.env(decl);
        let shape = match self.node(decl).map(|x| &x.kind) {
            Some(NodeKind::TypeAlias(x)) => {
                let target = match &x.target_type_expr {
                    Some(target) => self.resolve(&env, target, Bare::Filled),
                    None if !self.all_name_types(&env, &x.bounds, Bare::Filled) => None,
                    None => {
                        let joined = self.join(&env, &x.bounds, Bare::Filled, true);
                        if joined.is_none() {
                            self.unjoined.insert(decl);
                        }
                        joined
                    }
                };
                target.map(|target| Shape::Alias { target })
            }
            Some(NodeKind::TypeDef(x)) => {
                let inner = x.inner_type_expr.as_deref();
                let first = inner.map(|x| self.resolve(&env, x, Bare::Filled));
                let rule = x.rule.as_ref().map(|x| x.head.id);
                match first {
                    Some(None) => None,
                    None if x.subtype => None,
                    Some(Some(first)) if x.subtype => {
                        let more = x.more_parents.iter();
                        let more = more.filter_map(|x| self.resolve(&env, x, Bare::Filled));
                        let parents = std::iter::once(first).chain(more).collect();
                        Some(Shape::Subtype { parents, rule })
                    }
                    first => Some(Shape::Distinct {
                        inner: first.flatten(),
                        written_as_parts: inner.is_some_and(is_parts),
                        rule,
                    }),
                }
            }
            _ => None,
        };
        if let Some(shape) = shape {
            self.set_shape(decl, shape);
        }
        self.working.pop();
    }

    /// Reports each alias on a cycle, from its own place on it.
    fn alias_cycle(&mut self, cycle: &[Demand]) {
        let decls = cycle.iter().filter_map(|x| match x {
            Demand::Over(decl) => Some(*decl),
            Demand::Default(..) => None,
        });
        let decls: Vec<DeclId> = decls.collect();
        for (at, &decl) in decls.iter().enumerate() {
            if !self.cyclic.insert(decl) {
                continue;
            }
            let round = decls[at..].iter().chain(&decls[..=at]);
            let path = round.map(|&x| self.program.decls[x].name).collect();
            let (file, pos) = (self.program.decls[decl].file, self.program.decls[decl].pos);
            self.report(file, pos, 0, Problem::AliasCycle { path });
        }
    }

    /// Reports each `type` over itself, of `types` as they are built: a file's
    /// after those of the files it imports. The one that closes a cycle
    /// has the error, and is then over nothing.
    pub(super) fn break_cycles(&mut self, types: &[DeclId]) {
        for (at, &decl) in types.iter().enumerate() {
            if self.program.decls[decl].kind != DeclKind::Distinct {
                continue;
            }
            let mut path = vec![decl];
            let mut seen = types[at + 1..].to_vec();
            if !self.reaches_itself(decl, decl, &mut path, &mut seen) {
                continue;
            }
            let shape = self.program.type_decl(decl).map(|x| &x.shape);
            let subtype = matches!(shape, Some(Shape::Subtype { .. }));
            path.push(decl);
            let path = path.iter().map(|&x| self.program.decls[x].name).collect();
            let (file, pos) = (self.program.decls[decl].file, self.program.decls[decl].pos);
            self.report(file, pos, 0, Problem::TypeCycle { path, subtype });
            self.set_shape(decl, Shape::Unknown);
        }
    }

    /// Whether what `at` is over leads to `decl`, by a path through none of
    /// `seen`.
    fn reaches_itself(
        &self,
        at: DeclId,
        decl: DeclId,
        path: &mut Vec<DeclId>,
        seen: &mut Vec<DeclId>,
    ) -> bool {
        let over = match self.program.type_decl(at).map(|x| &x.shape) {
            Some(Shape::Alias { target }) => vec![*target],
            Some(Shape::Distinct { inner, .. }) => inner.iter().copied().collect(),
            Some(Shape::Subtype { parents, .. }) => parents.clone(),
            _ => return false,
        };
        let mut next = Vec::new();
        for ty in over {
            self.program.types.walk(ty, &mut |kind| {
                if let TypeKind::Named(decl, _) = kind {
                    next.push(*decl);
                }
            });
        }
        if next.contains(&decl) {
            return true;
        }
        for step in next {
            if seen.contains(&step) {
                continue;
            }
            seen.push(step);
            path.push(step);
            if self.reaches_itself(step, decl, path, seen) {
                return true;
            }
            path.pop();
        }
        false
    }

    /// The shape of a struct, an enum, a host type or an interface.
    pub(super) fn type_body(&mut self, decl: DeclId) {
        let env = self.env(decl);
        let shape = match self.node(decl).map(|x| &x.kind) {
            Some(NodeKind::StructDef(x)) => Shape::Struct {
                fields: self.fields(&env, decl, &x.fields),
                rule: x.rule.as_ref().map(|x| x.head.id),
            },
            Some(NodeKind::ExternType(_)) => Shape::Host,
            Some(NodeKind::EnumDef(x)) => {
                let variants = self.members_of(decl, x.variants.iter().map(|v| &*v.kind.name));
                for &variant in &variants {
                    if let Some(Part::Variant(written)) = self.part(variant) {
                        self.variant(&env, decl, variant, written);
                    }
                }
                Shape::Enum { variants }
            }
            Some(NodeKind::InterfaceDef(x)) => {
                let members = self.members_of(decl, x.methods.iter().map(|m| &*m.kind.name));
                let of = &self.program.decls[decl];
                let (file, pos) = (of.file, of.pos);
                let self_param = self.make_param(file, "self", pos);
                let mut env = env;
                self.add_params(&mut env, &[self_param]);
                for &member in &members {
                    self.member(&env, member);
                }
                Shape::Interface {
                    self_param,
                    members,
                }
            }
            _ => return,
        };
        self.set_shape(decl, shape);
    }

    /// The members `ty` declares under `names`, each once.
    fn members_of<'n>(&self, ty: DeclId, names: impl Iterator<Item = &'n str>) -> Vec<DeclId> {
        let mut out = Vec::new();
        for name in names {
            let name = self.program.names.find(name);
            let member = name.and_then(|name| self.program.members.get(&(ty, name)));
            if let Some(&member) = member.filter(|x| !out.contains(*x)) {
                out.push(member);
            }
        }
        out
    }

    fn fields(&mut self, env: &Env, decl: DeclId, written: &[Syntax<StructField>]) -> Vec<Field> {
        let mut out = Vec::new();
        for (slot, field) in written.iter().enumerate() {
            let ty = match (&field.kind.type_annotation, &field.kind.default) {
                (Some(ty), _) => self.resolve(env, ty, Bare::Filled),
                (None, Some(_)) => {
                    self.program.untyped.push(Untyped { decl, slot });
                    None
                }
                (None, None) => continue,
            };
            let ty = ty.unwrap_or_else(|| self.unknown());
            out.push(Field {
                name: self.program.names.intern(&field.kind.name),
                pos: field.head.pos,
                ty,
                has_default: field.kind.default.is_some(),
            });
        }
        out
    }

    fn variant(&mut self, env: &Env, owner: DeclId, decl: DeclId, written: &Syntax<EnumVariant>) {
        let x = &written.kind;
        let params = self.own_params(owner).to_vec();
        let args = self.program.types.params_of(&params);
        let whole = self.program.types.named(owner, &args);
        let mut variant = Variant {
            kind: x.kind,
            data: None,
            written_as_parts: false,
            fields: Vec::new(),
            embedded: None,
            ty: whole,
        };
        let mut takes = None;
        match x.kind {
            VariantKind::Bare => {}
            VariantKind::Positional => match x.data_type_expr.as_deref() {
                Some(data) => {
                    variant.written_as_parts = is_parts(data);
                    variant.data = self.resolve(env, data, Bare::Filled);
                    takes = variant.data;
                }
                None => variant.kind = VariantKind::Bare,
            },
            VariantKind::Struct => {
                variant.fields = self.fields(env, decl, &x.fields);
                let fields = variant.fields.iter().map(|x| (x.name, x.ty));
                let record = TypeKind::Record(fields.collect());
                if !variant.fields.is_empty() {
                    takes = Some(self.program.types.intern(record));
                }
            }
            VariantKind::Embedded => {
                let embedded = x.embedded_type_expr.as_deref();
                let embedded = embedded.and_then(|x| self.resolve(env, x, Bare::Filled));
                if let Some(embedded) = embedded {
                    takes = self.embed(env, owner, written, embedded, &mut variant);
                }
            }
        }
        if let Some(takes) = takes {
            variant.ty = self.program.types.func(&[takes], whole);
        }
        self.program.set_meaning(decl, Meaning::Variant(variant));
    }

    /// What the constructor of `embeds Type` takes: what the type is over, or
    /// the type itself, or nothing when it has one value.
    fn embed(
        &mut self,
        env: &Env,
        owner: DeclId,
        written: &Syntax<EnumVariant>,
        embedded: TypeId,
        variant: &mut Variant,
    ) -> Option<TypeId> {
        let decl = self.program.types.as_named(embedded).map(|x| x.0);
        if let Some(decl) = decl {
            let of = &self.program.decls[decl];
            if of.kind == DeclKind::Interface {
                let problem = Problem::EmbedsInterface { name: of.name };
                self.report(env.file, written.head.pos, 0, problem);
                return None;
            }
            if of.kind == DeclKind::Enum {
                let owner = self.program.decls[owner].name;
                let problem = Misdeclared::EmbedsEnum {
                    name: written.kind.name.clone(),
                    inner: self.program.text(of.name).into(),
                    outer: self.program.text(owner).into(),
                };
                let problem = Problem::Misdeclared(Box::new(problem));
                let width = written.kind.name.chars().count();
                self.report(env.file, written.head.pos, width, problem);
            }
        }
        variant.embedded = Some(embedded);
        variant.data = Some(embedded);
        let one_value = [Item::True, Item::False, Item::Unit, Item::Infallible];
        if decl.is_some_and(|x| one_value.iter().any(|&item| self.program.known.is(x, item))) {
            return None;
        }
        let shape = decl.and_then(|x| self.program.type_decl(x));
        let inner = match shape.map(|x| &x.shape) {
            Some(Shape::Distinct { inner, .. }) => match *inner {
                Some(inner) => {
                    let params = shape.map_or(Vec::new(), |x| x.params.clone());
                    let args = self.program.types.as_named(embedded);
                    let args = args.map_or(Vec::new(), |x| x.1.to_vec());
                    Some(self.program.types.substitute(inner, &params, &args))
                }
                None => return None,
            },
            Some(Shape::Subtype { .. }) => self.program.parents(embedded).first().copied(),
            _ => None,
        };
        if inner.is_some() {
            variant.data = inner;
        }
        variant.data
    }

    fn member(&mut self, env: &Env, decl: DeclId) {
        let Some(Part::Method(written)) = self.part(decl) else {
            return;
        };
        let x = &written.kind;
        let name = self.program.decls[decl].name;
        let host = x.is_extern;
        let context = format!("interface function '{}'", x.name);
        let mut env = env.clone();
        let type_params = self.function_params(&mut env, &x.type_params);
        let params = self.param_types(&env, decl, &x.params);
        let param_names = x.params.iter().map(|p| {
            let named = !p.type_only && p.destructure.is_none();
            named.then(|| self.program.names.intern(&p.name))
        });
        let param_names = param_names.collect();
        let ret = x.return_type_expr.as_deref();
        let ret = ret.and_then(|x| self.resolve(&env, x, Bare::Filled));
        if x.body.is_none() {
            for param in x.params.iter().filter(|x| x.default.is_some()) {
                let problem = Problem::DefaultWithoutBody {
                    function: name,
                    host,
                };
                self.report(env.file, param.pos, 0, problem);
            }
        }
        let (on_self, on_params): (Vec<_>, Vec<_>) = x
            .where_clauses
            .iter()
            .cloned()
            .partition(|clause| &*clause.name == "self");
        let wheres = self.where_bounds(&env, &on_params, &context);
        let mut self_bounds = Vec::new();
        match on_self.first() {
            Some(clause) if x.body.is_none() => {
                let problem = Problem::WhereSelfWithoutBody {
                    function: name,
                    host,
                };
                let bounds = clause.bounds.iter().map(crate::print::spelled);
                let bounds = bounds.collect::<Vec<_>>().join(" and ");
                let help = format!(
                    "every implementor writes a required function, so the bound has nothing to \
                     restrict; drop it, or give `fn {}` a default body that uses {bounds}",
                    x.name
                );
                let found = Diagnostic::new(env.file, clause.pos, problem);
                self.program.diagnostics.push(found.helped([help], None));
            }
            Some(_) => {
                for (_, bounds) in self.where_bounds(&env, &on_self, &context) {
                    self_bounds.extend(bounds);
                }
            }
            None => {}
        }
        let answer = match x.return_type_expr {
            Some(_) => ret,
            None => Some(self.unit()),
        };
        let of_params = (&x.type_params[..], &type_params[..]);
        self.signature_names(env.file, decl, of_params, (&params, answer, &wheres));
        self.names_answer(decl, answer);
        let in_body = x.body.as_ref().map_or((false, false), |body| {
            let (mut takes_apart, builds) = uses_self(body);
            for param in x.params.iter().filter_map(|x| x.destructure.as_ref()) {
                takes_apart |= uses_self(param).0;
            }
            (takes_apart, builds)
        });
        let member = Member {
            type_params,
            params,
            param_names,
            ret,
            has_default: x.body.is_some(),
            builds_self: in_body.1,
            takes_self_apart: in_body.0,
            defaults: x.params.iter().filter(|x| x.default.is_some()).count() as u32,
            open: x.open,
            host,
            wheres,
            self_bounds,
        };
        self.program.set_meaning(decl, Meaning::Member(member));
    }

    /// An interface function's type for one implementing type, with `args`
    /// for the interface's parameters.
    pub(crate) fn member_type(
        &mut self,
        interface: DeclId,
        member: &Member,
        receiver: TypeId,
        args: &[TypeId],
    ) -> Option<TypeId> {
        let of = self.program.type_decl(interface)?;
        let &Shape::Interface { self_param, .. } = &of.shape else {
            return None;
        };
        let mut params: Vec<ParamId> = of.params.clone();
        params.truncate(args.len());
        params.push(self_param);
        let mut args = args.to_vec();
        args.push(receiver);
        let ret = match member.ret {
            Some(ret) => ret,
            None => self.unit(),
        };
        let ty = self.function_type(FuncType {
            params: member.params.clone().into(),
            ret,
            defaults: member.defaults,
            wheres: member.wheres.clone().into(),
        });
        Some(self.program.types.substitute(ty, &params, &args))
    }

    pub(crate) fn unit(&mut self) -> TypeId {
        match self.program.known.get(Item::Unit) {
            Some(unit) => self.program.types.named(unit, &[]),
            None => self.program.types.tuple(&[]),
        }
    }
}

/// Whether an interface's body for a function takes a value of the type that
/// implements it apart, and whether it makes one.
fn uses_self(body: &impl nomi_syntax::shape::Field) -> (bool, bool) {
    let (mut takes_apart, mut builds) = (false, false);
    walk(body.view(), &mut |_, shape| {
        builds |= cast::<SelfExpr>(shape).is_some();
        let pattern = cast::<EnumPattern>(shape);
        takes_apart |= pattern.is_some_and(|x| matches!(x.variant.kind, Written::SelfType(_)));
        true
    });
    (takes_apart, builds)
}
