//! The body of a function, a default, a rule or a test, as the builder
//! reads it: the tree of the text, with what the checker recorded of each
//! node written in it.
//!
//! What a name means, which function a call reaches, what fills each
//! parameter and how a value enters its place are the checker's tables. What
//! the text says by itself is read from the text: where a name can be seen,
//! which parts of a report show their source, and how a literal is written.

use std::cell::Ref;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use nomi_build::body::*;
use nomi_build::input::{
    gap, Checker, Code, FnId, Payload, Point, Result, Shape, Span, Str, Tables, Ty, Type, TypeId,
};
use nomi_check::arena::{self, DeclId};
use nomi_check::made::Given;
use nomi_check::program::Program;
use nomi_syntax::ast::{self, Head, Node, NodeId, NodeKind, Syntax};
use nomi_syntax::shape::{cast, walk, Field, View};
use nomi_syntax::token::Pos;

use crate::cases::{returned, returns_in, Case as TestCase, Runs};
use crate::syntax::{place, point, pos_of, At};
use crate::texts::{self, Texts};
use crate::world::{signature, World};

mod calls;
mod exprs;
mod names;
mod operators;
mod patterns;
mod stmts;

/// Reads one body.
pub struct Reader<'w, 'a> {
    world: &'w World<'a>,
    p: Ref<'w, Program>,
    file: arena::FileId,
    locals: Vec<Local>,
    /// The locals by what the checker calls them, and the functions a body
    /// declares.
    names: HashMap<arena::LocalId, LocalId>,
    functions: HashMap<DeclId, LocalId>,
    /// The names that the choices of an or-pattern bind, which are the same
    /// in each.
    shared: Option<HashMap<String, LocalId>>,
    /// The locals that something reads.
    read: HashSet<LocalId>,
    scopes: Vec<Seen>,
    texts: Texts,
    testing: bool,
    /// What each name of a test was bound to.
    bound: HashMap<LocalId, &'a Node>,
    /// The names that the statements after a binding assert something of.
    asserted: Vec<&'a str>,
}

/// An expression that no report shows and that nothing converts.
fn bare(pos: Point, ty: Ty, kind: ExprKind) -> Expr {
    Expr {
        pos,
        span: None,
        ty,
        steps: Vec::new(),
        shown: None,
        kind,
    }
}

/// The body of `code`.
pub fn body<'a>(world: &World<'a>, code: &Code) -> Result<Body> {
    match code {
        Code::Function(id) => {
            let (mut r, at) = of_decl(world, world.fn_decl(*id))?;
            let params = r.params_of(at, &types(world, *id))?;
            let func = at.is::<ast::FuncDef>().and_then(|x| x.body.as_deref());
            let member = at.is::<ast::InterfaceMethod>();
            let block = match (func, member.and_then(|x| x.body.as_deref())) {
                (Some(body), _) => r.block(body)?,
                (_, Some(body)) => r.whole(body)?,
                _ => return gap("a function with no body"),
            };
            Ok(r.done(params, block))
        }
        Code::Default(id, slot) => {
            let (mut r, at) = of_decl(world, world.fn_decl(*id))?;
            let params = r.params_of(at, &types(world, *id))?;
            let written = signature(at).and_then(|x| x.params.get(*slot));
            let Some(value) = written.and_then(|x| x.default.as_deref()) else {
                return gap("a default with no tree");
            };
            let block = r.alone(value)?;
            // No function is around what it holds.
            let start = pos_of(value);
            for seen in &mut r.scopes {
                seen.alone |= seen.span.start >= start;
            }
            Ok(r.done(params, block))
        }
        Code::FieldDefault(ty, variant, name) => {
            let (file, value) = field_default(world, *ty, variant.as_ref(), name)?;
            let mut r = Reader::new(world, file);
            r.see(value.view(), false);
            // No function is around it, so its text ends no name.
            for seen in &mut r.scopes {
                seen.name = seen.name.map(|_| Point::MADE);
                seen.alone = true;
            }
            let block = r.alone(value)?;
            Ok(r.done(Vec::new(), block))
        }
        Code::Once(id) => {
            let decl = world.once_decl(*id);
            if matches!(
                world.program.borrow().given.get(&decl),
                Some(Given::Embed { .. })
            ) {
                return gap("the SHA-256 of a file that an `embed` holds");
            }
            let (mut r, at) = of_decl(world, decl)?;
            for seen in &mut r.scopes {
                seen.alone = seen.name.is_none();
                seen.name = seen.name.map(|_| Point::MADE);
            }
            let Some(once) = at.is::<ast::OnceBinding>() else {
                return gap("a `once` with no value");
            };
            let block = r.whole(&once.value)?;
            Ok(r.done(Vec::new(), block))
        }
        Code::Rule(id) => {
            let decl = world.type_decl(*id);
            let at = node_of(world, decl)?;
            let rule = match (at.is::<ast::StructDef>(), at.is::<ast::TypeDef>()) {
                (Some(x), _) => x.rule.as_deref(),
                (_, Some(x)) => x.rule.as_deref(),
                _ => None,
            };
            let Some(rule) = rule else {
                return gap("a rule with no tree");
            };
            let file = world.program.borrow().decls[decl].file;
            let mut r = Reader::new(world, file);
            r.see(rule.view(), false);
            let block = r.alone(rule)?;
            Ok(r.done(Vec::new(), block))
        }
        Code::Test(n) => test(world, world.case(*n)?),
        Code::Startup(n) => startup(world, world.startup(*n)?),
    }
}

