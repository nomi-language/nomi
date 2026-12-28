//! What each declaration is: the part of [`World`] that fills the tables.

use super::*;

/// The names a path has been given in a file: a second one is `path#2`.
type Taken = HashMap<(arena::FileId, String), u32>;

fn path(taken: &mut Taken, file: arena::FileId, path: String) -> Str {
    let n = taken.entry((file, path.clone())).or_default();
    *n += 1;
    match *n {
        1 => path.into(),
        n => format!("{path}#{n}").into(),
    }
}

/// What the declaration of a function writes that its type leaves out.
#[derive(Clone, Copy)]
pub struct Signature<'a> {
    pub params: &'a [ast::Param],
    pub answers: Option<&'a TypeExpr>,
}

/// The signature a function's declaration writes.
pub fn signature<'a>(at: At<'a>) -> Option<Signature<'a>> {
    let of = |params: &'a [ast::Param], answers: &'a Option<Box<TypeExpr>>| {
        let answers = answers.as_deref();
        Some(Signature { params, answers })
    };
    if let Some(x) = at.is::<ast::FuncDef>() {
        return of(&x.params, &x.return_type_expr);
    }
    if let Some(x) = at.is::<ast::ExternFunc>() {
        return of(&x.params, &x.return_type_expr);
    }
    if let Some(x) = at.is::<ast::InterfaceMethod>() {
        return of(&x.params, &x.return_type_expr);
    }
    let x = at.is::<ast::KeywordDecl>()?;
    of(&x.params, &x.return_type_expr)
}

impl<'a> World<'a> {
    /// Gives every declaration its id and its name.
    pub(super) fn add_all(&mut self) {
        let program = self.program.borrow();
        let t = &self.tables;
        let open = t.ty(Type::Open);
        let index = &mut self.index;
        let mut taken = Taken::new();
        let mut functions = Vec::new();
        for (id, of) in program.decls.iter() {
            let file = FileId(of.file.index() as u32);
            let name: Str = program.text(of.name).into();
            // A function or a `once` in a body is a name of the body's.
            let inside = of.scope != program.files[of.file].scope;
            match of.kind {
                kind if kind.is_type() && kind != DeclKind::Alias => {
                    let module = t.file(file).module.clone();
                    if kind == DeclKind::Interface && module.starts_with("std/") {
                        index.interfaces.entry(name.clone()).or_insert(id);
                    }
                    let ty = t.add_decl(TypeDecl {
                        path: path(&mut taken, of.file, name.to_string()),
                        name,
                        module,
                        params: Vec::new(),
                        shape: Shape::Host,
                        parents: Vec::new(),
                        rule: false,
                    });
                    index.types.insert(id, ty);
                    index.type_decls.push(id);
                }
                DeclKind::Function | DeclKind::HostFunction if of.holder.is_none() && !inside => {
                    let path = path(&mut taken, of.file, name.to_string());
                    functions.push((id, path, Home::Module));
                }
                DeclKind::Member => {
                    let Some(owner) = of.parent.and_then(|x| index.types.get(&x)) else {
                        continue;
                    };
                    let own = format!("{}.{name}", t.decl(*owner).path);
                    let path = path(&mut taken, of.file, own);
                    functions.push((id, path, Home::Interface(*owner)));
                }
                DeclKind::Once if of.holder.is_none() && !inside => {
                    let path = path(&mut taken, of.file, format!("once {name}"));
                    add_once(t, index, (id, of), name, path, open);
                }
                _ => {}
            }
        }
        for (id, of) in program.impls.iter() {
            let owner = owner(&program, &index.nodes[of.file.index()], of);
            let file = FileId(of.file.index() as u32);
            let imp = t.add_impl(Impl {
                path: path(&mut taken, of.file, owner.clone()),
                file,
                pos: point(of.pos).unwrap_or(Point::MADE),
                interface: None,
                written: "".into(),
                receiver: open,
                args: Vec::new(),
                apart: false,
                type_params: Vec::new(),
            });
            index.impls.insert(id, imp);
            index.impl_ids.push(id);
            for &item in &of.items {
                let decl = &program.decls[item];
                let name: Str = program.text(decl.name).into();
                let own = format!("{owner}.{name}");
                match decl.kind {
                    DeclKind::Once => {
                        let path = path(&mut taken, of.file, format!("once {own}"));
                        add_once(t, index, (item, decl), name, path, open);
                    }
                    _ => {
                        let path = path(&mut taken, of.file, own);
                        functions.push((item, path, Home::Impl(imp)));
                    }
                }
            }
        }
        for (id, path, home) in functions {
            let of = &program.decls[id];
            let pos = point(of.pos).unwrap_or(Point::MADE);
            let name: Str = program.text(of.name).into();
            let func = t.add_fn(FnDecl {
                path,
                file: FileId(of.file.index() as u32),
                pos,
                params: Vec::new(),
                result: open,
                type_params: Vec::new(),
                reads: Vec::new(),
                boot: home == Home::Module && &*name == "boot",
                name,
                home,
                host: of.kind == DeclKind::HostFunction,
                export: false,
                answers: pos,
                made: None,
            });
            index.fns.insert(id, func);
            index.fn_decls.push(id);
        }
    }

