//! What has a body: functions, `once`s, defaults, rules and tests.

use super::unfit::Place;
use nomi_syntax::ast::{
    AttachedTest, Block, EnumVariant, Head, ImplBlock, Node, NodeKind, Param, Span, StructField,
    Syntax,
};
use nomi_syntax::parser::MAX_DEPTH;
use nomi_syntax::token::Pos;

use crate::arena::{DeclId, FileId, ImplId, ParamId, TypeId};
use crate::coherence;
use crate::declare::annotation::Env;
use crate::declare::Part;
use crate::diagnostic::{Diagnostic, Matched, Problem};
use crate::exit::Closed;
use crate::infer::Mode;
use crate::known::Item;
use crate::misfit::Misfit;
use crate::names::Name;
use crate::program::{
    self, Field, FrameStart, ImplOrigin, LocalKind, Meaning, Member, Shape, Untyped,
};
use crate::rules;
use crate::rules::decls::Misdeclared;
use crate::rules::onces::Cyclic;
use crate::rules::resources::Closer;
use crate::types::{FuncType, TypeKind};

use super::syntax::path_text;
use super::{upto, Body, Boundary, Checker, Frame, Ty};
use crate::related::Beside;
use crate::source::Extent;

/// Where a block's value is said not to fit, and the value: at `whole` when
/// the value is on several lines or there is none.
fn ends_with(block: &Block, whole: Pos) -> Place<'_> {
    let Some(last) = block.stmts.last() else {
        return Extent::from(whole).into();
    };
    let last = match &last.kind {
        NodeKind::ExprStmt(x) => &x.expr,
        _ => last,
    };
    let at = Extent::from(last);
    let at = match at.start.line == at.end.line {
        true => at,
        false => whole.into(),
    };
    (at, last).into()
}

/// What a `where` asks of some type parameters.
type Wheres<'w> = &'w [(ParamId, Box<[TypeId]>)];

