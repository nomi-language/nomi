//! The bodies of the functions no text holds.
//!
//! A checker says that such a function is and what it is for
//! ([`Made`]). What it does follows from the type: its fields and variants in
//! order, the types it narrows, its rule. The body is written here as the
//! tree of any other function, at points no text holds, so one lowering
//! serves both.

use crate::body::*;
use crate::input::*;

/// Where all of it is.
const HERE: Point = Point {
    line: 1,
    col: 1,
    made: true,
};

const JSON: &str = "std/json";
const PHRASE: &str = "std/phrase";
const COMPARABLE: (&str, &str) = ("std/comparable", "Comparable");

/// The body of the function `decl`.
pub fn function(checker: &dyn Checker, decl: &FnDecl, made: &Made) -> Result<Body> {
    let mut m = Maker::new(checker);
    let mut scopes = Vec::new();
    // The rule is the one part a text holds. Its names come first, since it
    // counts them.
    let result = option_or_result(m.t, decl.result);
    let rule = match (made, result) {
        (Made::OptionFrom, Some(ty)) => {
            let of = m.of(ty)?;
            match of.decl.rule {
                true => {
                    let body = checker.body(&Code::Rule(of.id))?;
                    m.locals = body.locals.clone();
                    scopes = body.scopes.clone();
                    match body.block.stmts.last().map(|s| &s.kind) {
                        Some(StmtKind::Expr(e)) => Some(e.clone()),
                        _ => return gap("a rule that is no value"),
                    }
                }
                false => None,
            }
        }
        _ => None,
    };
    let mut params = Vec::new();
    for p in &decl.params {
        let local = m.local(&p.name, p.ty);
        if p.pos.line > 0 {
            m.locals[local.0 as usize].pos = p.pos;
        }
        params.push(local);
    }
    let answers = decl.result;
    let mut stmts = match (made, &*params, result) {
        (Made::Compare, &[a, b], _) => m.compare(a, b)?,
        (Made::ToJson(rename), &[value], _) => m.to_json(value, *rename)?,
        (Made::FromJson(rename), &[json], Some(ty)) => {
            vec![stmt(m.from_json(json, ty, answers, *rename)?)]
        }
        (Made::Variants, ..) => vec![stmt(m.variants(answers)?)],
        (Made::NameOnly, &[value], _) => {
            let of = m.of(m.ty_of(value))?;
            let name = &of.decl.name;
            vec![stmt(m.text(&match of.decl.shape {
                Shape::Host => name.to_string(),
                _ => format!("<opaque {name}>"),
            }))]
        }
        (Made::OptionFrom, &[value], Some(ty)) => m.option_from(value, ty, answers, rule)?,
        (
            Made::Phrase {
                span,
                name,
                table,
                arguments,
            },
            ..,
        ) => {
            scopes.extend(span.map(|span| Seen {
                span,
                name: None,
                alone: false,
            }));
            vec![stmt(m.phrase(name, table, arguments, &params)?)]
        }
        _ => return gap("a made function of another form"),
    };
    let params = params
        .into_iter()
        .map(|local| BodyParam {
            local,
            pattern: None,
        })
        .collect();
    end(&mut stmts);
    let made = !matches!(made, Made::OptionFrom);
    Ok(m.done(decl.file, params, stmts, scopes, made))
}

/// The body of a `once`.
pub fn once(checker: &dyn Checker, once: &Once, made: &Made) -> Result<Body> {
    let m = Maker::new(checker);
    let value = match made {
        Made::Noun { name, table } => {
            let args = vec![m.text(name), m.text(table)];
            m.std(PHRASE, "compiled_noun", &[], args)?
        }
        Made::Embed { files, missing } => {
            let func = checker.std_function("std/embed", "from_entries")?;
            let [entries, empty] = &m.t.func(func).params[..] else {
                return gap("std's function for an `embed` takes other values");
            };
            let missing = missing.iter().map(|base| m.text(base)).collect();
            let args = vec![
                expr(entries.ty, ExprKind::Embedded(files.clone())),
                list(empty.ty, missing),
            ];
            m.std("std/embed", "from_entries", &[], args)?
        }
        _ => return gap("a made `once` of another form"),
    };
    Ok(m.done(once.file, Vec::new(), vec![stmt(value)], Vec::new(), true))
}

/// A declared type at its arguments.
#[derive(Clone)]
struct Of {
    ty: Ty,
    id: TypeId,
    decl: std::rc::Rc<TypeDecl>,
    args: Vec<(Str, Ty)>,
}

/// What a pattern binds a part of a variant to.
struct Bound {
    name: Str,
    local: LocalId,
}

struct Maker<'c> {
    checker: &'c dyn Checker,
    t: &'c Tables,
    locals: Vec<Local>,
}

fn expr(ty: Ty, kind: ExprKind) -> Expr {
    Expr {
        pos: HERE,
        span: None,
        ty,
        steps: Vec::new(),
        shown: None,
        kind,
    }
}

fn stmt(e: Expr) -> Stmt {
    Stmt {
        pos: HERE,
        mark: None,
        kind: StmtKind::Expr(e),
    }
}

fn block(e: Expr) -> Expr {
    let ty = e.ty;
    let stmts = vec![stmt(e)];
    expr(ty, ExprKind::Block(Block { pos: HERE, stmts }))
}

fn list(ty: Ty, items: Vec<Expr>) -> Expr {
    let spreads = Vec::new();
    expr(ty, ExprKind::List(Seqs { items, spreads }))
}

fn make(ty: Ty, make: Make) -> Expr {
    expr(ty, ExprKind::Make(Box::new(make)))
}

fn case(ty: Ty, subject: Expr, arms: Vec<(Pattern, Expr)>) -> Expr {
    let arms = arms.into_iter().map(|(pattern, body)| Arm {
        test: Test::Pattern(pattern),
        guard: None,
        body,
    });
    let case = Case {
        subject: Some(subject),
        arms: arms.collect(),
    };
    expr(ty, ExprKind::Case(Box::new(case)))
}