/// Where a declaration's text is.
fn node_of<'a>(world: &World<'a>, decl: DeclId) -> Result<At<'a>> {
    match world.decl_node(&world.program.borrow(), decl) {
        Some(at) => Ok(at),
        None => gap("a declaration with no text"),
    }
}

fn of_decl<'w, 'a>(world: &'w World<'a>, decl: DeclId) -> Result<(Reader<'w, 'a>, At<'a>)> {
    let at = node_of(world, decl)?;
    let file = world.program.borrow().decls[decl].file;
    let mut r = Reader::new(world, file);
    r.see(View::Node(at.head, at.shape), false);
    Ok((r, at))
}

/// The types of the parameters of a function.
fn types(world: &World<'_>, id: FnId) -> Vec<Ty> {
    let decl = world.tables().func(id);
    decl.params.iter().map(|x| x.ty).collect()
}

fn field_default<'a>(
    world: &World<'a>,
    ty: TypeId,
    variant: Option<&Str>,
    name: &str,
) -> Result<(arena::FileId, &'a Node)> {
    let decl = world.type_decl(ty);
    let at = node_of(world, decl)?;
    let fields = match (at.is::<ast::StructDef>(), at.is::<ast::EnumDef>(), variant) {
        (Some(x), _, None) => &x.fields[..],
        (_, Some(x), Some(variant)) => {
            let found = x.variants.iter().find(|x| *x.kind.name == **variant);
            found.map_or(&[][..], |x| &x.kind.fields)
        }
        _ => &[],
    };
    let field = fields.iter().find(|x| &*x.kind.name == name);
    match field.and_then(|x| x.kind.default.as_deref()) {
        Some(value) => Ok((world.program.borrow().decls[decl].file, value)),
        None => gap("a field's default with no tree"),
    }
}

/// A test, with what its groups do before it.
fn test<'a>(world: &World<'a>, case: &TestCase<'a>) -> Result<Body> {
    let Runs::Block(body) = case.runs else {
        return gap("a test with no body");
    };
    let mut r = Reader::new(world, world.entry_file());
    r.testing = true;
    r.see(body.view(), false);
    r.texts.ends(body.view());
    let mut before = Vec::new();
    before.extend(r.row(case)?);
    for &setup in &case.setups {
        let shown = r.scopes.len();
        // Its own names are seen where the tests are.
        r.see(setup.view(), matches!(setup.kind, NodeKind::Block(_)));
        r.texts.ends(setup.view());
        for seen in r.scopes.iter_mut().skip(shown) {
            seen.alone = seen.name.is_none();
        }
        let block = r.whole(setup)?;
        let ty = match (r.ty(setup.head.id), returned(setup)) {
            (ty, Some(value)) if *r.kind(ty) == Type::Never => r.ty(value.head.id),
            (ty, _) => ty,
        };
        before.push(Before::Setup(Setup {
            block,
            ty,
            returns: !returns_in(setup).is_empty(),
        }));
    }
    if let Some(pattern) = case.context {
        before.push(Before::Context(r.pattern(pattern)?));
    }
    let block = r.block(body)?;
    let body = r.done(Vec::new(), block);
    Ok(Body {
        before,
        in_comment: case.in_comment,
        ..body
    })
}

