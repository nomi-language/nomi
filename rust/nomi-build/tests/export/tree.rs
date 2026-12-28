//! A function's body as the builder takes it, from the tree the export holds
//! and what the checker recorded about each node of it.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use nomi_build::body::*;
use nomi_build::input::*;

use super::json::Json;
use super::source::{made, point, split_file, Source, MADE_POINT};
use super::world::{At, World};

struct Reader<'w, 'a> {
    world: &'w World<'a>,
    source: &'a Source<'a>,
    locals: Vec<Local>,
    /// The names the body binds, by where they are bound.
    names: HashMap<String, LocalId>,
    /// The names of an `or` pattern, which each alternative binds.
    shared: Option<HashMap<String, LocalId>>,
    read: HashSet<LocalId>,
    scopes: Vec<Span>,
}

/// The body of the function `at` declares.
pub fn function<'a>(world: &World<'a>, at: At<'a>, decl: &FnDecl) -> Result<Body> {
    let mut r = Reader {
        world,
        source: at.source,
        locals: Vec::new(),
        names: HashMap::new(),
        shared: None,
        read: HashSet::new(),
        scopes: Vec::new(),
    };
    r.scopes_in(at.node);
    let types: Vec<Ty> = decl.params.iter().map(|p| p.ty).collect();
    let params = r.params(at.node, &types)?;
    let body = at.node.get("Body");
    if body.is_null() {
        return gap("a function with no body");
    }
    let block = r.block(body)?;
    Ok(Body {
        file: world.file_of(at),
        locals: r.locals,
        params,
        block,
        scopes: r.scopes,
        made: at.node.flag("AutoSynth") || at.node.has("Expansion"),
    })
}