fn pattern(ty: Ty, always: bool, kind: PatternKind) -> Pattern {
    Pattern {
        pos: HERE,
        ty,
        always,
        kind,
    }
}

fn any(ty: Ty) -> Pattern {
    pattern(ty, true, PatternKind::Any)
}

/// The type an `Option` or a `Result` is of.
fn option_or_result(t: &Tables, ty: Ty) -> Option<Ty> {
    match &*t.kind(ty) {
        Type::Named(_, args) => args.first().copied(),
        _ => None,
    }
}

/// Marks the calls after which nothing is left to do.
fn end(block: &mut [Stmt]) {
    fn mark(e: &mut Expr) {
        match &mut e.kind {
            ExprKind::Call(c) => c.tail = true,
            ExprKind::Block(b) => end(&mut b.stmts),
            ExprKind::Case(c) => c.arms.iter_mut().for_each(|a| mark(&mut a.body)),
            ExprKind::If(i) => {
                mark(&mut i.then);
                i.otherwise.iter_mut().for_each(mark);
            }
            _ => {}
        }
    }
    if let Some(StmtKind::Expr(e)) = block.last_mut().map(|s| &mut s.kind) {
        mark(e);
    }
}

/// `first_name` as a derive spells it.
fn renamed(name: &str, rename: Rename) -> String {
    let upper = |s: &str, all: bool| -> String {
        let mut chars = s.chars();
        let first = chars.next().map(|c| c.to_ascii_uppercase());
        match all {
            true => s.to_ascii_uppercase(),
            false => first.into_iter().chain(chars).collect(),
        }
    };
    let joined = || -> String { name.split('_').map(|part| upper(part, false)).collect() };
    match rename {
        Rename::Snake => name.into(),
        Rename::Camel => {
            let joined = joined();
            let mut chars = joined.chars();
            let first = chars.next().map(|c| c.to_ascii_lowercase());
            first.into_iter().chain(chars).collect()
        }
        Rename::Pascal => joined(),
        Rename::Kebab => name.replace('_', "-"),
        Rename::ScreamingSnake => upper(name, true),
    }
}

impl<'c> Maker<'c> {
    fn new(checker: &'c dyn Checker) -> Self {
        Maker {
            checker,
            t: checker.tables(),
            locals: Vec::new(),
        }
    }

    fn done(
        self,
        file: FileId,
        params: Vec<BodyParam>,
        stmts: Vec<Stmt>,
        scopes: Vec<Seen>,
        made: bool,
    ) -> Body {
        Body {
            file,
            locals: self.locals,
            params,
            block: Block { pos: HERE, stmts },
            before: Vec::new(),
            scopes,
            made,
        }
    }

    // --- names and types ---------------------------------------------------

    fn local(&mut self, name: &str, ty: Ty) -> LocalId {
        self.locals.push(Local {
            name: name.into(),
            ty,
            pos: HERE,
        });
        LocalId(self.locals.len() as u32 - 1)
    }

    fn ty_of(&self, local: LocalId) -> Ty {
        self.locals[local.0 as usize].ty
    }

    fn read(&self, local: LocalId) -> Expr {
        expr(self.ty_of(local), ExprKind::Local(local))
    }

    fn named(&self, local: LocalId) -> Pattern {
        pattern(self.ty_of(local), true, PatternKind::Name(Some(local)))
    }

    fn of(&self, ty: Ty) -> Result<Of> {
        let std = |module, name| Ok((self.checker.std_type(module, name)?, Vec::new()));
        let (id, args) = match &*self.t.kind(ty) {
            Type::Named(id, args) => (*id, self.t.args_of(*id, args)),
            Type::Bool => std("std/bool", "Bool")?,
            Type::Never => std("std/results", "Infallible")?,
            Type::Unit => std("std/unit", "Unit")?,
            _ => return gap("a made function of a type no file declares"),
        };
        let decl = self.t.decl(id);
        Ok(Of { ty, id, decl, args })
    }

    fn std_ty(&self, module: &str, name: &str, args: &[Ty]) -> Result<Ty> {
        let id = self.checker.std_type(module, name)?;
        Ok(self.t.ty(Type::Named(id, args.into())))
    }

    fn string(&self) -> Ty {
        self.t.ty(Type::String)
    }

    fn text(&self, text: &str) -> Expr {
        expr(self.string(), ExprKind::Text(text.into()))
    }

    /// The parts of a payload written as several.
    fn parts(&self, ty: Ty) -> Result<Vec<Ty>> {
        match &*self.t.kind(self.t.plain(ty)) {
            Type::Tuple(parts) => Ok(parts.to_vec()),
            _ => gap("parts that are no tuple"),
        }
    }

    // --- calls -------------------------------------------------------------

    fn call(&self, callee: Callee, through: Through, args: Vec<Expr>, ty: Ty) -> Expr {
        let of_module = through == Through::Name;
        let call = Call {
            callee,
            order: (0..args.len()).collect(),
            args: args.into_iter().map(Arg::Value).collect(),
            tail: false,
            never: false,
            by_name: false,
            of_module,
            member: false,
            through,
            unread: false,
        };
        expr(ty, ExprKind::Call(Box::new(call)))
    }

    /// A call of a function of std's, its type parameters standing for `of`.
    fn std(&self, module: &str, name: &str, of: &[Ty], mut args: Vec<Expr>) -> Result<Expr> {
        let func = self.checker.std_function(module, name)?;
        let decl = self.t.func(func);
        let names = decl.type_params.iter().cloned();
        let of: Vec<_> = names.zip(of.iter().copied()).collect();
        for (arg, param) in args.iter_mut().zip(&decl.params) {
            if arg.ty != param.ty && matches!(&*self.t.kind(param.ty), Type::Dyn(..)) {
                arg.steps.push(Step::As(param.ty));
            }
        }
        let ty = self.t.substitute(decl.result, &of);
        Ok(self.call(Callee::Fn(func, of), Through::Name, args, ty))
    }

