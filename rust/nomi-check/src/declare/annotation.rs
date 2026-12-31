//! From a type annotation to a type.

use nomi_syntax::ast::{TypeExpr, TypeKind as Written};
use nomi_syntax::token::Pos;

use crate::arena::{DeclId, FileId, ParamId, ScopeId, TypeId};
use crate::body::pattern::last_name;
use crate::diagnostic::{Case, Diagnostic, Problem};
use crate::elaborate::Step;
use crate::known::Item;
use crate::names::{is_snake_case, Name};
use crate::program::{DeclKind, Meaning, Means, Shape, Target};
use crate::source::Extent;
use crate::types::{FuncType, TypeKind};
use crate::unreached::Holder;

use super::{Declaring, Demand};

/// Where an annotation stands: the names it sees and the type parameters.
#[derive(Clone)]
pub struct Env {
    pub file: FileId,
    pub scope: ScopeId,
    /// The parameters by name, with an inner declaration's after an outer's.
    /// An interface has one named `self`.
    pub params: Vec<(Name, ParamId)>,
    /// The interface this is inside, which `self` stands for.
    pub interface: Option<DeclId>,
    /// The function whose body this is.
    pub function: Option<DeclId>,
    /// Whether this is a body, and not what a declaration says.
    pub in_body: bool,
}

impl Env {
    pub fn param(&self, name: Name) -> Option<ParamId> {
        let mut found = self.params.iter().rev();
        found.find(|x| x.0 == name).map(|x| x.1)
    }
}

/// Whether a generic type may stand without its arguments.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Bare {
    /// It is the declaration itself, as the interface of an `impl` is.
    Allowed,
    /// Its parameters' defaults are its arguments, and one without a default
    /// is an error.
    Filled,
}

/// The types an annotation can name in any file.
const BUILT_IN: &[Item] = &[
    Item::Int,
    Item::Float,
    Item::Decimal,
    Item::String,
    Item::Bool,
    Item::Unit,
    Item::Infallible,
    Item::True,
    Item::False,
    Item::List,
    Item::Map,
];

/// A named type as an annotation writes it.
struct Head<'t> {
    module: Option<&'t str>,
    name: String,
    args: Option<&'t [TypeExpr]>,
    pos: Pos,
    /// Where the name after a module's is.
    member: Option<Pos>,
}

impl Head<'_> {
    fn whole(&self) -> String {
        match self.module {
            Some(module) => format!("{module}.{}", self.name),
            None => self.name.clone(),
        }
    }
}