impl<'a> Reader<'_, 'a> {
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
            Some(text) => self.world.ty(self.source, text),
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
        let key = start.map(|start| {
            let (file, _) = split_file(node.text("at"));
            format!("{file}:{start}-{}", start + node.text("Name").len())
        });
        let by_place = key.and_then(|k| self.source.table("Sites", &k));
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
            Some(text) if !text.is_empty() => self.world.ty(self.source, text)?,
            _ => self.tables().ty(Type::Open),
        };
        let id = LocalId(self.locals.len() as u32);
        self.locals.push(Local {
            name: name.into(),
            ty,
            pos: written.unwrap_or(MADE_POINT),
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
            let pattern = match p.get("Pattern") {
                Json::Null => None,
                pattern => Some(self.pattern(pattern)?),
            };
            out.push(BodyParam { local, pattern });
        }
        Ok(out)
    }

    /// The parts of the text a name can be seen in.
    fn scopes_in(&mut self, node: &Json) {
        let place = || self.source.place(node);
        match node.node() {
            "Block" => {
                let span = point(node, "").zip(point(node, "End"));
                self.scopes
                    .extend(span.map(|(start, end)| Span { start, end }));
            }
            "Lambda" | "FuncDef" => self.scopes.extend(place().span),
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
                    self.scopes.extend(span);
                }
            }
            _ => {}
        }
        for (_, part) in node.fields() {
            self.scopes_in(part);
        }
        for part in node.items() {
            self.scopes_in(part);
        }
    }

    // --- statements --------------------------------------------------------

    fn block(&mut self, node: &'a Json<'a>) -> Result<Block> {
        let mut stmts = Vec::new();
        for s in node.list("Stmts") {
            stmts.push(self.stmt(s)?);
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
                StmtKind::Match(MatchBind {
                    pattern: self.pattern(node.get("Pattern"))?,
                    value,
                    otherwise,
                    falls_back,
                })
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
            "StructDef" | "EnumDef" | "TypeDef" | "TypeAlias" | "ImplBlock" | "ImportStmt"
            | "ImportBlock" | "InterfaceDef" => StmtKind::Nothing,
            other => match self.found(node).is_some() || matches!(other, "Return" | "Break") {
                true => StmtKind::Expr(self.expr(node)?),
                false => return gap(format!("a statement: {other}")),
            },
        };
        Ok(Stmt {
            pos: place.pos,
            mark: place.start,
            kind,
        })
    }

    fn binding(&mut self, node: &'a Json<'a>) -> Result<StmtKind> {
        let value = self.expr(node.get("Value"))?;
        let name = node.text("Name");
        let written = node.get("TypeAnnotation");
        let at = point(node, "").or(self.source.place(node).start);
        let local = self.bind(node, "", at, name)?;
        let mut ty = self.locals[local.0 as usize].ty;
        if !written.is_null() {
            ty = self.world.written(self.source, written)?;
        }
        Ok(StmtKind::Bind(Bind {
            local: (!name.starts_with('_')).then_some(local),
            ty,
            annotated: !written.is_null(),
            value,
        }))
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
        if node.has("TypeParams") {
            return gap("a generic function in a body");
        }
        let id = self.bind(node, "", point(node, ""), node.text("Name"))?;
        let ty = self.locals[id.0 as usize].ty;
        let Type::Func(types, result) = &*self.tables().kind(ty) else {
            return gap("a function in a body with no type");
        };
        let mut lambda = self.closure(node, types, *result)?;
        lambda.itself = self.read.contains(&id).then_some(id);
        Ok(StmtKind::Func(id, Rc::new(lambda)))
    }

    fn closure(&mut self, node: &'a Json<'a>, types: &[Ty], result: Ty) -> Result<Lambda> {
        let place = self.source.place(node);
        let params = self.params(node, types)?;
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
            if point(body, "End").is_some() {
                inside = self.source.place(body).pos;
            }
        }
        Ok(Lambda {
            pos: place.pos,
            params,
            param_types: types.to_vec(),
            result,
            block: self.block(body)?,
            inside,
            itself: None,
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
            kind: self.form(node, ty)?,
        })
    }

    fn steps(&self, node: &Json) -> Result<Vec<Step>> {
        let ty = |text: &Json| self.world.ty(self.source, text.str());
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

    fn text(&self, node: &Json) -> Str {
        match self.source.texts.get(node.text("at")) {
            Some(text) => text.str().into(),
            None => "".into(),
        }
    }

    fn form(&mut self, node: &'a Json<'a>, ty: Ty) -> Result<ExprKind> {
        let at = self.source.place(node).pos;
        Ok(match node.node() {
            "Ident" | "TypeIdent" => return self.name(node, node, ty),
            "DotVariant" => return self.variant(node.text("Name"), ty),
            "IntLit" | "FloatLit" | "DecimalLit" | "PercentLit" => return self.number(node, ty),
            "CodepointLit" => {
                let Type::Named(decl, _) = &*self.kind(ty) else {
                    return gap("a codepoint literal of another type");
                };
                let value = Expr {
                    pos: at,
                    span: None,
                    ty: self.tables().ty(Type::Int),
                    steps: Vec::new(),
                    kind: ExprKind::Int(node.int("Value")),
                };
                ExprKind::Make(Box::new(Make::Wrapper(*decl, vec![value])))
            }
            "StringLit" => {
                if self.record("TargetLiterals", node).is_some() {
                    return gap("a string literal of another type");
                }
                ExprKind::Text(node.text("Value").into())
            }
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
            "If" => return self.condition(node),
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
            "Unary" => return self.unary(node),
            "Binary" => return self.binary(node, ty),
            "Is" => ExprKind::Is(
                self.boxed(node.get("Value"))?,
                Box::new(self.pattern(node.get("Pattern"))?),
            ),
            "Call" => return self.call(node, node, ty, None),
            "FieldAccess" => return self.field(node, ty),
            "TupleLit" => ExprKind::Tuple(self.exprs(node.list("Items"))?),
            "StructLit" => return self.struct_lit(node, ty),
            "ListLit" => return self.sequence(node, ty),
            "MapLit" => {
                let mut entries = Vec::new();
                for e in node.list("Entries") {
                    entries.push((self.expr(e.get("Key"))?, self.expr(e.get("Value"))?));
                }
                if node.has("Spreads") {
                    return gap("a map literal with a spread");
                }
                ExprKind::Map(entries, Vec::new())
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
                let text = self.text(node.get("Expr"));
                self.keyword(node, value, text, at)
            }
            "Ascription" => ExprKind::Ascribe(self.boxed(node.get("Value"))?),
            "CurrentValue" => ExprKind::Old,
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
            other => return gap(format!("an expression: {other}")),
        })
    }

    fn keyword(&self, node: &Json, value: Box<Expr>, text: Str, whole: Point) -> ExprKind {
        match node.node() {
            "TryOp" => ExprKind::Try(value, whole, text),
            "Unwrap" => ExprKind::Must(value, text),
            _ => ExprKind::Dbg(value, text),
        }
    }

    fn number(&self, node: &Json, ty: Ty) -> Result<ExprKind> {
        let written: String = node.text("Lexeme").replace('_', "");
        let value = node.int("Value");
        let float = |text: &str| match text.parse() {
            Ok(f) => Ok(ExprKind::Float(f)),
            Err(_) => gap(format!("a number: {text}")),
        };
        Ok(match (node.node(), &*self.kind(ty)) {
            ("IntLit", _) if node.has("Big") => {
                return gap("an Int past 64 bits");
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
            return gap(format!("a name the checker did not record {} {}", name.text("Name"), name.node()));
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
                    return Ok(ExprKind::Local(id));
                }
                if self.record("DefaultedRefs", whole).is_some() {
                    return gap("a function value that fills defaults");
                }
                let func = self.world.function(at)?;
                let args = self.type_args(name, func)?;
                Ok(ExprKind::Func(Callee::Fn(func, args)))
            }
            "SymbolOnce" => Ok(ExprKind::Once(self.world.once(at)?)),
            "SymbolEnumVariant" => self.variant(means.text("name"), ty),
            "SymbolCurrentValue" => Ok(ExprKind::Old),
            "SymbolType" => match &*self.kind(ty) {
                Type::Unit => Ok(ExprKind::Unit),
                Type::Named(decl, _) => Ok(ExprKind::Marker(*decl)),
                _ => gap("a type's name as a value"),
            },
            other => gap(format!("a name that is a {other}")),
        }
    }

    fn variant(&self, name: &str, ty: Ty) -> Result<ExprKind> {
        match &*self.kind(ty) {
            Type::Bool => Ok(ExprKind::Bool(name == "True")),
            Type::Named(decl, _) => Ok(ExprKind::Make(Box::new(Make::Bare(*decl, name.into())))),
            Type::Func(_, result) => match &*self.kind(*result) {
                Type::Named(decl, _) => Ok(ExprKind::Maker(Maker::Variant(*decl, name.into()))),
                _ => gap("a variant used as a function to no enum"),
            },
            _ => gap("a variant of no enum"),
        }
    }

    fn type_args(&self, name: &Json, func: FnId) -> Result<Vec<(Str, Ty)>> {
        let decl = self.tables().func(func);
        let around = match decl.home {
            Home::Impl(id) => {
                let imp = self.tables().implementation(id);
                let hidden = imp.interface.is_some();
                let free = imp.type_params.iter();
                free.filter(|p| !hidden && !decl.type_params.contains(p)).cloned().collect()
            }
            Home::Interface(_) => vec!["self".into()],
            _ => Vec::new(),
        };
        let settled = self.site(name).map(|s| s.get("CallTypeArgs"));
        let mut out = Vec::new();
        for param in around.iter().chain(&decl.type_params) {
            match settled.map(|s| s.text(param)) {
                Some(text) if !text.is_empty() => {
                    out.push((param.clone(), self.world.ty(self.source, text)?));
                }
                _ => return gap("a type argument the checker did not record"),
            }
        }
        Ok(out)
    }

    fn field(&mut self, node: &'a Json<'a>, ty: Ty) -> Result<ExprKind> {
        let name = node.get("Field");
        if self.record("AppReads", node).is_some() {
            return Ok(ExprKind::App(name.text("Name").into()));
        }
        let kind = self.meaning(name).map_or("", |m| m.text("kind"));
        if !matches!(kind, "" | "SymbolField") {
            return self.name(node, name, ty);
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
                Shape::Wrapper(Some(_)) if &*field == "value" => FieldRead::Inner,
                _ => return gap("a field of a type that has none"),
            },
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
        let (decl, shape) = match &*self.kind(ty) {
            Type::Record(_) => return Ok(ExprKind::Record(fields)),
            Type::Map(..) => return Ok(ExprKind::Map(Vec::new(), Vec::new())),
            Type::Named(decl, _) => (*decl, self.tables().decl(*decl).shape.clone()),
            _ => return gap("a struct literal of no struct"),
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
                let mut name = node.get("TypeName");
                while name.node() == "QualifiedType" {
                    name = name.get("Member");
                }
                let name = name.text("Name");
                let found = variants.iter().find(|v| &*v.name == name);
                let Some(Payload::Fields(all)) = found.map(|v| &v.payload) else {
                    return gap("a literal of a variant with no fields");
                };
                let left = left(all);
                Make::VariantFields(decl, name.into(), fields, left)
            }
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
            _ => gap("a sequence literal of another type"),
        }
    }

    fn condition(&mut self, node: &'a Json<'a>) -> Result<ExprKind> {
        if node.get("Cond").is_null() {
            return gap("an `if` stage of a pipe");
        }
        let value = self.expr(node.get("Cond"))?;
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

    fn unary(&mut self, node: &'a Json<'a>) -> Result<ExprKind> {
        let value = self.boxed(node.get("Right"))?;
        match node.text("Op") {
            "not" => Ok(ExprKind::Not(value)),
            "-" => Ok(ExprKind::Negate(value)),
            "~~~" if self.machine(value.ty) => Ok(ExprKind::BitNot(value)),
            other => gap(format!("the operator {other}")),
        }
    }

    /// Whether the operators of `ty` are the machine's own.
    fn machine(&self, ty: Ty) -> bool {
        !matches!(
            &*self.kind(ty),
            Type::Named(..) | Type::Dyn(..) | Type::Both(_) | Type::Param(_)
        )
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
                Some(call) => self.call(call, call, ty, None),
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
                return Ok(ExprKind::Compare(compare, left, right));
            }
            let using = match compare {
                CompareOp::Eq | CompareOp::Ne => OperatorUse::Equal(compare),
                _ => OperatorUse::Rank(compare),
            };
            let callee = self.operator(record, form)?;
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
        if form == "OperatorByImpl" {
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
        let callee = self.operator(record, form)?;
        Ok(ExprKind::Operator(OperatorUse::Value, callee, left, right))
    }

    /// The function an operator's impl answers with.
    fn operator(&self, record: Option<&'a Json<'a>>, form: &str) -> Result<Callee> {
        let Some(found) = record.map(|r| r.get("Impl")) else {
            return gap("an operator the checker did not record");
        };
        if form != "OperatorByImpl" {
            return gap(format!("an operator the instance decides: {form}"));
        }
        let func = self.world.function(found.text("Method"))?;
        let receiver = self.world.ty(self.source, found.text("Receiver"))?;
        Ok(Callee::Fn(func, self.world.holder_args(func, receiver)?))
    }

    // --- pipes -------------------------------------------------------------

    fn pipe(&mut self, node: &'a Json<'a>, ty: Ty) -> Result<ExprKind> {
        let (left, right) = (node.get("Left"), node.get("Right"));
        let place = self.source.place(right);
        let start = place.start.unwrap_or(place.pos);
        let head = self.expr(left)?;
        let piped = Expr {
            steps: Vec::new(),
            pos: head.pos,
            span: head.span,
            ty: head.ty,
            kind: ExprKind::Piped(Box::new(head), self.text(left), start),
        };
        let kind = match right.node() {
            "Call" => self.call(right, right, ty, Some(piped))?,
            "TryOp" | "Unwrap" | "Dbg" if right.get("Expr").is_null() => {
                let whole = self.source.place(node).pos;
                self.keyword(right, Box::new(piped), self.text(left), whole)
            }
            "Case" => {
                let arms = self.arms(right.list("Branches"), true)?;
                ExprKind::Case(Box::new(Case {
                    subject: Some(piped),
                    arms,
                }))
            }
            other => return gap(format!("a pipe stage: {other}")),
        };
        let stage = Expr {
            pos: place.pos,
            span: place.span,
            ty,
            steps: Vec::new(),
            kind,
        };
        Ok(ExprKind::Pipe(Box::new(stage), self.text(right), start))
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
        let kind = callee.text("Kind");
        let written = node.list("Args");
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
                "SlotDefault" => Arg::Default,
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
                Arg::Default => gap("a value made with a default"),
            })
            .collect()
        };
        let func = node.get("Func");
        let name = match func.node() {
            "FieldAccess" => func.get("Field"),
            _ => func,
        };
        let callee = match kind {
            "CalleeVariant" => {
                let Type::Named(decl, _) = &*self.kind(ty) else {
                    return gap("a variant of no enum");
                };
                let name = callee.get("Ref").text("name").into();
                return Ok(ExprKind::Make(Box::new(Make::Variant(
                    *decl,
                    name,
                    values()?,
                ))));
            }
            "CalleeConstructor" => {
                return match &*self.tables().kind(ty) {
                    Type::Named(decl, _)
                        if matches!(self.tables().decl(*decl).shape, Shape::Wrapper(_)) =>
                    {
                        Ok(ExprKind::Make(Box::new(Make::Wrapper(*decl, values()?))))
                    }
                    _ => gap("a value made by a subtype's name"),
                };
            }
            "CalleeFunction" | "CalleeHost" | "CalleeImpl" => {
                let local = callee.get("Ref").text("at");
                if self.names.contains_key(local) {
                    Callee::Value(Rc::new(ExprBox(self.expr(func)?)))
                } else {
                    let id = self.world.function(callee.text("Decl"))?;
                    let mut args = match callee.has("For") {
                        true => {
                            let ty = self.world.ty(self.source, callee.text("For"))?;
                            self.world.holder_args(id, ty)?
                        }
                        false => Vec::new(),
                    };
                    args.extend(self.type_args(name, id)?);
                    Callee::Fn(id, args)
                }
            }
            "CalleeValue" => Callee::Value(Rc::new(ExprBox(self.expr(func)?))),
            other => return gap(format!("a call: {other} {}", callee.text("Form"))),
        };
        Ok(ExprKind::Call(Box::new(Call {
            callee,
            args,
            order,
            tail: node.flag("IsTailCall"),
            never: record.flag("NeverReturns"),
        })))
    }

    // --- patterns ----------------------------------------------------------

    fn patterns(&mut self, nodes: &'a [Json<'a>]) -> Result<Vec<Pattern>> {
        nodes.iter().map(|n| self.pattern(n)).collect()
    }

    fn pattern(&mut self, node: &'a Json<'a>) -> Result<Pattern> {
        let ty = match self.record("PatternTypes", node) {
            Some(Json::Str(text)) => self.world.ty(self.source, text)?,
            _ => self.tables().ty(Type::Open),
        };
        let always = matches!(
            self.record("IrrefutablePatterns", node),
            Some(Json::Bool(true))
        );
        Ok(Pattern {
            pos: self.source.place(node).pos,
            ty,
            always,
            kind: self.pattern_kind(node, ty)?,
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
        let local = match name.starts_with('_') {
            true => None,
            false => Some(self.bind(holder, part, at, name)?),
        };
        let kind = match name {
            "_" => PatternKind::Any,
            _ => PatternKind::Name(local),
        };
        Ok(Pattern {
            pos: at.unwrap_or(MADE_POINT),
            ty: match local {
                Some(id) => self.locals[id.0 as usize].ty,
                None => self.tables().ty(Type::Open),
            },
            always: true,
            kind,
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
                if node.node() == "CodepointLit" {
                    return gap("a codepoint pattern");
                }
                let kind = match node.node() {
                    "StringLit" => ExprKind::Text(node.text("Value").into()),
                    _ => self.number(node, ty)?,
                };
                PatternKind::Literal(Expr {
                    pos: place.pos,
                    span: place.span,
                    ty,
                    steps: Vec::new(),
                    kind,
                })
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
            "ListPattern" => {
                let vector = matches!(&*self.kind(ty), Type::Vector(_));
                if !vector && !matches!(&*self.kind(ty), Type::List(_)) {
                    return gap("a sequence pattern over no List or Vector");
                }
                let heads = self.patterns(node.list("Heads"))?;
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
                let tails = self.patterns(node.list("Tails"))?;
                PatternKind::List {
                    heads,
                    rest,
                    tails,
                    vector,
                }
            }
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
                    self.name_pattern(node, &part, point(f, "Binding"), f.text("Binding"))?
                }
                pattern => self.pattern(pattern)?,
            };
            out.push((f.text("Name").into(), pattern));
        }
        Ok(out)
    }

    fn enum_pattern(&mut self, node: &'a Json<'a>, ty: Ty) -> Result<PatternKind> {
        if self.record("SubtypePatterns", node).is_some() {
            return gap("a pattern that names a subtype");
        }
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
                Some(self.name_pattern(node, ".Binding", at, name)?)
            }
        };
        let payload = match node.get("Payload") {
            Json::Null => None,
            payload => Some(self.pattern(payload)?),
        };
        let decl = match &*self.kind(ty) {
            Type::Bool => TypeId(u32::MAX),
            Type::Named(decl, _) => *decl,
            _ => return gap("a variant pattern over no enum"),
        };
        if decl.0 != u32::MAX {
            if let Shape::Wrapper(_) = self.tables().decl(decl).shape {
                return match named.or(payload) {
                    Some(inner) => Ok(PatternKind::Wrapper(decl, Box::new(inner))),
                    None => Ok(PatternKind::Any),
                };
            }
        }
        let variant = self.variant_name(node.get("Variant"))?;
        Ok(PatternKind::Variant {
            decl,
            variant,
            payload: named.or(payload).map(Box::new),
            fields: None,
            whole: None,
        })
    }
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