impl<'a> Checker<'_, 'a> {
    pub(super) fn files(&mut self, files: &[FileId]) -> Vec<usize> {
        let sources = self.declared.sources;
        let mut ends = Vec::new();
        for &file in files {
            if sources.is_stopped() {
                break;
            }
            rules::text(self.declared, file);
            self.declared_types(file);
            for node in &sources[file].tree {
                self.item(file, node);
            }
            for node in &sources[file].tree {
                self.rule_of(file, node);
            }
            rules::statements(self.declared, file);
            rules::resources(self.declared, file);
            rules::starts(self.declared, file);
            rules::keywords::catalogs(self.declared, file);
            rules::repeats(self.declared, file);
            rules::tests(self.declared, file);
            rules::visibility(self.declared, file);
            self.conventions(file);
            rules::instances(self.declared, file);
            let late = std::mem::take(&mut self.late);
            let mut loose = std::mem::take(&mut self.loose);
            let found = &mut self.program().diagnostics;
            if late.is_empty() && !found.iter().any(|x| x.file == file) {
                found.append(&mut loose);
            }
            found.extend(late);
            rules::literals(self.declared, file);
            self.value_names(file);
            rules::unread_batches(self.declared, file);
            rules::iterations(self.declared, file);
            ends.push(self.program().diagnostics.len());
        }
        ends
    }

    /// Checks the bodies in one declaration.
    pub(super) fn item(&mut self, file: FileId, node: &'a Node) {
        let decl = self
            .declared
            .program
            .by_node
            .get(&(file, node.head.id))
            .copied();
        self.type_sees_params(file, &node.head, decl);
        match &node.kind {
            NodeKind::FuncDef(x) => {
                if let (Some(decl), Some(body)) = (decl, &x.body) {
                    self.function(&node.head, decl, &x.params, body);
                }
                if let (Some(decl), true) = (decl, x.export) {
                    rules::exports::export(self.declared, file, decl, x);
                }
                self.attached_to(file, node, decl, &x.attached_tests);
            }
            NodeKind::ExternFunc(x) => {
                if let Some(decl) = decl {
                    self.host_function(decl, &x.params);
                    rules::exports::host(self.declared, decl, x);
                }
                self.attached(file, node, &x.attached_tests);
            }
            NodeKind::OnceBinding(x) => {
                if let Some(decl) = decl {
                    self.once(decl, &x.value, x.type_annotation.is_some());
                }
                self.attached(file, node, &x.attached_tests);
            }
            NodeKind::StructDef(x) => {
                if let Some(decl) = decl {
                    self.takes_made_name(file, node, &x.items);
                    self.field_defaults(decl, decl, &x.fields);
                }
                self.attached(file, node, &x.attached_tests);
                if let Some(decl) = decl {
                    self.leaves_app_fields(decl, &x.items);
                }
                self.type_items(file, &x.name, &x.items);
            }
            NodeKind::EnumDef(x) => {
                for variant in &x.variants {
                    if let Some(decl) = decl {
                        self.variant_defaults(file, decl, variant);
                    }
                }
                self.attached(file, node, &x.attached_tests);
                self.type_items(file, &x.name, &x.items);
            }
            NodeKind::TypeDef(x) => {
                self.narrows(file, node, x);
                self.takes_made_name(file, node, &x.items);
                self.attached(file, node, &x.attached_tests);
                self.type_items(file, &x.name, &x.items);
            }
            NodeKind::ExternType(x) => {
                self.attached(file, node, &x.attached_tests);
                self.items(file, &x.items);
            }
            NodeKind::TypeAlias(x) => self.attached(file, node, &x.attached_tests),
            NodeKind::InterfaceDef(x) => {
                for method in &x.methods {
                    let id = (file, method.head.id);
                    if let Some(decl) = self.declared.program.by_node.get(&id).copied() {
                        let body = method.kind.body.as_deref();
                        self.default_body(&method.head, decl, &method.kind.params, body);
                    }
                }
                self.attached(file, node, &x.attached_tests);
            }
            NodeKind::ImplBlock(x) => {
                self.attached(file, node, &x.attached_tests);
                let header = self.declared.headers.remove(&(file, node.head.id));
                let header = header.unwrap_or_default();
                // What the receiver lacks comes after the interface.
                let receiver = x.receiver.as_ref().map(|x| x.head.pos);
                let named = header.iter().all(|x| Some(x.pos) >= receiver);
                self.may_implement(file, node, x);
                self.program().diagnostics.extend(header);
                self.impl_sees_params(file, &node.head, x);
                coherence::overlaps(self.declared, file, node);
                self.items(file, &x.items);
                if named {
                    let env = self.declared.file_env(file);
                    self.conforms(env, node, x);
                }
            }
            NodeKind::ImplConformance(x) => {
                self.derived_hash(file, node, x);
                self.attached(file, node, &x.attached_tests);
            }
            NodeKind::TestDecl(x) => {
                let env = self.declared.file_env(file);
                self.in_body(env, |c| {
                    let unit = c.unit();
                    c.test(node.head.id, x, unit);
                });
            }
            NodeKind::KeywordDecl(x) => {
                rules::keywords::worded(self.declared, file, node, x);
                if let Some(decl) = decl.filter(|_| x.has_params) {
                    self.host_function(decl, &x.params);
                }
            }
            // Its files are found before any body is checked.
            NodeKind::EmbedDecl(_) => {}
            _ => self.loose_statement(file, node),
        }
    }

    /// Checks what `decl` holds that the builder reads: what
    /// [`Checker::item`] does, without the tests above it and what is only to
    /// report. A declaration in a block is a part of the body around it.
    pub(super) fn left_body(&mut self, decl: DeclId) {
        let file = self.program().decls[decl].file;
        match self.declared.part(decl) {
            Some(Part::Node(node)) => {
                match &node.kind {
                    NodeKind::FuncDef(x) => {
                        if let Some(body) = &x.body {
                            self.function(&node.head, decl, &x.params, body);
                        }
                    }
                    NodeKind::ExternFunc(x) => self.host_function(decl, &x.params),
                    NodeKind::OnceBinding(x) => {
                        self.once(decl, &x.value, x.type_annotation.is_some());
                    }
                    NodeKind::StructDef(x) => self.field_defaults(decl, decl, &x.fields),
                    NodeKind::EnumDef(x) => {
                        for variant in &x.variants {
                            self.variant_defaults(file, decl, variant);
                        }
                    }
                    _ => {}
                }
                self.rule_of(file, node);
            }
            Some(Part::Method(x)) => {
                let body = x.kind.body.as_deref();
                self.default_body(&x.head, decl, &x.kind.params, body);
            }
            Some(Part::Variant(_)) | None => {}
        }
    }

    /// Notes how the functions of each impl in the files left stand for its
    /// interface's, where one of those has type parameters.
    pub(super) fn left_impls(&mut self) {
        for id in self.program().impls.ids().collect::<Vec<_>>() {
            let of = &self.declared.program.impls[id];
            let (file, node) = (of.file, of.node);
            let is_block = of.origin == ImplOrigin::Block;
            if !is_block || !self.kept.left.contains(&file) || !self.has_generic(id) {
                continue;
            }
            let of = self.declared.sources[file].tree.iter();
            let Some(node) = of.into_iter().find(|x| x.head.id == node) else {
                continue;
            };
            if let NodeKind::ImplBlock(x) = &node.kind {
                let env = self.declared.file_env(file);
                self.conforms(env, node, x);
            }
        }
    }

    /// Whether `id` is of an interface with a function that has type
    /// parameters.
    fn has_generic(&self, id: ImplId) -> bool {
        let program = &self.declared.program;
        let interface = program.impls[id].interface;
        let of = interface.and_then(|x| program.type_decl(x));
        let Some(Shape::Interface { members, .. }) = of.map(|x| &x.shape) else {
            return false;
        };
        let mut members = members.iter().filter_map(|&x| program.member(x));
        members.any(|x| !x.type_params.is_empty())
    }

    /// The defaults of the fields of `variant`, one of the enum `decl`.
    fn variant_defaults(&mut self, file: FileId, decl: DeclId, variant: &'a Syntax<EnumVariant>) {
        let of = self
            .declared
            .program
            .by_node
            .get(&(file, variant.head.id))
            .copied();
        if let Some(of) = of {
            self.field_defaults(decl, of, &variant.kind.fields);
        }
    }

    fn items(&mut self, file: FileId, items: &'a [Node]) {
        for item in items {
            self.item(file, item);
        }
    }

    /// Reports each of `items`, which the struct `owner` declares, that has
    /// the name of a field, when `owner` is an application: `App.port` always
    /// reads the field.
    fn leaves_app_fields(&mut self, owner: DeclId, items: &'a [Node]) {
        if !self.program().apps.contains(&owner) {
            return;
        }
        let whole = self.program().types.named(owner, &[]);
        let fields = self.fields_of(whole).unwrap_or_default();
        for item in items {
            let name = match &item.kind {
                NodeKind::FuncDef(x) => &x.name,
                NodeKind::OnceBinding(x) => &x.name,
                _ => continue,
            };
            if fields.iter().any(|x| self.text(x.name) == &**name) {
                let app = self.text(self.name_of(owner)).into();
                let name = name.clone();
                let what = Misdeclared::HidesAppField { app, name };
                self.problem(item.head.pos, Problem::Misdeclared(what.into()));
            }
        }
    }

    /// Checks what the body of the type `owner` declares, which is nothing the
    /// type has when it is itself declared in a body.
    fn type_items(&mut self, file: FileId, owner: &str, items: &'a [Node]) {
        if !self.body.env.in_body {
            return self.items(file, items);
        }
        for item in items {
            let name = match &item.kind {
                NodeKind::FuncDef(x) => &x.name,
                NodeKind::ExternFunc(x) => &x.name,
                NodeKind::OnceBinding(x) => &x.name,
                _ => continue,
            };
            let what = Misdeclared::ItemInBody {
                owner: owner.into(),
                name: name.clone(),
            };
            let at = item.head.span.start;
            self.problem(at, Problem::Misdeclared(what.into()));
        }
    }

    /// Checks a declaration written in a block, whose names are the block's.
    pub(super) fn nested(&mut self, node: &'a Node) {
        let file = self.file();
        let decl = self.declared.program.by_node.get(&(file, node.head.id));
        if let Some(decl) = decl {
            self.later.remove(decl);
        }
        self.item(file, node);
        self.rule_of(file, node);
    }

    /// The tests written above a declaration.
    fn attached(&mut self, file: FileId, node: &Node, tests: &'a [Syntax<AttachedTest>]) {
        self.attached_to(file, node, None, tests);
    }

    /// The tests written above `decl`, which see what is declared beside it.
    fn attached_to(
        &mut self,
        file: FileId,
        node: &Node,
        decl: Option<DeclId>,
        tests: &'a [Syntax<AttachedTest>],
    ) {
        for test in tests {
            let mut env = self.declared.file_env(file);
            if let Some(decl) = decl {
                env.scope = self.program().decls[decl].scope;
            }
            self.in_body(env, |c| {
                c.body.boundary = Boundary::Attached(node.head.id);
                c.block(&test.kind.body, None);
            });
        }
    }

    /// The names a function's body sees.
    fn function_env(&self, decl: DeclId, params: &[ParamId]) -> Env {
        let mut env = self.declared.outer_env(decl);
        self.declared.add_params(&mut env, params);
        env.function = Some(decl);
        env
    }

    /// Runs `check` with each type parameter also implementing what a `where`
    /// asks of it.
    fn with_bounds<T>(&mut self, wheres: Wheres<'_>, check: impl FnOnce(&mut Self) -> T) -> T {
        let mut before = Vec::new();
        for (param, bounds) in wheres {
            let of = &mut self.program().types.params[*param].bounds;
            before.push((*param, of.clone()));
            of.extend(bounds.iter().copied());
        }
        let result = check(self);
        for (param, bounds) in before.into_iter().rev() {
            self.program().types.params[param].bounds = bounds;
        }
        result
    }

    /// Checks the function `decl` with `check`: one written in a block as a
    /// part of the body around it, whose locals it reads, and any other as a
    /// body of its own.
    fn in_named(
        &mut self,
        decl: DeclId,
        mut env: Env,
        within: Span,
        check: impl FnOnce(&mut Self),
    ) {
        let scope = self.program().decls[decl].scope;
        let mut frames = self.body.frames.iter();
        if !frames.any(|x| matches!(*x, Frame::Block(id) if id == scope)) {
            self.in_body(env, |c| {
                c.body.function = Some(decl);
                c.in_scope(within, None, check);
            });
            return;
        }
        let mut params = self.body.env.params.clone();
        params.append(&mut env.params);
        let mut body = Body::new(Env {
            params,
            function: self.body.env.function,
            ..env
        });
        body.function = self.body.function;
        body.interface = self.body.interface;
        body.member = self.body.member;
        body.take(&mut self.body);
        let mut outer = std::mem::replace(&mut self.body, body);
        self.in_scope(within, None, check);
        outer.take(&mut self.body);
        self.body = outer;
    }

    /// Notes that the declaration of a type sees its type parameters, and an
    /// interface's its `self`.
    fn type_sees_params(&mut self, file: FileId, node: &Head, decl: Option<DeclId>) {
        let Some(of) = decl.and_then(|x| self.program().type_decl(x)) else {
            return;
        };
        let mut params = of.params.clone();
        if let Shape::Interface { self_param, .. } = of.shape {
            params.push(self_param);
        }
        self.sees_params(file, node, node.span.end, &params);
    }

    /// Notes that an impl's block sees its type parameters.
    fn impl_sees_params(&mut self, file: FileId, node: &Head, x: &ImplBlock) {
        let items = x.items.iter().map(|x| (file, x.head.id));
        let decl = items
            .filter_map(|x| self.declared.program.by_node.get(&x))
            .next();
        let holder = decl.and_then(|&x| self.declared.program.decls[x].holder);
        let head = holder.and_then(|x| self.declared.program.head(x));
        let params = head.map_or(Vec::new(), |x| x.params.clone());
        self.sees_params(file, node, x.end, &params);
    }

    /// Notes that the declaration `node`, which goes on to `end`, sees the
    /// type parameters `params`.
    fn sees_params(&mut self, file: FileId, node: &Head, end: Pos, params: &[ParamId]) {
        if params.is_empty() {
            return;
        }
        let (pos, depth) = (node.pos, 0);
        let frame = program::Frame {
            end,
            names: Vec::new(),
            params: params.to_vec(),
            block: None,
        };
        let frames = self.program().frames.entry(file).or_default();
        frames.insert(FrameStart { pos, depth }, frame);
    }

    fn function(
        &mut self,
        node: &Head,
        decl: DeclId,
        params: &'a [Param],
        body: &'a Syntax<Block>,
    ) {
        let Meaning::Function(of) = self.program().meaning(decl).clone() else {
            return;
        };
        let Some(ty) = self.program().types.as_func(of.ty).cloned() else {
            return;
        };
        let within = upto(&body.head, body.kind.end);
        let file = self.program().decls[decl].file;
        self.sees_params(file, node, within.end, &of.params);
        let env = self.function_env(decl, &[of.unnamed, of.params].concat());
        self.with_bounds(&ty.wheres.clone(), |c| {
            c.in_named(decl, env, within, |c| {
                let at = c.program().decls[decl].pos;
                let at = ends_with(&body.kind, at);
                c.signature_and_body(decl, params, &ty, |c| c.returning_block(body), at);
            });
        });
    }

    /// Checks the defaults of the parameters and then the body, whose value
    /// is what the function returns.
    fn signature_and_body(
        &mut self,
        decl: DeclId,
        params: &'a [Param],
        ty: &FuncType,
        body: impl FnOnce(&mut Self) -> Ty,
        at: Place<'a>,
    ) {
        self.params(decl, params, &ty.params);
        self.body.boundary = Boundary::Function(decl);
        self.body.ret = Some(ty.ret).filter(|&x| *self.kind(x) != TypeKind::Unknown);
        if let (Some(have), Some(want)) = (body(self), self.body.ret) {
            if !self.assignable(want, have) && !self.fits(want, have) {
                let (want, have) = (self.told(want), self.told(have));
                if self.is_refused(want) || self.is_refused(have) {
                    return;
                }
                let what = Misfit::from("return type mismatch");
                let problem = Problem::Mismatch {
                    what: what.clone(),
                    want,
                    have,
                };
                let mut found = Diagnostic::new(self.file(), at.at, problem);
                found.help = self.unfit(&what, at.node, want, have);
                if let Some(ret) = self.declared.written_return(decl) {
                    found = found.beside(self.file(), Extent::from(&ret.head), Beside::Returns);
                }
                self.program().diagnostics.push(found);
            }
        }
    }

    /// Defines a function's parameters and checks their defaults.
    fn params(&mut self, decl: DeclId, params: &'a [Param], types: &[TypeId]) {
        let known = |c: &Self, i: usize| {
            let ty = types.get(i).copied();
            ty.filter(|&x| *c.kind(x) != TypeKind::Unknown)
        };
        for (i, param) in params.iter().enumerate() {
            if param.destructure.is_none() {
                let name = if param.type_only { "_" } else { &param.name };
                let ty = known(self, i);
                self.define(name, param.pos, LocalKind::Param, ty);
            }
        }
        for (i, param) in params.iter().enumerate() {
            if let Some(pattern) = &param.destructure {
                let ty = known(self, i);
                self.must_match(pattern, ty, Matched::Param);
            }
        }
        for (i, param) in params.iter().enumerate() {
            if let Some(default) = &param.default {
                if self.untold((decl, i), ("parameter", &param.name, param.pos), default) {
                    continue;
                }
            }
            if let (Some(default), Some(ty)) = (&param.default, known(self, i)) {
                let label = self.param_label(param);
                let place = Closed::Param(label.clone());
                self.default_value(default, ty, param.pos, place, Misfit::Default(label));
            }
        }
    }

    pub(super) fn default_value(
        &mut self,
        default: &'a Node,
        ty: TypeId,
        pos: Pos,
        place: Closed,
        what: Misfit,
    ) {
        if let Some(have) = self.closed_to(place, |c| c.expr_as(default, ty)) {
            if !self.fits(ty, have) {
                self.mismatch(what, pos, ty, have);
            }
        }
    }

    /// A parameter as a message names it.
    pub(super) fn param_label(&mut self, param: &'a Param) -> Box<str> {
        let text = self.param_text(param);
        match param.destructure.is_none() && !param.type_only {
            true => format!("parameter '{text}'").into(),
            false => format!("parameter `{text}`").into(),
        }
    }

    fn host_function(&mut self, decl: DeclId, params: &'a [Param]) {
        let Meaning::Function(of) = self.program().meaning(decl).clone() else {
            return;
        };
        let Some(ty) = self.program().types.as_func(of.ty).cloned() else {
            return;
        };
        let env = self.function_env(decl, &[of.unnamed, of.params].concat());
        self.in_body(env, |c| c.params(decl, params, &ty.params));
    }

    /// The body an interface gives one of its functions.
    fn default_body(
        &mut self,
        node: &Head,
        decl: DeclId,
        params: &'a [Param],
        body: Option<&'a Node>,
    ) {
        let Meaning::Member(member) = self.program().meaning(decl).clone() else {
            return;
        };
        let Some(interface) = self.program().decls[decl].parent else {
            return;
        };
        let Some(of) = self.program().type_decl(interface).cloned() else {
            return;
        };
        let Shape::Interface { self_param, .. } = of.shape else {
            return;
        };
        let mut own = of.params;
        own.push(self_param);
        own.extend(&member.type_params);
        let env = self.function_env(interface, &own);
        let ty = FuncType {
            params: member.params.clone().into(),
            ret: match member.ret {
                Some(ret) => ret,
                None => self.unit(),
            },
            defaults: 0,
            wheres: Box::default(),
        };
        let Some(body) = body else {
            self.in_body(env, |c| c.params(decl, params, &ty.params));
            return;
        };
        let within = match &body.kind {
            NodeKind::Block(x) => upto(&body.head, x.end),
            _ => body.head.span,
        };
        let file = self.program().decls[decl].file;
        self.sees_params(file, node, within.end, &member.type_params);
        let on_self = self.self_bounds(interface, self_param, &member);
        self.with_bounds(&on_self, |c| {
            c.in_body(env, |c| {
                c.body.interface = Some((interface, self_param));
                c.body.member = Some(decl);
                let check = |c: &mut Self| match &body.kind {
                    NodeKind::Block(_) => c.returning_node(body),
                    _ => c.expr(body),
                };
                let at = match &body.kind {
                    NodeKind::Block(x) => ends_with(x, c.program().decls[decl].pos),
                    _ => body.into(),
                };
                c.in_scope(within, None, |c| {
                    c.signature_and_body(decl, params, &ty, check, at);
                });
            });
        });
    }

    /// What the `self` of a default body implements: its own interface, and
    /// what the function's `where` asks.
    fn self_bounds(
        &mut self,
        interface: DeclId,
        self_param: ParamId,
        member: &Member,
    ) -> Vec<(ParamId, Box<[TypeId]>)> {
        let params = self
            .program()
            .type_decl(interface)
            .map(|x| x.params.clone());
        let args = self.program().types.params_of(&params.unwrap_or_default());
        let own = self.program().types.named(interface, &args);
        let mut bounds = vec![own];
        bounds.extend(&member.self_bounds);
        let mut out = vec![(self_param, bounds.into())];
        out.extend(member.wheres.iter().cloned());
        out
    }

    fn returning_node(&mut self, node: &'a Node) -> Ty {
        let want = self.body.ret;
        self.block_node(node, want)
    }

    // `once`.

    fn once(&mut self, decl: DeclId, value: &'a Node, annotated: bool) {
        if !annotated {
            self.once_type(decl);
            if let Some(why) = self.kept.loops.get(&decl).cloned() {
                let pos = self.program().decls[decl].pos;
                self.problem(pos, Problem::Cyclic(why));
            }
            return;
        }
        let &Meaning::Once(ty) = self.program().meaning(decl) else {
            return;
        };
        let env = self.once_env(decl);
        let place = Closed::Once(self.name_of(decl));
        self.in_body(env, |c| {
            if let Some(have) = c.closed_to(place, |c| c.expr_as(value, ty)) {
                c.must_fit("type mismatch", value, ty, have);
            }
        });
    }

    fn once_env(&self, decl: DeclId) -> Env {
        self.declared.outer_env(decl)
    }

    /// The type of a `once`, which its value says when nothing is written.
    pub(super) fn once_type(&mut self, decl: DeclId) -> Ty {
        let &Meaning::Once(ty) = self.program().meaning(decl) else {
            return None;
        };
        if *self.kind(ty) != TypeKind::Unknown {
            return Some(ty);
        }
        if let Some(at) = self.working.iter().position(|x| *x == decl) {
            let ring: Vec<Name> = self.working[at..]
                .iter()
                .map(|x| self.name_of(*x))
                .collect();
            for (i, &once) in self.working[at..].iter().enumerate() {
                let through = ring[i..].iter().chain(&ring[..=i]).cloned().collect();
                let name = self.name_of(once);
                let why = Cyclic::Type { name, through };
                self.kept.loops.entry(once).or_insert(why);
            }
            return None;
        }
        if self.depth > MAX_DEPTH {
            let name = self.name_of(decl);
            self.kept.loops.entry(decl).or_insert(Cyclic::Deep { name });
        }
        if let Some(Cyclic::Deep { .. }) = self.kept.loops.get(&decl) {
            return None;
        }
        if !self.kept.typed.insert(decl) {
            return None;
        }
        let Some(Part::Node(node)) = self.declared.part(decl) else {
            return None;
        };
        let NodeKind::OnceBinding(x) = &node.kind else {
            return None;
        };
        if x.type_annotation.is_some() {
            return None;
        }
        self.working.push(decl);
        let env = self.once_env(decl);
        let ty = self.in_body(env, |c| {
            let place = Closed::Once(c.name_of(decl));
            let ty = c.closed_to(place, |c| c.expr(&x.value));
            c.decided(node.head.pos, &x.name, ty);
            let ty = c.once_range_type(&x.value, ty?);
            // What is reported to be open is known to no use of it.
            if c.wholly_open(ty) {
                let ty = c.resolved(ty);
                return Some(c.program().types.map(ty, &mut |types, x| {
                    matches!(types.kind(x), TypeKind::Var(_)).then(|| types.unknown())
                }));
            }
            Some(c.closed(ty))
        });
        self.working.pop();
        self.program().set_meaning(decl, Meaning::Once(ty?));
        ty
    }

    // Defaults.

    /// Types what the declaration stage left to a value: `once`s, and
    /// parameters and fields with a default alone.
    ///
    /// A default may read what takes its type from another, so those that
    /// have none are tried again while one is found.
    pub(super) fn untyped(&mut self) {
        let mut left = self.program().untyped.clone();
        left.retain(|x| self.program().is_new(x.decl));
        loop {
            let count = left.len();
            left.retain(|&x| !self.type_default(x));
            if left.is_empty() || left.len() == count {
                break;
            }
        }
        self.kept.untold.extend(left);
    }

    /// Gives the place `of` the type of its value. False when the value
    /// alone has none.
    fn type_default(&mut self, of: Untyped) -> bool {
        if let Meaning::Once(_) = self.program().meaning(of.decl) {
            self.once_type(of.decl);
            return true;
        }
        let Some(default) = self.default_of(of.decl, of.slot) else {
            return true;
        };
        let env = self.declared.outer_env(of.decl);
        let before = self.program().diagnostics.len();
        let ty = self.in_body(env, |c| {
            c.params_before(of.decl, of.slot);
            let ty = c.expr(default).map(|x| c.resolved(x));
            ty.filter(|&x| !c.open(x) && !c.is_untyped(x))
        });
        // The declaration's own check says what is wrong with the value.
        self.program().diagnostics.truncate(before);
        if let Some(ty) = ty {
            self.fill_default(of.decl, of.slot, ty);
        }
        ty.is_some()
    }

    /// Whether `ty` holds the type of a place that has none yet.
    fn is_untyped(&mut self, ty: TypeId) -> bool {
        self.any_part(ty, |_, kind| *kind == TypeKind::Unknown)
    }

    /// Reports the place at `slot` of `decl`, a `what` at `pos`, when its
    /// `default` alone does not tell its type.
    fn untold(
        &mut self,
        (decl, slot): (DeclId, usize),
        (what, name, pos): (&'static str, &str, Pos),
        default: &'a Node,
    ) -> bool {
        if !self.kept.untold.contains(&Untyped { decl, slot }) {
            return false;
        }
        let before = self.program().diagnostics.len();
        let ty = self.expr(default);
        let told = self.program().diagnostics.len() > before;
        self.program().diagnostics.truncate(before);
        let untyped = ty.is_none_or(|x| self.is_untyped(x));
        let depends = untyped && !told;
        let ty = ty.filter(|_| !untyped).map(|x| self.resolved(x));
        let text = self.written(default);
        let name = name.into();
        let what = Misdeclared::Untold {
            what,
            name,
            text,
            ty,
            depends,
        };
        self.problem(pos, Problem::Misdeclared(what.into()));
        true
    }

    /// Works out what releases and commits the values of each type.
    pub(super) fn closings(&mut self) {
        let mut found: Vec<(DeclId, bool, Closer)> = Vec::new();
        for id in self.program().new_impls() {
            let program = self.program();
            let of = &program.impls[id];
            let (Some(ty), Some(interface)) = (of.receiver, of.interface) else {
                continue;
            };
            let commits = program.known.is(interface, Item::Commit);
            let closes = commits || program.known.is(interface, Item::Release);
            if closes && of.origin == ImplOrigin::Block {
                for own in of.items.clone() {
                    found.push((ty, commits, self.closer(ty, own)));
                }
            }
        }
        for (ty, commits, closer) in found {
            let closing = self.program().closing.entry(ty).or_default();
            match commits {
                true => closing.commit = Some(closer),
                false => closing.release = Some(closer),
            }
        }
    }

    /// `own`, a function that gives back values of `ty`, with the call its
    /// body is.
    fn closer(&mut self, ty: DeclId, own: DeclId) -> Closer {
        let program = self.program();
        let itself = (program.decls[ty].name, program.decls[own].name);
        let itself = [itself.0, itself.1].map(|x| program.text(x).to_string());
        let mut closer = Closer {
            own,
            calls: None,
            text: itself.join(".").into(),
            bare: false,
        };
        let Some(Part::Node(node)) = self.declared.part(own) else {
            return closer;
        };
        let NodeKind::FuncDef(of) = &node.kind else {
            return closer;
        };
        let stmts = of.body.as_ref().map(|x| &x.kind.stmts[..]);
        let Some([stmt]) = stmts else {
            return closer;
        };
        let call = match &stmt.kind {
            NodeKind::ExprStmt(x) => &x.expr,
            _ => stmt,
        };
        let NodeKind::Call(call) = &call.kind else {
            return closer;
        };
        if let Some(text) = path_text(&call.func) {
            closer.bare = matches!(call.func.kind, NodeKind::Ident(_));
            closer.text = text.into();
        }
        let env = self.declared.outer_env(own);
        closer.calls = self.in_body(env, |c| {
            let before = c.point();
            let callee = c.callee(call, false);
            let decl = callee.ok().and_then(|x| x.decl);
            c.back_to(before);
            decl
        });
        closer
    }

    /// Defines the parameters before the one at `slot`, which its default may
    /// read.
    fn params_before(&mut self, decl: DeclId, slot: usize) {
        let types: Vec<TypeId> = match self.program().meaning(decl).clone() {
            Meaning::Function(x) => match self.program().types.as_func(x.ty) {
                Some(f) => f.params.to_vec(),
                None => return,
            },
            Meaning::Member(x) => x.params,
            _ => return,
        };
        let written = self.written_params(decl).unwrap_or_default();
        for (param, ty) in written.iter().zip(types).take(slot) {
            if param.destructure.is_none() && !param.type_only {
                let ty = self.if_known(ty);
                self.define(&param.name, param.pos, LocalKind::Param, ty);
            }
        }
    }

    pub(super) fn default_of(&self, decl: DeclId, slot: usize) -> Option<&'a Node> {
        if let Some(params) = self.written_params(decl) {
            return params.get(slot)?.default.as_deref();
        }
        self.written_field(decl, slot)?.kind.default.as_deref()
    }

    /// The field at `slot` of a struct or of a variant, as written.
    fn written_field(&self, decl: DeclId, slot: usize) -> Option<&'a Syntax<StructField>> {
        match self.declared.part(decl)? {
            Part::Node(node) => match &node.kind {
                NodeKind::StructDef(x) => x.fields.get(slot),
                _ => None,
            },
            Part::Variant(x) => x.kind.fields.get(slot),
            Part::Method(_) => None,
        }
    }

    /// The name and the place of a field.
    pub(super) fn field_at(&self, of: Untyped) -> Option<(&'a str, Pos)> {
        let field = self.written_field(of.decl, of.slot)?;
        Some((&field.kind.name, field.head.pos))
    }

    /// Gives a parameter or a field of `decl` its default's type.
    fn fill_default(&mut self, decl: DeclId, slot: usize, ty: TypeId) {
        let mut meaning = self.program().meaning(decl).clone();
        let field = |fields: &mut Vec<Field>| {
            if let Some(field) = fields.get_mut(slot) {
                field.ty = ty;
            }
        };
        match &mut meaning {
            Meaning::Function(x) => {
                let Some(mut f) = self.program().types.as_func(x.ty).cloned() else {
                    return;
                };
                if let Some(param) = f.params.get_mut(slot) {
                    *param = ty;
                }
                x.ty = self.program().types.intern(TypeKind::Func(f));
            }
            Meaning::Member(x) => {
                if let Some(param) = x.params.get_mut(slot) {
                    *param = ty;
                }
            }
            Meaning::Variant(x) => {
                field(&mut x.fields);
                let fields = x.fields.iter().map(|x| (x.name, x.ty)).collect();
                let record = self.program().types.intern(TypeKind::Record(fields));
                let whole = self.program().types.as_func(x.ty).map(|x| x.ret);
                if let Some(whole) = whole {
                    x.ty = self.program().types.func(&[record], whole);
                }
            }
            Meaning::Type(x) => {
                if let Shape::Struct { fields, .. } = &mut x.shape {
                    field(fields);
                }
            }
            _ => {}
        }
        self.program().set_meaning(decl, meaning);
    }

    /// The defaults of the fields of a struct, or of a variant of an enum.
    fn field_defaults(&mut self, owner: DeclId, decl: DeclId, fields: &'a [Syntax<StructField>]) {
        if fields.iter().all(|x| x.kind.default.is_none()) {
            return;
        }
        let of = match self.program().meaning(decl) {
            Meaning::Variant(x) => x.fields.clone(),
            Meaning::Type(x) => match &x.shape {
                Shape::Struct { fields, .. } => fields.clone(),
                _ => return,
            },
            _ => return,
        };
        let mut shown = self.text(self.name_of(decl)).to_string();
        let mut holder = self.program().decls[decl].parent;
        while let Some(of) = holder {
            shown = format!("{}.{shown}", self.text(self.name_of(of)));
            holder = self.program().decls[of].parent;
        }
        let shown: Box<str> = shown.into();
        let mut env = self.declared.env(owner);
        let qualifiers = std::mem::take(&mut env.params);
        self.in_body(env, |c| {
            c.body.qualifiers = qualifiers;
            for (slot, (written, field)) in fields.iter().zip(of).enumerate() {
                if let Some(default) = &written.kind.default {
                    let place = ("field", &*written.kind.name, written.head.pos);
                    if c.untold((decl, slot), place, default) {
                        continue;
                    }
                    let (name, owner) = (field.name, shown.clone());
                    let place = Closed::Field {
                        name,
                        owner: owner.clone(),
                    };
                    let what = Misfit::Field { name, owner };
                    c.default_value(default, field.ty, default.head.pos, place, what);
                }
            }
        });
    }

    /// The rule of the type `node` declares, a function from what it is over
    /// to a `Bool`. A file's are checked after its declarations.
    fn rule_of(&mut self, file: FileId, node: &'a Node) {
        let rule = match &node.kind {
            NodeKind::StructDef(x) => &x.rule,
            NodeKind::TypeDef(x) => &x.rule,
            _ => return,
        };
        let decl = self
            .declared
            .program
            .by_node
            .get(&(file, node.head.id))
            .copied();
        let (Some(rule), Some(decl)) = (rule.as_deref(), decl) else {
            return;
        };
        let Some(of) = self.program().type_decl(decl).cloned() else {
            return;
        };
        let args = self.program().types.params_of(&of.params);
        let whole = self.program().types.named(decl, &args);
        let over = match of.shape {
            Shape::Distinct { inner, .. } => inner,
            Shape::Subtype { .. } => {
                let parents = self.program().parents(whole);
                parents.first().copied()
            }
            Shape::Unknown => None,
            _ => Some(whole),
        };
        let env = self.declared.env(decl);
        self.in_body(env, |c| {
            c.body.ruled = Some(decl);
            // Nothing is known of the value a rule over an unknown type reads.
            let (Some(over), Some(bool)) = (over, c.std(Item::Bool, &[])) else {
                return;
            };
            let want = c.program().types.func(&[over], bool);
            if let Some(have) = c.expr_as(rule, want) {
                if !c.attempt(Mode::Assign, want, have) {
                    c.mismatch("type mismatch", rule, want, have);
                }
            }
        });
    }
}
