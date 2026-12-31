//! A function's body as the builder takes it, from the tree the export holds
//! and what the checker recorded about each node of it.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use nomi_build::body::*;
use nomi_build::input::*;

use super::source::{made, point, split_file, Source};
use super::world::{last_name, At, TestCase, World};
use crate::json::Json;

struct Reader<'w, 'a> {
    world: &'w World<'a>,
    source: &'a Source<'a>,
    locals: Vec<Local>,
    /// The names the body binds, by where they are bound.
    names: HashMap<String, LocalId>,
    /// The names of an `or` pattern, which each alternative binds.
    shared: Option<HashMap<String, LocalId>>,
    read: HashSet<LocalId>,
    /// The type parameters of the functions the body declares.
    generics: HashMap<LocalId, Vec<Str>>,
    scopes: Vec<Seen>,
    /// The interface the body is a default of, as the export writes it: there
    /// it is also what the export writes for `self`.
    own: Option<String>,
    /// It is a test.
    testing: bool,
    /// What the names of a test are bound to, and the texts of the parts of
    /// a pipe that is.
    bound: HashMap<LocalId, &'a Json<'a>>,
    /// The names the statements that follow assert bare.
    asserted: Vec<&'a str>,
    /// What a call through a name for a function leaves to its defaults,
    /// while that function is read.
    filling: Option<&'a Json<'a>>,
    /// The key of the name that stands for a value lowered before.
    looked: &'a str,
}

/// The body of the function `at` declares.
pub fn function<'a>(world: &World<'a>, at: At<'a>, decl: &FnDecl) -> Result<Body> {
    let mut r = Reader::new(world, at).of(decl);
    let types: Vec<Ty> = decl.params.iter().map(|p| p.ty).collect();
    let params = r.params(at.node, &types)?;
    let body = at.node.get("Body");
    if body.is_null() {
        return gap("a function with no body");
    }
    let block = r.block(body)?;
    Ok(r.done(at, params, block))
}

/// The default of the parameter `slot` of the function `at` declares.
pub fn default<'a>(world: &World<'a>, at: At<'a>, decl: &FnDecl, slot: usize) -> Result<Body> {
    let mut r = Reader::new(world, at).of(decl);
    let types: Vec<Ty> = decl.params.iter().map(|p| p.ty).collect();
    let params = r.params(at.node, &types)?;
    let value = at.node.list("Params").get(slot).map(|p| p.get("Default"));
    let Some(value) = value.filter(|v| !v.is_null()) else {
        return gap("a default with no tree");
    };
    let block = r.alone(value)?;
    // No function is around what it holds.
    let start = r.source.place(value).pos;
    for seen in &mut r.scopes {
        seen.alone |= seen.span.start >= start;
    }
    Ok(r.done(at, params, block))
}

/// The rule a type is declared with.
pub fn rule<'a>(world: &World<'a>, at: At<'a>) -> Result<Body> {
    let mut r = Reader::new(world, at);
    let block = r.alone(at.node)?;
    Ok(r.done(at, Vec::new(), block))
}

/// What a `once` works out.
pub fn once<'a>(world: &World<'a>, at: At<'a>) -> Result<Body> {
    let mut r = Reader::new(world, at);
    for seen in &mut r.scopes {
        seen.alone = seen.name.is_none();
        seen.name = seen.name.map(|_| Point::MADE);
    }
    let block = match at.node.get("Body") {
        Json::Null => match at.node.get("Value") {
            block if block.node() == "Block" => r.block(block)?,
            value => r.alone(value)?,
        },
        body => r.block(body)?,
    };
    Ok(r.done(at, Vec::new(), block))
}

/// A test, with what its groups do before it.
pub fn test<'a>(world: &World<'a>, case: &TestCase<'a>) -> Result<Body> {
    let at = At {
        source: case.source,
        node: case.body,
    };
    let mut r = Reader::new(world, at);
    r.testing = true;
    let mut before = Vec::new();
    before.extend(r.row(case)?);
    for &setup in &case.setups {
        let shown = r.scopes.len();
        // Its own names are seen where the tests are.
        match setup.node() {
            "Block" => setup
                .fields()
                .iter()
                .for_each(|(_, part)| r.scopes_in(part, true)),
            _ => r.scopes_in(setup, false),
        }
        for seen in r.scopes.iter_mut().skip(shown) {
            seen.alone = seen.name.is_none();
        }
        let block = match setup.node() {
            "Block" => r.block(setup)?,
            _ => r.alone(setup)?,
        };
        before.push(Before::Setup(Setup {
            block,
            ty: match (r.ty(setup)?, returned(setup)) {
                (ty, Some(value)) if world.is_never(ty) => r.ty(value)?,
                (ty, _) => ty,
            },
            returns: returns(setup),
        }));
    }
    if let Some(pattern) = case.context {
        before.push(Before::Context(r.pattern(pattern)?));
    }
    let block = r.block(case.body)?;
    let body = r.done(at, Vec::new(), block);
    Ok(Body {
        before,
        in_comment: case.in_comment,
        ..body
    })
}

/// Where a [`Site`] is written.
pub struct SiteOf<'a> {
    source: &'a Source<'a>,
    /// The literal, or the declaration of a generic subtype.
    node: &'a Json<'a>,
    /// The record of the fields of the literal, which its own rule reads.
    record: &'a str,
    /// The step of the literal's checks that says what is read, or the rule's.
    step: &'a Json<'a>,
    kind: SiteKind,
}

#[derive(Clone, Copy, PartialEq)]
enum SiteKind {
    Literal,
    Check,
    Rule,
}

/// What a load checks, in the order the Go builder makes it in.
pub fn sites<'a>(world: &World<'a>) -> Vec<SiteOf<'a>> {
    let source = world.user;
    let mut literals = Vec::new();
    let mut rules = Vec::new();
    for (table, out) in [
        ("SubtypeLiterals", &mut literals),
        ("SubtypeRuleChecks", &mut rules),
    ] {
        for (key, row) in source.rows(table) {
            if let Some(node) = source.inner_node(key) {
                let at = source.place(node);
                let span = at.span.map_or((at.pos, at.pos), |s| (s.start, s.end));
                let (file, _) = split_file(key);
                let order = (at.pos.line, at.pos.col, span.1.line, span.1.col);
                out.push(((file, order), node, row));
            }
        }
        out.sort_by(|a, b| a.0.cmp(&b.0));
    }
    let mut out = Vec::new();
    for (_, node, row) in literals {
        let steps = row.list("Steps");
        let read = steps.iter().find(|s| !s.has("Check")).or(steps.first());
        let mut add = |step: &'a Json<'a>, kind| {
            out.push(SiteOf {
                source,
                node,
                record: step.text("Record"),
                step,
                kind,
            })
        };
        if let Some(step) = read.filter(|_| !plain_literal(world, node)) {
            add(step, SiteKind::Literal);
        }
        for step in steps.iter().filter(|s| s.has("Check")) {
            add(step, SiteKind::Check);
        }
    }
    for (_, node, row) in rules {
        if let Some(step) = row.list("Tries").first() {
            out.push(SiteOf {
                source,
                node,
                record: "",
                step,
                kind: SiteKind::Rule,
            });
        }
    }
    out
}

/// Whether a load reads the value of the literal `node` from the tree: a
/// number of its own type, a String or a Bool.
fn plain_literal(world: &World, node: &Json) -> bool {
    let own = |want: Type| {
        let text = world.user.types.get(node.text("at"));
        let ty = text.and_then(|text| world.ty(world.user, text).ok());
        let t = world.tables();
        ty.is_none_or(|ty| *t.kind(t.plain(ty)) == want)
    };
    match node.node() {
        "GroupedExpr" => plain_literal(world, node.get("Expr")),
        "Unary" => node.text("Op") == "-" && plain_literal(world, node.get("Right")),
        "IntLit" => own(Type::Int),
        "FloatLit" => own(Type::Float),
        "StringLit" => true,
        "TypeIdent" => matches!(node.text("Name"), "True" | "False"),
        _ => false,
    }
}

pub fn site<'a>(world: &World<'a>, of: &SiteOf<'a>) -> Result<Site> {
    let at = At {
        source: of.source,
        node: of.node,
    };
    let mut r = Reader::new(world, at);
    let pos = of.source.place(of.node).pos;
    let check = match of.kind {
        SiteKind::Literal => Check::Reads(world.checked(r.typed(of.step.text("Type"))?)?),
        SiteKind::Check => Check::Rules(r.typed(of.step.text("Type"))?),
        SiteKind::Rule => Check::Rules(world.type_over(at, r.typed(of.step.text("Arg"))?)?),
    };
    let reads = match check {
        Check::Reads(ty) => ty,
        Check::Rules(ty) => world.checked(ty)?,
    };
    let value = match of.kind {
        SiteKind::Rule => None,
        _ => Some(r.site_value(of, reads)?),
    };
    let name = match of.kind {
        SiteKind::Rule => format!("subtype rule of {}", of.node.text("Name")),
        SiteKind::Literal => format!("subtype literal at {}:{}", pos.line, pos.col),
        SiteKind::Check => format!("subtype check at {}:{}", pos.line, pos.col),
    };
    let block = Block {
        pos,
        stmts: Vec::new(),
    };
    Ok(Site {
        name: name.into(),
        pos,
        value,
        check,
        body: Rc::new(r.done(at, Vec::new(), block)),
    })
}

/// What a group gives its `boot`.
pub fn startup<'a>(world: &World<'a>, case: &TestCase<'a>) -> Result<Body> {
    let at = At {
        source: case.source,
        node: case.body,
    };
    let mut r = Reader::new(world, at);
    let before = r.row(case)?.into_iter().collect();
    let block = r.alone(case.body)?;
    for seen in &mut r.scopes {
        seen.alone = true;
    }
    let body = r.done(at, Vec::new(), block);
    Ok(Body { before, ..body })
}

/// Whether a `return` in `node` is for it.
fn returns(node: &Json) -> bool {
    match node.node() {
        "Return" => true,
        "Lambda" | "FuncDef" => false,
        _ => {
            node.fields().iter().any(|(_, part)| returns(part)) || node.items().iter().any(returns)
        }
    }
}

/// The first value a `return` in `node` answers for it.
fn returned<'a>(node: &'a Json<'a>) -> Option<&'a Json<'a>> {
    match node.node() {
        "Return" => Some(node.get("Value")).filter(|v| !v.is_null()),
        "Lambda" | "FuncDef" => None,
        _ => {
            let mut parts = node.fields().iter().map(|(_, part)| part);
            let found = parts.find_map(returned);
            found.or_else(|| node.items().iter().find_map(returned))
        }
    }
}

/// Adds the names assertions in `node` are about to `out`.
fn asserted<'a>(node: &'a Json<'a>, out: &mut Vec<&'a str>) {
    let about = match node.node() {
        "Assertion" => node.get("Expr"),
        "PatternDestructure" => node.get("Value"),
        "Call" if node.get("Func").get("Field").text("Name") == "check" => {
            node.list("Args").first().unwrap_or(&Json::Null)
        }
        _ => &Json::Null,
    };
    if about.node() == "Ident" {
        out.push(about.text("Name"));
    }
    for (_, part) in node.fields() {
        asserted(part, out);
    }
    for part in node.items() {
        asserted(part, out);
    }
}

/// The value written at `at`.
pub fn value<'a>(world: &World<'a>, at: At<'a>) -> Result<Body> {
    let mut r = Reader::new(world, at);
    // No function is around it, so its text ends no name.
    for seen in &mut r.scopes {
        seen.name = seen.name.map(|_| Point::MADE);
    }
    let block = r.alone(at.node)?;
    // No function is around what it holds.
    for seen in &mut r.scopes {
        seen.alone = true;
    }
    Ok(r.done(at, Vec::new(), block))
}

impl<'w, 'a> Reader<'w, 'a> {
    fn new(world: &'w World<'a>, at: At<'a>) -> Self {
        let mut r = Reader {
            world,
            source: at.source,
            locals: Vec::new(),
            names: HashMap::new(),
            shared: None,
            read: HashSet::new(),
            generics: HashMap::new(),
            scopes: Vec::new(),
            own: None,
            testing: false,
            bound: HashMap::new(),
            asserted: Vec::new(),
            filling: None,
            looked: "",
        };
        r.scopes_in(at.node, false);
        r
    }

    fn of(mut self, decl: &FnDecl) -> Self {
        self.own = self.world.own(&decl.home);
        self
    }

    /// The type the export writes as `text`.
    fn typed(&self, text: &str) -> Result<Ty> {
        self.world.ty_in(self.source, text, self.own.as_deref())
    }

