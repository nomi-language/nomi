//! The type of an expression in the new tree, and the type that a place in it
//! expects.
//!
//! What the checker recorded at the same place comes first. It has nothing for
//! a statement that did not parse, so for the shapes that the text before a
//! dot or a pipe has, the type is read from the names in them.

use nomi_check::arena::{DeclId, FileId, ParamId, TypeId};
use nomi_check::known::Item;
use nomi_check::program::{DeclKind, Field, Meaning, Means, Shape};
use nomi_check::types::TypeKind;
use nomi_syntax::ast::{
    Binary, Binding, Block, Call, Case, CaseBranch, EnumPattern, ExprStmt, FieldAccess, FilePath,
    FuncDef, GroupedExpr, Head, If, Lambda, ListLit, NamedArg, Node, NodeId, NodeKind, Return,
    StructFieldVal, StructLit, TestDecl, TypeExpr, TypeKind as Written, With,
};
use nomi_syntax::parser::ORDINALS;
use nomi_syntax::shape::Shape as _;
use nomi_syntax::token::Pos;

use crate::place::{Hit, Kind};
use crate::request::Request;

/// A field that a value has.
#[derive(Clone, Debug)]
pub(crate) struct Has {
    pub name: String,
    pub ty: TypeId,
    pub has_default: bool,
    /// Where a struct declares it.
    pub written: Option<(FileId, Pos)>,
}

/// What type parameters stand for.
type Solved = Vec<(ParamId, TypeId)>;

impl<'a> Request<'a> {
    /// The node of the checked text at the place of one of the new tree, of
    /// the same kind.
    fn checked(&self, head: &Head, name: &str) -> Option<NodeId> {
        let pos = self.positions.same(head.pos).filter(|x| x.is_known())?;
        let path = nomi_query::nodes_at(&self.sources[self.file], pos);
        let is_it = |x: &&nomi_query::Around| x.head.pos == pos && x.shape.name() == name;
        path.iter().rev().find(is_it).map(|x| x.head.id)
    }

    /// The type that the checker gave a node.
    pub fn recorded(&self, node: &Node) -> Option<TypeId> {
        let id = self.checked(&node.head, node.kind.name())?;
        self.known(*self.program.values.get(&(self.file, id))?)
    }

    /// `ty`, unless it is no type yet.
    fn known(&self, ty: TypeId) -> Option<TypeId> {
        let types = self.types.borrow();
        let is_open = matches!(types.kind(ty), TypeKind::Unknown | TypeKind::Var(_));
        (!is_open).then_some(ty)
    }

    pub fn type_of(&self, node: &Node) -> Option<TypeId> {
        if let Some(ty) = self.recorded(node) {
            return Some(ty);
        }
        let known = |x| self.std_type(x);
        match &node.kind {
            NodeKind::GroupedExpr(x) => self.type_of(&x.expr),
            NodeKind::IntLit(_) => known(Item::Int),
            NodeKind::FloatLit(_) => known(Item::Float),
            NodeKind::StringLit(_) | NodeKind::StringInterp(_) => known(Item::String),
            NodeKind::CodepointLit(_) => known(Item::Codepoint),
            NodeKind::Ident(x) => self.value_type(self.lookup(&x.name)?),
            NodeKind::FieldAccess(x) => match self.member_of(x) {
                Some(means) => self.value_type(means),
                None => {
                    let of = self.type_of(&x.object)?;
                    self.field(of, &x.field.kind.name).map(|x| x.ty)
                }
            },
            NodeKind::Call(x) => self.call(&x.func, x, None),
            NodeKind::Binary(x) if x.op.0 == "|>" => match &x.right.kind {
                NodeKind::Call(stage) => self.call(&stage.func, stage, Some(&x.left)),
                NodeKind::Ident(_) | NodeKind::FieldAccess(_) => {
                    let stage = Call {
                        func: x.right.clone(),
                        args: Vec::new(),
                        end_trivia: Vec::new(),
                        type_args: Vec::new(),
                    };
                    self.call(&x.right, &stage, Some(&x.left))
                }
                _ => None,
            },
            _ => None,
        }
    }

    pub fn std_type(&self, item: Item) -> Option<TypeId> {
        self.declared(self.program.known.get(item)?)
    }