    pub(super) fn set_types(&self) {
        let program = self.program.borrow();
        for (n, &decl) in self.index.type_decls.iter().enumerate() {
            let id = TypeId(n as u32);
            let Meaning::Type(of) = program.meaning(decl) else {
                continue;
            };
            let node = self.decl_node(&program, decl);
            let params = of.params.iter().map(|&x| self.param(&program, x));
            let made = TypeDecl {
                params: params.collect(),
                shape: self.shape(&program, &of.shape, node),
                parents: self.parents(&program, decl, &of.shape, node),
                rule: of.shape.rule().is_some(),
                ..(*self.tables.decl(id)).clone()
            };
            self.tables.set_decl(id, made);
        }
    }

    pub fn decl_node(&self, program: &Program, decl: DeclId) -> Option<At<'a>> {
        let of = &program.decls[decl];
        self.node((of.file, of.node?))
    }

    fn shape(&self, p: &Program, shape: &checked::Shape, node: Option<At<'a>>) -> Shape {
        match shape {
            checked::Shape::Struct { fields, .. } => {
                let written = node.and_then(|x| x.is::<ast::StructDef>());
                let written = written.map_or(&[][..], |x| &x.fields);
                Shape::Struct(self.fields(p, fields, written))
            }
            checked::Shape::Enum { variants } => {
                let all = variants.iter().map(|&x| self.variant(p, x));
                Shape::Enum(all.collect())
            }
            checked::Shape::Distinct {
                inner,
                written_as_parts,
                ..
            } => Shape::Wrapper {
                inner: inner.map(|x| self.ty(p, x)),
                spread: *written_as_parts,
            },
            checked::Shape::Subtype { parents, .. } => match parents.first() {
                Some(&base) => Shape::Subtype(self.ty(p, base)),
                None => Shape::Host,
            },
            checked::Shape::Interface { .. } => Shape::Interface,
            checked::Shape::Unknown | checked::Shape::Host | checked::Shape::Alias { .. } => {
                Shape::Host
            }
        }
    }

    fn fields(
        &self,
        p: &Program,
        fields: &[checked::Field],
        written: &[ast::Syntax<ast::StructField>],
    ) -> Vec<Field> {
        let field = |x: &checked::Field| {
            let name = p.text(x.name);
            let written = written.iter().find(|x| &*x.kind.name == name);
            let written = written.and_then(|x| x.kind.type_annotation.as_deref());
            Field {
                name: name.into(),
                ty: self.ty(p, x.ty),
                written: written.map(|x| type_text(Some(x)).into()),
                default: x.has_default,
            }
        };
        fields.iter().map(field).collect()
    }

    fn variant(&self, p: &Program, decl: DeclId) -> Variant {
        let node = self.decl_node(p, decl);
        let node = node.and_then(|x| x.is::<ast::EnumVariant>());
        let ty = |x: Option<arena::TypeId>| match x {
            Some(x) => self.ty(p, x),
            None => self.tables.ty(Type::Open),
        };
        let payload = match p.meaning(decl) {
            Meaning::Variant(of) => match of.kind {
                VariantKind::Bare => Payload::None,
                VariantKind::Positional => Payload::Value {
                    ty: ty(of.data),
                    spread: of.written_as_parts,
                    written: type_text(node.and_then(|x| x.data_type_expr.as_deref())).into(),
                },
                VariantKind::Struct => {
                    let written = node.map_or(&[][..], |x| &x.fields);
                    Payload::Fields(self.fields(p, &of.fields, written))
                }
                VariantKind::Embedded => Payload::Embedded(ty(of.embedded)),
            },
            _ => Payload::None,
        };
        Variant {
            name: p.text(p.decls[decl].name).into(),
            payload,
        }
    }

    fn parents(
        &self,
        p: &Program,
        decl: DeclId,
        shape: &checked::Shape,
        node: Option<At<'a>>,
    ) -> Vec<Ty> {
        let ty = |x: &arena::TypeId| self.ty(p, *x);
        match shape {
            checked::Shape::Subtype { parents, .. } => parents.iter().map(ty).collect(),
            checked::Shape::Distinct { inner, .. } => {
                // The checker sorts the members of an intersection.
                let def = node.and_then(|x| x.is::<ast::TypeDef>());
                let written = def.and_then(|x| x.inner_type_expr.as_deref());
                let members = match written.map(|x| &x.kind) {
                    Some(ast::TypeKind::ConjunctionType(x)) => &x.members[..],
                    _ => &[],
                };
                let file = p.decls[decl].file;
                let each = members.iter().map(|x| self.written(p, file, x));
                match each.collect::<Result<Vec<_>>>() {
                    Ok(all) if !all.is_empty() => all,
                    _ => inner.iter().map(ty).collect(),
                }
            }
            _ => Vec::new(),
        }
    }

    pub(super) fn set_impls(&self) {
        let program = self.program.borrow();
        for (n, &id) in self.index.impl_ids.iter().enumerate() {
            let (Some(head), of) = (program.head(id), &program.impls[id]) else {
                continue;
            };
            let receiver = self.ty(&program, head.receiver);
            let mut type_params = Vec::new();
            self.open_params(receiver, &mut type_params);
            let interface = of.interface.map(|x| program.text(program.decls[x].name));
            let block = self.node((of.file, of.node));
            let written = block.and_then(|x| x.is::<ast::ImplBlock>());
            let written = written.and_then(|x| x.interface.as_deref());
            let args = head.args.iter().map(|x| match x {
                Some(x) => self.ty(&program, *x),
                None => self.tables.ty(Type::Open),
            });
            let made = Impl {
                interface: interface.map(Str::from),
                written: written.map_or(interface.unwrap_or(""), last_name).into(),
                receiver,
                args: args.collect(),
                apart: program.is_apart(id),
                type_params,
                ..(*self.tables.implementation(ImplId(n as u32))).clone()
            };
            self.tables.set_impl(ImplId(n as u32), made);
        }
    }

    /// The type parameters `ty` names, in the order it names them.
    fn open_params(&self, ty: Ty, out: &mut Vec<Str>) {
        let kind = self.tables.kind(ty);
        match &*kind {
            Type::Param(name) if !out.contains(name) => out.push(name.clone()),
            _ => {}
        }
        for part in kind.parts() {
            self.open_params(part, out);
        }
    }

    pub(super) fn set_functions(&self) {
        let program = self.program.borrow();
        for (n, &decl) in self.index.fn_decls.iter().enumerate() {
            let id = FnId(n as u32);
            let had = self.tables.func(id);
            let made = self.set_function(&program, decl, (*had).clone());
            self.tables.set_fn(id, made);
        }
    }

    fn set_function(&self, p: &Program, decl: DeclId, had: FnDecl) -> FnDecl {
        let node = self.decl_node(p, decl);
        let written = node.and_then(signature);
        let own = own_params(p, decl);
        let mut names: Vec<Str> = Vec::new();
        let (types, ret, host) = match p.meaning(decl) {
            Meaning::Function(of) => {
                let of = p.types.as_func(of.ty);
                let types = of.map_or(&[][..], |x| &x.params);
                (types, of.map(|x| x.ret), had.host)
            }
            Meaning::Member(of) => (&of.params[..], of.ret, of.host),
            _ => return had,
        };
        if written.is_none() {
            names = self.member_names(p, decl);
        }
        let param = |(i, &ty): (usize, &arena::TypeId)| {
            let of = written.and_then(|x| x.params.get(i));
            Param {
                name: match of {
                    Some(x) => (&*x.name).into(),
                    None => names.get(i).cloned().unwrap_or_else(|| "value".into()),
                },
                ty: self.ty(p, ty),
                pos: of.and_then(|x| point(x.pos)).unwrap_or_default(),
                default: of.is_some_and(|x| x.default.is_some()),
            }
        };
        let answers = written.and_then(|x| x.answers);
        let export = node.and_then(|x| x.is::<ast::FuncDef>());
        let made = self.made(p, decl);
        FnDecl {
            params: types.iter().enumerate().map(param).collect(),
            result: ret.map_or_else(|| self.tables.ty(Type::Unit), |x| self.ty(p, x)),
            type_params: self.in_order(p, decl, own),
            reads: p.reads(decl).iter().map(|&x| self.param(p, x)).collect(),
            host: host && made.is_none(),
            export: export.is_some_and(|x| x.export),
            answers: answers.map_or(had.pos, |x| place(&x.head).pos),
            // No text holds one that the checker made for a type.
            pos: match p.decls[decl].node {
                Some(_) => had.pos,
                None => Point::MADE,
            },
            made,
            ..had
        }
    }

    /// `own`, the type parameters of `decl` itself. Those of an impl's
    /// function are in the order of the interface's, which a row of it has.
    fn in_order(&self, p: &Program, decl: DeclId, mut own: Vec<ParamId>) -> Vec<Str> {
        let of = &p.decls[decl];
        let table = of
            .node
            .and_then(|x| p.elaboration.implements.get(&(of.file, x)));
        if let Some(table) = table {
            own.sort_by_key(|x| table.params.iter().position(|y| y.1 == *x));
        }
        own.iter().map(|&x| self.param(p, x)).collect()
    }

    /// The names an interface gives the parameters of a function that no text
    /// writes.
    fn member_names(&self, p: &Program, decl: DeclId) -> Vec<Str> {
        let of = &p.decls[decl];
        let interface = of.holder.and_then(|x| p.impls[x].interface);
        let member = interface.and_then(|x| p.members.get(&(x, of.name)));
        let member = member.and_then(|&x| p.member(x));
        let names = member.map_or(&[][..], |x| &x.param_names);
        let name = |x: &Option<_>| x.map_or("_", |x| p.text(x)).into();
        names.iter().map(name).collect()
    }

    pub(super) fn set_onces(&self) {
        let program = self.program.borrow();
        for (n, &decl) in self.index.once_decls.iter().enumerate() {
            let id = OnceId(n as u32);
            let Meaning::Once(ty) = *program.meaning(decl) else {
                continue;
            };
            let made = Once {
                ty: self.ty(&program, ty),
                made: self.made(&program, decl),
                ..(*self.tables.once(id)).clone()
            };
            self.tables.set_once(id, made);
        }
    }

    /// What `decl` does, where no text holds it.
    fn made(&self, p: &Program, decl: DeclId) -> Option<Made> {
        let of = &p.decls[decl];
        if let Some(given) = p.given.get(&decl) {
            return self.given(p, decl, given);
        }
        let id = of.holder.filter(|_| of.node.is_none())?;
        let interface = p.impls[id].interface.and_then(|x| p.known.item(x));
        let rename = || match p.made.get(&id) {
            Some(made::Made::Parts { case: Some(case) }) => {
                let name = p.text(p.decls[*case].name);
                match name.rsplit('.').next() {
                    Some("Camel") => Rename::Camel,
                    Some("Pascal") => Rename::Pascal,
                    Some("Kebab") => Rename::Kebab,
                    Some("ScreamingSnake") => Rename::ScreamingSnake,
                    _ => Rename::Snake,
                }
            }
            _ => Rename::Snake,
        };
        Some(match (p.impls[id].origin, interface) {
            (ImplOrigin::NameOnlyDebug, _) => Made::NameOnly,
            (ImplOrigin::OwnOptionFrom | ImplOrigin::OptionFrom, _) => Made::OptionFrom,
            (ImplOrigin::Derive, Some(Item::Comparable)) => Made::Compare,
            (ImplOrigin::Derive, Some(Item::ToJson)) => Made::ToJson(rename()),
            (ImplOrigin::Derive, Some(Item::FromJson)) => Made::FromJson(rename()),
            (ImplOrigin::Derive, Some(Item::Variants)) => Made::Variants,
            _ => return None,
        })
    }

    fn given(&self, p: &Program, decl: DeclId, given: &Given) -> Option<Made> {
        let of = &p.decls[decl];
        Some(match given {
            Given::Phrase { name, table, takes } => Made::Phrase {
                span: self.decl_node(p, decl).and_then(|x| place(x.head).span),
                name: (&**name).into(),
                table: (&**table).into(),
                arguments: takes.iter().map(|x| x.function().into()).collect(),
            },
            Given::Noun { name, table } => Made::Noun {
                name: (&**name).into(),
                table: (&**table).into(),
            },
            // The loader has no SHA-256, so the reader has no body for it.
            Given::Embed { files, .. } if files.iter().any(|x| x.sum.is_empty()) => return None,
            Given::Embed { files, missing } => Made::Embed {
                files: files.iter().map(embedded).collect(),
                missing: missing.iter().map(|x| (&**x).into()).collect(),
            },
            Given::Host { .. } if &*self.sources[of.file].package == "std" => return None,
            Given::Host { crosses } => Made::Host {
                no_json: match crosses {
                    Some(why) => why.message(p).into(),
                    None => "".into(),
                },
            },
        })
    }
}