    fn done(self, at: At<'a>, params: Vec<BodyParam>, block: Block) -> Body {
        Body {
            file: self.world.file_of(at),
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
        let Some((rows, value)) = case.row else {
            return Ok(None);
        };
        self.scopes_in(rows, false);
        let ty = match self.record("GroupRowTypes", rows) {
            Some(text) => Some(self.world.ty(case.source, text.str())?),
            None => None,
        };
        let value = self.expr(value)?;
        let pattern = self.pattern(rows.get("Pattern"))?;
        Ok(Some(Before::Row(pattern, value, ty)))
    }

    /// The literal of a site as its check reads it: the fields' record for the
    /// struct's own rule, and the arguments' tuple for a rule of the tuple a
    /// call wraps.
    fn site_value(&mut self, of: &SiteOf<'a>, mut reads: Ty) -> Result<Expr> {
        let node = of.node;
        let base = self.kind(reads);
        let place = self.source.place(node);
        let kind = if !of.record.is_empty() {
            let Some(lit) = self.source.inner_node(of.record) else {
                return gap("a checked struct with no literal");
            };
            let mut fields = Vec::new();
            for f in lit.list("Fields") {
                fields.push((f.text("Name").into(), self.expr(f.get("Value"))?));
            }
            reads = self.record_of(reads);
            ExprKind::Record(fields)
        } else if node.node() == "Call"
            && node.list("Args").len() > 1
            && matches!(&*base, Type::Tuple(_))
        {
            ExprKind::Tuple(self.exprs(node.list("Args"))?)
        } else {
            let ty = self.ty(node)?;
            return Ok(Expr {
                steps: Vec::new(),
                ty,
                ..self.expr(node)?
            });
        };
        Ok(Expr {
            pos: place.pos,
            span: place.span,
            ty: self.tables().plain(reads),
            steps: Vec::new(),
            shown: None,
            kind,
        })
    }

    /// The variant of the enum `ty` that a literal is named for, and what it
    /// holds: `Json.Obj{"a" => 1}`.
    fn variant_named(&self, node: &Json, ty: Ty) -> Option<(TypeId, Str, Ty)> {
        let t = self.tables();
        let kind = self.kind(ty);
        let Type::Named(id, args) = &*kind else {
            return None;
        };
        let decl = t.decl(*id);
        let Shape::Enum(all) = &decl.shape else {
            return None;
        };
        let name = node.get("TypeName");
        let name = match self.meaning(name) {
            Some(means) if means.text("kind") == "SymbolEnumVariant" => means.text("name"),
            _ => last_name(name),
        };
        let found = all.iter().find(|v| &*v.name == name)?;
        let Payload::Value { ty, .. } = &found.payload else {
            return None;
        };
        let args: Vec<_> = decl
            .params
            .iter()
            .cloned()
            .zip(args.iter().copied())
            .collect();
        Some((*id, found.name.clone(), t.plain(t.substitute(*ty, &args))))
    }

    fn variant_literal(&mut self, node: &'a Json<'a>, ty: Ty) -> Result<ExprKind> {
        let Some((id, name, held)) = self.variant_named(node, ty) else {
            return gap("a literal named for no variant");
        };
        let place = self.source.place(node);
        let value = Expr {
            pos: place.pos,
            span: place.span,
            ty: held,
            steps: Vec::new(),
            shown: None,
            kind: self.form(node, held)?,
        };
        Ok(ExprKind::Make(Box::new(Make::Variant(
            id,
            name,
            vec![value],
        ))))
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
        let args: Vec<_> = decl
            .params
            .iter()
            .cloned()
            .zip(args.iter().copied())
            .collect();
        let field = |f: &Field| (f.name.clone(), t.plain(t.substitute(f.ty, &args)));
        let mut fields: Vec<_> = fields.iter().map(field).collect();
        fields.sort_by(|a, b| a.0.cmp(&b.0));
        t.ty(Type::Record(fields.into()))
    }

    /// A block of one value.
    fn alone(&mut self, node: &'a Json<'a>) -> Result<Block> {
        let value = self.expr(node)?;
        let place = self.source.place(node);
        Ok(Block {
            pos: place.pos,
            stmts: vec![Stmt {
                pos: place.pos,
                mark: place.start,
                kind: StmtKind::Expr(value),
            }],
        })
    }

    fn tables(&self) -> &Tables {
        self.world.tables()
    }

    fn record(&self, table: &str, node: &Json) -> Option<&'a Json<'a>> {
        self.source.table(table, node.text("at"))
    }

    // --- types -------------------------------------------------------------

    fn found(&self, node: &Json) -> Option<&'a str> {
        self.source.types.get(node.text("at")).map(|t| &**t)
    }

    fn ty(&self, node: &Json) -> Result<Ty> {
        match self.found(node) {
            Some(text) => self.typed(text),
            None => Ok(self.tables().ty(Type::Open)),
        }
    }

    /// The type's kind, with a subtype seen as its base.
    fn kind(&self, ty: Ty) -> Rc<Type> {
        let t = self.tables();
        t.kind(t.plain(ty))
    }

    // --- names -------------------------------------------------------------

    /// What the name `node` writes means.
    fn meaning(&self, node: &Json) -> Option<&'a Json<'a>> {
        let row = match self.source.place(node).offset {
            Some(start) => {
                let (file, _) = split_file(node.text("at"));
                let end = start + node.text("Name").len();
                self.source.refs.get(&*format!("{file}:{start}-{end}"))
            }
            None => None,
        };
        let row = row.or_else(|| self.source.refs.get(node.text("at")))?;
        Some(row.get("means"))
    }

    /// What a call of the name `node` writes settled.
    fn site(&self, node: &Json) -> Option<&'a Json<'a>> {
        let start = self.source.place(node).offset;
        let (file, _) = split_file(node.text("at"));
        let len = match node.node() {
            "TryOp" => "try".len(),
            _ => node.text("Name").len(),
        };
        // A name the checker writes takes no text.
        let mut ends = start.into_iter().flat_map(|s| [(s, s + len), (s, s)]);
        let by_place = ends.find_map(|(start, end)| {
            let key = format!("{file}:{start}-{end}");
            self.source.table("Sites", &key)
        });
        by_place.or_else(|| self.record("Sites", node))
    }

    /// Binds a name written at `at`, or one that `holder` holds as `part`.
    fn bind(
        &mut self,
        holder: &Json,
        part: &str,
        at: Option<Point>,
        name: &str,
    ) -> Result<LocalId> {
        let holder = holder.text("at");
        let written = at.filter(|p| !p.made);
        let key = match written.and_then(|p| self.source.name_key(holder, p, name)) {
            Some(key) => key,
            None => format!("{holder}{part}"),
        };
        if let Some(&had) = self.shared.as_ref().and_then(|s| s.get(name)) {
            self.names.insert(key, had);
            return Ok(had);
        }
        let ty = match self.source.defs.get(&*key).map(|d| d.text("type")) {
            Some(text) if !text.is_empty() => self.typed(text)?,
            _ => self.tables().ty(Type::Open),
        };
        let id = LocalId(self.locals.len() as u32);
        self.locals.push(Local {
            name: name.into(),
            ty,
            pos: written.unwrap_or(Point::MADE),
        });
        self.names.insert(key, id);
        if let Some(shared) = &mut self.shared {
            shared.insert(name.to_string(), id);
        }
        Ok(id)
    }

    fn params(&mut self, node: &'a Json<'a>, types: &[Ty]) -> Result<Vec<BodyParam>> {
        let mut out = Vec::new();
        for (i, p) in node.list("Params").iter().enumerate() {
            let at = point(p, "");
            let local = self.bind(node, &format!(".Params.{i}"), at, p.text("Name"))?;
            if let Some(&ty) = types.get(i) {
                self.locals[local.0 as usize].ty = ty;
            }
            let pattern = match p.get("Destructure") {
                Json::Null => None,
                pattern => Some(self.pattern(pattern)?),
            };
            out.push(BodyParam { local, pattern });
        }
        Ok(out)
    }

    /// The parts of the text a name can be seen in.
    fn scopes_in(&mut self, node: &Json, inner: bool) {
        let source = self.source;
        let place = || source.place(node);
        let see = |r: &mut Self, span: Option<Span>, name| {
            r.scopes.extend(span.map(|span| Seen {
                span,
                name,
                alone: false,
            }));
        };
        match node.node() {
            "Block" => {
                let start = point(node, "").or(place().start);
                let span = start.zip(point(node, "End"));
                see(self, span.map(|(start, end)| Span { start, end }), None);
            }
            // A name bound before the body's block is in no part of the
            // function that says where it ends.
            "Lambda" => see(self, place().span, None),
            "FuncDef" => see(self, place().span, inner.then(|| place().pos)),
            "Case" => {
                let end = place().span.map(|s| s.end);
                let starts: Vec<_> = node
                    .list("Branches")
                    .iter()
                    .map(|b| self.source.place(b.get("Pattern")).start)
                    .collect();
                for (i, start) in starts.iter().enumerate() {
                    let to = starts.get(i + 1).copied().flatten().or(end);
                    let span = start.zip(to).map(|(start, end)| Span { start, end });
                    see(self, span, None);
                }
            }
            _ => {}
        }
        for (_, part) in node.fields() {
            self.scopes_in(part, true);
        }
        for part in node.items() {
            self.scopes_in(part, true);
        }
    }

    // --- statements --------------------------------------------------------

    fn block(&mut self, node: &'a Json<'a>) -> Result<Block> {
        let mut stmts = Vec::new();
        // A lambda of one expression has a block no text has, and a
        // debugger stops for no statement of it.
        let written = point(node, "End").is_some();
        let all = node.list("Stmts");
        for (i, s) in all.iter().enumerate() {
            if self.testing && s.node() == "Binding" {
                self.asserted.clear();
                for s in &all[i + 1..] {
                    asserted(s, &mut self.asserted);
                }
            }
            let mut s = self.stmt(s)?;
            s.mark = s.mark.filter(|_| written);
            stmts.push(s);
        }
        Ok(Block {
            pos: self.source.place(node).pos,
            stmts,
        })
    }

    /// A block, or an expression where one can be.
    fn arm(&mut self, node: &'a Json<'a>) -> Result<Expr> {
        self.expr(node)
    }

    fn stmt(&mut self, node: &'a Json<'a>) -> Result<Stmt> {
        let place = self.source.place(node);
        let kind = match node.node() {
            "ExprStmt" => StmtKind::Expr(self.expr(node.get("Expr"))?),
            "Binding" => self.binding(node)?,
            "PatternBinding" => {
                let value = self.expr(node.get("Value"))?;
                let otherwise = match node.get("Else") {
                    Json::Null => None,
                    other => Some(self.otherwise(other)?),
                };
                let falls_back = self
                    .record("BindingFallbacks", node)
                    .is_some_and(|v| !v.is_null());
                StmtKind::Match(Box::new(MatchBind {
                    pattern: self.pattern(node.get("Pattern"))?,
                    value,
                    otherwise,
                    falls_back,
                }))
            }
            "Defer" => StmtKind::Defer {
                call: self.expr(node.get("Call"))?,
                on_error: node.flag("OnError"),
            },
            "With" => StmtKind::With {
                field: node.get("Target").get("Field").text("Name").into(),
                value: self.expr(node.get("Value"))?,
            },
            "FuncDef" => self.inner_function(node)?,
            "PatternDestructure" => {
                let value = self.expr(node.get("Value"))?;
                StmtKind::AssertMatch(Box::new(AssertMatch {
                    defined: self.defined(node.get("Value")),
                    value,
                    pattern: self.pattern(node.get("Pattern"))?,
                    text: self.text(node),
                }))
            }
            "Subtests" => {
                let Some(row) = self.record("SubtestsRowTypes", node) else {
                    return gap("`subtests` whose rows the checker did not record");
                };
                let rows = self.expr(node.get("Rows"))?;
                let pattern = self.pattern(node.get("Pattern"))?;
                let name = match node.get("Name") {
                    Json::Null => None,
                    name => Some((self.expr(name)?, self.text(name))),
                };
                StmtKind::Subtests(Box::new(Subtests {
                    text: self.text(node.get("Rows")),
                    row: self.typed(row.str())?,
                    rows,
                    pattern,
                    name,
                    body: self.block(node.get("Body"))?,
                }))
            }
            "StructDef" | "EnumDef" | "TypeDef" | "TypeAlias" | "ImplBlock" | "ImportStmt"
            | "ImportBlock" | "InterfaceDef" => StmtKind::Nothing,
            other => match self.found(node).is_some()
                || matches!(other, "Return" | "Break" | "Assertion")
            {
                true => StmtKind::Expr(self.expr(node)?),
                false => return gap(format!("a statement: {other}")),
            },
        };
        Ok(Stmt {
            pos: place.pos,
            mark: match &kind {
                StmtKind::Nothing => place.start.filter(|_| node.node().starts_with("Import")),
                _ => place.start,
            },
            kind,
        })
    }