impl Declaring<'_> {
    /// The type `ty` names. Absent after an error, which is reported.
    pub(crate) fn resolve(&mut self, env: &Env, ty: &TypeExpr, bare: Bare) -> Option<TypeId> {
        self.depth += 1;
        let found = self.type_of(env, ty, bare);
        self.depth -= 1;
        if let Some(found) = found {
            self.names_type(env.file, ty, found);
        }
        found
    }

    /// Notes the type that `written` names, and the name after a module.
    pub(super) fn names_type(&mut self, file: FileId, written: &TypeExpr, ty: TypeId) {
        let mut note = |x: &TypeExpr| {
            let step = Step::Written(ty);
            self.program.elaboration.note((file, x.head.id), step);
        };
        note(written);
        if let Written::QualifiedType(x) = &written.kind {
            note(&x.member);
        }
    }

    fn type_of(&mut self, env: &Env, ty: &TypeExpr, bare: Bare) -> Option<TypeId> {
        let pos = ty.head.pos;
        match &ty.kind {
            Written::SimpleType(x) => self.resolve_named(
                env,
                &Head {
                    module: None,
                    name: x.name.to_string(),
                    args: None,
                    pos,
                    member: None,
                },
                bare,
            ),
            Written::GenericType(x) => self.resolve_named(
                env,
                &Head {
                    module: None,
                    name: x.name.to_string(),
                    args: Some(&x.params),
                    pos,
                    member: None,
                },
                bare,
            ),
            Written::QualifiedType(x) => {
                let (name, args, pos) = match &x.member.kind {
                    Written::SimpleType(m) => (&m.name, None, pos),
                    // An error about `shapes.Bag<Int>` is at `Bag`, as in Go.
                    Written::GenericType(m) => (&m.name, Some(&m.params[..]), x.member.head.pos),
                    _ => return None,
                };
                // `Json.Error` is one name, and `json.Json` a name in a module.
                let dotted = x.module.starts_with(char::is_uppercase);
                let head = Head {
                    module: (!dotted).then_some(&*x.module),
                    name: if dotted {
                        format!("{}.{name}", x.module)
                    } else {
                        name.to_string()
                    },
                    args,
                    pos,
                    member: Some(x.member.head.pos),
                };
                if dotted {
                    if let Some(decl) = self.type_named(env, None, &head.name) {
                        self.used(env.file, ty.head.pos, Means::Decl(decl));
                    }
                } else {
                    self.note_module(env, ty.head.pos, (&x.module, last_name(ty)));
                }
                self.resolve_named(env, &head, bare)
            }
            Written::FuncType(x) => {
                let params = self.resolve_all(env, &x.params, bare)?;
                let Some(ret) = &x.ret else {
                    return Some(self.program.types.tuple(&params));
                };
                let ret = self.resolve(env, ret, bare)?;
                Some(self.program.types.func(&params, ret))
            }
            Written::SelfType(_) => {
                let name = self.program.names.intern("self");
                match env.param(name) {
                    Some(param) => {
                        if let Some(interface) = env.interface {
                            self.used(env.file, pos, Means::Decl(interface));
                        }
                        Some(self.program.types.param(param))
                    }
                    None => {
                        if let Some(interface) = env.interface {
                            self.used(env.file, pos, Means::Decl(interface));
                        }
                        self.report(env.file, pos, 0, Problem::SelfOutsideInterface);
                        None
                    }
                }
            }
            Written::AnonStructType(x) => {
                let mut fields: Vec<(Name, TypeId)> = Vec::new();
                for field in &x.fields {
                    let name = self.program.names.intern(&field.kind.name);
                    let at = field.head.pos;
                    if !is_snake_case(&field.kind.name) {
                        let problem = Problem::NameCase {
                            what: "anon struct field name",
                            name: field.kind.name.clone(),
                            case: Case::Snake,
                            of_function: false,
                        };
                        self.report(env.file, at, 0, problem);
                        return None;
                    }
                    if fields.iter().any(|x| x.0 == name) {
                        self.report(env.file, at, 0, Problem::DuplicateRecordField { name });
                        return None;
                    }
                    let ty = self.resolve(env, field.kind.type_annotation.as_deref()?, bare)?;
                    if field.kind.name.ends_with('?') && !self.program.may_answer(ty) {
                        let problem = Problem::StrayQuestionMark {
                            name: field.kind.name.clone(),
                            what: "anon struct field name",
                            ty: Some(ty),
                        };
                        self.report(env.file, at, 0, problem);
                        return None;
                    }
                    let (file, pos) = (env.file, at);
                    self.used_as(file, pos, Means::Field { file, name, pos }, Some(ty));
                    fields.push((name, ty));
                }
                Some(self.program.types.intern(TypeKind::Record(fields.into())))
            }
            Written::ConjunctionType(x) => self.join(env, &x.members, bare, false),
            Written::DotVariantType(_) => None,
        }
    }

    fn resolve_all(&mut self, env: &Env, types: &[TypeExpr], bare: Bare) -> Option<Vec<TypeId>> {
        let mut all = Some(Vec::new());
        for x in types {
            // What follows one that is refused is read for its names alone.
            let before = (self.program.diagnostics.len(), self.aliases.len());
            let ty = self.resolve(env, x, bare);
            if all.is_none() {
                self.program.diagnostics.truncate(before.0);
                self.aliases.truncate(before.1);
            }
            all = all.zip(ty).map(|(mut all, ty)| {
                all.push(ty);
                all
            });
        }
        all
    }

    /// Whether each of `types` names a type. Reports every one that does not.
    pub(super) fn all_name_types(&mut self, env: &Env, types: &[TypeExpr], bare: Bare) -> bool {
        let named = |x| self.resolve(env, x, bare).is_some();
        types.iter().map(named).filter(|x| !x).count() == 0
    }

    /// The type `name` stands for. A file's own declaration comes before the
    /// language's types, and those before what it imports.
    pub(crate) fn type_named(&self, env: &Env, module: Option<&str>, name: &str) -> Option<DeclId> {
        let found = self.program.find_type(env.scope, module, name);
        let found = found.filter(|&x| self.program.decls[x].kind.is_type());
        if module.is_some() || found.is_some_and(|x| self.program.decls[x].file == env.file) {
            return found;
        }
        let built_in = BUILT_IN.iter().filter_map(|&x| self.program.known.get(x));
        let mut built_in =
            built_in.filter(|&x| self.program.text(self.program.decls[x].name) == name);
        built_in.next().or(found)
    }

    fn resolve_named(&mut self, env: &Env, head: &Head<'_>, bare: Bare) -> Option<TypeId> {
        let args = head.args.map(|x| self.resolve_all(env, x, bare));
        if let Some(None) = args {
            // The name is right all the same.
            if let Some(decl) = self.type_named(env, head.module, &head.name) {
                self.used(env.file, head.member.unwrap_or(head.pos), Means::Decl(decl));
            }
            return None;
        }
        let args = args.flatten();
        let name = self.program.names.intern(&head.name);
        let param = env.param(name).filter(|_| head.module.is_none());
        if let (Some(param), got) = (param, args.as_ref().map_or(0, Vec::len)) {
            if got > 0 {
                self.arity(env.file, head, 0, 0, got);
                return None;
            }
            self.used(env.file, head.pos, Means::Param(param));
            if let Some(problem) = self.unsaid(env, param) {
                self.report(env.file, head.pos, head.name.len(), problem);
                return None;
            }
            return Some(self.program.types.param(param));
        }
        if head.module.is_none() && head.name == "Partial" {
            if let Some(args) = &args {
                return self.partial(env.file, head, args);
            }
        }
        let Some(decl) = self.type_named(env, head.module, &head.name) else {
            let name = head.whole();
            // A path that a body writes has the error of the file it leads to.
            if env.in_body && name.contains("::") {
                return None;
            }
            // Go ends a type in a file at its first name, unless it has
            // arguments.
            let width = match name.contains('.') && head.args.is_none() {
                true => 0,
                false => name.len(),
            };
            let help = match name.rsplit_once('.') {
                None => self.program.type_help(env, &name),
                Some((owner, name)) => self.program.member_type_help(env.scope, owner, name),
            };
            let mut at = Extent::from(head.pos);
            if width > 0 {
                at.end = head.pos.right(width);
            }
            let problem = Problem::UnknownType { name: name.into() };
            self.found(Diagnostic::new(env.file, at, problem).helped(help, None));
            return None;
        };
        self.used(env.file, head.member.unwrap_or(head.pos), Means::Decl(decl));
        self.instance(env.file, head, decl, args, bare)
    }

    /// What is wrong with `param` in a body: it is a parameter of a type whose
    /// function this is, and the function's signature does not name it. A call
    /// through an interface says the whole type it is for, and so every
    /// parameter of an impl.
    pub(crate) fn unsaid(&self, env: &Env, param: ParamId) -> Option<Problem> {
        let function = env.function?;
        let Meaning::Function(of) = self.program.meaning(function) else {
            return None;
        };
        let decl = &self.program.decls[function];
        let holder = &self.program.impls[decl.holder?];
        let unsaid = holder.interface.is_none() && of.unnamed.contains(&param);
        unsaid.then_some(Problem::UnsaidParam {
            name: self.program.types.params[param].name,
            owner: self.program.decls[holder.receiver?].name,
            function: decl.name,
        })
    }

    /// Notes the module before a `.` in an annotation, which each name of its
    /// path stands for.
    pub(crate) fn note_module(&mut self, env: &Env, pos: Pos, (path, member): (&str, &str)) {
        let name = self.program.names.intern(path);
        let found = self.program.lookup(env.scope, name).map(|x| x.target);
        let Some(Target::Module(file)) = found else {
            self.unreached(env, pos, (path, member), None);
            return;
        };
        let mut at = pos;
        for segment in path.split("::") {
            self.used(env.file, at, Means::Module(file));
            at = at.right(segment.len() + 2);
        }
    }

    /// Reports the `path` written at `pos`, which names no file, once. `held`
    /// is the local that has its first name.
    pub(crate) fn unreached(
        &mut self,
        env: &Env,
        pos: Pos,
        (path, member): (&str, &str),
        held: Option<Holder>,
    ) {
        let seen = (env.file, env.scope);
        let of = self
            .program
            .unreached(self.sources, seen, (path, member), held);
        let Some((what, help)) = of else {
            return;
        };
        let mut told = self.program.diagnostics.iter();
        if told.any(|x| {
            x.file == env.file && x.pos == pos && matches!(x.problem, Problem::Unreached(_))
        }) {
            return;
        }
        let end = pos.right(path.len());
        let fix = what.fix(pos, end);
        let at = Extent { start: pos, end };
        let found = Diagnostic::new(env.file, at, Problem::Unreached(what));
        self.program.diagnostics.push(found.helped(help, fix));
    }

    fn partial(&mut self, file: FileId, head: &Head<'_>, args: &[TypeId]) -> Option<TypeId> {
        let [inner] = *args else {
            self.arity(file, head, 1, 1, args.len());
            return None;
        };
        let has_fields = match self.program.types.kind(inner) {
            TypeKind::Param(_) | TypeKind::Record(_) => true,
            TypeKind::Named(decl, _) => self.program.decls[*decl].kind == DeclKind::Struct,
            _ => false,
        };
        if !has_fields {
            let problem = Problem::PartialOfNoStruct { ty: inner };
            self.report(file, head.pos, 0, problem);
            return None;
        }
        Some(self.program.types.intern(TypeKind::Partial(inner)))
    }

    /// Whether an alias on a cycle is being worked out.
    fn on_cycle(&self) -> bool {
        let last = self.working.last();
        last.is_some_and(|x| matches!(x, Demand::Over(decl) if self.cyclic.contains(decl)))
    }

    /// `decl` with `args`, or with its defaults for those left out.
    fn instance(
        &mut self,
        file: FileId,
        head: &Head<'_>,
        decl: DeclId,
        args: Option<Vec<TypeId>>,
        bare: Bare,
    ) -> Option<TypeId> {
        let params = self.own_params(decl).to_vec();
        if self.program.decls[decl].kind == DeclKind::Alias {
            self.demand(decl);
            let target = match self.program.type_decl(decl).map(|x| &x.shape) {
                Some(&Shape::Alias { target }) => target,
                // An alias on a cycle has its own error.
                _ if self.cyclic.contains(&decl) && self.on_cycle() => return None,
                _ if self.unjoined.contains(&decl) => return None,
                _ => {
                    let name = head.whole();
                    let width = name.len();
                    let problem = Problem::UnknownType { name: name.into() };
                    self.report(file, head.pos, width, problem);
                    return None;
                }
            };
            let Some(args) = args else {
                if params.is_empty() {
                    return Some(target);
                }
                let problem = Problem::AliasNeedsArgs {
                    name: self.program.decls[decl].name,
                    params: params
                        .iter()
                        .map(|&x| self.program.types.params[x].name)
                        .collect(),
                };
                self.report(file, head.pos, 0, problem);
                return None;
            };
            if args.len() != params.len() {
                self.arity(file, head, params.len(), params.len(), args.len());
                return None;
            }
            let ty = self.program.types.substitute(target, &params, &args);
            return Some(self.normalize(ty));
        }
        if args.is_none() && bare == Bare::Allowed {
            return Some(self.program.types.named(decl, &[]));
        }
        let mut args = args.unwrap_or_default();
        for i in args.len()..params.len() {
            self.demand_default(decl, i);
        }
        let defaults = params.iter().map(|&x| self.program.types.params[x].default);
        let defaults: Vec<Option<TypeId>> = defaults.collect();
        let required = defaults.iter().filter(|x| x.is_none()).count();
        if args.len() < required || args.len() > params.len() {
            self.arity(file, head, required, params.len(), args.len());
            return None;
        }
        args.extend(defaults[args.len()..].iter().flatten());
        Some(self.program.types.named(decl, &args))
    }

    /// `ty` with each conjunction and intersection in it worked out again,
    /// since replacing a type parameter can make two members one.
    fn normalize(&mut self, ty: TypeId) -> TypeId {
        let mut joined = Vec::new();
        self.program.types.walk(ty, &mut |kind| {
            if let TypeKind::Conjunction(items) | TypeKind::Intersection(items) = kind {
                joined.push((kind.clone(), items.to_vec()));
            }
        });
        let mut ty = ty;
        for (kind, members) in joined {
            let old = self.program.types.intern(kind.clone());
            let new = match kind {
                TypeKind::Conjunction(_) => self.program.conjunction(&members),
                _ => self.program.intersection(&members),
            };
            if new != old {
                let mut swap = |_: &mut _, part| (part == old).then_some(new);
                ty = self.program.types.map(ty, &mut swap);
            }
        }
        ty
    }

    fn arity(&mut self, file: FileId, head: &Head<'_>, required: usize, most: usize, got: usize) {
        let problem = Problem::TypeArgCount {
            name: head.whole().into(),
            required,
            most,
            got,
        };
        self.report(file, head.pos, 0, problem);
    }

    /// `A and B`, of interfaces or of subtypes of one type. As in Go, `each`
    /// member that is neither is reported where an alias is of the whole, and
    /// else the first.
    pub(crate) fn join(
        &mut self,
        env: &Env,
        members: &[TypeExpr],
        bare: Bare,
        each: bool,
    ) -> Option<TypeId> {
        let mut interfaces = Vec::new();
        let mut subtypes: Vec<(TypeId, TypeId)> = Vec::new();
        let mut joins = true;
        for member in members {
            let ty = self.resolve(env, member, bare)?;
            self.demand_parents(ty);
            if self.program.is_subtype(ty) {
                let base = self.program.subtype_base(ty);
                if let Some(&(first, first_base)) = subtypes.first() {
                    let types = &self.program.types;
                    if base != first_base
                        && !types.has_params(base)
                        && !types.has_params(first_base)
                    {
                        let problem = Problem::IntersectionOfTwoBases {
                            ty,
                            base,
                            first,
                            first_base,
                        };
                        self.report(env.file, member.head.pos, 0, problem);
                        return None;
                    }
                }
                subtypes.push((ty, base));
                continue;
            }
            let Some(all) = self.program.interfaces_of(ty) else {
                self.report(env.file, member.head.pos, 0, Problem::NotJoinable { ty });
                if !each {
                    return None;
                }
                joins = false;
                continue;
            };
            interfaces.extend(all);
        }
        if !joins {
            return None;
        }
        if subtypes.is_empty() {
            return Some(self.program.conjunction(&interfaces));
        }
        let subtypes: Vec<TypeId> = subtypes.into_iter().map(|x| x.0).collect();
        Some(self.program.intersection(&subtypes))
    }

    /// A function's type with `wheres` and `defaults`.
    pub(crate) fn function_type(&mut self, f: FuncType) -> TypeId {
        self.program.types.intern(TypeKind::Func(f))
    }
}