    /// A call of the function an interface of std's has for a `ty`.
    fn method(&self, of: (&str, &str), name: &str, ty: Ty, args: Vec<Expr>) -> Result<Expr> {
        let interface = self.checker.std_type(of.0, of.1)?;
        let mut all = self.checker.methods(interface)?.into_iter();
        let Some(method) = all.find(|&f| &*self.t.func(f).name == name) else {
            return gap("a function an interface of std's has not");
        };
        let decl = self.t.func(method);
        let me: Str = "self".into();
        let by = |p: &Param| *self.t.kind(p.ty) == Type::Param(me.clone());
        let callee = Callee::Method {
            method,
            args: Vec::new(),
            ty,
            by: decl.params.iter().position(by),
        };
        let result = self.t.substitute(decl.result, &[(me.clone(), ty)]);
        Ok(self.call(callee, Through::Interface, args, result))
    }

    /// `T.option_from(value)`
    fn checked(&self, of: &Of, value: Expr) -> Result<Expr> {
        let func = self.checker.option_from(of.id)?;
        let result = self.t.substitute(self.t.func(func).result, &of.args);
        let callee = Callee::Fn(func, of.args.clone());
        Ok(self.call(callee, Through::Type, vec![value], result))
    }

    // --- values ------------------------------------------------------------

    /// `Some(value)`, `Ok(value)` or `Err(value)`, as a `ty`.
    fn holding(&self, ty: Ty, variant: &str, value: Expr) -> Result<Expr> {
        let id = self.of(ty)?.id;
        Ok(make(ty, Make::Variant(id, variant.into(), vec![value])))
    }

    fn bare(&self, of: &Of, variant: &str) -> Expr {
        match &*self.t.kind(of.ty) {
            Type::Bool => expr(of.ty, ExprKind::Bool(variant == "True")),
            _ => make(of.ty, Make::Bare(of.id, variant.into())),
        }
    }

    /// The field `name` of the struct in `local`.
    fn field(&self, of: &Of, local: LocalId, f: &Field) -> Expr {
        let ty = self.t.substitute(f.ty, &of.args);
        let read = FieldRead::Struct(of.id, f.name.clone());
        expr(ty, ExprKind::Field(Box::new(self.read(local)), read))
    }

    /// Each part of the tuple in `local`.
    fn items(&self, local: LocalId) -> Result<Vec<Expr>> {
        let parts = self.parts(self.ty_of(local))?.into_iter().enumerate();
        let item = |(i, ty)| {
            let of = Box::new(self.read(local));
            expr(ty, ExprKind::Field(of, FieldRead::Tuple(i)))
        };
        Ok(parts.map(item).collect())
    }

    // --- patterns ----------------------------------------------------------

    /// `variant(payload)` of the enum `ty`.
    fn holds(&self, ty: Ty, variant: &str, payload: Option<Pattern>) -> Result<Pattern> {
        let of = self.of(ty)?;
        let one = matches!(&of.decl.shape, Shape::Enum(all) if all.len() == 1);
        let kind = PatternKind::Variant {
            decl: of.id,
            variant: variant.into(),
            payload: payload.map(Box::new),
            fields: None,
            whole: None,
        };
        Ok(pattern(ty, one, kind))
    }

    /// The pattern of the variant `v`, whose parts are called for `side`:
    /// `a0`, or `a_width` for a field.
    fn variant(&mut self, of: &Of, v: &Variant, side: &str) -> Result<(Pattern, Vec<Bound>)> {
        let mut parts = Vec::new();
        let mut one = |m: &mut Self, name: String, field: &str, ty: Ty| {
            let local = m.local(&name, m.t.substitute(ty, &of.args));
            let name = field.into();
            parts.push(Bound { name, local });
            m.named(local)
        };
        let payload = match &v.payload {
            Payload::None => None,
            Payload::Value {
                ty, spread: true, ..
            } => {
                let mut items = Vec::new();
                for (i, part) in self.parts(*ty)?.into_iter().enumerate() {
                    items.push(one(self, format!("{side}{i}"), "", part));
                }
                let ty = self.t.substitute(*ty, &of.args);
                Some(pattern(ty, true, PatternKind::Tuple(items)))
            }
            Payload::Value { ty, .. } | Payload::Embedded(ty) => {
                Some(one(self, format!("{side}0"), "", *ty))
            }
            Payload::Fields(all) => {
                let mut fields = Vec::new();
                for f in all {
                    let name = format!("{side}_{}", f.name);
                    fields.push((f.name.clone(), one(self, name, &f.name, f.ty)));
                }
                let mut found = self.holds(of.ty, &v.name, None)?;
                if let PatternKind::Variant { fields: held, .. } = &mut found.kind {
                    *held = Some(fields);
                }
                return Ok((found, parts));
            }
        };
        Ok((self.holds(of.ty, &v.name, payload)?, parts))
    }

    /// `T(name) = value`, and the name.
    fn unwrapped(&mut self, of: &Of, name: &str, value: LocalId) -> Result<(Stmt, LocalId)> {
        let Shape::Wrapper {
            inner: Some(inner), ..
        } = of.decl.shape
        else {
            return gap("the value of a type that wraps none");
        };
        let local = self.local(name, self.t.substitute(inner, &of.args));
        let kind = PatternKind::Wrapper(Box::new(self.named(local)));
        let bind = MatchBind {
            pattern: pattern(of.ty, true, kind),
            value: self.read(value),
            otherwise: None,
            falls_back: false,
        };
        let stmt = Stmt {
            pos: HERE,
            mark: None,
            kind: StmtKind::Match(Box::new(bind)),
        };
        Ok((stmt, local))
    }
}