    fn binding(&mut self, node: &'a Json<'a>) -> Result<StmtKind> {
        let value = self.expr(node.get("Value"))?;
        let name = node.text("Name");
        let written = node.get("TypeAnnotation");
        let at = point(node, "").or(self.source.place(node).start);
        let local = self.bind(node, "", at, name)?;
        let stages = match self.asserted.contains(&name) {
            true => self.pipe_texts(node.get("Value")),
            false => Vec::new(),
        };
        self.bound.insert(local, node.get("Value"));
        let mut ty = self.locals[local.0 as usize].ty;
        if !written.is_null() {
            ty = self.world.written(self.source, written)?;
        }
        Ok(StmtKind::Bind(Bind {
            local: (!name.starts_with('_') || name.starts_with("__")).then_some(local),
            ty,
            annotated: !written.is_null(),
            value,
            stages,
        }))
    }

    /// The text of each part of the pipe `node` is, the whole last. None when
    /// it is no pipe.
    fn pipe_texts(&self, node: &'a Json<'a>) -> Vec<Str> {
        let mut out = Vec::new();
        let mut at = node;
        while at.node() == "Binary" && at.text("Op") == "|>" {
            out.push(self.text(at));
            at = at.get("Left");
        }
        if !out.is_empty() {
            out.push(self.text(at));
        }
        out.reverse();
        out
    }

    /// What the name an assertion is about was bound to in this test.
    fn defined(&self, node: &'a Json<'a>) -> Option<Defined> {
        if node.node() != "Ident" {
            return None;
        }
        let local = *self.names.get(self.meaning(node)?.text("at"))?;
        Some(Defined {
            name: node.text("Name").into(),
            text: self.text(self.bound.get(&local)?),
            local,
        })
    }

    fn assertion(
        &mut self,
        keyword: Keyword,
        pos: Point,
        node: &'a Json<'a>,
        stages: Vec<Str>,
    ) -> Result<ExprKind> {
        let value = self.expr(node);
        Ok(ExprKind::Assert(Box::new(Assertion {
            keyword,
            pos,
            value: value?,
            text: self.text(node),
            defined: self.defined(node),
            stages,
        })))
    }

    fn otherwise(&mut self, node: &'a Json<'a>) -> Result<(Point, Otherwise)> {
        let at = self.source.place(node).pos;
        let made = match node.get("Block") {
            Json::Null => Otherwise::Arms(self.arms(node.list("Arms"), true)?),
            block => Otherwise::Block(self.arm(block)?),
        };
        Ok((at, made))
    }

    fn inner_function(&mut self, node: &'a Json<'a>) -> Result<StmtKind> {
        let id = self.bind(node, "", point(node, ""), node.text("Name"))?;
        let own = node.list("TypeParams").iter();
        let type_params: Vec<Str> = own.map(|p| p.text("Name").into()).collect();
        self.generics.insert(id, type_params.clone());
        let ty = self.locals[id.0 as usize].ty;
        let Type::Func(types, result) = &*self.tables().kind(ty) else {
            return gap("a function in a body with no type");
        };
        let mut lambda = self.closure(node, types, *result)?;
        lambda.itself = self.read.contains(&id).then_some(id);
        lambda.type_params = type_params;
        Ok(StmtKind::Func(id, Rc::new(lambda)))
    }

    fn closure(&mut self, node: &'a Json<'a>, types: &[Ty], result: Ty) -> Result<Lambda> {
        let place = self.source.place(node);
        let mut params = self.params(node, types)?;
        // One that is used as a function of fewer works the rest out itself.
        let mut own = Vec::new();
        for (i, param) in params.drain(types.len().min(params.len())..).enumerate() {
            let default = node.list("Params")[types.len() + i].get("Default");
            if default.is_null() {
                return gap("a lambda that takes more than its type says");
            }
            let value = self.expr(default)?;
            let ty = self.locals[param.local.0 as usize].ty;
            let kind = match param.pattern {
                None => StmtKind::Bind(Bind {
                    local: Some(param.local),
                    ty,
                    annotated: true,
                    value,
                    stages: Vec::new(),
                }),
                Some(pattern) => StmtKind::Match(Box::new(MatchBind {
                    pattern,
                    value,
                    otherwise: None,
                    falls_back: false,
                })),
            };
            own.push(Stmt {
                pos: place.pos,
                mark: None,
                kind,
            });
        }
        let body = node.get("Body");
        let mut inside = place.start.unwrap_or(place.pos);
        if node.node() == "Lambda" {
            if let Some(last) = node.list("Params").last().and_then(|p| point(p, "")) {
                if !last.made {
                    inside = Point {
                        col: last.col + 1,
                        ..last
                    };
                }
            }
        }
        if point(body, "End").is_some() {
            inside = self.source.place(body).pos;
        }
        let mut defaults = Vec::new();
        for (i, param) in node.list("Params").iter().enumerate() {
            defaults.push(match (param.get("Default"), types.get(i)) {
                (Json::Null, _) | (_, None) => None,
                (value, Some(&ty)) => Some(Rc::new(Lambda {
                    pos: place.pos,
                    type_params: Vec::new(),
                    params: params.iter().take(i).cloned().collect(),
                    param_types: types.iter().take(i).copied().collect(),
                    result: ty,
                    block: self.alone(value)?,
                    inside,
                    itself: None,
                    defaults: Vec::new(),
                })),
            });
        }
        let mut block = self.block(body)?;
        block.stmts.splice(0..0, own);
        Ok(Lambda {
            pos: place.pos,
            type_params: Vec::new(),
            params,
            param_types: types.to_vec(),
            result,
            block,
            inside,
            itself: None,
            defaults,
        })
    }

    // --- expressions -------------------------------------------------------

