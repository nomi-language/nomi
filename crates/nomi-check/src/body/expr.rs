//! Expressions: which rule checks each kind.

use super::aside::Quoted;
use nomi_syntax::ast::{Is, Node, NodeId, NodeKind, Span, StringPart};
use nomi_syntax::token::Pos;

use crate::arena::{DeclId, TypeId};
use crate::coverage::Coverage;
use crate::declare::annotation::Bare;
use crate::diagnostic::{Diagnostic, Edit, Fix, Matched, Problem};
use crate::elaborate::{Display, Place, Rows, Step};
use crate::exit::Closed;
use crate::infer::Mode;
use crate::known::Item;
use crate::misfit::Misfit;
use crate::misshapen::Misshapen;
use crate::print::spelled;
use crate::program::{LocalKind, Shape};
use crate::rules::repeats::Miswritten;
use crate::rules::tests::Mistested;
use crate::types::TypeKind;

use super::instead::Compared;
use super::pattern::Binds;
use super::syntax::{argument, is_literal, names_in, path_text, pattern_text};
use super::{upto, Boundary, Checker, Ty};
use crate::source::Extent;

impl<'a> Checker<'_, 'a> {
    /// Checks `node` where nothing says what type it is to have.
    pub(super) fn expr(&mut self, node: &'a Node) -> Ty {
        self.depth += 1;
        let ty = self.expr_kind(node);
        self.depth -= 1;
        let ty = self.ranged(node, ty);
        self.record(node, ty);
        ty
    }

    /// Checks `node` where a `want` is asked for. The answer is what it is,
    /// which may not be that.
    pub(super) fn expr_as(&mut self, node: &'a Node, want: TypeId) -> Ty {
        let want = self.resolved(want);
        let outer = self.body.expected;
        // A place whose type nothing declares asks for what the one around it
        // does.
        if *self.kind(want) != TypeKind::Unknown {
            self.body.expected = Some(want);
        }
        self.depth += 1;
        let ty = self.expr_kind_as(node, want);
        self.depth -= 1;
        self.body.expected = outer;
        self.placed(node, ty, want)
    }

    /// The type of a `node` of `ty` where a `want` is asked for: what is
    /// known of its value may prove more than its type says.
    pub(super) fn placed(&mut self, node: &'a Node, ty: Ty, want: TypeId) -> Ty {
        let mut ty = self.ranged(node, ty);
        // Its type is one of the things that say what its value can be.
        self.found(node.head.id, ty);
        let proven = self.proven(node, ty, want);
        ty = proven
            .or_else(|| self.callback_passed(node, ty, want))
            .or(ty);
        self.record(node, ty);
        self.note(node.head.id, Step::Place(Place::of(want)));
        ty
    }

    /// Notes that a `want` is what the place of `node` asks for, once a call
    /// has solved it.
    pub(super) fn asks(&mut self, node: &Node, want: TypeId) {
        self.note(node.head.id, Step::Place(Place::of(want)));
    }

    fn expr_kind(&mut self, node: &'a Node) -> Ty {
        let pos = node.head.pos;
        match &node.kind {
            NodeKind::IntLit(_) => self.std(Item::Int, &[]),
            NodeKind::Ident(x) if *x.name == *"_" => self.hole_in(node, None),
            NodeKind::FloatLit(_) => self.std(Item::Float, &[]),
            NodeKind::DecimalLit(_) | NodeKind::PercentLit(_) => self.std(Item::Decimal, &[]),
            NodeKind::CodepointLit(_) => self.std(Item::Codepoint, &[]),
            NodeKind::StringLit(x) => {
                let source = &x.source;
                let dollars: Vec<_> = x.dollars.iter().collect();
                self.in_text(Quoted { source, pos }, &dollars);
                self.std(Item::String, &[])
            }
            NodeKind::StringInterp(x) => {
                let mut dollars = Vec::new();
                for part in &x.parts {
                    match part {
                        StringPart::Text(x) => dollars.extend(&x.dollars),
                        StringPart::Expr(x) => {
                            let ty = self.expr(&x.expr);
                            self.interpolated(&x.expr, ty);
                        }
                    }
                }
                let source = &x.source;
                self.in_text(Quoted { source, pos }, &dollars);
                self.std(Item::String, &[])
            }
            NodeKind::TaggedString(x) => self.tagged(node, x, None),
            NodeKind::ListLit(x) => self.list(node, x, None),
            NodeKind::MapLit(x) => self.map(node, x, None),
            NodeKind::TupleLit(x) => self.tuple(&x.items, None),
            NodeKind::StructLit(x) => self.struct_lit(node, x, None),
            NodeKind::Ident(_) | NodeKind::TypeIdent(_) | NodeKind::FieldAccess(_) => {
                let found = self.reference(node, false);
                self.instantiated(node, found)
            }
            NodeKind::DotVariant(x) => self.dot_variant(pos, &x.name, false),
            NodeKind::SelfExpr(_) => self.self_value(pos),
            NodeKind::Unary(x) => self.unary(node, x, None),
            NodeKind::Binary(x) => self.binary(node, x, None),
            NodeKind::GroupedExpr(x) => self.expr(&x.expr),
            NodeKind::Is(x) => {
                let ty = self.expr(&x.value);
                self.in_scope(Span::default(), None, |c| c.is_match(pos, x, ty));
                self.std(Item::Bool, &[])
            }
            NodeKind::Ascription(x) => {
                let Some(ty) = self.annotated(&x.ty) else {
                    self.expr(&x.value);
                    return None;
                };
                self.same_type(node, &x.value, &x.ty, ty);
                let have = self.expr_as(&x.value, ty);
                if let Some(have) = have {
                    let before = self.program().diagnostics.len();
                    self.must_fit("type mismatch", &x.value, ty, have);
                    if self.program().diagnostics.len() > before {
                        let help = self.conversion(&x.value, ty, have);
                        if let Some(last) = self.program().diagnostics.last_mut() {
                            last.help.splice(0..0, help);
                        }
                    }
                }
                Some(ty)
            }
            NodeKind::If(x) => self.if_else(node, x, None),
            NodeKind::Case(x) => self.case(node, x, None),
            NodeKind::Block(_) => self.block_node(node, None),
            NodeKind::With(x) => {
                self.with(node, x);
                Some(self.unit())
            }
            NodeKind::Defer(x) => self.defer(pos, x),
            NodeKind::Dbg(x) => {
                let Some(shown) = x.expr.as_deref() else {
                    self.misshapen(pos, Misshapen::DbgOfNothing);
                    return None;
                };
                let ty = self.expr(shown);
                self.shows(node, ty);
                ty
            }
            NodeKind::Unwrap(x) => {
                let ty = self.expr(&x.expr);
                self.payload(node, None, &x.expr, ty)
            }
            NodeKind::Todo(_) | NodeKind::Unreachable(_) => self.never(),
            NodeKind::ConcurrentBlock(x) => self.concurrent(pos, x.scope.as_deref(), &x.body),
            NodeKind::Call(x) => self.call(node, x, None),
            NodeKind::FilePath(_) => None,
            NodeKind::RangeLit(x) => self.range(pos, x, None),
            NodeKind::Lambda(x) => self.lambda(&node.head, x, true),
            NodeKind::Return(x) => self.returned(pos, x.value.as_deref()),
            NodeKind::Break(x) => self.broken(pos, x.value.as_deref()),
            NodeKind::Continue(x) => self.continued(pos, x.value.as_deref()),
            NodeKind::TryOp(x) => {
                let ty = self.expr(x.expr.as_deref()?);
                self.tried(node, ty)
            }
            NodeKind::Then(_) | NodeKind::Tap(_) => None,
            NodeKind::CurrentValue(_) => {
                if self.body.old.is_none() {
                    self.problem(pos, Problem::NothingToUpdate);
                }
                let old = self.body.old.as_ref().map(|x| x.ty);
                old.and_then(|x| self.if_known(x))
            }
            NodeKind::NamedArg(x) => self.expr(&x.value),

            NodeKind::Binding(x) => self.binding(node, x),
            NodeKind::PatternBinding(x) => self.pattern_binding(node, x),
            NodeKind::PatternDestructure(x) => {
                let ty = self.expr(&x.value);
                let with = Compared {
                    value: Some(&x.value),
                    guarded: false,
                };
                self.shadows_once(&x.pattern, with);
                let defined = self.body.defined.len();
                self.bound_once(&x.pattern);
                self.pattern(&x.pattern, ty);
                self.all_decided(defined, &x.value);
                self.note_assertion(node.head.id, ty);
                self.asserts(pos, "assert");
                Some(self.unit())
            }
            NodeKind::ExprStmt(x) => self.expr(&x.expr),
            NodeKind::Assertion(x) => self.assertion(node, x),
            NodeKind::Subtests(x) => self.subtests(node, x),
            NodeKind::BindingElse(_) | NodeKind::ErrorNode(_) => None,

            NodeKind::WildcardPattern(_)
            | NodeKind::IdentPattern(_)
            | NodeKind::AsPattern(_)
            | NodeKind::OrPattern(_)
            | NodeKind::EnumPattern(_)
            | NodeKind::StructPattern(_)
            | NodeKind::TuplePattern(_)
            | NodeKind::ListPattern(_)
            | NodeKind::MapPattern(_) => None,

            NodeKind::FuncDef(_)
            | NodeKind::OnceBinding(_)
            | NodeKind::TestDecl(_)
            | NodeKind::GroupSubtests(_)
            | NodeKind::StructDef(_)
            | NodeKind::EnumDef(_)
            | NodeKind::TypeDef(_)
            | NodeKind::TypeAlias(_)
            | NodeKind::InterfaceDef(_)
            | NodeKind::ImplBlock(_)
            | NodeKind::ImplConformance(_)
            | NodeKind::ImportStmt(_)
            | NodeKind::ImportBlock(_)
            | NodeKind::KeywordDecl(_)
            | NodeKind::EmbedDecl(_)
            | NodeKind::ExternFunc(_)
            | NodeKind::ExternType(_) => {
                if let Some(what) = Miswritten::of_body(node) {
                    self.problem(node.head.pos, Problem::Miswritten(what));
                }
                self.nested(node);
                Some(self.unit())
            }
        }
    }

    /// The call that converts `value`, a `have`, to the `want` it is written
    /// `as`.
    fn conversion(&mut self, value: &Node, want: TypeId, have: TypeId) -> Option<String> {
        let by = [
            (Item::Int, Item::Float, "Int.to_float"),
            (Item::Float, Item::Int, "Float.to_int"),
            (Item::String, Item::Int, "String.to_int"),
            (Item::String, Item::Float, "String.to_float"),
            (Item::Int, Item::String, "Int.to_string"),
            (Item::Float, Item::String, "Float.to_string"),
            (Item::Decimal, Item::Float, "Decimal.to_float"),
            (Item::Decimal, Item::Int, "Decimal.to_int"),
            (Item::Byte, Item::Int, "Byte.to_int"),
            (Item::Codepoint, Item::Int, "Codepoint.to_int"),
            (Item::Bool, Item::String, "Display.to_string"),
            (Item::Decimal, Item::String, "Decimal.to_string"),
            (Item::Codepoint, Item::String, "Codepoint.to_string"),
        ];
        let mut by = by.into_iter();
        let by = by.find(|x| self.is(Some(have), x.0) && self.is(Some(want), x.1))?;
        Some(format!(
            "`as` doesn't convert a value; write `{}({})`",
            by.2,
            self.written(value)
        ))
    }

    /// Checks the pattern of `value is pattern`, a value of `ty`.
    fn is_match(&mut self, pos: Pos, x: &'a Is, ty: Ty) {
        let pattern = &*x.pattern;
        let names = names_in(pattern);
        for of in &names {
            let name = self.intern(of.name);
            let problem = Problem::Coverage(Coverage::IsBinds { name });
            let help = self.instead_of_is(&x.value, pattern, of);
            self.problem_helped(of.pos, problem, help, None);
        }
        let always = self.verdict(pattern, ty, Binds::Always);
        if let (Some(true), true, Some(ty)) = (always, names.is_empty(), ty) {
            let (pattern, ty) = (pattern_text(pattern).into(), self.resolved(ty));
            self.problem(pos, Problem::Coverage(Coverage::AlwaysIs { pattern, ty }));
        }
    }

    /// Notes that an interpolation shows `node`, a value of `ty`.
    pub(super) fn interpolated(&mut self, node: &Node, ty: Ty) {
        if let Some(ty) = ty {
            self.note(node.head.id, Step::Shown(Display::of(ty)));
        }
    }

    /// A type's name where a `Type<T>` is asked for.
    fn type_name_as(&mut self, node: &'a Node, want: TypeId) -> Ty {
        if !self.is(Some(want), Item::Type) {
            return None;
        }
        let env = self.body.env.clone();
        let (module, name) = match &node.kind {
            NodeKind::TypeIdent(x) => (None, &x.name),
            NodeKind::FieldAccess(x) => (Some(path_text(&x.object)?), &x.field.kind.name),
            _ => return None,
        };
        let text = self.intern(name);
        let ty = match env.param(text).filter(|_| module.is_none()) {
            Some(param) => self.program().types.param(param),
            None => {
                let decl = self.declared.type_named(&env, module.as_deref(), name)?;
                self.program().types.named(decl, &[])
            }
        };
        let known = match &node.kind {
            NodeKind::TypeIdent(x) => self.find(&x.name).is_some(),
            _ => true,
        };
        if known {
            self.reference(node, true);
        }
        self.std(Item::Type, &[ty])
    }

    fn expr_kind_as(&mut self, node: &'a Node, want: TypeId) -> Ty {
        if let Some(ty) = self
            .text_as(node, want)
            .or_else(|| self.type_name_as(node, want))
        {
            return Some(ty);
        }
        if let NodeKind::RangeLit(x) = &node.kind {
            return self.range(node.head.pos, x, Some(want));
        }
        if self.program().is_subtype(want) && self.is_literal_of(node, want) {
            return self.literal_as(node, want);
        }
        if self.takes_number(node, want) {
            return self.number_as(node, want);
        }
        let is_form = self.program().is_subtype(want) && self.is_form_of(node, want);
        let before = self.program().diagnostics.len();
        let ty = match &node.kind {
            NodeKind::DotVariant(x) => self.dot_variant(node.head.pos, &x.name, false),
            NodeKind::Ident(x) if *x.name == *"_" => self.hole_in(node, Some(want)),
            NodeKind::Ident(_) | NodeKind::TypeIdent(_) | NodeKind::FieldAccess(_) => {
                self.reference_as(node, want)
            }
            NodeKind::GroupedExpr(x) => self.expr_as(&x.expr, want),
            NodeKind::NamedArg(x) => self.expr_as(&x.value, want),
            NodeKind::Call(x) => self.call(node, x, Some(want)),
            NodeKind::Binary(x) => self.binary(node, x, Some(want)),
            NodeKind::Unary(x) => self.unary(node, x, Some(want)),
            NodeKind::Case(x) => self.case(node, x, Some(want)),
            NodeKind::TryOp(x) => self.try_as(node, x.expr.as_deref()?, want),
            NodeKind::Block(_) => self.block_node(node, Some(want)),
            NodeKind::If(x) => self.if_else(node, x, Some(want)),
            NodeKind::Dbg(x) => {
                let Some(shown) = x.expr.as_deref() else {
                    return self.expr(node);
                };
                let ty = self.expr_as(shown, want);
                self.shows(node, ty);
                ty
            }
            NodeKind::Lambda(x) => match self.kind(want).clone() {
                TypeKind::Func(f) => self.lambda_as(&node.head, x, &f),
                kind => {
                    let alone = matches!(kind, TypeKind::Var(_) | TypeKind::Param(_));
                    self.lambda(&node.head, x, alone)
                }
            },
            NodeKind::ListLit(x) => self.list(node, x, Some(want)),
            NodeKind::MapLit(x) => self.map(node, x, Some(want)),
            NodeKind::TupleLit(x) => self.tuple(&x.items, Some(want)),
            NodeKind::StructLit(x) => self.struct_lit(node, x, Some(want)),
            NodeKind::TaggedString(x) => self.tagged(node, x, Some(want)),
            _ => self.expr_kind(node),
        };
        // A form that is refused says nothing more of its value.
        match is_form && self.program().diagnostics.len() > before {
            true => Some(want),
            false => ty,
        }
    }

    /// Whether `node` builds a value of the type that `want`, a subtype, is
    /// one of: by the type's call form, or a variant's.
    fn is_form_of(&mut self, node: &'a Node, want: TypeId) -> bool {
        let call = match &node.kind {
            NodeKind::Binary(x) if *x.op.0 == *"|>" => &x.right.kind,
            kind => kind,
        };
        let NodeKind::Call(x) = call else {
            return false;
        };
        let base = self.base(want);
        let of = self.named(base).map(|x| x.0);
        let built = self.built_by(&x.func).map(|(variant, decl)| match variant {
            true => self.program().decls[decl].parent,
            false => Some(decl),
        });
        of.is_some() && built == Some(of)
    }

    // Literals of a subtype.

    /// Whether `node` is a literal of the type `want` is a subtype of, whose
    /// rule the checker can hold it to.
    fn is_literal_of(&mut self, node: &'a Node, want: TypeId) -> bool {
        if is_literal(node) {
            return true;
        }
        let base = self.base(want);
        let Some((decl, _)) = self.named(base) else {
            return false;
        };
        match self.shape_of(base) {
            Some(Shape::Struct { .. }) => {
                let NodeKind::StructLit(x) = &node.kind else {
                    return false;
                };
                let own = |head| self.head_decl(head) == Some(decl);
                x.spread.is_none()
                    && x.positional.is_empty()
                    && x.type_name.as_deref().is_none_or(own)
            }
            Some(Shape::Enum { .. }) => self.is_variant_of(node, decl),
            Some(Shape::Distinct { .. }) => match &node.kind {
                NodeKind::ListLit(x) => self.heads(x.type_name.as_deref(), decl),
                NodeKind::MapLit(x) => self.heads(x.type_name.as_deref(), decl),
                NodeKind::StructLit(x) => {
                    x.fields.is_empty()
                        && x.positional.is_empty()
                        && x.spread.is_none()
                        && self.heads(x.type_name.as_deref(), decl)
                }
                NodeKind::Call(x) => {
                    self.built_by(&x.func) == Some((false, decl)) && self.is_constant(node)
                }
                _ => false,
            },
            _ => false,
        }
    }

    fn heads(&mut self, head: Option<&'a nomi_syntax::ast::TypeExpr>, decl: DeclId) -> bool {
        head.is_some_and(|x| self.head_decl(x) == Some(decl))
    }

    /// Whether `node` is a variant of the enum `of`, with a payload whose
    /// text says all of it.
    fn is_variant_of(&mut self, node: &'a Node, of: DeclId) -> bool {
        let names = |c: &mut Self, node: &'a Node| {
            matches!(node.kind, NodeKind::DotVariant(_))
                || c.built_by(node).is_some_and(|(variant, decl)| {
                    variant && c.program().decls[decl].parent == Some(of)
                })
        };
        match &node.kind {
            NodeKind::DotVariant(_) | NodeKind::TypeIdent(_) | NodeKind::FieldAccess(_) => {
                names(self, node)
            }
            NodeKind::Call(x) => {
                names(self, &x.func) && x.args.iter().all(|x| self.is_constant(argument(x)))
            }
            NodeKind::StructLit(x) if x.spread.is_none() => {
                let Some(head) = x.type_name.as_deref() else {
                    return false;
                };
                if let nomi_syntax::ast::TypeKind::DotVariantType(_) = &head.kind {
                    return true;
                }
                let owner = self.program().types.named(of, &[]);
                let variant = self.pattern_variant(head, Some(owner));
                variant.is_some_and(|x| self.program().decls[x].parent == Some(of))
            }
            _ => false,
        }
    }

    fn literal_as(&mut self, node: &'a Node, want: TypeId) -> Ty {
        // The literal says what the call around has yet to solve.
        let want = match self.foreign(want) {
            true => self.opened(want, &mut Vec::new()),
            false => want,
        };
        let base = self.base(want);
        if let Some(have) = self.expr_as(node, base) {
            if !self.fits(base, have) {
                self.mismatch("type mismatch", (node.head.pos, node), want, have);
            }
        }
        Some(self.resolved(want))
    }

    // Fitting.

    pub(super) fn fits(&mut self, want: TypeId, have: TypeId) -> bool {
        self.attempt(Mode::Assign, want, have)
    }

    /// Reports a value of `have` where only a `want` will do.
    pub(super) fn must_fit(
        &mut self,
        what: impl Into<Misfit>,
        node: &'a Node,
        want: TypeId,
        have: TypeId,
    ) -> bool {
        let fits = self.fits(want, have);
        if !fits {
            self.mismatch(what, node, want, have);
        }
        fits
    }

    /// `with App.field = value`
    fn with(&mut self, node: &'a Node, x: &'a nomi_syntax::ast::With) {
        let target = &x.target.kind;
        let name = &target.field.kind.name;
        let written: Box<str> = format!("{}.{name}", self.written(&target.object)).into();
        if self.app_field(&target.object, name).is_none() {
            self.problem(target.field.head.pos, Problem::NotAnAppField { written });
            self.expr(&x.value);
            return;
        }
        let ty = {
            let at = x.target.head.id;
            self.field_access(at, None, (&target.object, &target.field), false)
        };
        let ty = ty.ty;
        let have = self.expr_wanting(&x.value, ty);
        if let (Some(want), Some(have)) = (ty, have) {
            if !self.fits(want, have) {
                self.mismatch(Misfit::Replacement(written), node.head.pos, want, have);
            }
        }
    }

    /// The text `node` was read from, on one line.
    pub(super) fn written(&mut self, node: &Node) -> Box<str> {
        match &node.kind {
            NodeKind::Ident(x) => return x.name.clone(),
            NodeKind::TypeIdent(x) => return x.name.clone(),
            _ => {}
        }
        let file = self.file();
        self.declared.sources[file].written(node).into()
    }

    pub(super) fn problem(&mut self, at: impl Into<Extent>, problem: Problem) {
        let (file, at) = (self.file(), at.into());
        self.declared.report_to(file, at.start, at.end, problem);
    }

    /// [`Checker::problem`], with what only this place says to do about it.
    pub(super) fn problem_helped(
        &mut self,
        at: impl Into<Extent>,
        problem: Problem,
        help: impl IntoIterator<Item = String>,
        fix: Option<Fix>,
    ) {
        let found = Diagnostic::new(self.file(), at, problem).helped(help, fix);
        self.program().diagnostics.push(found);
    }

    pub(super) fn misshapen(&mut self, at: impl Into<Extent>, what: Misshapen) {
        self.problem(at, Problem::Misshapen(what));
    }

    /// [`Checker::misshapen`], with what puts it right: `text` in the place
    /// of what is from `start` to `end`.
    pub(super) fn misshapen_fix(
        &mut self,
        at: impl Into<Extent>,
        what: Misshapen,
        title: String,
        (start, end, text): (Pos, Pos, String),
    ) {
        let fix = Fix::new(title, vec![Edit::new(start, end, text)]);
        self.problem_helped(at, Problem::Misshapen(what), None, Some(fix));
    }

    /// The name of `node`, when it is one.
    pub(super) fn ident(&self, node: &Node) -> Option<Box<str>> {
        match &node.kind {
            NodeKind::Ident(x) => Some(x.name.clone()),
            _ => None,
        }
    }

    pub(super) fn subtests(&mut self, node: &Node, x: &'a nomi_syntax::ast::Subtests) -> Ty {
        let (at, pos) = (node.head.id, node.head.pos);
        let rows = x.rows.as_deref().and_then(|x| self.expr(x));
        let row = rows.and_then(|ty| self.row_of(at, x.rows.as_deref(), ty));
        self.note_assertion(at, rows);
        match self.body.boundary {
            Boundary::Closed(Closed::Row) => self.problem(pos, Problem::NestedRows),
            Boundary::Setup(_) => self.problem(pos, Problem::Mistested(Mistested::InSetup)),
            _ => self.asserts(pos, "subtests"),
        }
        let mut within = upto(&x.body.head, x.body.kind.end);
        if let Some(name) = x.name.as_ref().filter(|x| x.head.span.is_known()) {
            let at = name.head.span.start;
            within.start = Pos::new(at.line, at.col.saturating_sub(1));
        }
        self.rows(
            within,
            row,
            x.pattern.as_deref(),
            x.name.as_deref(),
            false,
            |c| {
                c.closed_to(Closed::Row, |c| c.block(&x.body, None));
            },
        );
        Some(self.unit())
    }

    /// The type of a row of the table of the `subtests` at `of`, a value of
    /// `ty`.
    pub(super) fn row_of(&mut self, of: NodeId, rows: Option<&'a Node>, ty: TypeId) -> Ty {
        let row = self.element_of(ty);
        let at = rows.map_or(Pos::default().into(), Extent::from);
        let ty = self.resolved(ty);
        let problem = match row {
            None if self.is_refused(ty) => return None,
            None => Problem::RowsOfNothing { ty },
            // What is wrong in the rows may be why.
            Some(row) if self.open(row) => {
                if rows.is_some_and(|x| self.has_error_in(x.head.span)) {
                    return None;
                }
                Problem::RowsUndecided { ty }
            }
            Some(row) => {
                let walk = None;
                self.note(of, Step::Rows(Rows { ty, row, walk }));
                return Some(row);
            }
        };
        self.problem(at, problem);
        None
    }

    /// Runs `check` over a place that nothing leaves.
    pub(super) fn closed_to<T>(&mut self, place: Closed, check: impl FnOnce(&mut Self) -> T) -> T {
        let boundary = std::mem::replace(&mut self.body.boundary, Boundary::Closed(place));
        let unwinds = self.body.unwinds.take();
        let result = check(self);
        self.body.unwinds = unwinds;
        self.body.boundary = boundary;
        result
    }

    /// The bindings a pattern of a table row makes, with the block they are
    /// seen in, which `within` ends with.
    pub(super) fn rows(
        &mut self,
        within: Span,
        row: Ty,
        pattern: Option<&'a Node>,
        name: Option<&'a Node>,
        group: bool,
        body: impl FnOnce(&mut Self),
    ) {
        self.in_scope(within, None, |c| {
            if let Some(pattern) = pattern {
                match &pattern.kind {
                    NodeKind::Ident(x) => {
                        c.define(&x.name, pattern.head.pos, LocalKind::Binding, row);
                    }
                    _ if row.is_none() => c.pattern(pattern, None),
                    _ => c.must_match(pattern, row, Matched::Row),
                }
            }
            if let Some(name) = name {
                c.closed_to(Closed::RowName, |c| {
                    let text = c.std(Item::String, &[]);
                    let ty = c.expr(name);
                    if let (Some(text), Some(ty)) = (text, ty) {
                        if !c.attempt(Mode::Same, text, ty) {
                            let ty = c.resolved(ty);
                            let what = Mistested::RowName { ty, group };
                            c.problem(name, Problem::Mistested(what));
                        }
                    }
                    if let Some(text) = text {
                        c.note(name.head.id, Step::Place(Place::of(text)));
                    }
                });
            }
            body(c);
        });
    }

    /// What going over a value gives.
    pub(super) fn element_of(&mut self, ty: TypeId) -> Ty {
        let ty = self.base(ty);
        for item in [Item::List, Item::Vector, Item::Set, Item::Iter] {
            if let Some(&[item]) = self.args_of(ty, item) {
                return Some(item);
            }
        }
        let hole = self.hole();
        let iter = self.std(Item::Iter, &[hole])?;
        self.attempt(Mode::Assign, iter, ty)
            .then(|| self.resolved(hole))
    }

    pub(super) fn range(&mut self, pos: Pos, x: &'a nomi_syntax::ast::RangeLit, want: Ty) -> Ty {
        if want.is_some_and(|x| self.program().is_subtype(x)) {
            if let (Some(whole), Some(under)) = self.wanted_target(want) {
                if self.is(Some(under), Item::Range) {
                    let ty = self.range(pos, x, Some(under))?;
                    return Some(self.built(whole, under, ty));
                }
            }
        }
        let asked = match want {
            Some(want) => {
                let base = self.base(want);
                let end = self
                    .args_of(base, Item::Range)
                    .and_then(|x| x.first().copied());
                end.filter(|&x| self.concrete(Some(x)))
            }
            None => None,
        };
        let start = x.start.as_deref().and_then(|x| self.expr_wanting(x, asked));
        let end = x.end.as_deref().and_then(|x| self.expr_wanting(x, asked));
        let mut item = start.or(end);
        if let (Some(start), Some(end)) = (start, end) {
            if !self.unify(Mode::Same, start, end) {
                let joined = self.subtype_join(start, end);
                if joined.is_none() && !self.is_refused(start) && !self.is_refused(end) {
                    let (start, end) = (self.resolved(start), self.resolved(end));
                    self.problem(pos, Problem::UnlikeEndpoints { start, end });
                }
                item = joined.or(item);
            }
        }
        let mut item = match item {
            Some(item) => item,
            None => self.std(Item::Int, &[])?,
        };
        if asked.is_none() {
            item = self.without_subtypes(item);
        }
        self.std(Item::Range, &[item])
    }

    fn annotated_bare(&mut self, written: &nomi_syntax::ast::TypeExpr) -> Ty {
        let env = self.type_env();
        self.declared.resolve(&env, written, Bare::Allowed)
    }

    /// Reports the head of a literal, which names no type. One that an import
    /// did not find has the import's error.
    pub(super) fn unresolved(&mut self, head: &'a nomi_syntax::ast::TypeExpr) {
        if !self.is_headed_by_nothing(head) && !self.no_literal_name(head.head.pos, head) {
            self.annotated_bare(head);
        }
    }

    /// Whether the head of a literal is a name that an import did not find, or
    /// is in a file below one. A type `a.Point` in a file `a` that no import
    /// found is reported all the same, as an annotation is.
    pub(super) fn is_headed_by_nothing(&self, head: &nomi_syntax::ast::TypeExpr) -> bool {
        let head = spelled(head);
        let whole = head.split('<').next().unwrap_or(&head);
        match whole.split_once("::") {
            Some((first, _)) => self.imported_nothing(first),
            None => self.imported_nothing(whole),
        }
    }

    /// The declaration a literal's head names.
    pub(super) fn head_decl(
        &mut self,
        head: &nomi_syntax::ast::TypeExpr,
    ) -> Option<crate::arena::DeclId> {
        match self.head_ty(head) {
            Some(ty) => self.named(ty).map(|x| x.0),
            None => self.dotted_head(head),
        }
    }

    /// The type a literal's head is, without its arguments unless an alias
    /// says them. It reports nothing.
    pub(super) fn head_ty(&mut self, head: &nomi_syntax::ast::TypeExpr) -> Ty {
        let before = self.program().diagnostics.len();
        let ty = self.annotated_bare(head);
        self.program().diagnostics.truncate(before);
        ty
    }
}
