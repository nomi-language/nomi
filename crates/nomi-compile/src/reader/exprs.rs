//! Expressions: literals, reads of fields, and the forms that hold others.

use nomi_check::elaborate::Enters;
use nomi_check::program::{DeclKind, Means};
use nomi_syntax::ast::{StringPart, TypeExpr, TypeKind};

use super::calls::Written;
use super::names::name_of;
use super::stmts::text;
use super::*;
use crate::syntax::last_name;

impl<'a> Reader<'_, 'a> {
    pub(super) fn exprs(&mut self, nodes: &'a [Node]) -> Result<Vec<Expr>> {
        nodes.iter().map(|x| self.expr(x)).collect()
    }

    pub(super) fn boxed(&mut self, node: &'a Node) -> Result<Box<Expr>> {
        self.expr(node).map(Box::new)
    }

    fn maybe(&mut self, node: &'a Option<Box<Node>>) -> Result<Option<Box<Expr>>> {
        match node {
            Some(node) => self.boxed(node).map(Some),
            None => Ok(None),
        }
    }

    pub(super) fn expr(&mut self, node: &'a Node) -> Result<Expr> {
        if let NodeKind::NamedArg(x) = &node.kind {
            return self.expr(&x.value);
        }
        let of = place(&node.head);
        let ty = self.ty(node.head.id);
        Ok(Expr {
            pos: of.pos,
            span: match node.kind {
                NodeKind::StringInterp(_) => Some(extent(node)),
                _ => of.span,
            },
            ty,
            steps: self.steps(node.head.id)?,
            shown: self.shown(node),
            kind: self.form(node, ty)?,
        })
    }

    /// How an assertion's report shows it, or a test that ends in it.
    fn shown(&self, node: &Node) -> Option<Rc<Shown>> {
        let around = self.texts.of(node)?;
        let form = match &node.kind {
            NodeKind::Lambda(_) | NodeKind::Block(_) | NodeKind::TypeIdent(_) => Form::Silent,
            NodeKind::StringLit(x) if x.triple && !x.raw => Form::Value,
            NodeKind::StringLit(_)
            | NodeKind::IntLit(_)
            | NodeKind::FloatLit(_)
            | NodeKind::CodepointLit(_) => Form::Literal,
            _ => Form::Value,
        };
        Some(Rc::new(Shown {
            text: text(node),
            form,
            around,
        }))
    }

    /// How the value of the expression at `node` enters its place.
    pub(super) fn steps(&self, node: NodeId) -> Result<Vec<Step>> {
        let Some(place) = self.p.elaboration.places.get(&(self.file, node)) else {
            return Ok(Vec::new());
        };
        Ok(match &place.enters {
            Enters::Same => Vec::new(),
            Enters::Held(x) => vec![Step::As(self.typed(x.into))],
            Enters::Parts(_) => vec![Step::As(self.typed(place.ty))],
            Enters::Walked(x) => {
                let item = match (x.item, &*self.kind(self.typed(place.ty))) {
                    (Some(item), _) => self.typed(item),
                    (None, Type::Seq(item)) => *item,
                    _ => return gap("a value gone over for no `Iter`"),
                };
                vec![Step::View(item)]
            }
        })
    }

    pub(super) fn form(&mut self, node: &'a Node, ty: Ty) -> Result<ExprKind> {
        let at = place(&node.head).pos;
        Ok(match &node.kind {
            NodeKind::Ident(_) | NodeKind::TypeIdent(_) => {
                let Some(name) = name_of(node) else {
                    return gap("a name with no text");
                };
                // `todo` with no reason is a name.
                if name.text == "todo" && self.means(name.pos).is_none() {
                    return Ok(ExprKind::Todo("".into()));
                }
                let kind = self.name(node, name, ty)?;
                let function = matches!(kind, ExprKind::Func(_) | ExprKind::Forward(_));
                match (&node.kind, function) {
                    (NodeKind::Ident(_), true) => {
                        ExprKind::Outer(name.text.into(), Box::new(bare(at, ty, kind)))
                    }
                    _ => kind,
                }
            }
            // The name of the `type` that `self` is, as the function it is.
            NodeKind::SelfExpr(_) => {
                let name = super::names::Name {
                    pos: node.head.pos,
                    text: "",
                };
                return self.forward(node, name, ty, |_, values| {
                    Ok(ExprKind::Make(Box::new(Make::Wrapper(values))))
                });
            }
            NodeKind::DotVariant(x) => return self.variant(&x.name, ty),
            NodeKind::IntLit(_)
            | NodeKind::FloatLit(_)
            | NodeKind::DecimalLit(_)
            | NodeKind::PercentLit(_) => return self.number(node, ty),
            NodeKind::CodepointLit(x) => {
                let Type::Named(..) = &*self.kind(ty) else {
                    return gap("a codepoint literal of another type");
                };
                let int = self.tables().ty(Type::Int);
                let value = bare(at, int, ExprKind::Int(i64::from(u32::from(x.value))));
                ExprKind::Make(Box::new(Make::Wrapper(vec![value])))
            }
            NodeKind::StringLit(_) | NodeKind::StringInterp(_) if self.is_tagged(node) => {
                return self.untagged(node, ty);
            }
            NodeKind::StringLit(x) => ExprKind::Text((&*x.value).into()),
            NodeKind::StringInterp(x) => {
                let mut parts = Vec::new();
                for part in &x.parts {
                    parts.push(match part {
                        StringPart::Text(x) => Part::Text((&*x.value).into()),
                        StringPart::Expr(x) => Part::Hole(self.expr(&x.expr)?),
                    });
                }
                ExprKind::Interp(parts)
            }
            NodeKind::TaggedString(x) if self.is_tagged(node) => {
                return self.literal(node, x, ty);
            }
            NodeKind::TaggedString(x) => return self.html(node, x, ty),
            NodeKind::GroupedExpr(x) => ExprKind::Group(self.boxed(&x.expr)?),
            NodeKind::Block(x) => ExprKind::Block(self.stmts(&node.head, x)?),
            NodeKind::If(x) => return self.condition(x, None),
            NodeKind::Case(x) => {
                let subject = match x.value.as_deref() {
                    Some(value) => Some(self.expr(value)?),
                    None => None,
                };
                let arms = self.arms(&x.branches, subject.is_some())?;
                ExprKind::Case(Box::new(Case { subject, arms }))
            }
            NodeKind::Lambda(x) => {
                let Type::Func(types, result) = &*self.tables().kind(ty) else {
                    return gap("a lambda with no type");
                };
                let head = (&node.head, true);
                ExprKind::Lambda(Rc::new(
                    self.closure(head, &x.params, &x.body, types, *result)?,
                ))
            }
            NodeKind::Unary(x) => return self.unary(node, x, ty),
            NodeKind::Binary(x) => return self.binary(node, x, ty),
            NodeKind::Is(x) => {
                ExprKind::Is(self.boxed(&x.value)?, Box::new(self.pattern(&x.pattern)?))
            }
            NodeKind::Call(x) => {
                let written = Written {
                    func: Some(&x.func),
                    args: x.args.iter().collect(),
                    pos: at,
                };
                return self.call(node, written, ty, None);
            }
            NodeKind::FieldAccess(x) => return self.field(node, x, ty),
            NodeKind::TupleLit(x) => ExprKind::Tuple(self.exprs(&x.items)?),
            NodeKind::StructLit(x) => return self.struct_lit(node, x, ty),
            NodeKind::ListLit(x) => {
                if let Some(of) = self.variant_named(x.type_name.as_deref(), ty) {
                    return self.variant_literal(node, of);
                }
                return self.sequence(node, x, ty);
            }
            NodeKind::MapLit(x) => {
                if let Some(of) = self.variant_named(x.type_name.as_deref(), ty) {
                    return self.variant_literal(node, of);
                }
                let mut entries = Vec::new();
                for x in &x.entries {
                    entries.push((self.expr(&x.key)?, self.expr(&x.value)?));
                }
                ExprKind::Map(entries, self.spreads(&x.spreads)?, self.lookup(ty)?)
            }
            NodeKind::RangeLit(x) => {
                let (from, to) = (self.maybe(&x.start)?, self.maybe(&x.end)?);
                ExprKind::Range(from, to, x.inclusive)
            }
            NodeKind::TryOp(ast::TryOp { expr: Some(x) }) => {
                let value = self.boxed(x)?;
                self.attempt(node, value, text(node), at)?
            }
            NodeKind::Unwrap(x) => ExprKind::Must(self.boxed(&x.expr)?, texts::must(&x.expr)),
            NodeKind::Dbg(ast::Dbg { expr: Some(x) }) => ExprKind::Dbg(self.boxed(x)?, text(x)),
            NodeKind::Assertion(x) => {
                let Some(about) = x.expr.as_deref() else {
                    return gap("an assertion of nothing");
                };
                let keyword = match x.refute {
                    true => Keyword::Refute,
                    false => Keyword::Assert,
                };
                self.assertion(keyword, at, about, Vec::new())?
            }
            NodeKind::Ascription(x) => ExprKind::Ascribe(self.boxed(&x.value)?),
            NodeKind::CurrentValue(_) => ExprKind::Old,
            NodeKind::ConcurrentBlock(x) => {
                let scope = match x.scope.as_deref() {
                    Some(name) => self.bind(name.head.pos, &name.kind.name),
                    None => {
                        let scope = self.world.std_decl("std/tasks", "ConcurrentScope");
                        let scope = scope.and_then(|x| self.world.type_id(x));
                        let ty = scope.map_or(Type::Open, |x| Type::Named(x, [].into()));
                        self.local("", self.tables().ty(ty), Point::MADE)
                    }
                };
                ExprKind::Concurrent(scope, self.block(&x.body)?)
            }
            NodeKind::Return(x) => ExprKind::Return(self.maybe(&x.value)?),
            NodeKind::Break(x) => ExprKind::Break(self.maybe(&x.value)?),
            NodeKind::Continue(_) => ExprKind::Continue,
            NodeKind::Todo(x) => {
                let reason = x.reason.as_deref();
                ExprKind::Todo(reason.map_or("", |x| &x.kind.value).into())
            }
            NodeKind::Unreachable(x) => {
                let reason = x.reason.as_deref();
                ExprKind::Unreachable(reason.map_or("", |x| &x.kind.value).into())
            }
            other => {
                let name = nomi_syntax::shape::Shape::name(other);
                return gap(format!("an expression: {name}"));
            }
        })
    }

    pub(super) fn attempt(
        &self,
        node: &'a Node,
        value: Box<Expr>,
        text: Str,
        whole: Point,
    ) -> Result<ExprKind> {
        let Some(found) = self.p.elaboration.tries.get(&self.key(node)) else {
            return gap("a `try` the checker did not record");
        };
        let from = match &found.converts {
            None => None,
            Some(from) => Some(Box::new(self.answer(from, "from")?)),
        };
        Ok(ExprKind::Try(value, whole, text, from))
    }

    fn number(&self, node: &Node, ty: Ty) -> Result<ExprKind> {
        let float = |text: &str| match text.replace('_', "").parse() {
            Ok(x) => Ok(ExprKind::Float(x)),
            Err(_) => gap(format!("a number: {text}")),
        };
        let kind = &*self.kind(ty);
        Ok(match &node.kind {
            NodeKind::IntLit(x) => match (kind, x.value.as_i64()) {
                (Type::Byte, Some(x)) => ExprKind::Byte(x as u8),
                (Type::Float, Some(x)) => ExprKind::Float(x as f64),
                (Type::Float, None) => return float(&x.value.to_string()),
                (Type::Decimal, _) => ExprKind::Decimal(x.value.to_string().into()),
                (_, Some(x)) => ExprKind::Int(x),
                (_, None) => ExprKind::BigInt(x.value.to_string().into()),
            },
            NodeKind::PercentLit(x) => {
                let text = percent(&x.lexeme.replace('_', ""));
                match kind {
                    Type::Float => return float(&text),
                    _ => ExprKind::Decimal(text.into()),
                }
            }
            NodeKind::DecimalLit(x) => ExprKind::Decimal((&*x.lexeme).into()),
            NodeKind::FloatLit(x) => match kind {
                Type::Decimal => ExprKind::Decimal((&*x.lexeme).into()),
                _ => return float(&x.lexeme),
            },
            _ => return gap("a number of another form"),
        })
    }

    pub(super) fn literal_kind(&self, node: &Node, ty: Ty) -> Result<ExprKind> {
        match &node.kind {
            NodeKind::StringLit(x) => Ok(ExprKind::Text((&*x.value).into())),
            _ => self.number(node, ty),
        }
    }

    // --- strings that a type reads -------------------------------------------

    fn is_tagged(&self, node: &Node) -> bool {
        self.p.elaboration.tagged.contains_key(&self.key(node))
    }

    /// The string `node`, which its place reads as a `ty`: the literal whose
    /// tag is the type's name.
    fn untagged(&mut self, node: &'a Node, ty: Ty) -> Result<ExprKind> {
        let Some(found) = self.p.elaboration.tagged.get(&self.key(node)) else {
            return gap("a typed literal the checker did not record");
        };
        let tag: Box<str> = self.decl_text(found.tag).into();
        let (parts, raw, triple) = match &node.kind {
            NodeKind::StringInterp(x) => (&x.parts[..], false, x.triple),
            NodeKind::StringLit(x) => (&[][..], x.raw, x.triple),
            _ => return gap("a typed literal that is no string"),
        };
        let mut read = vec![Part::Text("".into())];
        if let NodeKind::StringLit(x) = &node.kind {
            read = vec![Part::Text((&*x.value).into())];
        }
        self.parts(parts, &mut read)?;
        let mut shown = node.clone();
        shown.kind = ast::TaggedString {
            tag: tag.clone(),
            raw,
            triple,
            parts: match &node.kind {
                NodeKind::StringLit(x) => vec![StringPart::Text(ast::StringText {
                    value: x.value.clone(),
                    dollars: x.dollars.clone(),
                })],
                _ => parts.to_vec(),
            },
            body_col: 0,
        }
        .into();
        let mut at = place(&node.head).pos;
        let last = extent(node).end;
        at.col += tag.len() as i32;
        self.read_literal(
            node,
            &tag,
            (raw, triple),
            (at, last),
            read,
            text(&shown),
            ty,
        )
    }

    fn literal(&mut self, node: &'a Node, x: &'a ast::TaggedString, ty: Ty) -> Result<ExprKind> {
        let mut read = vec![Part::Text("".into())];
        self.parts(&x.parts, &mut read)?;
        let at = (place(&node.head).pos, extent(node).end);
        self.read_literal(node, &x.tag, (x.raw, x.triple), at, read, text(node), ty)
    }

    /// Adds the parts of a string: texts and holes take turns, with a text
    /// first and last.
    fn parts(&mut self, parts: &'a [StringPart], out: &mut Vec<Part>) -> Result<()> {
        for part in parts {
            match (part, out.last_mut()) {
                (StringPart::Text(x), Some(Part::Text(before))) => {
                    *before = format!("{before}{}", x.value).into();
                }
                (StringPart::Text(x), _) => out.push(Part::Text((&*x.value).into())),
                (StringPart::Expr(x), _) => {
                    out.extend([Part::Hole(self.expr(&x.expr)?), Part::Text("".into())]);
                }
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn read_literal(
        &self,
        node: &Node,
        written: &str,
        (raw, triple): (bool, bool),
        (at, last): (Point, Point),
        parts: Vec<Part>,
        text: Str,
        ty: Ty,
    ) -> Result<ExprKind> {
        let Some(found) = self.p.elaboration.tagged.get(&self.key(node)) else {
            return gap("a typed literal the checker did not record");
        };
        let t = self.tables();
        let decl = self.world.type_id(found.tag)?;
        // A tag written without its type's arguments takes the literal's.
        let tag = match &*self.kind(ty) {
            Type::Named(of, _) if *of == decl => ty,
            _ => t.ty(Type::Named(decl, [].into())),
        };
        let shown = match text.contains('\n') {
            true if raw => format!("{written}`…`"),
            true if triple => format!("{written}\"\"\"…\"\"\""),
            true => format!("{written}\"…\""),
            false => text.to_string(),
        };
        let col = (at.col - written.len() as i32).max(1);
        let checked = format!("{written} literal at {}:{col}", at.line);
        Ok(ExprKind::Literal(Rc::new(Literal {
            whole: Span {
                start: Point { col, ..at },
                end: point(node.head.span.end).unwrap_or_default(),
            },
            at,
            last,
            name: format!("{shown} at {}:{col}", at.line).into(),
            tag,
            slot: found
                .slot
                .map_or_else(|| t.ty(Type::Open), |x| self.typed(x)),
            parts,
            checked: found.checked.then(|| checked.into()),
        })))
    }

    /// An `Html` literal: the pieces that its text and what writes each slot
    /// make, put together.
    fn html(&mut self, node: &'a Node, x: &'a ast::TaggedString, ty: Ty) -> Result<ExprKind> {
        let t = self.tables();
        let at = place(&node.head).pos;
        let assemble = self
            .world
            .function(self.world.std_decl("std/html", "assemble")?)?;
        let string = t.ty(Type::String);
        let (mut items, mut pending) = (Vec::new(), String::new());
        for part in &x.parts {
            let slot = match part {
                StringPart::Text(x) => {
                    pending.push_str(&x.value);
                    continue;
                }
                StringPart::Expr(x) => &*x.expr,
            };
            let found = self.p.elaboration.slots.get(&self.key(slot)).cloned();
            let Some((decl, writes)) = found.and_then(|x| Some((x.by.decl?, x))) else {
                return gap("a slot of an `Html` literal the checker did not record");
            };
            if let Some(attribute) = &writes.attribute {
                pending.truncate(attribute.starts);
            }
            if !pending.is_empty() {
                let text = std::mem::take(&mut pending);
                items.push(bare(at, string, ExprKind::Text(text.into())));
            }
            let start = place(&slot.head);
            let start = start.start.unwrap_or(start.pos);
            let pos = Point {
                col: (start.col - 2).max(1),
                ..start
            };
            let callee = self.callee(decl, &writes.by)?;
            let ty = self.answers(&callee).unwrap_or(ty);
            let name = writes
                .attribute
                .map(|x| ExprKind::Text(x.name.as_ref().into()));
            let name = name.map(|x| bare(pos, string, x));
            let mut args = Vec::from_iter(name);
            args.push(self.expr(slot)?);
            items.push(bare(pos, ty, called(callee, args)));
        }
        if !pending.is_empty() {
            items.push(bare(at, string, ExprKind::Text(pending.into())));
        }
        let Some(list) = t.func(assemble).params.first().map(|x| x.ty) else {
            return gap("an `Html` that nothing puts together");
        };
        // A text among the pieces enters the list as the others do.
        if let Type::List(piece) = &*t.kind(list) {
            for item in &mut items {
                if item.ty != *piece {
                    item.steps.push(Step::As(*piece));
                }
            }
        }
        let spreads = Vec::new();
        let list = bare(at, list, ExprKind::List(Seqs { items, spreads }));
        let call = called(Callee::Fn(assemble, Vec::new()), vec![list]);
        Ok(ExprKind::Tagged(Box::new(bare(at, ty, call))))
    }

    // --- fields -------------------------------------------------------------

    fn field(&mut self, node: &'a Node, x: &'a ast::FieldAccess, ty: Ty) -> Result<ExprKind> {
        let name = &x.field.kind.name;
        if self.p.elaboration.app_reads.contains_key(&self.key(node)) {
            return Ok(ExprKind::App((&**name).into()));
        }
        let item = self.p.elaboration.items.get(&self.key(node)).copied();
        let read = matches!(
            self.means(x.field.head.pos),
            None | Some(Means::Field { .. })
        );
        if let (false, None, Some(of)) = (read, item, name_of(node)) {
            return self.name(node, of, ty);
        }
        let object = self.boxed(&x.object)?;
        if let Some(n) = item {
            return Ok(ExprKind::Field(object, FieldRead::Tuple(n)));
        }
        let field: Str = (&**name).into();
        let read = match &*self.kind(object.ty) {
            Type::Record(_) => FieldRead::Record(field),
            Type::Named(decl, _) => match &self.tables().decl(*decl).shape {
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

    fn struct_lit(&mut self, node: &'a Node, x: &'a ast::StructLit, ty: Ty) -> Result<ExprKind> {
        let mut fields = Vec::new();
        for field in &x.fields {
            fields.push(((&*field.name).into(), self.expr(&field.value)?));
        }
        if let Some(base) = x.spread.as_deref() {
            let base = self.expr(base)?;
            return Ok(ExprKind::Update(Box::new(Update { base, fields })));
        }
        self.struct_of((node, x.type_name.as_deref()), ty, fields)
    }

    /// The variant a literal is named for, by the name it is declared with.
    fn variant_text<'b>(&'b self, name: Option<&'b TypeExpr>) -> &'b str {
        let Some(mut name) = name else {
            return "";
        };
        while let TypeKind::QualifiedType(x) = &name.kind {
            name = &x.member;
        }
        match self.decl_at(name.head.pos) {
            Some(decl) if self.p.decls[decl].kind == DeclKind::Variant => self.decl_text(decl),
            _ => last_name(name),
        }
    }

    /// A literal of these fields. One of a type that wraps a struct makes the
    /// struct, and so does one of a variant that embeds it.
    fn struct_of(
        &self,
        (node, name): (&'a Node, Option<&'a TypeExpr>),
        ty: Ty,
        fields: Vec<(Str, Expr)>,
    ) -> Result<ExprKind> {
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
            let kind = self.struct_of((node, name), ty, fields)?;
            Ok(vec![bare(place(&node.head).pos, ty, kind)])
        };
        let left = |all: &[nomi_build::input::Field]| -> Vec<Str> {
            let written = |x: &&nomi_build::input::Field| fields.iter().all(|(n, _)| *n != x.name);
            all.iter().filter(written).map(|x| x.name.clone()).collect()
        };
        Ok(ExprKind::Make(Box::new(match shape {
            Shape::Struct(all) => {
                let left = left(&all);
                Make::Struct(decl, fields, left)
            }
            Shape::Enum(variants) => {
                let name = self.variant_text(name);
                let of = variants.iter().find(|x| &*x.name == name);
                match of.map(|x| &x.payload) {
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

    // --- collections ----------------------------------------------------------

    /// The variant of the enum `ty` that a literal is named for, and what it
    /// holds: `Json.Obj{"a" => 1}`.
    fn variant_named(&self, name: Option<&TypeExpr>, ty: Ty) -> Option<(TypeId, Str, Ty)> {
        let t = self.tables();
        let kind = self.kind(ty);
        let Type::Named(id, args) = &*kind else {
            return None;
        };
        let decl = t.decl(*id);
        let Shape::Enum(all) = &decl.shape else {
            return None;
        };
        let name = self.variant_text(name);
        let found = all.iter().find(|x| &*x.name == name)?;
        let Payload::Value { ty, .. } = &found.payload else {
            return None;
        };
        let held = t.plain(t.substitute(*ty, &t.args_of(*id, args)));
        Some((*id, found.name.clone(), held))
    }

    fn variant_literal(
        &mut self,
        node: &'a Node,
        (id, name, held): (TypeId, Str, Ty),
    ) -> Result<ExprKind> {
        let of = place(&node.head);
        let value = Expr {
            span: of.span,
            ..bare(of.pos, held, self.form(node, held)?)
        };
        Ok(ExprKind::Make(Box::new(Make::Variant(
            id,
            name,
            vec![value],
        ))))
    }

    fn spreads(&mut self, spreads: &'a [ast::Spread]) -> Result<Vec<(usize, Expr)>> {
        let spread = |x: &'a ast::Spread| Ok((x.at as usize, self.expr(&x.head)?));
        spreads.iter().map(spread).collect()
    }

    fn sequence(&mut self, node: &'a Node, x: &'a ast::ListLit, ty: Ty) -> Result<ExprKind> {
        let seqs = Seqs {
            items: self.exprs(&x.items)?,
            spreads: self.spreads(&x.spreads)?,
        };
        match &*self.kind(ty) {
            Type::List(_) => Ok(ExprKind::List(seqs)),
            Type::Set(_) => Ok(ExprKind::Set(seqs)),
            Type::Vector(_) => Ok(ExprKind::Vector(seqs)),
            Type::Named(decl, _) => match &self.tables().decl(*decl).shape {
                Shape::Enum(all) => {
                    let name = self.variant_text(x.type_name.as_deref());
                    let of = all.iter().find(|x| &*x.name == name).map(|x| &x.payload);
                    let Some(&(Payload::Embedded(own) | Payload::Value { ty: own, .. })) = of
                    else {
                        return gap("a literal of a variant with no value");
                    };
                    let at = place(&node.head).pos;
                    let value = bare(at, self.held(ty, own), ExprKind::List(seqs));
                    let made = Make::Variant(*decl, name.into(), vec![value]);
                    Ok(ExprKind::Make(Box::new(made)))
                }
                // One of a type that wraps a collection makes the collection.
                _ => Ok(ExprKind::List(seqs)),
            },
            _ => gap("a sequence literal of another type"),
        }
    }

    /// The `Option` a lookup in the map `ty`, or the one it wraps, answers.
    pub(super) fn lookup(&self, ty: Ty) -> Result<Ty> {
        let t = self.tables();
        match &*self.kind(ty) {
            Type::Map(_, had) => {
                let option = self
                    .world
                    .type_id(self.world.std_decl("std/option", "Option")?)?;
                Ok(t.ty(Type::Named(option, [*had].into())))
            }
            Type::Named(decl, _) => match t.decl(*decl).shape {
                Shape::Wrapper {
                    inner: Some(inner), ..
                } => self.lookup(self.held(ty, inner)),
                _ => gap("a map that is none"),
            },
            _ => gap("a map that is none"),
        }
    }

    // --- choices --------------------------------------------------------------

    pub(super) fn condition(&mut self, x: &'a ast::If, piped: Option<Expr>) -> Result<ExprKind> {
        let value = match (piped, x.cond.as_deref()) {
            (Some(value), _) => value,
            (None, Some(cond)) => self.expr(cond)?,
            (None, None) => return gap("an `if` with no condition"),
        };
        let cond = match x.cond_pattern.as_deref() {
            None => Cond::Holds(value),
            Some(pattern) => Cond::Matches(self.pattern(pattern)?, value),
        };
        let then = self.arm(&x.then)?;
        let otherwise = match x.otherwise.as_deref() {
            None => None,
            Some(other) => Some(self.expr(other)?),
        };
        Ok(ExprKind::If(Box::new(If {
            cond,
            then,
            otherwise,
        })))
    }

    /// The arms of a `case`. With nothing to match, their patterns are
    /// conditions.
    pub(super) fn arms(
        &mut self,
        arms: &'a [Syntax<ast::CaseBranch>],
        patterns: bool,
    ) -> Result<Vec<Arm>> {
        let mut out = Vec::new();
        for arm in arms {
            let pattern = &*arm.kind.pattern;
            let test = match (patterns, &pattern.kind) {
                (true, _) => Test::Pattern(self.pattern(pattern)?),
                (false, NodeKind::WildcardPattern(_)) => Test::Always(place(&pattern.head).pos),
                (false, _) => Test::Holds(self.expr(pattern)?),
            };
            let guard = match arm.kind.guard.as_deref() {
                None => None,
                Some(guard) => Some(self.expr(guard)?),
            };
            let body = self.expr(&arm.kind.body)?;
            out.push(Arm { test, guard, body });
        }
        Ok(out)
    }
}

/// A call that no text writes, of `callee` with `args`.
fn called(callee: Callee, args: Vec<Expr>) -> ExprKind {
    ExprKind::Call(Box::new(Call {
        callee,
        order: (0..args.len()).collect(),
        args: args.into_iter().map(Arg::Value).collect(),
        never: false,
        by_name: false,
        of_module: true,
        member: false,
        through: Through::Name,
    }))
}

/// Where a string's own text starts and ends, as far as its holes say.
fn extent(node: &Node) -> Span {
    fn reach(node: &Node) -> Point {
        let at = place(&node.head).pos;
        match &node.kind {
            NodeKind::StringLit(x) => point(x.end).unwrap_or(at),
            NodeKind::StringInterp(x) => point(x.end).unwrap_or_else(|| parts(&x.parts, at)),
            NodeKind::TaggedString(x) => parts(&x.parts, at),
            _ => at,
        }
    }
    fn parts(all: &[StringPart], at: Point) -> Point {
        let ends = all.iter().filter_map(|x| match x {
            StringPart::Expr(x) => Some(reach(&x.expr)),
            StringPart::Text(_) => None,
        });
        ends.fold(at, |a, b| match (b.line, b.col) > (a.line, a.col) {
            true => b,
            false => a,
        })
    }
    Span {
        start: place(&node.head).pos,
        end: reach(node),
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