/// The type parameters a function has itself, without those of what holds it.
pub fn own_params(p: &Program, decl: DeclId) -> Vec<ParamId> {
    match p.meaning(decl) {
        Meaning::Function(of) => {
            // A function in a type's body has the type's parameters as its own.
            let block = p.decls[decl].holder;
            let block = block.filter(|&x| p.impls[x].interface.is_some());
            let around = block.and_then(|x| p.head(x));
            let around = around.map_or(&[][..], |x| &x.params);
            let own = of.params.iter().filter(|x| !around.contains(x));
            own.copied().collect()
        }
        Meaning::Member(of) => of.type_params.clone(),
        _ => Vec::new(),
    }
}

fn embedded(x: &made::Embedded) -> Embedded {
    Embedded {
        path: (&*x.path).into(),
        source: (&*x.source).into(),
        size: i64::try_from(x.size).unwrap_or(i64::MAX),
        sum: (&*x.sum).into(),
    }
}

fn add_once(
    t: &Tables,
    index: &mut Index<'_>,
    (id, of): (DeclId, &checked::Decl),
    name: Str,
    path: Str,
    open: Ty,
) {
    let once = t.add_once(Once {
        name,
        path,
        file: FileId(of.file.index() as u32),
        pos: point(of.pos).unwrap_or(Point::MADE),
        ty: open,
        made: None,
    });
    index.onces.insert(id, once);
    index.once_decls.push(id);
}