/// What each kind does.
impl Maker<'_> {
    // --- Comparable --------------------------------------------------------

    fn ordering(&self, name: &str) -> Result<Expr> {
        let ty = self.std_ty("std/comparable", "Ordering", &[])?;
        Ok(self.bare(&self.of(ty)?, name))
    }

    /// The order of the first pair that is not equal.
    fn in_order(&self, pairs: Vec<(Expr, Expr)>) -> Result<Expr> {
        let mut out = None;
        for (a, b) in pairs.into_iter().rev() {
            let ty = a.ty;
            let compared = self.method(COMPARABLE, "compare", ty, vec![a, b])?;
            out = Some(match out {
                None => compared,
                Some(rest) => {
                    let ty = compared.ty;
                    let arm = |name: &str, body| Ok((self.holds(ty, name, None)?, body));
                    let arms = vec![
                        arm("Less", self.ordering("Less")?)?,
                        arm("Greater", self.ordering("Greater")?)?,
                        arm("Equal", rest)?,
                    ];
                    case(ty, compared, arms)
                }
            });
        }
        out.map_or_else(|| self.ordering("Equal"), Ok)
    }

    fn compare(&mut self, a: LocalId, b: LocalId) -> Result<Vec<Stmt>> {
        let of = self.of(self.ty_of(a))?;
        let decl = of.decl.clone();
        Ok(match &decl.shape {
            Shape::Struct(fields) => {
                let pair = |f: &Field| (self.field(&of, a, f), self.field(&of, b, f));
                vec![stmt(self.in_order(fields.iter().map(pair).collect())?)]
            }
            Shape::Enum(variants) => vec![stmt(self.compare_enum(&of, variants, a, b)?)],
            Shape::Wrapper {
                inner: Some(_),
                spread,
            } => {
                let (first, av) = self.unwrapped(&of, "av", a)?;
                let (second, bv) = self.unwrapped(&of, "bv", b)?;
                let pairs = match spread {
                    true => self.items(av)?.into_iter().zip(self.items(bv)?).collect(),
                    false => vec![(self.read(av), self.read(bv))],
                };
                vec![first, second, stmt(self.in_order(pairs)?)]
            }
            Shape::Wrapper { inner: None, .. } | Shape::Host => {
                vec![stmt(self.ordering("Equal")?)]
            }
            _ => return gap("an order derived for a type of no values"),
        })
    }

    /// Variants are in the order they are declared.
    fn compare_enum(
        &mut self,
        of: &Of,
        variants: &[Variant],
        a: LocalId,
        b: LocalId,
    ) -> Result<Expr> {
        let ordering = self.ordering("Equal")?.ty;
        let mut arms = Vec::new();
        for (i, v) in variants.iter().enumerate() {
            let (found, left) = self.variant(of, v, "a")?;
            let mut inner = Vec::new();
            for before in &variants[..i] {
                let before = self.variant(of, before, "b")?.0;
                inner.push((before, self.ordering("Greater")?));
            }
            let (same, right) = self.variant(of, v, "b")?;
            let pairs = left.iter().zip(&right);
            let pairs = pairs.map(|(a, b)| (self.read(a.local), self.read(b.local)));
            inner.push((same, self.in_order(pairs.collect())?));
            if i + 1 < variants.len() {
                inner.push((any(of.ty), self.ordering("Less")?));
            }
            arms.push((found, case(ordering, self.read(b), inner)));
        }
        Ok(case(ordering, self.read(a), arms))
    }

    fn variants(&self, ty: Ty) -> Result<Expr> {
        let Type::List(item) = &*self.t.kind(ty) else {
            return gap("the variants of an enum that are no list");
        };
        let of = self.of(*item)?;
        let Shape::Enum(all) = &of.decl.shape else {
            return gap("the variants of no enum");
        };
        Ok(list(
            ty,
            all.iter().map(|v| self.bare(&of, &v.name)).collect(),
        ))
    }

    // --- JSON --------------------------------------------------------------

    fn json(&self) -> Result<Ty> {
        self.std_ty(JSON, "Json", &[])
    }

    /// What the variant of `Json` holds.
    fn json_part(&self, variant: &str) -> Result<Ty> {
        let of = self.of(self.json()?)?;
        let Shape::Enum(all) = &of.decl.shape else {
            return gap("a `Json` that is no enum");
        };
        match all.iter().find(|v| &*v.name == variant).map(|v| &v.payload) {
            Some(Payload::Value { ty, .. }) => Ok(self.t.plain(*ty)),
            _ => gap("a `Json` with no such variant"),
        }
    }

    fn entries(&self, ty: Ty, entries: Vec<(Expr, Expr)>) -> Result<Expr> {
        let Type::Map(_, held) = &*self.t.kind(ty) else {
            return gap("the entries of no map");
        };
        let found = self.std_ty("std/option", "Option", &[*held])?;
        Ok(expr(ty, ExprKind::Map(entries, Vec::new(), found)))
    }

    /// `Json.Obj{name => value}`
    fn tagged(&self, name: &str, value: Expr) -> Result<Expr> {
        let entries = vec![(self.text(name), value)];
        let held = self.entries(self.json_part("Obj")?, entries)?;
        self.holding(self.json()?, "Obj", held)
    }

    fn to_json_of(&self, value: Expr) -> Result<Expr> {
        self.method((JSON, "ToJson"), "to_json", value.ty, vec![value])
    }

    /// The object of a struct's fields: one whose value has no JSON is left
    /// out.
    fn object(&self, fields: Vec<(String, Expr)>) -> Result<Expr> {
        let func = self.checker.std_function(JSON, "object_of_fields")?;
        let Some(ty) = self.t.func(func).params.first().map(|p| p.ty) else {
            return gap("std's function for an object takes no fields");
        };
        let mut entries = Vec::new();
        for (key, value) in fields {
            let of = value.ty;
            let value = self.method((JSON, "ToJson"), "to_json_field", of, vec![value])?;
            entries.push((self.text(&key), value));
        }
        let entries = self.entries(ty, entries)?;
        self.std(JSON, "object_of_fields", &[], vec![entries])
    }

    fn array(&self, items: Vec<Expr>) -> Result<Expr> {
        let items: Result<_> = items.into_iter().map(|i| self.to_json_of(i)).collect();
        self.holding(self.json()?, "Arr", list(self.json_part("Arr")?, items?))
    }

    fn to_json(&mut self, value: LocalId, rename: Rename) -> Result<Vec<Stmt>> {
        let of = self.of(self.ty_of(value))?;
        let decl = of.decl.clone();
        let json = self.json()?;
        Ok(match &decl.shape {
            Shape::Struct(fields) => {
                let field = |f: &Field| (renamed(&f.name, rename), self.field(&of, value, f));
                vec![stmt(self.object(fields.iter().map(field).collect())?)]
            }
            Shape::Enum(variants) => {
                let mut arms = Vec::new();
                for v in variants {
                    let (found, parts) = self.variant(&of, v, "v")?;
                    let read = |p: &Bound| self.read(p.local);
                    let body = match (&v.payload, &*parts) {
                        (Payload::None, _) => self.holding(json, "String", self.text(&v.name))?,
                        (Payload::Fields(_), _) => {
                            let field = |p: &Bound| (renamed(&p.name, rename), read(p));
                            let fields = parts.iter().map(field).collect();
                            self.tagged(&v.name, self.object(fields)?)?
                        }
                        (Payload::Value { spread: true, .. }, _) => {
                            let items = self.array(parts.iter().map(read).collect())?;
                            self.tagged(&v.name, items)?
                        }
                        (_, [part]) => self.tagged(&v.name, self.to_json_of(read(part))?)?,
                        _ => return gap("a variant of one part with several"),
                    };
                    arms.push((found, body));
                }
                vec![stmt(case(json, self.read(value), arms))]
            }
            Shape::Wrapper {
                inner: Some(_),
                spread,
            } => {
                let (first, inner) = self.unwrapped(&of, "inner", value)?;
                let body = match spread {
                    true => self.array(self.items(inner)?)?,
                    false => self.to_json_of(self.read(inner))?,
                };
                vec![first, stmt(body)]
            }
            Shape::Wrapper { inner: None, .. } | Shape::Host => {
                vec![stmt(self.holding(json, "String", self.text(&decl.name))?)]
            }
            _ => return gap("JSON derived for a type of no values"),
        })
    }

    fn shape_error(&self) -> Result<Ty> {
        self.std_ty(JSON, "Json.ShapeError", &[])
    }

    /// `Err` of the JSON `got` where `expected` was.
    fn unexpected(&self, answers: Ty, expected: &str, got: LocalId) -> Result<Expr> {
        self.holding(answers, "Err", self.refused(expected, got)?)
    }

    fn refused(&self, expected: &str, got: LocalId) -> Result<Expr> {
        let args = vec![self.text(expected), self.read(got)];
        self.std(JSON, "shape_error_root", &[], args)
    }

    fn within(&self, error: Expr, segment: &str) -> Result<Expr> {
        let args = vec![error, self.text(segment)];
        self.std(JSON, "shape_error_prepend", &[], args)
    }

    /// `case read { Ok(name) -> then; Err(e) -> Err(e, in each segment) }`
    fn then(
        &mut self,
        answers: Ty,
        read: Expr,
        name: &str,
        segments: &[&str],
        then: impl FnOnce(&mut Self, LocalId) -> Result<Expr>,
    ) -> Result<Expr> {
        let Some(ty) = option_or_result(self.t, read.ty) else {
            return gap("a read that answers no `Result`");
        };
        let value = self.local(name, ty);
        let error = self.local("__err", self.shape_error()?);
        let ok = self.holds(read.ty, "Ok", Some(self.named(value)))?;
        let failed = self.holds(read.ty, "Err", Some(self.named(error)))?;
        let mut why = self.read(error);
        for segment in segments {
            why = self.within(why, segment)?;
        }
        let why = self.holding(answers, "Err", why)?;
        let then = then(self, value)?;
        Ok(case(answers, read, vec![(ok, then), (failed, why)]))
    }

    fn from_json_as(&self, ty: Ty, json: LocalId) -> Result<Expr> {
        let args = vec![self.read(json)];
        self.method((JSON, "FromJson"), "from_json", ty, args)
    }

    fn from_json(&mut self, json: LocalId, ty: Ty, answers: Ty, rename: Rename) -> Result<Expr> {
        let of = self.of(ty)?;
        let decl = of.decl.clone();
        match &decl.shape {
            Shape::Struct(fields) => {
                let object = Object {
                    name: decl.name.to_string(),
                    variant: None,
                    fields,
                    partial: false,
                    rename,
                };
                self.read_object(json, &of, &object, answers)
            }
            Shape::Enum(variants) => self.read_enum(json, &of, variants, answers, rename),
            Shape::Wrapper {
                inner: Some(inner), ..
            } => {
                let read = self.from_json_as(self.t.substitute(*inner, &of.args), json)?;
                self.then(answers, read, "inner", &[], |m, inner| {
                    let value = make(ty, Make::Wrapper(vec![m.read(inner)]));
                    m.holding(answers, "Ok", value)
                })
            }
            Shape::Wrapper { inner: None, .. } | Shape::Host => {
                self.holding(answers, "Ok", expr(ty, ExprKind::Marker(of.id)))
            }
            _ => gap("JSON derived for a type of no values"),
        }
    }

    /// A variant that holds nothing is the string of its name, and another an
    /// object of its name and what it holds.
    fn read_enum(
        &mut self,
        json: LocalId,
        of: &Of,
        variants: &[Variant],
        answers: Ty,
        rename: Rename,
    ) -> Result<Expr> {
        let name = &*of.decl.name;
        let is_bare = |v: &&Variant| matches!(v.payload, Payload::None);
        let (bare, tagged): (Vec<_>, Vec<_>) = variants.iter().partition(is_bare);
        let rest = match tagged.split_last() {
            None => self.unexpected(answers, name, json)?,
            Some((last, _)) => {
                let func = self.checker.std_function(JSON, "tagged_entry")?;
                let Some(tags) = self.t.func(func).params.get(2).map(|p| p.ty) else {
                    return gap("std's function for a variant takes no names");
                };
                let names = tagged.iter().map(|v| self.text(&v.name)).collect();
                let args = vec![self.read(json), self.text(name), list(tags, names)];
                let entry = self.std(JSON, "tagged_entry", &[], args)?;
                let Some(found) = option_or_result(self.t, entry.ty) else {
                    return gap("std's function for a variant answers no `Result`");
                };
                let mut arms = Vec::new();
                for v in &tagged {
                    // It answers a name it was given, and the arms before the
                    // last took the others.
                    let key = match std::ptr::eq(*v, *last) {
                        true => any(self.string()),
                        false => self.literal(&v.name),
                    };
                    let payload = self.local("__payload", self.json()?);
                    let parts = vec![key, self.named(payload)];
                    let both = pattern(found, false, PatternKind::Tuple(parts));
                    let arm = self.holds(entry.ty, "Ok", Some(both))?;
                    let read = self.read_variant(payload, of, v, variants, answers, rename)?;
                    // The errors of parts name the variant already.
                    let read = match v.payload {
                        Payload::Value { spread: true, .. } => read,
                        Payload::Embedded(_) => {
                            self.then(answers, read, "__variant", &[&v.name], |m, held| {
                                m.variant_of(answers, of, v, m.read(held))
                            })?
                        }
                        _ => self.then(answers, read, "__variant", &[&v.name], |m, made| {
                            m.holding(answers, "Ok", m.read(made))
                        })?,
                    };
                    arms.push((arm, read));
                }
                let error = self.local("__err", self.shape_error()?);
                let failed = self.holds(entry.ty, "Err", Some(self.named(error)))?;
                arms.push((failed, self.holding(answers, "Err", self.read(error))?));
                case(answers, entry, arms)
            }
        };
        if bare.is_empty() {
            return Ok(rest);
        }
        let tag = self.local("__tag", self.string());
        let mut arms = Vec::new();
        for v in bare {
            let value = self.holding(answers, "Ok", self.bare(of, &v.name))?;
            arms.push((self.literal(&v.name), value));
        }
        arms.push((any(self.string()), self.unknown(name, tag, answers)?));
        let named = case(answers, self.read(tag), arms);
        let text = self.holds(self.json()?, "String", Some(self.named(tag)))?;
        let arms = vec![(text, named), (any(self.json()?), rest)];
        Ok(case(answers, self.read(json), arms))
    }

    /// `Err` of a name no variant has, which it shows.
    fn unknown(&self, name: &str, tag: LocalId, answers: Ty) -> Result<Expr> {
        let ty = self.shape_error()?;
        let of = self.of(ty)?;
        let Shape::Struct(fields) = &of.decl.shape else {
            return gap("an error of JSON that is no struct");
        };
        let Some(path) = fields.iter().find(|f| &*f.name == "path") else {
            return gap("an error of JSON with no path");
        };
        let quote = || Part::Text("\"".into());
        let got = Expr {
            span: Some(Span {
                start: HERE,
                end: HERE,
            }),
            ..expr(
                self.string(),
                ExprKind::Interp(vec![quote(), Part::Hole(self.read(tag)), quote()]),
            )
        };
        let fields = vec![
            ("path".into(), list(path.ty, Vec::new())),
            ("expected".into(), self.text(name)),
            ("got".into(), got),
        ];
        let error = make(ty, Make::Struct(of.id, fields, Vec::new()));
        self.holding(answers, "Err", error)
    }

    fn literal(&self, text: &str) -> Pattern {
        let kind = PatternKind::Literal(self.text(text));
        pattern(self.string(), false, kind)
    }

    /// `Ok` of the variant `v` around `value`.
    fn variant_of(&self, answers: Ty, of: &Of, v: &Variant, value: Expr) -> Result<Expr> {
        let variant = Make::Variant(of.id, v.name.clone(), vec![value]);
        self.holding(answers, "Ok", make(of.ty, variant))
    }

    /// The variant `v` of what is under its name, or the value it embeds.
    fn read_variant(
        &mut self,
        payload: LocalId,
        of: &Of,
        v: &Variant,
        all: &[Variant],
        answers: Ty,
        rename: Rename,
    ) -> Result<Expr> {
        let made = |m: &Self, value: Expr| m.variant_of(answers, of, v, value);
        match &v.payload {
            Payload::None => gap("a variant with nothing under its name"),
            Payload::Fields(fields) => {
                let object = Object {
                    name: format!("{}.{}", of.decl.name, v.name),
                    variant: Some(&v.name),
                    fields,
                    partial: all.len() > 1,
                    rename,
                };
                self.read_object(payload, of, &object, answers)
            }
            Payload::Embedded(ty) => {
                let read = self.from_json_as(self.t.substitute(*ty, &of.args), payload)?;
                let held = read.ty;
                self.then(held, read, "__a0", &[], |m, a| {
                    m.holding(held, "Ok", m.read(a))
                })
            }
            Payload::Value {
                ty, spread: false, ..
            } => {
                let read = self.from_json_as(self.t.substitute(*ty, &of.args), payload)?;
                self.then(answers, read, "__a0", &[], |m, a| made(m, m.read(a)))
            }
            Payload::Value { ty, written, .. } => {
                let ty = self.t.substitute(*ty, &of.args);
                let parts = self.parts(ty)?;
                let json = self.json()?;
                let mut heads = Vec::new();
                for i in 0..parts.len() {
                    heads.push(self.local(&format!("__j{i}"), json));
                }
                let mut read = Vec::new();
                let body =
                    self.read_parts(answers, &v.name, &parts, &heads, &mut read, &|m, r| {
                        let items = r.iter().map(|&a| m.read(a)).collect();
                        made(m, expr(ty, ExprKind::Tuple(items)))
                    })?;
                let items = PatternKind::List {
                    heads: heads.iter().map(|&h| self.named(h)).collect(),
                    rest: None,
                    tails: Vec::new(),
                };
                let items = pattern(self.json_part("Arr")?, false, items);
                let why = self.within(self.refused(written, payload)?, &v.name)?;
                let arms = vec![
                    (self.holds(json, "Arr", Some(items))?, body),
                    (any(json), self.holding(answers, "Err", why)?),
                ];
                Ok(case(answers, self.read(payload), arms))
            }
        }
    }

    /// Reads each of `heads` as the type in its place, and then `then` of
    /// them.
    fn read_parts(
        &mut self,
        answers: Ty,
        variant: &str,
        types: &[Ty],
        heads: &[LocalId],
        read: &mut Vec<LocalId>,
        then: &dyn Fn(&Self, &[LocalId]) -> Result<Expr>,
    ) -> Result<Expr> {
        let i = read.len();
        let (Some(&ty), Some(&head)) = (types.get(i), heads.get(i)) else {
            return then(self, read);
        };
        let part = self.from_json_as(ty, head)?;
        let (name, at) = (format!("__a{i}"), format!("[{i}]"));
        self.then(answers, part, &name, &[&at, variant], |m, a| {
            read.push(a);
            m.read_parts(answers, variant, types, heads, read, then)
        })
    }

    fn read_object(&mut self, json: LocalId, of: &Of, o: &Object, answers: Ty) -> Result<Expr> {
        let ty = self.json()?;
        let held = self.local("fields", self.json_part("Obj")?);
        let found = self.holds(ty, "Obj", Some(self.named(held)))?;
        let mut read = Vec::new();
        let body = self.read_fields(json, held, of, o, answers, &mut read)?;
        let arms = vec![
            (found, body),
            (any(ty), self.unexpected(answers, &o.name, json)?),
        ];
        Ok(case(answers, self.read(json), arms))
    }

    /// Reads the fields after those in `read`, and makes the value of all. A
    /// field whose type its default says is left to that.
    fn read_fields(
        &mut self,
        json: LocalId,
        held: LocalId,
        of: &Of,
        o: &Object,
        answers: Ty,
        read: &mut Vec<LocalId>,
    ) -> Result<Expr> {
        let mut written = o.fields.iter().filter(|f| f.written.is_some());
        let Some(f) = written.nth(read.len()) else {
            return self.made_of(json, of, o, answers, read);
        };
        let ty = self.t.substitute(f.ty, &of.args);
        let mut args = vec![self.read(held), self.text(&renamed(&f.name, o.rename))];
        let name = match f.default {
            true => "decode_defaulted_field",
            false => {
                args.push(self.text(f.written.as_deref().unwrap_or("")));
                "decode_field"
            }
        };
        let field = self.std(JSON, name, &[ty], args)?;
        let name = format!("__value_{}", f.name);
        self.then(answers, field, &name, &[], |m, value| {
            read.push(value);
            m.read_fields(json, held, of, o, answers, read)
        })
    }

    fn made_of(
        &mut self,
        json: LocalId,
        of: &Of,
        o: &Object,
        answers: Ty,
        read: &[LocalId],
    ) -> Result<Expr> {
        let written = o.fields.iter().filter(|f| f.written.is_some());
        let (left, needed): (Vec<_>, Vec<_>) = written.zip(read).partition(|(f, _)| f.default);
        let value = |fields: Vec<(Str, Expr)>| {
            let without = |f: &&Field| fields.iter().all(|(n, _)| *n != f.name);
            let rest = o.fields.iter().filter(without);
            let rest = rest.map(|f| f.name.clone()).collect();
            make(
                of.ty,
                match o.variant {
                    None => Make::Struct(of.id, fields, rest),
                    Some(name) => Make::VariantFields(of.id, name.clone(), fields, rest),
                },
            )
        };
        let given = |m: &Self| -> Vec<(Str, Expr)> {
            let one = |(f, v): &(&Field, &LocalId)| (f.name.clone(), m.read(**v));
            needed.iter().map(one).collect()
        };
        if left.is_empty() {
            let fields = given(self);
            return self.answered(json, of, o, answers, fields, &value);
        }
        // The value of the fields that must be there has the defaults of the
        // others.
        let mut names = Vec::new();
        let mut fields = given(self);
        for (f, &found) in left {
            let ty = self.t.substitute(f.ty, &of.args);
            let default = self.local(&format!("__default_{}", f.name), ty);
            names.push((f.name.clone(), self.named(default)));
            let v = self.local("__v", ty);
            let had = self.ty_of(found);
            let arms = vec![
                (self.holds(had, "Some", Some(self.named(v)))?, self.read(v)),
                (self.holds(had, "None", None)?, self.read(default)),
            ];
            fields.push((f.name.clone(), case(ty, self.read(found), arms)));
        }
        let taken = match o.variant {
            None => pattern(of.ty, true, PatternKind::Struct(of.id, names)),
            Some(name) => {
                let mut found = self.holds(of.ty, name, None)?;
                if let PatternKind::Variant { fields, .. } = &mut found.kind {
                    *fields = Some(names);
                }
                found
            }
        };
        let some = value(given(self));
        let mut arms = vec![(taken, self.answered(json, of, o, answers, fields, &value)?)];
        if o.partial {
            arms.push((any(of.ty), self.unexpected(answers, &o.name, json)?));
        }
        Ok(case(answers, some, arms))
    }

    /// `Ok` of the value of `fields`, which a rule may refuse.
    fn answered(
        &mut self,
        json: LocalId,
        of: &Of,
        o: &Object,
        answers: Ty,
        fields: Vec<(Str, Expr)>,
        value: &dyn Fn(Vec<(Str, Expr)>) -> Expr,
    ) -> Result<Expr> {
        if !of.decl.rule || o.variant.is_some() {
            return self.holding(answers, "Ok", value(fields));
        }
        let func = self.checker.option_from(of.id)?;
        let Some(record) = self.t.func(func).params.first().map(|p| p.ty) else {
            return gap("a rule that reads nothing");
        };
        let found = self.checked(of, expr(record, ExprKind::Record(fields)))?;
        let checked = self.local("__checked", of.ty);
        let (some, none) = (
            self.holds(found.ty, "Some", Some(self.named(checked)))?,
            self.holds(found.ty, "None", None)?,
        );
        let arms = vec![
            (some, self.holding(answers, "Ok", self.read(checked))?),
            (none, self.unexpected(answers, &o.name, json)?),
        ];
        Ok(case(answers, found, arms))
    }

    // --- rules -------------------------------------------------------------

    /// `value` where it has the rules of `ty`: those of each type it narrows,
    /// and then its own.
    fn option_from(
        &mut self,
        value: LocalId,
        ty: Ty,
        answers: Ty,
        rule: Option<Expr>,
    ) -> Result<Vec<Stmt>> {
        let of = self.of(ty)?;
        let parents: Vec<Ty> = of.decl.parents.clone();
        let parents: Vec<Ty> = parents
            .iter()
            .map(|&p| self.t.substitute(p, &of.args))
            .collect();
        let reads = parents.first().copied().unwrap_or(ty);
        let mut out = Vec::new();
        let rule = rule.map(|declared| {
            let bool = self.t.ty(Type::Bool);
            let ty = self.t.ty(Type::Func([reads].into(), bool));
            let local = self.local("rule", ty);
            out.push(bind(local, ty, true, declared));
            local
        });
        let held = self.local("parent", reads);
        let none = |m: &Self| Ok(m.bare(&m.of(answers)?, "None"));
        if parents.is_empty() {
            let Some(rule) = rule else {
                return gap("a check of no rule");
            };
            let whole = self.of_record(&of, value)?;
            out.push(bind(held, ty, false, whole));
            let some = self.holding(answers, "Some", self.read(held))?;
            out.push(stmt(self.when(rule, held, some, none(self)?)));
            return Ok(out);
        }
        let made = match &of.decl.shape {
            Shape::Wrapper { .. } => ExprKind::Make(Box::new(Make::Wrapper(vec![self.read(held)]))),
            _ => ExprKind::Group(Box::new(self.read(held))),
        };
        let some = self.holding(answers, "Some", expr(ty, made))?;
        let mut body = match rule {
            Some(rule) => self.when(rule, held, some, none(self)?),
            None => some,
        };
        for (i, &parent) in parents.iter().enumerate().rev() {
            let found = self.parent_check(parent, value)?;
            let inside = match i {
                0 => self.named(held),
                _ => any(parent),
            };
            let arms = vec![
                (self.holds(found.ty, "Some", Some(inside))?, body),
                (any(found.ty), none(self)?),
            ];
            body = case(answers, found, arms);
        }
        out.push(stmt(body));
        Ok(out)
    }

    /// `if rule(value) then some else none`
    fn when(&self, rule: LocalId, value: LocalId, some: Expr, none: Expr) -> Expr {
        let (rule, value) = (Box::new(self.read(rule)), Box::new(self.read(value)));
        let holds = expr(self.t.ty(Type::Bool), ExprKind::Rule(rule, value));
        expr(
            some.ty,
            ExprKind::If(Box::new(If {
                cond: Cond::Holds(holds),
                then: block(some),
                otherwise: Some(block(none)),
            })),
        )
    }

    /// `Some(value)` where it has the rules of `parent`.
    fn parent_check(&self, parent: Ty, value: LocalId) -> Result<Expr> {
        let value = self.read(value);
        let narrows = match &*self.t.kind(parent) {
            Type::Named(id, _) => matches!(self.t.decl(*id).shape, Shape::Subtype(_)),
            _ => false,
        };
        let found = match narrows {
            true => self.checked(&self.of(parent)?, value)?,
            false => {
                let option = self.std_ty("std/option", "Option", &[parent])?;
                self.holding(option, "Some", value)?
            }
        };
        Ok(expr(found.ty, ExprKind::Group(Box::new(found))))
    }

    /// The struct of the fields of the record `value`.
    fn of_record(&mut self, of: &Of, value: LocalId) -> Result<Expr> {
        let ty = self.ty_of(value);
        let kind = self.t.kind(self.t.plain(ty));
        let Type::Record(has) = &*kind else {
            return gap("a struct made of no record");
        };
        let held = self.local("%record~", ty);
        let read = |(name, ty): &(Str, Ty)| {
            let whole = Box::new(self.read(held));
            let read = FieldRead::Record(name.clone());
            (name.clone(), expr(*ty, ExprKind::Field(whole, read)))
        };
        let fields = has.iter().map(read).collect();
        let made = Box::new(Make::Struct(of.id, fields, Vec::new()));
        let value = Box::new(self.read(value));
        Ok(expr(of.ty, ExprKind::Held(held, value, made)))
    }

    // --- phrases -----------------------------------------------------------

    fn phrase(
        &self,
        name: &str,
        table: &str,
        arguments: &[Str],
        params: &[LocalId],
    ) -> Result<Expr> {
        let func = self.checker.std_function(PHRASE, "compiled")?;
        let Some(ty) = self.t.func(func).params.get(2).map(|p| p.ty) else {
            return gap("std's function for a phrase takes no arguments");
        };
        let mut given = Vec::new();
        for (argument, &param) in arguments.iter().zip(params) {
            let of = [self.ty_of(param)];
            let named = || {
                let value = vec![self.read(param)];
                self.std("std/phrase/format", "variant_name", &of, value)
            };
            let args = match &**argument {
                "variant" => vec![named()?],
                "localized_variant" => vec![named()?, self.read(param)],
                _ => vec![self.read(param)],
            };
            given.push(self.std(PHRASE, argument, &of, args)?);
        }
        let args = vec![self.text(name), self.text(table), list(ty, given)];
        self.std(PHRASE, "compiled", &[], args)
    }
}

/// `local = value`
fn bind(local: LocalId, ty: Ty, annotated: bool, value: Expr) -> Stmt {
    Stmt {
        pos: HERE,
        mark: None,
        kind: StmtKind::Bind(Bind {
            local: Some(local),
            ty,
            annotated,
            value,
            stages: Vec::new(),
        }),
    }
}

/// The fields that are read from an object.
struct Object<'f> {
    /// What an error calls it.
    name: String,
    /// The variant they are of, when it is no struct.
    variant: Option<&'f Str>,
    fields: &'f [Field],
    /// The enum has other variants.
    partial: bool,
    rename: Rename,
}