    fn exprs(&mut self, nodes: &'a [Json<'a>]) -> Result<Vec<Expr>> {
        nodes.iter().map(|n| self.expr(n)).collect()
    }

    fn boxed(&mut self, node: &'a Json<'a>) -> Result<Box<Expr>> {
        self.expr(node).map(Box::new)
    }

    fn expr(&mut self, node: &'a Json<'a>) -> Result<Expr> {
        if node.node() == "NamedArg" {
            return self.expr(node.get("Value"));
        }
        // `todo` with no reason is a name.
        if let Some(todo) = self.record("TodoPlaceholders", node) {
            return match self.source.node(todo.str()) {
                Some(todo) => {
                    let made = self.expr(todo)?;
                    let place = self.source.place(node);
                    Ok(Expr {
                        pos: place.pos,
                        span: place.span,
                        ..made
                    })
                }
                None => gap("a `todo` with no tree"),
            };
        }
        let place = self.source.place(node);
        let ty = self.ty(node)?;
        Ok(Expr {
            pos: place.pos,
            span: match node.node() {
                "StringInterp" => Some(self.interp_extent(node, place.pos)),
                _ => place.span,
            },
            ty,
            steps: self.steps(node)?,
            shown: self.shown(node),
            kind: self.form(node, ty)?,
        })
    }

    /// How an assertion's report shows it, or a test that ends in it.
    fn shown(&self, node: &Json) -> Option<Rc<Shown>> {
        let row = self.source.texts.get(node.text("at"))?;
        let around = self.source.arounds.get(node.text("at"));
        Some(Rc::new(Shown {
            text: row.str().into(),
            form: match node.node() {
                "Lambda" | "Block" | "TypeIdent" => Form::Silent,
                "StringLit" if node.flag("Triple") && !node.flag("Raw") => Form::Value,
                "StringLit" | "IntLit" | "FloatLit" | "CodepointLit" => Form::Literal,
                _ => Form::Value,
            },
            around: around.map(|a| (a.text("before").into(), a.text("after").into())),
        }))
    }

    fn steps(&self, node: &Json) -> Result<Vec<Step>> {
        let ty = |text: &Json| self.typed(text.str());
        let mut out = Vec::new();
        if let Some(view) = self.record("IterViews", node) {
            if view.has("Elem") {
                out.push(Step::View(ty(view.get("Elem"))?));
            }
        }
        if let Some(change) = self.record("Conversions", node) {
            out.push(Step::As(ty(change.get("To"))?));
        }
        if let Some(seen) = self.record("Coercions", node) {
            let to = match seen.get("Iface") {
                Json::Null => seen.get("Conj"),
                iface => iface,
            };
            out.push(Step::As(ty(to)?));
        }
        Ok(out)
    }

    /// Where an interpolation's own text ends, as far as its holes say.
    fn interp_extent(&self, node: &Json, at: Point) -> Span {
        fn reach(source: &Source, node: &Json) -> Point {
            let at = source.place(node).pos;
            let end = point(node, "End").filter(|p| !p.made);
            match node.node() {
                "StringLit" => end.unwrap_or(at),
                "StringInterp" => end.unwrap_or_else(|| parts(source, node, at)),
                "TaggedString" => parts(source, node, at),
                _ => at,
            }
        }
        fn parts(source: &Source, node: &Json, at: Point) -> Point {
            let holes = node.list("Parts").iter().map(|p| p.get("Expr"));
            let ends = holes.filter(|e| !e.is_null()).map(|e| reach(source, e));
            ends.fold(at, |a, b| match (b.line, b.col) > (a.line, a.col) {
                true => b,
                false => a,
            })
        }
        Span {
            start: at,
            end: reach(self.source, node),
        }
    }

    /// What a failed `must` shows of the value it is before.
    fn must_text(&self, node: &Json) -> Str {
        match self.source.musts.get(node.text("at")) {
            Some(text) => text.str().into(),
            None => "".into(),
        }
    }

    fn text(&self, node: &Json) -> Str {
        match self.source.texts.get(node.text("at")) {
            Some(text) => text.str().into(),
            None => "".into(),
        }
    }

    /// The text of a stage of a pipe, as a debugger shows it: on one line,
    /// and cut after 60 characters.
    fn stage_text(&self, node: &Json) -> Str {
        let text = self.text(node);
        let text: Vec<&str> = text.split_whitespace().collect();
        let text = text.join(" ");
        match text.chars().count() > 60 {
            true => format!("{}…", text.chars().take(59).collect::<String>()).into(),
            false => text.into(),
        }
    }

    fn form(&mut self, node: &'a Json<'a>, ty: Ty) -> Result<ExprKind> {
        let at = self.source.place(node).pos;
        Ok(match node.node() {
            "Ident" if node.text("at") == self.looked => ExprKind::Looked,
            "Ident" => {
                let kind = self.name(node, node, ty)?;
                if !matches!(kind, ExprKind::Func(_) | ExprKind::Forward(_)) {
                    return Ok(kind);
                }
                let value = Expr {
                    pos: at,
                    span: None,
                    ty,
                    steps: Vec::new(),
                    shown: None,
                    kind,
                };
                ExprKind::Outer(node.text("Name").into(), Box::new(value))
            }
            "TypeIdent" => return self.name(node, node, ty),
            // The name of the `type` that `self` is, as the function it is.
            "SelfExpr" => {
                return self.forward(node, node, ty, |_, values| {
                    Ok(ExprKind::Make(Box::new(Make::Wrapper(values))))
                })
            }
            "DotVariant" => return self.variant(node.text("Name"), ty),
            "IntLit" | "FloatLit" | "DecimalLit" | "PercentLit" => return self.number(node, ty),
            "CodepointLit" => {
                let Type::Named(..) = &*self.kind(ty) else {
                    return gap("a codepoint literal of another type");
                };
                let value = Expr {
                    pos: at,
                    span: None,
                    ty: self.tables().ty(Type::Int),
                    steps: Vec::new(),
                    shown: None,
                    kind: ExprKind::Int(node.int("Value")),
                };
                ExprKind::Make(Box::new(Make::Wrapper(vec![value])))
            }
            "StringLit" | "StringInterp" if self.record("TargetLiterals", node).is_some() => {
                let twin = self.record("TargetLiterals", node).map(|r| r.str());
                return match twin.and_then(|at| self.source.node(at)) {
                    Some(twin) => self.literal(twin, ty),
                    None => gap("a string literal of another type with no tree"),
                };
            }
            "StringLit" => ExprKind::Text(node.text("Value").into()),
            "StringInterp" => {
                let mut parts = Vec::new();
                for part in node.list("Parts") {
                    parts.push(match part.get("Expr") {
                        Json::Null => Part::Text(part.text("Value").into()),
                        hole => Part::Hole(self.expr(hole)?),
                    });
                }
                ExprKind::Interp(parts)
            }
            "GroupedExpr" => ExprKind::Group(self.boxed(node.get("Expr"))?),
            "Block" => ExprKind::Block(self.block(node)?),
            "If" => return self.condition(node, None),
            "Case" => {
                let subject = match node.get("Value") {
                    Json::Null => None,
                    value => Some(self.expr(value)?),
                };
                let arms = self.arms(node.list("Branches"), subject.is_some())?;
                ExprKind::Case(Box::new(Case { subject, arms }))
            }
            "Lambda" => {
                let Type::Func(types, result) = &*self.tables().kind(ty) else {
                    return gap("a lambda with no type");
                };
                ExprKind::Lambda(Rc::new(self.closure(node, types, *result)?))
            }
            "Unary" => return self.unary(node, ty),
            "Binary" => return self.binary(node, ty),
            "Is" => ExprKind::Is(
                self.boxed(node.get("Value"))?,
                Box::new(self.pattern(node.get("Pattern"))?),
            ),
            "Call" => return self.call(node, node, ty, None),
            "FieldAccess" => return self.field(node, ty),
            "TupleLit" => ExprKind::Tuple(self.exprs(node.list("Items"))?),
            "StructLit" => return self.struct_lit(node, ty),
            "ListLit" | "MapLit" if self.variant_named(node, ty).is_some() => {
                return self.variant_literal(node, ty);
            }
            "ListLit" => return self.sequence(node, ty),
            "MapLit" => {
                let mut entries = Vec::new();
                for e in node.list("Entries") {
                    entries.push((self.expr(e.get("Key"))?, self.expr(e.get("Value"))?));
                }
                let mut spreads = Vec::new();
                for s in node.list("Spreads") {
                    spreads.push((s.int("At") as usize, self.expr(s.get("Head"))?));
                }
                ExprKind::Map(entries, spreads, self.lookup(ty)?)
            }
            "RangeLit" => {
                let mut end = |name: &str| match node.get(name) {
                    Json::Null => Ok(None),
                    n => self.boxed(n).map(Some),
                };
                let (from, to) = (end("Start")?, end("End")?);
                ExprKind::Range(from, to, node.flag("Inclusive"))
            }
            "TryOp" | "Unwrap" | "Dbg" => {
                let value = self.boxed(node.get("Expr"))?;
                let text = match node.node() {
                    "Dbg" => self.text(node.get("Expr")),
                    "Unwrap" => self.must_text(node),
                    _ => self.text(node),
                };
                self.keyword(node, value, text, at)?
            }
            "Assertion" => {
                let keyword = match node.flag("Refute") {
                    true => Keyword::Refute,
                    false => Keyword::Assert,
                };
                self.assertion(keyword, at, node.get("Expr"), Vec::new())?
            }
            "Ascription" => ExprKind::Ascribe(self.boxed(node.get("Value"))?),
            "CurrentValue" => ExprKind::Old,
            "ConcurrentBlock" => {
                let name = node.get("Scope");
                let written = (!name.is_null()).then(|| self.source.place(name).pos);
                let scope = self.bind(node, ".Scope", written, name.text("Name"))?;
                ExprKind::Concurrent(scope, self.block(node.get("Body"))?)
            }
            "Return" | "Break" => {
                let value = match node.get("Value") {
                    Json::Null => None,
                    value => Some(self.boxed(value)?),
                };
                match node.node() {
                    "Return" => ExprKind::Return(value),
                    _ => ExprKind::Break(value),
                }
            }
            "Continue" => ExprKind::Continue,
            "Todo" | "Unreachable" => {
                let reason = node.get("Reason").text("Value").into();
                match node.node() {
                    "Todo" => ExprKind::Todo(reason),
                    _ => ExprKind::Unreachable(reason),
                }
            }
            // The checker writes the call an `Html` literal is.
            "TaggedString" if node.has("expansion") => {
                ExprKind::Tagged(self.boxed(node.get("expansion"))?)
            }
            "TaggedString" => return self.literal(node, ty),
            other => return gap(format!("an expression: {other}")),
        })
    }

    /// The value of the declared type `ty` its name makes of `values`.
    fn made(&mut self, ty: Ty, mut values: Vec<Expr>) -> Result<ExprKind> {
        let kind = self.tables().kind(ty);
        let decl = match &*kind {
            Type::Named(decl, _) => decl,
            // `self(n)`, in an interface whose types are all `type`s.
            Type::Param(_) => return Ok(ExprKind::Make(Box::new(Make::Wrapper(values)))),
            _ => return gap("a value made by the name of no type"),
        };
        let shape = self.tables().decl(*decl).shape.clone();
        match &shape {
            Shape::Wrapper { .. } => Ok(ExprKind::Make(Box::new(Make::Wrapper(values)))),
            // It is a value of the base, which the name may be of itself:
            // `Id(4)` where a subtype of `Id` is wanted.
            Shape::Subtype(_) => match (values.len(), &*self.kind(ty)) {
                (1, Type::Named(base, _))
                    if matches!(self.tables().decl(*base).shape, Shape::Wrapper { .. })
                        && !matches!(&*self.kind(values[0].ty), Type::Named(of, _) if of == base) =>
                {
                    Ok(ExprKind::Make(Box::new(Make::Wrapper(values))))
                }
                (1, _) => Ok(ExprKind::Group(Box::new(values.remove(0)))),
                (_, Type::Named(..)) => Ok(ExprKind::Make(Box::new(Make::Wrapper(values)))),
                _ => Ok(ExprKind::Tuple(values)),
            },
            Shape::Struct(all) if values.len() == 1 => {
                let all: Vec<Str> = all.iter().map(|f| f.name.clone()).collect();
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
        let left = all.iter().filter(|f| has.iter().all(|(n, _)| n != *f));
        let left = left.cloned().collect();
        // One written there has its fields as written.
        let value = match value.kind {
            ExprKind::Piped(of, ..) if matches!(of.kind, ExprKind::Record(_)) => *of,
            kind => Expr { kind, ..value },
        };
        let value = match value.kind {
            ExprKind::Record(fields) => {
                let left = all.iter().filter(|f| fields.iter().all(|(n, _)| n != *f));
                let left = left.cloned().collect();
                return Ok(ExprKind::Make(Box::new(make(fields, left))));
            }
            _ => value,
        };
        let pos = value.pos;
        let bare = |ty: Ty, kind: ExprKind| Expr {
            pos,
            span: None,
            ty,
            steps: Vec::new(),
            shown: None,
            kind,
        };
        let id = LocalId(self.locals.len() as u32);
        self.locals.push(Local {
            name: match pos.made {
                true => "%record~".into(),
                false => format!("%record{}.{}", pos.line, pos.col).into(),
            },
            ty: value.ty,
            pos,
        });
        let read = |(name, ty): &(Str, Ty)| {
            let whole = Box::new(bare(value.ty, ExprKind::Local(id)));
            let read = FieldRead::Record(name.clone());
            (name.clone(), bare(*ty, ExprKind::Field(whole, read)))
        };
        let fields = has.iter().map(read).collect();
        let made = Box::new(make(fields, left));
        Ok(ExprKind::Held(id, Box::new(value), made))
    }

    fn literal(&mut self, node: &'a Json<'a>, ty: Ty) -> Result<ExprKind> {
        let record = self.record("TypedLiterals", node);
        let Some(record) = record else {
            return gap("a typed literal the checker did not record");
        };
        let tag = self.typed(record.text("Tag"))?;
        // A tag written without its type's arguments takes the literal's.
        let tag = match (&*self.kind(tag), &*self.kind(ty)) {
            (Type::Named(a, none), Type::Named(b, _)) if a == b && none.is_empty() => ty,
            _ => tag,
        };
        let slot = self.typed(record.text("Slot"))?;
        // Texts and holes take turns, with a text first and last.
        let mut parts = vec![Part::Text("".into())];
        for part in node.list("Parts") {
            match (part.get("Expr"), parts.last_mut()) {
                (Json::Null, Some(Part::Text(before))) => {
                    *before = format!("{before}{}", part.text("Value")).into();
                }
                (Json::Null, _) => parts.push(Part::Text(part.text("Value").into())),
                (hole, _) => parts.extend([Part::Hole(self.expr(hole)?), Part::Text("".into())]),
            }
        }
        let text = self.text(node);
        let written = node.text("Tag");
        let shown = match text.contains('\n') {
            true if node.flag("Raw") => format!("{written}`…`"),
            true if node.flag("Triple") => format!("{written}\"\"\"…\"\"\""),
            true => format!("{written}\"…\""),
            false => text.to_string(),
        };
        let at = self.source.place(node).pos;
        let col = (at.col - written.len() as i32).max(1);
        let _ = ty;
        let last = self.interp_extent(node, at).end;
        Ok(ExprKind::Literal(Rc::new(Literal {
            whole: Span {
                start: Point { col, ..at },
                end: Point::default(),
            },
            at,
            last,
            name: format!("{shown} at {}:{col}", at.line).into(),
            tag,
            slot,
            parts,
            checked: matches!(self.record("CheckedLiterals", node), Some(Json::Bool(true)))
                .then(|| format!("{written} literal at {}:{col}", at.line).into()),
        })))
    }

    /// The function the name at `name` makes of the values it takes: `make`
    /// is what calls it with them.
    fn forward(
        &mut self,
        whole: &'a Json<'a>,
        name: &'a Json<'a>,
        ty: Ty,
        make: impl FnOnce(&mut Self, Vec<Expr>) -> Result<ExprKind>,
    ) -> Result<ExprKind> {
        let Type::Func(types, result) = &*self.tables().kind(ty) else {
            return gap("a function value of no function type");
        };
        let pos = self.source.place(name).pos;
        let bare = |ty: Ty, kind: ExprKind| Expr {
            pos,
            span: None,
            ty,
            steps: Vec::new(),
            shown: None,
            kind,
        };
        let mut params = Vec::new();
        let mut args = Vec::new();
        for (i, &ty) in types.iter().enumerate() {
            let id = LocalId(self.locals.len() as u32);
            self.locals.push(Local {
                name: format!("arg{i}").into(),
                ty,
                pos: Point::MADE,
            });
            params.push(id);
            args.push(bare(ty, ExprKind::Local(id)));
        }
        let kind = make(self, args)?;
        Ok(ExprKind::Forward(Rc::new(Forward {
            name: spelled(whole).into(),
            bare: matches!(whole.get("Object").node(), "Null" | "Ident" | "TypeIdent"),
            params,
            result: *result,
            value: bare(*result, kind),
        })))
    }

    /// The function `func` as a value, called with `callee`'s types.
    fn function_value(
        &mut self,
        whole: &'a Json<'a>,
        name: &'a Json<'a>,
        ty: Ty,
        func: FnId,
        callee: Callee,
    ) -> Result<ExprKind> {
        let decl = self.tables().func(func);
        let filled = self
            .filling
            .take()
            .or_else(|| self.record("DefaultedRefs", whole));
        let from: Vec<(usize, FnId)> = filled.map_or(Ok(Vec::new()), |f| self.filled(f))?;
        if filled.is_none() && !decl.host && matches!(decl.home, Home::Module | Home::Body) {
            return Ok(ExprKind::Func(callee));
        }
        self.forward(whole, name, ty, |_, given| {
            let mut given = given.into_iter();
            let mut args = Vec::new();
            for i in 0..decl.params.len() {
                args.push(match from.iter().find(|(slot, _)| *slot == i) {
                    Some(&(_, from)) => Arg::Default(from),
                    None => match given.next() {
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

    /// The parameters a record says defaults fill, and whose they are.
    fn filled(&self, record: &'a Json<'a>) -> Result<Vec<(usize, FnId)>> {
        let mut out = Vec::new();
        for (i, slot) in record.list("Slots").iter().enumerate() {
            let Json::Num(slot) = slot else {
                return gap("a default of no parameter");
            };
            let slot = slot
                .parse()
                .map_err(|_| Gap("a default of no parameter".into()))?;
            let from = record.list("From").get(i).map_or("", |f| f.str());
            let from = if from.is_empty() {
                record.text("Decl")
            } else {
                from
            };
            out.push((slot, self.world.function(from)?));
        }
        Ok(out)
    }

    fn keyword(
        &self,
        node: &Json<'a>,
        value: Box<Expr>,
        text: Str,
        whole: Point,
    ) -> Result<ExprKind> {
        Ok(match node.node() {
            "TryOp" => {
                let site = self.site(node);
                let from = match site.filter(|s| !s.text("DispatchImpl").is_empty()) {
                    None => None,
                    Some(site) => {
                        let func = self.world.function(site.text("DispatchImpl"))?;
                        let to = self.typed(site.text("DispatchReceiver"))?;
                        let args = self.world.holder_args(func, to)?;
                        Some(Box::new(Callee::Fn(func, args)))
                    }
                };
                ExprKind::Try(value, whole, text, from)
            }
            "Unwrap" => ExprKind::Must(value, text),
            _ => ExprKind::Dbg(value, text),
        })
    }

    fn number(&self, node: &Json, ty: Ty) -> Result<ExprKind> {
        let written: String = node.text("Lexeme").replace('_', "");
        let value = node.int("Value");
        let float = |text: &str| match text.parse() {
            Ok(f) => Ok(ExprKind::Float(f)),
            Err(_) => gap(format!("a number: {text}")),
        };
        Ok(match (node.node(), &*self.kind(ty)) {
            ("IntLit", kind) if node.has("Big") => {
                let digits = whole(node.get("Big").list("abs"))?;
                match kind {
                    Type::Float => return float(&digits),
                    Type::Decimal => ExprKind::Decimal(digits.into()),
                    _ => ExprKind::BigInt(digits.into()),
                }
            }
            ("IntLit", Type::Byte) => ExprKind::Byte(value as u8),
            ("IntLit", Type::Float) => ExprKind::Float(value as f64),
            ("IntLit", Type::Decimal) => ExprKind::Decimal(value.to_string().into()),
            ("IntLit", _) => ExprKind::Int(value),
            ("PercentLit", Type::Float) => return float(&percent(&written)),
            ("PercentLit", _) => ExprKind::Decimal(percent(&written).into()),
            ("FloatLit", Type::Decimal) | ("DecimalLit", _) => {
                ExprKind::Decimal(node.text("Lexeme").into())
            }
            _ => return float(&written),
        })
    }

    /// A name used as a value, found at `name` and typed at `whole`.
    fn name(&mut self, whole: &'a Json<'a>, name: &'a Json<'a>, ty: Ty) -> Result<ExprKind> {
        let Some(means) = self.meaning(name) else {
            // The name of a type of the machine's own is recorded nowhere.
            return match self.witness(ty) {
                Some(of) => Ok(ExprKind::Witness(of)),
                None => gap("a name the checker did not record"),
            };
        };
        let at = means.text("at");
        match means.text("kind") {
            "SymbolParam" | "SymbolBinding" => match self.names.get(at) {
                Some(&id) => {
                    self.read.insert(id);
                    Ok(ExprKind::Local(id))
                }
                None => gap("a name bound outside the function"),
            },
            "SymbolFunction" => {
                if let Some(&id) = self.names.get(at) {
                    self.read.insert(id);
                    let own = self.generics.get(&id);
                    let Some(own) = own.filter(|own| !own.is_empty()) else {
                        return Ok(ExprKind::Local(id));
                    };
                    let open = self.locals[id.0 as usize].ty;
                    let args = self.settled_args(name, own, open, Some(ty))?;
                    return Ok(ExprKind::Instance(id, args));
                }
                let func = self.world.function_named(at, name.text("Name"))?;
                let args = self.type_args(name, func, Some(ty))?;
                self.function_value(whole, name, ty, func, Callee::Fn(func, args))
            }
            "SymbolInterfaceMethod" => {
                let func = self.world.function(at)?;
                let me = match self.settled_self(name) {
                    Some(me) => self.typed(me)?,
                    None => {
                        let decl = self.tables().func(func);
                        let params = decl.params.iter().map(|p| p.ty).collect();
                        let open = self.tables().ty(Type::Func(params, decl.result));
                        let mut found = Vec::new();
                        self.world.unify(open, ty, &mut found);
                        match found.iter().find(|(p, _)| &**p == "self") {
                            Some(&(_, me)) => me,
                            None => return gap("an interface's function as a value for no type"),
                        }
                    }
                };
                let given = match &*self.kind(ty) {
                    Type::Func(given, _) => given.to_vec(),
                    _ => Vec::new(),
                };
                let callee = self.method(name, func, me, &given)?;
                self.function_value(whole, name, ty, func, callee)
            }
            "SymbolOnce" => Ok(ExprKind::Once(self.world.once(at)?)),
            "SymbolEnumVariant" => {
                let variant: Str = means.text("name").into();
                let result = match &*self.tables().kind(ty) {
                    Type::Func(_, result) => self.kind(*result),
                    _ => return self.variant(&variant, ty),
                };
                match &*result {
                    Type::Named(decl, _) => self.forward(whole, name, ty, |_, values| {
                        Ok(ExprKind::Make(Box::new(Make::Variant(
                            *decl, variant, values,
                        ))))
                    }),
                    _ => gap("a variant used as a function to no enum"),
                }
            }
            "SymbolCurrentValue" => Ok(ExprKind::Old),
            "SymbolType" if matches!(&*self.kind(ty), Type::Unit | Type::Bool) => {
                Ok(match name.text("Name") {
                    "Unit" => ExprKind::Unit,
                    text => ExprKind::Bool(text == "True"),
                })
            }
            "SymbolType" if matches!(&*self.tables().kind(ty), Type::Func(..)) => {
                self.forward(whole, name, ty, |r, values| {
                    let Type::Func(_, result) = &*r.tables().kind(ty) else {
                        return gap("a type's name as a value");
                    };
                    r.made(*result, values)
                })
            }
            "SymbolType" => match (&*self.kind(ty), self.witness(ty)) {
                (Type::Unit, _) => Ok(ExprKind::Unit),
                (_, Some(of)) => Ok(ExprKind::Witness(of)),
                (Type::Named(decl, _), _) => Ok(ExprKind::Marker(*decl)),
                _ => gap("a type's name as a value"),
            },
            other => gap(format!("a name that is a {other}")),
        }
    }

    /// The `Option` a lookup in the map `ty`, or the one it wraps, answers.
    fn lookup(&self, ty: Ty) -> Result<Ty> {
        let option = self.typed("std/option::Option<Int>")?;
        match (&*self.kind(option), &*self.kind(ty)) {
            (Type::Named(decl, _), Type::Map(_, had)) => {
                let found = Type::Named(*decl, vec![*had].into());
                Ok(self.tables().ty(found))
            }
            (_, Type::Named(decl, args)) => match self.tables().decl(*decl).shape {
                Shape::Wrapper {
                    inner: Some(inner), ..
                } => {
                    let args = self.tables().args_of(*decl, args);
                    self.lookup(self.tables().substitute(inner, &args))
                }
                _ => gap("a map that is none"),
            },
            _ => gap("a map that is none"),
        }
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

    fn variant(&self, name: &str, ty: Ty) -> Result<ExprKind> {
        match &*self.kind(ty) {
            Type::Bool => Ok(ExprKind::Bool(name == "True")),
            Type::Named(decl, _) => Ok(ExprKind::Make(Box::new(Make::Bare(*decl, name.into())))),
            _ => gap("a variant of no enum"),
        }
    }

    fn type_args(&self, name: &Json, func: FnId, made: Option<Ty>) -> Result<Vec<(Str, Ty)>> {
        let decl = self.tables().func(func);
        let around = match decl.home {
            Home::Impl(id) => {
                let imp = self.tables().implementation(id);
                let hidden = imp.interface.is_some();
                let free = imp.type_params.iter();
                free.filter(|p| !hidden && !decl.type_params.contains(p))
                    .cloned()
                    .collect()
            }
            _ => Vec::new(),
        };
        let own: Vec<Str> = around.iter().chain(&decl.type_params).cloned().collect();
        let params = decl.params.iter().map(|p| p.ty).collect();
        let open = self.tables().ty(Type::Func(params, decl.result));
        self.settled_args(name, &own, open, made)
    }

    /// What `own`, the type parameters of a function of the type `open`, are
    /// where `name` names it.
    fn settled_args(
        &self,
        name: &Json,
        own: &[Str],
        open: Ty,
        made: Option<Ty>,
    ) -> Result<Vec<(Str, Ty)>> {
        let settled = self.site(name).map(|s| s.get("CallTypeArgs"));
        let (mut out, mut left) = (Vec::new(), Vec::new());
        for param in own {
            match settled.map(|s| s.text(param)) {
                Some(text) if !text.is_empty() => {
                    out.push((param.clone(), self.typed(text)?));
                }
                _ => left.push(param.clone()),
            }
        }
        // The type the function has at this call says the others.
        if left.is_empty() {
            return Ok(out);
        }
        let called = self.site(name).map_or("", |s| s.text("CallType"));
        let t = self.tables();
        let Type::Func(_, result) = *t.kind(open) else {
            return gap("type arguments of no function");
        };
        // Or what the call answers does, or a function's own type as a value.
        let func = |ty: Ty| matches!(&*t.kind(ty), Type::Func(..));
        let (open, called) = match (called.is_empty(), made) {
            (false, _) => (open, self.typed(called)?),
            (true, Some(made)) if func(made) && !func(result) => (open, made),
            (true, Some(made)) => (result, made),
            _ => return gap("a type argument the checker did not record"),
        };
        let mut found = Vec::new();
        self.world.unify(open, called, &mut found);
        // One a function calls its own fellow with is the same there.
        for param in left {
            let ty = found.iter().find(|(p, _)| *p == param).map(|x| x.1);
            let ty = ty.unwrap_or_else(|| t.ty(Type::Param(param.clone())));
            out.push((param, ty));
        }
        Ok(out)
    }

    fn field(&mut self, node: &'a Json<'a>, ty: Ty) -> Result<ExprKind> {
        let name = node.get("Field");
        if self.record("AppReads", node).is_some() {
            return Ok(ExprKind::App(name.text("Name").into()));
        }
        let kind = |node| self.meaning(node).map_or("", |m| m.text("kind"));
        if !matches!(kind(name), "" | "SymbolField") {
            return self.name(node, name, ty);
        }
        if kind(node.get("Object")) == "SymbolTypeAlias" {
            return self.variant(name.text("Name"), ty);
        }
        let object = self.boxed(node.get("Object"))?;
        if let Some(Json::Num(n)) = self.record("TupleItems", node) {
            let n = n.parse().map_err(|_| Gap("a tuple's item".into()))?;
            return Ok(ExprKind::Field(object, FieldRead::Tuple(n)));
        }
        let field: Str = name.text("Name").into();
        let t = self.tables();
        let read = match &*self.kind(object.ty) {
            Type::Record(_) => FieldRead::Record(field),
            Type::Named(decl, _) => match &t.decl(*decl).shape {
                Shape::Enum(_) => FieldRead::Enum(*decl, field),
                Shape::Struct(_) => FieldRead::Struct(*decl, field),
                Shape::Wrapper { inner: Some(_), .. } if &*field == "value" => FieldRead::Inner,
                _ => return gap("a field of a type that has none"),
            },
            Type::Range(_) | Type::Set(_) => FieldRead::Language(field),
            _ => return gap("a field of a type that has none"),
        };
        Ok(ExprKind::Field(object, read))
    }

    fn struct_lit(&mut self, node: &'a Json<'a>, ty: Ty) -> Result<ExprKind> {
        let mut fields = Vec::new();
        for f in node.list("Fields") {
            let name: Str = f.text("Name").into();
            fields.push((name, self.expr(f.get("Value"))?));
        }
        if node.has("Spread") {
            let base = self.expr(node.get("Spread"))?;
            return Ok(ExprKind::Update(Box::new(Update { base, fields })));
        }
        self.struct_of(node, ty, fields)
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

    /// The variant the literal `node` names, by the name it is declared with.
    fn variant_of<'b>(&self, node: &'b Json<'a>) -> &'b str
    where
        'a: 'b,
    {
        let mut name = node.get("TypeName");
        while name.node() == "QualifiedType" {
            name = name.get("Member");
        }
        match self.meaning(name) {
            Some(means) if means.text("kind") == "SymbolEnumVariant" => means.text("name"),
            _ => name.text("Name"),
        }
    }

    /// A literal of these fields. One of a type that wraps a struct makes the
    /// struct, and so does one of a variant that embeds it.
    fn struct_of(&self, node: &Json<'a>, ty: Ty, fields: Vec<(Str, Expr)>) -> Result<ExprKind> {
        let (decl, shape) = match &*self.kind(ty) {
            Type::Record(_) => return Ok(ExprKind::Record(fields)),
            Type::Map(..) => {
                return Ok(ExprKind::Map(Vec::new(), Vec::new(), self.lookup(ty)?));
            }
            Type::Named(decl, _) => (*decl, self.tables().decl(*decl).shape.clone()),
            _ => return gap("a struct literal of no struct"),
        };
        let inside = |inner: Ty, fields| -> Result<Vec<Expr>> {
            let ty = self.held(ty, inner);
            Ok(vec![Expr {
                pos: self.source.place(node).pos,
                span: None,
                ty,
                steps: Vec::new(),
                shown: None,
                kind: self.struct_of(node, ty, fields)?,
            }])
        };
        let left = |all: &[Field]| -> Vec<Str> {
            let written = |f: &&Field| !fields.iter().any(|(n, _)| *n == f.name);
            all.iter().filter(written).map(|f| f.name.clone()).collect()
        };
        Ok(ExprKind::Make(Box::new(match shape {
            Shape::Struct(all) => {
                let left = left(&all);
                Make::Struct(decl, fields, left)
            }
            Shape::Enum(variants) => {
                let name = self.variant_of(node);
                match variants
                    .iter()
                    .find(|v| &*v.name == name)
                    .map(|v| &v.payload)
                {
                    Some(Payload::Fields(all)) => {
                        let left = left(all);
                        Make::VariantFields(decl, name.into(), fields, left)
                    }
                    Some(&(Payload::Embedded(own) | Payload::Value { ty: own, .. })) => {
                        Make::Variant(decl, name.into(), inside(own, fields)?)
                    }
                    _ => return gap("a literal of a variant with no fields"),
                }
            }
            Shape::Wrapper {
                inner: Some(inner), ..
            } => Make::Wrapper(inside(inner, fields)?),
            _ => return gap("a struct literal of no struct"),
        })))
    }

    fn sequence(&mut self, node: &'a Json<'a>, ty: Ty) -> Result<ExprKind> {
        let mut spreads = Vec::new();
        for s in node.list("Spreads") {
            spreads.push((s.int("At") as usize, self.expr(s.get("Head"))?));
        }
        let seqs = Seqs {
            items: self.exprs(node.list("Items"))?,
            spreads,
        };
        match &*self.kind(ty) {
            Type::List(_) => Ok(ExprKind::List(seqs)),
            Type::Set(_) => Ok(ExprKind::Set(seqs)),
            Type::Vector(_) => Ok(ExprKind::Vector(seqs)),
            Type::Named(decl, _) => match &self.tables().decl(*decl).shape {
                Shape::Enum(all) => {
                    let name = self.variant_of(node);
                    let of = all.iter().find(|v| &*v.name == name).map(|v| &v.payload);
                    let Some(&(Payload::Embedded(own) | Payload::Value { ty: own, .. })) = of
                    else {
                        return gap("a literal of a variant with no value");
                    };
                    let value = Expr {
                        pos: self.source.place(node).pos,
                        span: None,
                        ty: self.held(ty, own),
                        steps: Vec::new(),
                        shown: None,
                        kind: ExprKind::List(seqs),
                    };
                    let made = Make::Variant(*decl, name.into(), vec![value]);
                    Ok(ExprKind::Make(Box::new(made)))
                }
                // One of a type that wraps a collection makes the collection.
                _ => Ok(ExprKind::List(seqs)),
            },
            _ => gap("a sequence literal of another type"),
        }
    }

    fn condition(&mut self, node: &'a Json<'a>, piped: Option<Expr>) -> Result<ExprKind> {
        let value = match piped {
            Some(value) => value,
            None => self.expr(node.get("Cond"))?,
        };
        let cond = match node.get("CondPattern") {
            Json::Null => Cond::Holds(value),
            pattern => Cond::Matches(self.pattern(pattern)?, value),
        };
        let then = self.arm(node.get("Then"))?;
        let otherwise = match node.get("Else") {
            Json::Null => None,
            other => Some(self.arm(other)?),
        };
        Ok(ExprKind::If(Box::new(If {
            cond,
            then,
            otherwise,
        })))
    }

    /// The arms of a `case`. With nothing to match, their patterns are
    /// conditions.
    fn arms(&mut self, nodes: &'a [Json<'a>], patterns: bool) -> Result<Vec<Arm>> {
        let mut out = Vec::new();
        for node in nodes {
            let pattern = node.get("Pattern");
            let test = match (patterns, pattern.node()) {
                (true, _) => Test::Pattern(self.pattern(pattern)?),
                (false, "WildcardPattern") => Test::Always(self.source.place(pattern).pos),
                (false, _) => Test::Holds(self.expr(pattern)?),
            };
            let guard = match node.get("Guard") {
                Json::Null => None,
                guard => Some(self.expr(guard)?),
            };
            let body = self.arm(node.get("Body"))?;
            out.push(Arm { test, guard, body });
        }
        Ok(out)
    }

    // --- operators ---------------------------------------------------------

    fn unary(&mut self, node: &'a Json<'a>, ty: Ty) -> Result<ExprKind> {
        let value = self.boxed(node.get("Right"))?;
        let record = self.record("Operators", node);
        let form = record.map_or("", |r| r.text("Form"));
        match node.text("Op") {
            "not" => Ok(ExprKind::Not(value)),
            "-" => Ok(ExprKind::Negate(value)),
            "~~~" if matches!(&*self.kind(value.ty), Type::Int) => Ok(ExprKind::BitNot(value)),
            "~~~" => {
                let callee = self.operator(record, form, &[value.ty, ty], "~~~")?;
                // A report shows an operator's value alone.
                let value = Expr {
                    shown: None,
                    ..*value
                };
                Ok(ExprKind::Call(Box::new(Call {
                    callee,
                    args: vec![Arg::Value(value)],
                    order: vec![0],
                    never: false,
                    by_name: false,
                    of_module: false,
                    member: false,
                    through: Through::Unnamed,
                })))
            }
            other => gap(format!("the operator {other}")),
        }
    }

    /// Whether the operators of `ty` are the machine's own.
    fn machine(&self, ty: Ty) -> bool {
        match &*self.kind(ty) {
            Type::Named(decl, _) => &*self.tables().decl(*decl).module == "std/dynamic",
            Type::Dyn(..) | Type::Both(_) | Type::Param(_) => false,
            _ => true,
        }
    }

    fn binary(&mut self, node: &'a Json<'a>, ty: Ty) -> Result<ExprKind> {
        let op = node.text("Op");
        if op == "|>" {
            return self.pipe(node, ty);
        }
        if op == "in" {
            let Some(call) = self.record("Memberships", node) else {
                return gap("an `in` the checker did not record");
            };
            return match self.source.node(call.str()) {
                Some(call) => {
                    let mut kind = self.call(call, call, ty, None)?;
                    let ExprKind::Call(made) = &mut kind else {
                        return gap("an `in` that is no call");
                    };
                    made.member = true;
                    let Some(Arg::Value(value)) = made.args.get_mut(1) else {
                        return gap("an `in` of no value");
                    };
                    let looked = Expr {
                        steps: std::mem::take(&mut value.steps),
                        kind: ExprKind::Looked,
                        ..value.clone()
                    };
                    let value = std::mem::replace(value, looked);
                    let call = Expr {
                        pos: self.source.place(call).pos,
                        span: None,
                        ty,
                        steps: Vec::new(),
                        shown: None,
                        kind,
                    };
                    Ok(ExprKind::In(Box::new(value), Box::new(call)))
                }
                None => gap("an `in` whose call has no tree"),
            };
        }
        let left = self.boxed(node.get("Left"))?;
        let right = self.boxed(node.get("Right"))?;
        if op == "and" {
            return Ok(ExprKind::And(left, right));
        }
        if op == "or" {
            return Ok(ExprKind::Or(left, right));
        }
        let compare = match op {
            "==" => Some(CompareOp::Eq),
            "!=" => Some(CompareOp::Ne),
            "<" => Some(CompareOp::Lt),
            "<=" => Some(CompareOp::Le),
            ">" => Some(CompareOp::Gt),
            ">=" => Some(CompareOp::Ge),
            _ => None,
        };
        let record = self.record("Operators", node);
        let form = record.map_or("", |r| r.text("Form"));
        if let Some(compare) = compare {
            if form == "OperatorStructural" || (form == "OperatorByImpl" && self.machine(left.ty)) {
                // One beside a value of an interface is held as one.
                let held = |ty| matches!(&*self.kind(ty), Type::Dyn(..) | Type::Both(_));
                let of = if held(right.ty) { right.ty } else { left.ty };
                return Ok(ExprKind::Compare(compare, of, left, right));
            }
            let using = match compare {
                CompareOp::Eq | CompareOp::Ne => OperatorUse::Equal(compare),
                _ => OperatorUse::Rank(compare),
            };
            let callee = self.operator(record, form, &[left.ty], op)?;
            return Ok(ExprKind::Operator(using, callee, left, right));
        }
        let arith = match op {
            "+" => ArithOp::Add,
            "-" => ArithOp::Sub,
            "*" => ArithOp::Mul,
            "/" => ArithOp::Div,
            "&&&" => ArithOp::And,
            "|||" => ArithOp::Or,
            "^^^" => ArithOp::Xor,
            "<<<" => ArithOp::Shl,
            ">>>" => ArithOp::Shr,
            other => return gap(format!("the operator {other}")),
        };
        let method = record.map_or("", |r| r.get("Impl").text("Method"));
        if form == "OperatorByImpl" && method.starts_with("std/") {
            match (&*self.kind(left.ty), arith) {
                (Type::String | Type::List(_), ArithOp::Add) => {
                    return Ok(ExprKind::Join(left, right));
                }
                (Type::Int | Type::Float | Type::Decimal, _) => {
                    return Ok(ExprKind::Arith(arith, left, right));
                }
                _ => {}
            }
        }
        let of = [left.ty, right.ty, ty];
        let callee = self.operator(record, form, &of, op)?;
        Ok(ExprKind::Operator(OperatorUse::Value, callee, left, right))
    }

    /// The function an operator's impl answers with. `of` is the type of its
    /// first operand, then what the arguments of its interface stand for.
    fn operator(
        &self,
        record: Option<&'a Json<'a>>,
        form: &str,
        of: &[Ty],
        op: &str,
    ) -> Result<Callee> {
        let Some(found) = record.map(|r| r.get("Impl")) else {
            return gap("an operator the checker did not record");
        };
        if form == "OperatorPerInstance" || form == "OperatorDispatched" {
            let (module, interface, method) = match op {
                "==" | "!=" => ("equatable", "Equatable", "equal?"),
                "<" | "<=" | ">" | ">=" => ("comparable", "Comparable", "compare"),
                "+" => ("add", "Add", "add"),
                "-" => ("subtract", "Subtract", "subtract"),
                "*" => ("multiply", "Multiply", "multiply"),
                "/" => ("divide", "Divide", "divide"),
                "&&&" => ("bitwise", "BitwiseAnd", "bitwise_and"),
                "|||" => ("bitwise", "BitwiseOr", "bitwise_or"),
                "^^^" => ("bitwise", "BitwiseXor", "bitwise_xor"),
                "~~~" => ("bitwise", "BitwiseNot", "bitwise_not"),
                other => return gap(format!("the operator {other} of a type parameter")),
            };
            let method = self.world.std_method(module, interface, method)?;
            let Some((&ty, of)) = of.split_first() else {
                return gap("an operator of nothing");
            };
            let args = match self.tables().func(method).home {
                Home::Interface(id) => self.tables().args_of(id, of),
                _ => Vec::new(),
            };
            return Ok(Callee::Method {
                method,
                args,
                ty,
                by: Some(0),
            });
        }
        if form != "OperatorByImpl" {
            return gap(format!("an operator the checker did not settle: {form}"));
        }
        let func = self.world.function(found.text("Method"))?;
        let receiver = self.typed(found.text("Receiver"))?;
        Ok(Callee::Fn(func, self.world.holder_args(func, receiver)?))
    }

    // --- pipes -------------------------------------------------------------

    fn pipe(&mut self, node: &'a Json<'a>, ty: Ty) -> Result<ExprKind> {
        let (left, right) = (node.get("Left"), node.get("Right"));
        let place = match right.node() {
            "Unwrap" => self.source.place(right.get("Expr")),
            _ => self.source.place(right),
        };
        let start = place.start.unwrap_or(place.pos);
        let head = self.expr(left)?;
        let piped = Expr {
            steps: Vec::new(),
            shown: None,
            pos: head.pos,
            span: head.span,
            ty: head.ty,
            kind: ExprKind::Piped(Box::new(head), self.stage_text(left), start),
        };
        let stage = self.pipe_stage(node, right, piped, ty)?;
        let text = format!("|> {}", self.stage_text(right)).into();
        let place = self.source.place(right);
        let start = place.start.unwrap_or(place.pos);
        Ok(ExprKind::Pipe(Box::new(stage), text, start))
    }

    /// The stage `right` of the pipe `node`, which `piped` goes into.
    fn pipe_stage(
        &mut self,
        node: &'a Json<'a>,
        right: &'a Json<'a>,
        piped: Expr,
        ty: Ty,
    ) -> Result<Expr> {
        let place = self.source.place(right);
        let mut ty = ty;
        let kind = match right.node() {
            "Call" => {
                let kind = self.call(right, right, ty, Some(piped))?;
                if let ExprKind::Call(call) = &kind {
                    // Under a `must` or a `not`, the pipe's type is not the
                    // call's.
                    ty = self.answers(&call.callee).unwrap_or(ty);
                }
                kind
            }
            "Then" => {
                let func = right.get("Lambda");
                let at = self.source.place(func);
                let kind = self.applied(right, func, piped)?;
                return Ok(Expr {
                    pos: at.pos,
                    span: at.span,
                    ty,
                    steps: Vec::new(),
                    shown: None,
                    kind,
                });
            }
            "Tap" => {
                let func = match right.get("Lambda") {
                    Json::Null => right.get("Name"),
                    lambda => lambda,
                };
                let at = self.source.place(func);
                let id = LocalId(self.locals.len() as u32);
                self.locals.push(Local {
                    name: "tapped".into(),
                    ty: piped.ty,
                    pos: Point::MADE,
                });
                let held = Expr {
                    kind: ExprKind::Local(id),
                    steps: Vec::new(),
                    shown: None,
                    ..piped.clone()
                };
                let kind = self.applied(right, func, held)?;
                let call = Expr {
                    pos: at.pos,
                    span: at.span,
                    ty: self.tables().ty(Type::Unit),
                    steps: Vec::new(),
                    shown: None,
                    kind,
                };
                ExprKind::Tap(Box::new(piped), id, Box::new(call))
            }
            "TryOp" | "Dbg" if right.get("Expr").is_null() => {
                let whole = self.source.place(node).pos;
                let text = match right.node() {
                    "TryOp" => self.text(node),
                    _ => self.text(node.get("Left")),
                };
                self.keyword(right, Box::new(piped), text, whole)?
            }
            "Unwrap" => {
                let inner = self.pipe_stage(node, right.get("Expr"), piped, ty)?;
                ExprKind::Must(Box::new(inner), self.must_text(right))
            }
            "Unary" if right.text("Op") == "not" => ExprKind::Not(Box::new(self.pipe_stage(
                node,
                right.get("Right"),
                piped,
                ty,
            )?)),
            "Case" => {
                let arms = self.arms(right.list("Branches"), true)?;
                ExprKind::Case(Box::new(Case {
                    subject: Some(piped),
                    arms,
                }))
            }
            "If" => self.condition(right, Some(piped))?,
            "Ident" | "Todo" | "Unreachable" => {
                let next = self.expr(right)?;
                ExprKind::After(Box::new(piped), Box::new(Expr { ty, ..next }))
            }
            other => return gap(format!("a pipe stage: {other}")),
        };
        Ok(Expr {
            pos: place.pos,
            span: place.span,
            ty,
            steps: Vec::new(),
            shown: None,
            kind,
        })
    }

    /// The function `func` of the stage `at`, called with `value`.
    fn applied(&mut self, at: &'a Json<'a>, func: &'a Json<'a>, value: Expr) -> Result<ExprKind> {
        let never = self
            .record("Calls", at)
            .is_some_and(|r| r.flag("NeverReturns"));
        Ok(ExprKind::Call(Box::new(Call {
            callee: Callee::Value(Rc::new(ExprBox(self.expr(func)?))),
            args: vec![Arg::Value(value)],
            order: vec![0],
            never,
            by_name: false,
            of_module: false,
            member: false,
            through: Through::Unnamed,
        })))
    }

    /// What a call of `callee` answers.
    fn answers(&self, callee: &Callee) -> Option<Ty> {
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

    // --- calls -------------------------------------------------------------

    /// The call `node`, whose placement is recorded at `at`.
    fn call(
        &mut self,
        at: &'a Json<'a>,
        node: &'a Json<'a>,
        ty: Ty,
        mut piped: Option<Expr>,
    ) -> Result<ExprKind> {
        let Some(record) = self.record("Calls", at) else {
            return gap("a call the checker did not record");
        };
        let callee = record.get("Callee");
        // A variant named through a `typealias`.
        let owner = self.meaning(node.get("Func").get("Object"));
        let aliased = owner.is_some_and(|m| m.text("kind") == "SymbolTypeAlias");
        let kind = match callee.text("Kind") {
            "CalleeValue" if aliased => "CalleeVariant",
            kind => kind,
        };
        let written = node.list("Args");
        // `testing.check`, by whatever name.
        if kind == "CalleeKeyword" && callee.get("Ref").text("kind") == "SymbolAssertion" {
            let name = match node.get("Func").node() {
                "FieldAccess" => self.source.place(node.get("Func").get("Field")).pos,
                _ => self.source.place(node).pos,
            };
            return match (written, piped.take()) {
                ([value], None) => {
                    let stages = self.pipe_texts(value);
                    self.assertion(Keyword::Check, name, value, stages)
                }
                ([], Some(value)) => {
                    let ExprKind::Piped(_, text, _) = &value.kind else {
                        return gap("a `check` of a stage with no text");
                    };
                    Ok(ExprKind::Assert(Box::new(Assertion {
                        keyword: Keyword::Check,
                        pos: name,
                        text: text.clone(),
                        value,
                        defined: None,
                        stages: Vec::new(),
                    })))
                }
                _ => gap("a `check` of no one value"),
            };
        }
        // A function in a body is a value, which has its own defaults.
        let inner = self.names.contains_key(callee.get("Ref").text("at"));
        let defaults = match self.record("CallDefaults", at) {
            Some(record) if !inner => self.filled(record)?,
            _ => Vec::new(),
        };
        let mut args = Vec::new();
        let mut of = vec![usize::MAX; written.len()];
        for (i, slot) in record.list("Slots").iter().enumerate() {
            args.push(match slot.text("Fill") {
                "SlotArg" => {
                    let index = slot.int("Arg") as usize;
                    let Some(arg) = written.get(index) else {
                        return gap("a call's argument that is not written");
                    };
                    of[index] = i;
                    Arg::Value(self.expr(arg)?)
                }
                "SlotPiped" => match piped.take() {
                    Some(value) => Arg::Value(value),
                    None => return gap("a call with a piped value and no pipe"),
                },
                "SlotDefault" => match defaults.iter().find(|(slot, _)| *slot == i) {
                    Some(&(_, from)) => Arg::Default(from),
                    None if inner || kind == "CalleeValue" => Arg::Own,
                    None => return gap("a default the checker did not record"),
                },
                "SlotNone" => Arg::Nothing,
                other => return gap(format!("a parameter filled by {other}")),
            });
        }
        let ordered = record.list("Order").iter().filter_map(|n| match n {
            Json::Num(n) => of.get(n.parse::<usize>().ok()?).copied(),
            _ => None,
        });
        let mut order: Vec<usize> = Vec::new();
        for (i, slot) in record.list("Slots").iter().enumerate() {
            if slot.text("Fill") == "SlotPiped" {
                order.push(i);
            }
        }
        order.extend(ordered);
        let mut values = || -> Result<Vec<Expr>> {
            let made = std::mem::take(&mut args).into_iter();
            made.map(|a| match a {
                Arg::Value(e) => Ok(e),
                _ => gap("a value made with a default"),
            })
            .collect()
        };
        let func = node.get("Func");
        let name = match func.node() {
            "FieldAccess" => func.get("Field"),
            _ => func,
        };
        let copied = self
            .record("CallDefaults", at)
            .filter(|r| !r.text("Ref").is_empty());
        if let (Some(filled), Some(from)) = (
            copied,
            copied.and_then(|r| self.source.inner_node(r.text("Ref"))),
        ) {
            // The function the name stands for, of what the call gives it.
            args.retain(|a| matches!(a, Arg::Value(_)));
            let ty = self.ty(func)?;
            let Type::Func(types, result) = &*self.kind(ty) else {
                return gap("a call of a name for no function");
            };
            let given = types.iter().take(args.len()).copied().collect();
            let ty = self.tables().ty(Type::Func(given, *result));
            self.filling = Some(filled);
            let value = Expr {
                pos: self.source.place(from).pos,
                span: None,
                ty,
                steps: Vec::new(),
                shown: None,
                kind: self.form(from, ty)?,
            };
            return Ok(ExprKind::Call(Box::new(Call {
                callee: Callee::Value(Rc::new(ExprBox(value))),
                order: (0..args.len()).collect(),
                args,
                never: record.flag("NeverReturns"),
                by_name: false,
                of_module: false,
                member: false,
                through: Through::Name,
            })));
        }
        let open = self.tables().ty(Type::Open);
        let given = |args: &[Arg]| -> Vec<Ty> {
            let ty = |a: &Arg| match a {
                Arg::Value(e) => e.ty,
                _ => open,
            };
            args.iter().map(ty).collect()
        };
        let callee = match kind {
            "CalleeVariant" => {
                let Type::Named(decl, _) = &*self.kind(ty) else {
                    return gap("a variant of no enum");
                };
                let name: Str = match callee.get("Ref").text("name") {
                    "" => callee.text("Method").into(),
                    name => name.into(),
                };
                let payload = match &self.tables().decl(*decl).shape {
                    Shape::Enum(all) => all.iter().find(|v| v.name == name),
                    _ => None,
                }
                .map(|v| v.payload.clone());
                let mut values = values()?;
                let fields = match payload {
                    Some(Payload::Fields(all)) => {
                        Some(all.iter().map(|f| f.name.clone()).collect::<Vec<_>>())
                    }
                    // A record is made the struct the variant is.
                    Some(Payload::Embedded(of)) if values.len() == 1 => {
                        let value = &values[0];
                        if matches!(&*self.kind(value.ty), Type::Record(_)) {
                            values = vec![Expr {
                                pos: value.pos,
                                span: None,
                                ty: of,
                                steps: Vec::new(),
                                shown: None,
                                kind: self.made(of, values)?,
                            }];
                        }
                        None
                    }
                    _ => None,
                };
                if let Some(all) = fields.filter(|_| values.len() == 1) {
                    let make = |fields, left| Make::VariantFields(*decl, name, fields, left);
                    return self.of_record(values.remove(0), &all, make);
                }
                return Ok(ExprKind::Make(Box::new(Make::Variant(*decl, name, values))));
            }
            "CalleeConstructor" => {
                let values = values()?;
                return self.made(ty, values);
            }
            "CalleeFunction" | "CalleeHost" | "CalleeImpl" => {
                let local = callee.get("Ref").text("at");
                if self.names.contains_key(local) {
                    Callee::Value(Rc::new(ExprBox(self.expr(func)?)))
                } else {
                    let mut id = self.world.function(callee.text("Decl"))?;
                    let of = match callee.text("For") {
                        "" => None,
                        text => Some(self.typed(text)?),
                    };
                    // `Port.from_json(json)` is a call of the interface's.
                    if of.is_some_and(|ty| !self.tables().rules(ty).is_empty()) {
                        id = self.world.of_reader(id)?.unwrap_or(id);
                    }
                    if let Home::Interface(_) = self.tables().func(id).home {
                        let me = match (of, self.settled_self(name)) {
                            (Some(ty), _) => ty,
                            (None, Some(text)) => self.typed(text)?,
                            _ => return gap("an interface's function for no type"),
                        };
                        self.method(name, id, me, &given(&args))?
                    } else {
                        let mut args = match of {
                            Some(ty) => self.world.holder_args(id, ty)?,
                            None => Vec::new(),
                        };
                        args.extend(self.type_args(name, id, Some(ty))?);
                        Callee::Fn(id, args)
                    }
                }
            }
            "CalleeInterface" => {
                let func = self.world.function(callee.text("Decl"))?;
                let ty = self.typed(callee.text("For"))?;
                self.method(name, func, ty, &given(&args))?
            }
            "CalleeValue" => Callee::Value(Rc::new(ExprBox(self.expr(func)?))),
            other => return gap(format!("a call: {other} {}", callee.text("Form"))),
        };
        Ok(ExprKind::Call(Box::new(Call {
            callee,
            args,
            order,
            never: record.flag("NeverReturns"),
            by_name: node.list("Args").iter().any(|a| a.node() == "NamedArg"),
            member: false,
            through: match record.get("Callee").get("Qualifier").text("Kind") {
                "QualType" => Through::Type,
                "QualInterface" => Through::Interface,
                _ => Through::Name,
            },
            of_module: func.node() == "FieldAccess" && func.get("Object").node() == "Ident",
        })))
    }

    /// What `self` stands for in the interface's function named at `name`.
    fn settled_self(&self, name: &Json<'a>) -> Option<&'a str> {
        let me = self.site(name)?.get("CallTypeArgs").text("self");
        Some(me).filter(|m| !m.is_empty())
    }

    /// The interface's function `func`, called at `name` for a `ty`.
    ///
    /// Where the checker recorded no types of a generic interface, those it
    /// takes, `given`, say them.
    fn method(&self, name: &Json, func: FnId, ty: Ty, given: &[Ty]) -> Result<Callee> {
        let t = self.tables();
        let decl = t.func(func);
        let Home::Interface(id) = decl.home else {
            return gap("a call through an interface of none's function");
        };
        let mut args = self.type_args(name, func, None)?;
        if !t.decl(id).params.is_empty() {
            let site = self.site(name);
            let of = match &*t.kind(ty) {
                Type::Dyn(dyn_, of) if *dyn_ == id => of.to_vec(),
                _ => match site.map_or("", |s| s.text("CallInterface")) {
                    "" => {
                        let mut found = Vec::new();
                        for (p, &ty) in decl.params.iter().zip(given) {
                            self.world.unify(p.ty, ty, &mut found);
                        }
                        let params = &t.decl(id).params;
                        let of = |p: &Str| found.iter().find(|(n, _)| n == p).map(|x| x.1);
                        match params.iter().map(of).collect() {
                            Some(of) => of,
                            None => return gap("a generic interface with no types recorded"),
                        }
                    }
                    text => match &*t.kind(self.world.ty(self.source, text)?) {
                        Type::Dyn(_, of) => of.to_vec(),
                        Type::Seq(of) => vec![*of],
                        _ => return gap("a call through an interface that is none"),
                    },
                },
            };
            args.extend(t.args_of(id, &of));
        }
        let me = |p: &Param| matches!(&*t.kind(p.ty), Type::Param(name) if &**name == "self");
        Ok(Callee::Method {
            method: func,
            args,
            ty,
            by: decl.params.iter().position(me),
        })
    }

    // --- patterns ----------------------------------------------------------

    fn patterns(&mut self, nodes: &'a [Json<'a>]) -> Result<Vec<Pattern>> {
        nodes.iter().map(|n| self.pattern(n)).collect()
    }

    fn pattern(&mut self, node: &'a Json<'a>) -> Result<Pattern> {
        let ty = match self.record("PatternTypes", node) {
            Some(Json::Str(text)) => self.typed(text)?,
            _ => self.tables().ty(Type::Open),
        };
        let always = matches!(
            self.record("IrrefutablePatterns", node),
            Some(Json::Bool(true))
        );
        let pos = self.source.place(node).pos;
        let rule = self.record("SubtypePatterns", node);
        let rule = match rule.filter(|r| r.flag("Tests")) {
            Some(record) => Some(self.typed(record.text("Subtype"))?),
            None => None,
        };
        let of = |kind| Pattern {
            pos,
            ty,
            always,
            kind,
        };
        // A subtype's name around a pattern of its values adds nothing but
        // the rule.
        let enums = node.node() == "EnumPattern";
        let inside = match enums && self.record("SubtypePatterns", node).is_some() {
            true => match self.enum_parts(node)? {
                Some(inner) => Pattern { ty, ..inner },
                None => of(PatternKind::Any),
            },
            false => of(self.pattern_kind(node, ty)?),
        };
        Ok(match rule {
            Some(subtype) => of(PatternKind::Rule(subtype, Box::new(inside))),
            None => Pattern { always, ..inside },
        })
    }

    /// The pattern of a bare name in `holder`, whose value is a `ty`.
    fn name_pattern(
        &mut self,
        holder: &'a Json<'a>,
        part: &str,
        at: Option<Point>,
        name: &str,
    ) -> Result<Pattern> {
        // A name a `derive` wrote starts with two.
        let local = match name.starts_with('_') && !name.starts_with("__") {
            true => None,
            false => Some(self.bind(holder, part, at, name)?),
        };
        let kind = match name {
            "_" => PatternKind::Any,
            _ => PatternKind::Name(local),
        };
        Ok(Pattern {
            pos: at.unwrap_or(Point::MADE),
            ty: match local {
                Some(id) => self.locals[id.0 as usize].ty,
                None => self.tables().ty(Type::Open),
            },
            always: true,
            kind,
        })
    }

    /// A pattern in brackets or braces. A name before them is of a type that
    /// wraps the collection, of a variant that holds it, or of a subtype.
    fn collection(&mut self, node: &'a Json<'a>, ty: Ty) -> Result<PatternKind> {
        let place = self.source.place(node);
        if let Type::Named(decl, _) = &*self.kind(ty) {
            let shape = self.tables().decl(*decl).shape.clone();
            let own = match &shape {
                Shape::Wrapper {
                    inner: Some(inner), ..
                } => (None, *inner),
                Shape::Enum(variants) => {
                    let name = self.variant_name(node.get("TypeName"))?;
                    let found = variants.iter().find(|v| v.name == name);
                    match found.map(|v| &v.payload) {
                        Some(&(Payload::Value { ty, .. } | Payload::Embedded(ty))) => {
                            (Some(name), ty)
                        }
                        _ => return gap("the parts of a variant that holds none"),
                    }
                }
                _ => return gap("a collection's pattern over no collection"),
            };
            let inner = self.held(ty, own.1);
            // A variant's value is what the type it embeds holds.
            let inner = match (&own.0, &*self.kind(inner)) {
                (Some(_), Type::Named(decl, _)) => match self.tables().decl(*decl).shape {
                    Shape::Wrapper {
                        inner: Some(part), ..
                    } => self.held(inner, part),
                    _ => inner,
                },
                _ => inner,
            };
            let inside = Box::new(Pattern {
                pos: place.pos,
                ty: inner,
                always: false,
                kind: self.collection(node, inner)?,
            });
            return Ok(match own.0 {
                None => PatternKind::Wrapper(inside),
                Some(variant) => PatternKind::Variant {
                    decl: *decl,
                    variant,
                    payload: Some(inside),
                    fields: None,
                    whole: None,
                },
            });
        }
        if node.node() == "MapPattern" {
            let mut entries = Vec::new();
            for e in node.list("Entries") {
                let key = self.expr(e.get("Key"))?;
                entries.push((key, self.pattern(e.get("Pattern"))?));
            }
            let found = self.lookup(ty)?;
            return Ok(PatternKind::Map(found, entries));
        }
        let set = matches!(&*self.kind(ty), Type::Set(_));
        let (heads, elements) = match set {
            true => (Vec::new(), self.exprs(node.list("Heads"))?),
            false => (self.patterns(node.list("Heads"))?, Vec::new()),
        };
        let rest = match node.get("TailSpread") {
            Json::Null if node.flag("BareRest") => Some(Box::new(Pattern {
                pos: place.pos,
                ty,
                always: true,
                kind: PatternKind::Any,
            })),
            Json::Null => None,
            rest => Some(Box::new(self.pattern(rest)?)),
        };
        Ok(match &*self.kind(ty) {
            Type::Set(_) => PatternKind::Set(elements, rest),
            Type::List(_) | Type::Vector(_) => PatternKind::List {
                heads,
                rest,
                tails: self.patterns(node.list("Tails"))?,
            },
            _ => return gap("a collection's pattern over no collection"),
        })
    }

    fn pattern_kind(&mut self, node: &'a Json<'a>, ty: Ty) -> Result<PatternKind> {
        let place = self.source.place(node);
        Ok(match node.node() {
            "WildcardPattern" => PatternKind::Any,
            "IdentPattern" => {
                self.name_pattern(node, "", Some(place.pos), node.text("Name"))?
                    .kind
            }
            "IntLit" | "FloatLit" | "DecimalLit" | "PercentLit" | "StringLit" | "CodepointLit" => {
                let literal = |ty, kind| {
                    PatternKind::Literal(Expr {
                        pos: place.pos,
                        span: place.span,
                        ty,
                        steps: Vec::new(),
                        shown: None,
                        kind,
                    })
                };
                match (node.node(), &*self.kind(ty)) {
                    ("CodepointLit", Type::Named(..)) => {
                        let ty = self.tables().ty(Type::Int);
                        let kind = literal(ty, ExprKind::Int(node.int("Value")));
                        PatternKind::Wrapper(Box::new(Pattern {
                            pos: place.pos,
                            ty,
                            always: false,
                            kind,
                        }))
                    }
                    ("CodepointLit", _) => return gap("a codepoint pattern of another type"),
                    ("StringLit", _) => literal(ty, ExprKind::Text(node.text("Value").into())),
                    _ => literal(ty, self.number(node, ty)?),
                }
            }
            "Binary" => {
                let left = node.get("Left");
                let place = self.source.place(left);
                let text: Str = left.text("Value").into();
                let prefix = Expr {
                    pos: place.pos,
                    span: place.span,
                    ty: self.tables().ty(Type::String),
                    steps: Vec::new(),
                    shown: None,
                    kind: ExprKind::Text(text.clone()),
                };
                let rest = self.pattern(node.get("Right"))?;
                PatternKind::Prefix(prefix, text, Box::new(rest))
            }
            "TuplePattern" => PatternKind::Tuple(self.patterns(node.list("Patterns"))?),
            "OrPattern" => {
                let outer = self.shared.take();
                self.shared = Some(outer.clone().unwrap_or_default());
                let choices = self.patterns(node.list("Alternatives"));
                self.shared = outer;
                PatternKind::Or(choices?)
            }
            "AsPattern" => {
                let inner = self.pattern(node.get("Pattern"))?;
                let at = point(node, "Name");
                let local = self.bind(node, ".Name", at, node.text("Name"))?;
                PatternKind::As(Box::new(inner), local)
            }
            "ListPattern" | "MapPattern" => return self.collection(node, ty),
            "StructPattern" => {
                let fields = self.field_patterns(node)?;
                match &*self.kind(ty) {
                    Type::Record(_) => PatternKind::Record(fields),
                    Type::Named(decl, _) => match &self.tables().decl(*decl).shape {
                        Shape::Enum(_) => PatternKind::Variant {
                            decl: *decl,
                            variant: self.variant_name(node.get("TypeName"))?,
                            payload: None,
                            fields: Some(fields),
                            whole: None,
                        },
                        _ => PatternKind::Struct(*decl, fields),
                    },
                    _ => return gap("a struct pattern over no struct"),
                }
            }
            "EnumPattern" => return self.enum_pattern(node, ty),
            other => return gap(format!("a pattern: {other}")),
        })
    }

    fn variant_name(&self, written: &'a Json<'a>) -> Result<Str> {
        match self.record("PatternVariants", written) {
            Some(Json::Str(name)) => Ok((**name).into()),
            _ => gap("a pattern's variant the checker did not record"),
        }
    }

    fn field_patterns(&mut self, node: &'a Json<'a>) -> Result<Vec<(Str, Pattern)>> {
        let mut out = Vec::new();
        for (i, f) in node.list("Fields").iter().enumerate() {
            let pattern = match f.get("Pattern") {
                Json::Null => {
                    let part = format!(".Fields.{i}.Binding");
                    let at = point(f, "Binding");
                    let named = self.name_pattern(node, &part, at, f.text("Binding"))?;
                    Pattern {
                        pos: self.source.place(node).pos,
                        ..named
                    }
                }
                pattern => self.pattern(pattern)?,
            };
            out.push((f.text("Name").into(), pattern));
        }
        Ok(out)
    }

    /// What a pattern with a name before it has in its parentheses, or after
    /// it.
    fn enum_parts(&mut self, node: &'a Json<'a>) -> Result<Option<Pattern>> {
        let place = self.source.place(node);
        let named = match node.text("Binding") {
            "" => None,
            name => {
                let col = node.int("BindingCol");
                let at = match made(node.int("Line")) || place.pos.made || col == 0 {
                    true => None,
                    false => Some(Point {
                        col: col as i32,
                        ..place.pos
                    }),
                };
                let named = self.name_pattern(node, ".Binding", at, name)?;
                Some(Pattern {
                    pos: place.pos,
                    ..named
                })
            }
        };
        let payload = match node.get("Payload") {
            Json::Null => None,
            payload => Some(self.pattern(payload)?),
        };
        Ok(named.or(payload))
    }

    fn enum_pattern(&mut self, node: &'a Json<'a>, ty: Ty) -> Result<PatternKind> {
        let inside = self.enum_parts(node)?;
        let decl = match &*self.kind(ty) {
            Type::Unit => return Ok(PatternKind::Any),
            // `self(n)`, in an interface whose types are all `type`s.
            Type::Param(_) => {
                let inside = inside.map(|p| PatternKind::Wrapper(Box::new(p)));
                return Ok(inside.unwrap_or(PatternKind::Any));
            }
            Type::Bool => TypeId(u32::MAX),
            Type::Named(decl, _) => *decl,
            _ => return gap("a variant pattern over no enum"),
        };
        if decl.0 != u32::MAX {
            if let Shape::Wrapper { .. } = self.tables().decl(decl).shape {
                return match inside {
                    Some(inner) => Ok(PatternKind::Wrapper(Box::new(inner))),
                    None => Ok(PatternKind::Any),
                };
            }
        }
        let variant = self.variant_name(node.get("Variant"))?;
        Ok(PatternKind::Variant {
            decl,
            variant,
            payload: inside.map(Box::new),
            fields: None,
            whole: None,
        })
    }
}

/// A name as the text has it, with what qualifies it.
fn spelled(node: &Json) -> String {
    match node.node() {
        "FieldAccess" => {
            let field = node.get("Field").text("Name");
            format!("{}.{field}", spelled(node.get("Object")))
        }
        _ => node.text("Name").into(),
    }
}

/// The number of these 64-bit words, the least first, in base 10.
fn whole(words: &[Json]) -> Result<String> {
    let mut digits = vec![0_u32];
    for word in words.iter().rev() {
        let Json::Num(word) = word else {
            return gap("a number of no digits");
        };
        let mut carry: u128 = word
            .parse()
            .map_err(|_| Gap("a number of no digits".into()))?;
        for digit in &mut digits {
            let sum = (u128::from(*digit) << 64) + carry;
            *digit = (sum % 10) as u32;
            carry = sum / 10;
        }
        while carry > 0 {
            digits.push((carry % 10) as u32);
            carry /= 10;
        }
    }
    let digits = digits.iter().rev();
    Ok(digits.filter_map(|&d| char::from_digit(d, 10)).collect())
}

/// The value of `text`, a number and a `%`, in base 10.
fn percent(text: &str) -> String {
    let text = text.trim_end_matches('%');
    let (sign, text) = match text.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", text),
    };
    let (whole, part) = text.split_once('.').unwrap_or((text, ""));
    let digits = format!("{whole}{part}");
    let scale = part.len() + 2;
    let digits = format!("{digits:0>width$}", width = scale + 1);
    let (whole, part) = digits.split_at(digits.len() - scale);
    let whole = match whole.trim_start_matches('0') {
        "" => "0",
        whole => whole,
    };
    format!("{sign}{whole}.{part}")
}