    /// The type of the value that a name stands for. A type is no value.
    pub fn value_type(&self, means: Means) -> Option<TypeId> {
        let ty = match means {
            Means::Local(id) => self.program.locals[id].ty?,
            Means::Decl(decl) => match self.program.meaning(decl) {
                Meaning::Function(x) => x.ty,
                Meaning::Variant(x) => x.ty,
                Meaning::Once(ty) => *ty,
                Meaning::Member(x) => {
                    let ret = x.ret?;
                    self.types.borrow_mut().func(&x.params, ret)
                }
                Meaning::Type(_) | Meaning::Unknown => return None,
            },
            _ => return None,
        };
        self.known(ty)
    }

    /// The type that `decl` declares, with its own parameters.
    pub fn declared(&self, decl: DeclId) -> Option<TypeId> {
        let of = self.program.type_decl(decl)?;
        if let Shape::Alias { target } = of.shape {
            return self.known(target);
        }
        let mut types = self.types.borrow_mut();
        let args = types.params_of(&of.params);
        Some(types.named(decl, &args))
    }

    pub fn type_named(&self, means: Means) -> Option<TypeId> {
        match means {
            Means::Decl(decl) => self.declared(decl),
            Means::Param(param) => Some(self.types.borrow_mut().param(param)),
            _ => None,
        }
    }