/// What a group gives its `boot`.
fn startup<'a>(world: &World<'a>, case: &TestCase<'a>) -> Result<Body> {
    let Runs::Value(value) = case.runs else {
        return gap("a `boot` that is given nothing");
    };
    let mut r = Reader::new(world, world.entry_file());
    r.see(value.view(), false);
    let before = r.row(case)?.into_iter().collect();
    let block = r.alone(value)?;
    for seen in &mut r.scopes {
        seen.alone = true;
    }
    let body = r.done(Vec::new(), block);
    Ok(Body { before, ..body })
}

impl<'w, 'a> Reader<'w, 'a> {
    pub fn new(world: &'w World<'a>, file: arena::FileId) -> Self {
        Reader {
            world,
            p: world.program.borrow(),
            file,
            locals: Vec::new(),
            names: HashMap::new(),
            functions: HashMap::new(),
            shared: None,
            read: HashSet::new(),
            scopes: Vec::new(),
            texts: Texts::default(),
            testing: false,
            bound: HashMap::new(),
            asserted: Vec::new(),
        }
    }

    /// Notes what the body reads of its text before it is read: the parts
    /// its names can be seen in, without `view`'s own when `parts` is set,
    /// and what a report shows.
    pub fn see(&mut self, view: View<'_>, parts: bool) {
        let mut texts = std::mem::take(&mut self.texts);
        texts.add(view, &|x| self.is_check(x));
        self.texts = texts;
        let scopes = &mut self.scopes;
        let mut first = true;
        walk(view, &mut |head, shape| {
            let inner = !std::mem::replace(&mut first, false);
            if let (Some(head), true) = (head, inner || !parts) {
                scopes_of(At { head, shape }, inner, scopes);
            }
            true
        });
    }

    pub fn done(self, params: Vec<BodyParam>, block: Block) -> Body {
        Body {
            file: self.world.file_id(self.file),
            locals: self.locals,
            params,
            block,
            before: Vec::new(),
            scopes: self.scopes,
            in_comment: false,
            made: false,
        }
    }

    /// The row of its group's table a test is for.
    fn row(&mut self, case: &TestCase<'a>) -> Result<Option<Before>> {
        let Some(row) = case.row else {
            return Ok(None);
        };
        self.see(row.table.view(), false);
        let rows = self.p.elaboration.rows.get(&(self.file, row.table.head.id));
        let ty = rows.map(|x| self.typed(x.row));
        let value = self.expr(row.value)?;
        let Some(pattern) = row.table.kind.pattern.as_deref() else {
            return gap("a table with no pattern");
        };
        Ok(Some(Before::Row(self.pattern(pattern)?, value, ty)))
    }

    /// A block, or an expression that is a body by itself.
    fn whole(&mut self, node: &'a Node) -> Result<Block> {
        match &node.kind {
            NodeKind::Block(x) => self.stmts(&node.head, x),
            _ => self.alone(node),
        }
    }

    /// A block of one value.
    fn alone(&mut self, node: &'a Node) -> Result<Block> {
        let value = self.expr(node)?;
        let place = place(&node.head);
        Ok(Block {
            pos: place.pos,
            stmts: vec![Stmt {
                pos: place.pos,
                mark: place.start,
                kind: StmtKind::Expr(value),
            }],
        })
    }

    // --- types -------------------------------------------------------------