/// The name of an impl by what it is written for.
fn owner(p: &Program, nodes: &Nodes<'_>, of: &checked::Impl) -> String {
    let block = nodes.get(&of.node).and_then(|x| x.is::<ast::ImplBlock>());
    if let Some(block) = block {
        let receiver = type_text(block.receiver.as_deref());
        return match block.interface.as_deref() {
            None => receiver,
            interface => format!("impl {} for {receiver}", type_text(interface)),
        };
    }
    let name = |x: Option<DeclId>| x.map_or("_", |x| p.text(p.decls[x].name));
    let params = of.receiver.and_then(|x| p.type_decl(x));
    let params = params.map_or(&[][..], |x| &x.params).iter();
    let params: Vec<&str> = params.map(|&x| p.text(p.types.params[x].name)).collect();
    let receiver = match params.is_empty() {
        true => name(of.receiver).to_string(),
        false => format!("{}<{}>", name(of.receiver), params.join(", ")),
    };
    match of.origin {
        ImplOrigin::TypeBody | ImplOrigin::OwnOptionFrom => receiver,
        ImplOrigin::OptionFrom => {
            format!(
                "impl OptionFrom<base({})> for {receiver}",
                name(of.receiver)
            )
        }
        _ => format!("impl {} for {receiver}", name(of.interface)),
    }
}