    /// The type that an annotation of the new tree names. One whose arguments
    /// name nothing is without them.
    pub fn annotated(&self, ty: &TypeExpr) -> Option<TypeId> {
        match &ty.kind {
            Written::SimpleType(x) => self.type_named(self.lookup(&x.name)?),
            Written::GenericType(x) => {
                let of = self.type_named(self.lookup(&x.name)?)?;
                Some(self.with_arguments(of, &x.params))
            }
            Written::QualifiedType(x) => {
                let Means::Module(file) = self.lookup(&x.module)? else {
                    return None;
                };
                let member = |name: &str| {
                    let name = self.program.names.find(name)?;
                    let scope = self.program.module_scope(file);
                    self.declared(scope.names.get(&name)?.target.decl()?)
                };
                match &x.member.kind {
                    Written::SimpleType(x) => member(&x.name),
                    Written::GenericType(x) => {
                        Some(self.with_arguments(member(&x.name)?, &x.params))
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }

    fn with_arguments(&self, of: TypeId, args: &[TypeExpr]) -> TypeId {
        let args: Option<Vec<TypeId>> = args.iter().map(|x| self.annotated(x)).collect();
        let mut types = self.types.borrow_mut();
        let named = types.as_named(of).map(|x| (x.0, x.1.len()));
        match (named, args) {
            (Some((decl, n)), Some(args)) if args.len() == n => types.named(decl, &args),
            _ => of,
        }
    }

    /// What a name, or a member of a module, stands for.
    pub fn means(&self, node: &Node) -> Option<Means> {
        match &node.kind {
            NodeKind::Ident(x) => self.lookup(&x.name),
            NodeKind::TypeIdent(x) => self.lookup(&x.name),
            NodeKind::FilePath(x) => self.lookup(&spelled(x)),
            NodeKind::FieldAccess(x) => match self.means(&x.object)? {
                Means::Module(file) => self.in_module(file, &x.field.kind.name),
                _ => None,
            },
            _ => None,
        }
    }

    pub fn in_module(&self, file: FileId, name: &str) -> Option<Means> {
        let name = self.program.names.find(name)?;
        let binding = self.program.module_scope(file).names.get(&name)?;
        nomi_query::target(binding.target)
    }

    /// The function or the member that `X.name` is. None for the field of a
    /// value.
    pub fn member_of(&self, access: &FieldAccess) -> Option<Means> {
        let name = &access.field.kind.name;
        if let Some(pos) = self.positions.same(access.field.head.pos) {
            let named = nomi_query::meaning_at(self.program, self.sources, self.file, pos);
            if let Some(Means::Decl(decl)) = named.map(|x| x.means) {
                if self.name_of(decl) == &**name {
                    return Some(Means::Decl(decl));
                }
            }
        }
        match self.means(&access.object)? {
            Means::Module(file) => self.in_module(file, name),
            Means::Decl(decl) if self.program.decls[decl].kind.is_type() => {
                let owner = self.owner(decl);
                let own = self.functions_of(owner).get(&**name).copied();
                let name = self.program.names.find(name)?;
                let own = own.or_else(|| self.program.members.get(&(owner, name)).copied());
                own.map(Means::Decl)
            }
            _ => None,
        }
    }

    /// The type that an alias stands for, or `decl` itself.
    pub fn owner(&self, decl: DeclId) -> DeclId {
        let of = self.program.decls[decl].kind == DeclKind::Alias;
        let target = of.then(|| self.declared(decl)).flatten();
        let types = self.types.borrow();
        let target = target.and_then(|x| types.as_named(x));
        target.map_or(decl, |x| x.0)
    }

    /// What a call answers, with what the arguments give the parameters of a
    /// generic function.
    fn call(&self, callee: &Node, call: &Call, piped: Option<&Node>) -> Option<TypeId> {
        let ty = self.type_of(callee)?;
        let of = self.types.borrow().as_func(ty)?.clone();
        if !self.types.borrow().has_params(of.ret) {
            return self.known(of.ret);
        }
        if !call.type_args.is_empty() {
            return None;
        }
        let mut solved = Vec::new();
        if let (Some(piped), Some(&first)) = (piped, of.params.first()) {
            if let Some(ty) = self.type_of(piped) {
                self.solve(first, ty, &mut solved);
            }
        }
        let names = self.callee_params(callee);
        let names: Vec<&str> = names.iter().map(|x| &*x.name).collect();
        let slots = places(
            &call.args,
            usize::from(piped.is_some()),
            &names,
            of.params.len(),
        );
        for (arg, slot) in call.args.iter().zip(slots) {
            let arg = match &arg.kind {
                NodeKind::NamedArg(x) => &x.value,
                _ => arg,
            };
            let param = slot.and_then(|x| of.params.get(x));
            if let (Some(&param), Some(ty)) = (param, self.type_of(arg)) {
                self.solve(param, ty, &mut solved);
            }
        }
        let (params, args): (Vec<_>, Vec<_>) = solved.into_iter().unzip();
        let mut types = self.types.borrow_mut();
        let out = types.substitute(of.ret, &params, &args);
        // A parameter of the function that no argument gives.
        let mut own = Vec::new();
        types.walk(ty, &mut |x| {
            if let TypeKind::Param(x) = x {
                own.push(*x);
            }
        });
        let own = own
            .into_iter()
            .filter(|x| !args.iter().any(|y| types.mentions(*y, *x)));
        let own: Vec<ParamId> = own.collect();
        (!own.into_iter().any(|x| types.mentions(out, x))).then_some(out)
    }

    /// Finds what the parameters in `want` are for a value of type `have`.
    fn solve(&self, want: TypeId, have: TypeId, solved: &mut Solved) {
        let (wants, has) = {
            let types = self.types.borrow();
            (types.kind(want).clone(), types.kind(have).clone())
        };
        match (wants, has) {
            (TypeKind::Param(param), _) => {
                if !solved.iter().any(|x| x.0 == param) {
                    solved.push((param, have));
                }
            }
            (TypeKind::Named(want, wants), TypeKind::Named(of, args)) if want == of => {
                for (want, have) in wants.iter().zip(&*args) {
                    self.solve(*want, *have, solved);
                }
            }
            // The interface that the value's type has an impl of.
            (TypeKind::Named(interface, wants), TypeKind::Named(of, _)) => {
                let block = self.program.answers.get(&(of, interface));
                let head = block.and_then(|x| self.program.head(*x.first()?));
                let Some(head) = head else {
                    return;
                };
                let mut own = Vec::new();
                self.solve(head.receiver, have, &mut own);
                let (params, args): (Vec<_>, Vec<_>) = own.into_iter().unzip();
                for (want, arg) in wants.iter().zip(&head.args) {
                    if let Some(arg) = *arg {
                        let arg = self.types.borrow_mut().substitute(arg, &params, &args);
                        self.solve(*want, arg, solved);
                    }
                }
            }
            (TypeKind::Tuple(wants), TypeKind::Tuple(all)) => {
                for (want, have) in wants.iter().zip(&*all) {
                    self.solve(*want, *have, solved);
                }
            }
            (TypeKind::Func(want), TypeKind::Func(have)) => {
                for (want, have) in want.params.iter().zip(&*have.params) {
                    self.solve(*want, *have, solved);
                }
                self.solve(want.ret, have.ret, solved);
            }
            _ => {}
        }
    }

    /// The fields that a value of `ty` is made with.
    pub fn fields(&self, ty: TypeId) -> Vec<Has> {
        let kind = self.types.borrow().kind(ty).clone();
        match kind {
            TypeKind::Record(fields) => fields.iter().map(|x| self.has(x.0, x.1)).collect(),
            TypeKind::Named(decl, args) => {
                let of = self.program.type_decl(decl);
                let Some(Shape::Struct { fields, .. }) = of.map(|x| &x.shape) else {
                    return Vec::new();
                };
                let params = of.map_or(&[][..], |x| &x.params);
                self.fields_with(self.program.decls[decl].file, fields, params, &args)
            }
            _ => Vec::new(),
        }
    }

    fn has(&self, name: nomi_check::names::Name, ty: TypeId) -> Has {
        Has {
            name: self.program.text(name).to_string(),
            ty,
            has_default: false,
            written: None,
        }
    }

    pub fn fields_with(
        &self,
        file: FileId,
        fields: &[Field],
        params: &[ParamId],
        args: &[TypeId],
    ) -> Vec<Has> {
        let mut types = self.types.borrow_mut();
        let field = |x: &Field| Has {
            ty: types.substitute(x.ty, params, args),
            has_default: x.has_default,
            written: Some((file, x.pos)),
            ..self.has(x.name, x.ty)
        };
        fields.iter().map(field).collect()
    }

    /// The type whose fields a literal or a pattern of `ty` names: the struct
    /// that a type is over.
    pub fn braced(&self, ty: TypeId) -> TypeId {
        let mut at = ty;
        while let Some(inner) = self.inner(at) {
            at = inner;
        }
        match self.fields(at).is_empty() {
            true => ty,
            false => at,
        }
    }

    /// The type that the declared type `ty` is over.
    pub fn inner(&self, ty: TypeId) -> Option<TypeId> {
        let types = self.types.borrow();
        let of = self.program.type_decl(types.as_named(ty)?.0)?;
        match &of.shape {
            Shape::Distinct { inner, .. } => *inner,
            Shape::Subtype { parents, .. } => parents.first().copied(),
            _ => None,
        }
    }

    /// What `x.` reads from a value of `ty`: its fields, or the items of a
    /// tuple by their names.
    pub fn reads(&self, ty: TypeId) -> Vec<Has> {
        let mut tuple = Some(ty);
        while let Some(at) = tuple {
            if let TypeKind::Tuple(items) = self.types.borrow().kind(at) {
                let items = items.iter().zip(ORDINALS);
                let item = |(ty, name): (&TypeId, &str)| Has {
                    name: name.to_string(),
                    ty: *ty,
                    has_default: false,
                    written: None,
                };
                return items.map(item).collect();
            }
            tuple = self.inner(at);
        }
        self.fields(ty)
    }

    pub fn field(&self, ty: TypeId, name: &str) -> Option<Has> {
        self.reads(ty).into_iter().find(|x| x.name == name)
    }

    /// Whether a value of `have` can stand where `want` is expected.
    pub fn fits(&self, have: TypeId, want: TypeId) -> bool {
        let types = self.types.borrow();
        if matches!(
            types.kind(want),
            TypeKind::Unknown | TypeKind::Var(_) | TypeKind::Param(_)
        ) {
            return false;
        }
        if have == want {
            return true;
        }
        let Some((want_decl, _)) = types.as_named(want) else {
            return false;
        };
        let have_decl = types.as_named(have).map(|x| x.0);
        if self.program.decls[want_decl].kind == DeclKind::Interface {
            let is_open = matches!(types.kind(have), TypeKind::Unknown | TypeKind::Param(_));
            let is_debug = self.program.known.is(want_decl, Item::Debug) && !is_open;
            return is_debug || have_decl.is_some_and(|x| self.implements(x, want_decl));
        }
        (types.has_params(have) || types.has_params(want)) && have_decl == Some(want_decl)
    }

    /// Whether the type `of`, or one that it narrows, has an impl of
    /// `interface`.
    pub fn implements(&self, of: DeclId, interface: DeclId) -> bool {
        if of == interface || self.program.answers.contains_key(&(of, interface)) {
            return true;
        }
        let parent = match self.program.type_decl(of).map(|x| &x.shape) {
            Some(Shape::Subtype { parents, .. }) => parents.first(),
            _ => None,
        };
        let parent = parent.and_then(|x| self.program.types.as_named(*x));
        parent.is_some_and(|x| self.implements(x.0, interface))
    }

    /// The type that the cursor's place expects.
    pub fn expected_type(&self) -> Option<TypeId> {
        if let Kind::Variant { clock: true } = self.place.kind {
            return self.std_type(Item::Clock);
        }
        self.expected_at(self.place.hit.as_ref()?, 0)
    }

    /// The type that the place of the step `up` above the cursor expects. The
    /// steps that pass what they are expected to be on to a part, as a block
    /// to its last statement, ask what is around them.
    pub fn expected_at(&self, hit: &Hit<'a>, mut up: usize) -> Option<TypeId> {
        while let Some(step) = hit.up(up) {
            if let Some(head) = step.head {
                let places = &self.program.elaboration.places;
                let id = self.checked(head, step.shape.name());
                let place = id.and_then(|x| places.get(&(self.file, x)));
                if let Some(ty) = place.and_then(|x| self.known(x.ty)) {
                    return Some(ty);
                }
            }
            let around = hit.up(up + 1)?;
            let field = step.field;
            if let Some(call) = around.is::<Call>() {
                return match field {
                    "args" => self.parameter(hit, up + 1, call, Err(step.index)),
                    _ => None,
                };
            }
            if let Some(argument) = around.is::<NamedArg>() {
                let call = hit.above::<Call>(up + 2)?;
                return self.parameter(hit, up + 2, call, Ok(&argument.name));
            }
            if let Some(binding) = around.is::<Binding>() {
                let ty = binding.type_annotation.as_ref();
                return self.annotated(ty.filter(|_| field == "value")?);
            }
            if around.is::<Return>().is_some() {
                let mut above = up + 2;
                while let Some(step) = hit.up(above) {
                    if let Some(function) = step.is::<FuncDef>() {
                        return self.annotated(function.return_type_expr.as_ref()?);
                    }
                    // A lambda's type is not written.
                    if step.is::<Lambda>().is_some() {
                        return None;
                    }
                    above += 1;
                }
                return None;
            }
            if let Some(value) = around.is::<StructFieldVal>() {
                let literal = hit.above::<StructLit>(up + 2)?;
                let ty = self.literal_type(hit, up + 2, literal)?;
                return self.field(ty, &value.name).map(|x| x.ty);
            }
            if let Some(binary) = around.is::<Binary>() {
                let compares = matches!(binary.op.0, "==" | "!=") && field == "right";
                return compares.then(|| self.type_of(&binary.left)).flatten();
            }
            if let Some(list) = around.is::<ListLit>() {
                let list = Some(list).filter(|_| field == "items");
                let ty = list.and_then(|_| self.expected_at(hit, up + 1))?;
                let types = self.types.borrow();
                let (decl, args) = types.as_named(ty)?;
                let is_list = self.program.known.is(decl, Item::List);
                return args.first().copied().filter(|_| is_list);
            }
            if let Some(with) = around.is::<With>() {
                let target = &with.target;
                let object = Some(target).filter(|_| field == "value")?;
                let of = match self.member_of(&object.kind) {
                    Some(means) => return self.value_type(means),
                    None => match self.means(&object.kind.object) {
                        Some(means) => self.type_named(means)?,
                        None => self.type_of(&object.kind.object)?,
                    },
                };
                return self.field(of, &object.kind.field.kind.name).map(|x| x.ty);
            }
            if around.is::<TestDecl>().is_some() {
                return (field == "clock")
                    .then(|| self.std_type(Item::Clock))
                    .flatten();
            }
            if let Some(function) = around.is::<FuncDef>() {
                let ty = function.return_type_expr.as_ref();
                return self.annotated(ty.filter(|_| field == "body")?);
            }
            if around.is::<CaseBranch>().is_some() && field == "pattern" {
                let case = hit.above::<Case>(up + 2)?;
                return self.type_of(case.value.as_ref()?);
            }
            let passes = around.is::<CaseBranch>().is_some() && field == "body"
                || around.is::<Case>().is_some() && field == "branches"
                || around.is::<If>().is_some() && matches!(field, "then" | "otherwise")
                || around
                    .is::<Block>()
                    .is_some_and(|x| step.index + 1 == x.stmts.len())
                || around.is::<ExprStmt>().is_some()
                || around.is::<GroupedExpr>().is_some()
                || around.is::<EnumPattern>().is_some() && field == "variant";
            if !passes {
                return None;
            }
            up += 1;
        }
        None
    }

    /// The type of the parameter of `call` that an argument fills, by its name
    /// or its place among the arguments. `up` is the step of the call.
    fn parameter(
        &self,
        hit: &Hit<'a>,
        up: usize,
        call: &Call,
        argument: Result<&str, usize>,
    ) -> Option<TypeId> {
        let ty = self.type_of(&call.func)?;
        let at = match argument {
            Ok(name) => self
                .callee_params(&call.func)
                .iter()
                .position(|x| &*x.name == name)?,
            Err(at) => {
                let pipe = hit.above::<Binary>(up + 1);
                let is_stage = pipe.is_some_and(|x| x.op.0 == "|>") && hit.field(up) == "right";
                at + usize::from(is_stage)
            }
        };
        let types = self.types.borrow();
        types.as_func(ty)?.params.get(at).copied()
    }

    /// The parameters of the declared function that a callee names.
    pub fn callee_params(&self, callee: &Node) -> &'a [nomi_syntax::ast::Param] {
        match self.callee(callee) {
            Some(decl) => self.params(decl),
            None => &[],
        }
    }

    pub fn callee(&self, callee: &Node) -> Option<DeclId> {
        let means = match &callee.kind {
            NodeKind::Ident(x) => self.lookup(&x.name)?,
            NodeKind::FieldAccess(x) => self.member_of(x)?,
            _ => return None,
        };
        match means {
            Means::Decl(decl) => Some(decl),
            _ => None,
        }
    }

    /// The type that a struct literal builds: the one it names, its spread's,
    /// or the one that its place expects.
    pub fn literal_type(&self, hit: &Hit<'a>, up: usize, of: &StructLit) -> Option<TypeId> {
        if let Some(name) = &of.type_name {
            return match &name.kind {
                Written::DotVariantType(x) => {
                    let of = self.expected_at(hit, up)?;
                    self.payload(of, &x.name)
                }
                _ => self.annotated(name),
            };
        }
        if let Some(spread) = &of.spread {
            return self.type_of(spread);
        }
        let expected = self.expected_at(hit, up);
        expected.or_else(|| {
            let id = self.checked(hit.up(up)?.head?, "StructLit")?;
            self.known(*self.program.values.get(&(self.file, id))?)
        })
    }

    /// The type of what the variant `name` of the enum `of` holds: a record of
    /// its fields, the type it embeds, or its data.
    pub fn payload(&self, of: TypeId, name: &str) -> Option<TypeId> {
        let (decl, args) = {
            let types = self.types.borrow();
            let (decl, args) = types.as_named(of)?;
            (decl, args.to_vec())
        };
        let declared = self.program.type_decl(decl)?;
        let Shape::Enum { variants } = &declared.shape else {
            return None;
        };
        let variant = variants.iter().find(|x| self.name_of(**x) == name)?;
        let Meaning::Variant(variant) = self.program.meaning(*variant) else {
            return None;
        };
        let mut types = self.types.borrow_mut();
        let ty = if !variant.fields.is_empty() {
            let fields = variant.fields.iter().map(|x| (x.name, x.ty));
            types.intern(TypeKind::Record(fields.collect()))
        } else {
            variant.embedded.or(variant.data)?
        };
        Some(types.substitute(ty, &declared.params, &args))
    }
}

pub(crate) fn spelled(path: &FilePath) -> String {
    let names: Vec<&str> = path.segments.iter().map(|x| &*x.name).collect();
    names.join("::")
}

/// The parameter that each argument fills, of a function with `count` of them.
/// The first `piped` are taken. A lambda that comes last fills the last one.
pub(crate) fn places(
    args: &[Node],
    piped: usize,
    names: &[&str],
    count: usize,
) -> Vec<Option<usize>> {
    let mut claimed = vec![false; count];
    let mut out = Vec::new();
    for arg in args {
        let slot = match &arg.kind {
            NodeKind::NamedArg(x) => names.iter().take(count).position(|y| **y == *x.name),
            _ => None,
        };
        if let Some(slot) = slot {
            claimed[slot] = true;
        }
        out.push(slot);
    }
    let (mut next, mut last, mut after_named) = (piped, None, false);
    for (i, arg) in args.iter().enumerate() {
        if matches!(arg.kind, NodeKind::NamedArg(_)) {
            after_named = true;
            continue;
        }
        while after_named && claimed.get(next) == Some(&true) {
            next += 1;
        }
        out[i] = (next < count).then_some(next);
        next += 1;
        last = Some(i);
    }
    if let (Some(last), Some(end)) = (last, count.checked_sub(1)) {
        if !claimed[end] && matches!(args[last].kind, NodeKind::Lambda(_)) {
            out[last] = Some(end);
        }
    }
    out
}