    fn tables(&self) -> &'w Tables {
        self.world.tables()
    }

    fn typed(&self, ty: arena::TypeId) -> Ty {
        self.world.ty(&self.p, ty)
    }

    /// The type of the expression at `node`.
    fn ty(&self, node: NodeId) -> Ty {
        match self.p.values.get(&(self.file, node)) {
            Some(&ty) => self.typed(ty),
            None => self.tables().ty(Type::Open),
        }
    }

    /// The type's kind, with a subtype seen as its base.
    fn kind(&self, ty: Ty) -> Rc<Type> {
        let t = self.tables();
        t.kind(t.plain(ty))
    }

    /// The type a `ty` holds as its declaration has it, for these arguments.
    fn held(&self, ty: Ty, part: Ty) -> Ty {
        match &*self.kind(ty) {
            Type::Named(decl, args) => {
                let t = self.tables();
                t.substitute(part, &t.args_of(*decl, args))
            }
            _ => part,
        }
    }

    // --- the checks of a load -----------------------------------------------

    /// The literal `node` as its check reads it, a value of `reads`: the
    /// record of the fields of `record` for the struct's own rule, and the
    /// tuple of the arguments for a rule of the tuple a call wraps.
    pub fn site_value(
        &mut self,
        node: &'a Node,
        record: Option<&'a ast::StructLit>,
        reads: Ty,
    ) -> Result<Expr> {
        let place = place(&node.head);
        let (ty, kind) = match (record, &node.kind, &*self.kind(reads)) {
            (Some(lit), ..) => {
                let mut fields = Vec::new();
                for field in &lit.fields {
                    fields.push(((&*field.name).into(), self.expr(&field.value)?));
                }
                (self.record_of(reads), ExprKind::Record(fields))
            }
            (_, NodeKind::Call(x), Type::Tuple(_)) if x.args.len() > 1 => {
                (reads, ExprKind::Tuple(self.exprs(&x.args)?))
            }
            _ => {
                let ty = self.ty(node.head.id);
                return Ok(Expr {
                    steps: Vec::new(),
                    ty,
                    ..self.expr(node)?
                });
            }
        };
        Ok(Expr {
            span: place.span,
            ..bare(place.pos, self.tables().plain(ty), kind)
        })
    }

    /// The record of the fields of the struct `ty`.
    fn record_of(&self, ty: Ty) -> Ty {
        let t = self.tables();
        let kind = self.kind(ty);
        let Type::Named(id, args) = &*kind else {
            return ty;
        };
        let decl = t.decl(*id);
        let Shape::Struct(fields) = &decl.shape else {
            return ty;
        };
        let args = t.args_of(*id, args);
        let fields = fields.iter();
        let fields = fields.map(|x| (x.name.clone(), t.plain(t.substitute(x.ty, &args))));
        let mut fields: Vec<(Str, Ty)> = fields.collect();
        fields.sort_by(|a, b| a.0.cmp(&b.0));
        t.ty(Type::Record(fields.into()))
    }
}

/// Adds the parts of the text that a name bound in the node can be seen in.
fn scopes_of(at: At<'_>, inner: bool, out: &mut Vec<Seen>) {
    let of = place(at.head);
    let mut see = |start: Option<Point>, end: Option<Point>, name| {
        let span = start.zip(end).map(|(start, end)| Span { start, end });
        out.extend(span.map(|span| Seen {
            span,
            name,
            alone: false,
        }));
    };
    let (start, end) = (of.span.map(|x| x.start), of.span.map(|x| x.end));
    if let Some(x) = at.is::<ast::Block>() {
        see(point(at.head.pos).or(of.start), point(x.end), None);
    } else if at.is::<ast::Lambda>().is_some() {
        see(start, end, None);
    } else if at.is::<ast::FuncDef>().is_some() {
        see(start, end, inner.then_some(of.pos));
    } else if let Some(x) = at.is::<ast::Case>() {
        let start = |x: &Syntax<ast::CaseBranch>| place(&x.kind.pattern.head).start;
        let starts: Vec<_> = x.branches.iter().map(start).collect();
        for (i, &start) in starts.iter().enumerate() {
            see(start, starts.get(i + 1).copied().flatten().or(end), None);
        }
    }
}
