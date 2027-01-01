//! Statements, and the functions and lambdas a body holds.

use nomi_check::program::Meaning;

use super::*;

impl<'a> Reader<'_, 'a> {
    pub(super) fn block(&mut self, block: &'a Syntax<ast::Block>) -> Result<Block> {
        self.stmts(&block.head, &block.kind)
    }

    pub(super) fn stmts(&mut self, head: &'a Head, block: &'a ast::Block) -> Result<Block> {
        let mut stmts = Vec::new();
        // A lambda of one expression has a block no text has, and a
        // debugger stops for no statement of it.
        let written = block.end.is_known();
        for (i, node) in block.stmts.iter().enumerate() {
            if self.testing && matches!(node.kind, NodeKind::Binding(_)) {
                let mut names = Vec::new();
                for next in &block.stmts[i + 1..] {
                    asserted_in(next, &|x| self.is_check(x), &mut names);
                }
                self.asserted = names;
            }
            let mut stmt = self.stmt(node)?;
            stmt.mark = stmt.mark.filter(|_| written);
            stmts.push(stmt);
        }
        Ok(Block {
            pos: place(head).pos,
            stmts,
        })
    }

    /// A block, where an expression can be.
    pub(super) fn arm(&mut self, block: &'a Syntax<ast::Block>) -> Result<Expr> {
        let place = place(&block.head);
        Ok(Expr {
            span: place.span,
            steps: self.steps(block.head.id)?,
            kind: ExprKind::Block(self.block(block)?),
            ..bare(place.pos, self.ty(block.head.id), ExprKind::Unit)
        })
    }

    fn stmt(&mut self, node: &'a Node) -> Result<Stmt> {
        let place = place(&node.head);
        let kind = match &node.kind {
            NodeKind::ExprStmt(x) => StmtKind::Expr(self.expr(&x.expr)?),
            NodeKind::Binding(x) => self.binding(node, x)?,
            NodeKind::PatternBinding(x) => {
                let value = self.expr(&x.value)?;
                let otherwise = match x.otherwise.as_deref() {
                    None => None,
                    Some(other) => Some(self.otherwise(other)?),
                };
                let falls_back = self.p.elaboration.fallbacks.get(&self.key(node));
                StmtKind::Match(Box::new(MatchBind {
                    falls_back: falls_back.is_some_and(Option::is_some),
                    pattern: self.pattern(&x.pattern)?,
                    value,
                    otherwise,
                }))
            }
            NodeKind::Defer(x) => StmtKind::Defer {
                call: self.expr(&x.call)?,
                on_error: x.on_error,
            },
            NodeKind::With(x) => StmtKind::With {
                field: (&*x.target.kind.field.kind.name).into(),
                value: self.expr(&x.value)?,
            },
            NodeKind::FuncDef(x) => self.inner_function(node, x)?,
            NodeKind::PatternDestructure(x) => {
                let value = self.expr(&x.value)?;
                StmtKind::AssertMatch(Box::new(AssertMatch {
                    defined: self.defined(&x.value),
                    value,
                    pattern: self.pattern(&x.pattern)?,
                    text: text(node),
                }))
            }
            NodeKind::Subtests(x) => self.subtests(node, x)?,
            NodeKind::StructDef(_)
            | NodeKind::EnumDef(_)
            | NodeKind::TypeDef(_)
            | NodeKind::TypeAlias(_)
            | NodeKind::ImplBlock(_)
            | NodeKind::ImplConformance(_)
            | NodeKind::ImportStmt(_)
            | NodeKind::ImportBlock(_)
            | NodeKind::InterfaceDef(_) => StmtKind::Nothing,
            _ => StmtKind::Expr(self.expr(node)?),
        };
        let import = matches!(
            node.kind,
            NodeKind::ImportStmt(_) | NodeKind::ImportBlock(_)
        );
        let marked = import || !matches!(kind, StmtKind::Nothing);
        Ok(Stmt {
            pos: place.pos,
            mark: place.start.filter(|_| marked),
            kind,
        })
    }

    fn subtests(&mut self, node: &'a Node, x: &'a ast::Subtests) -> Result<StmtKind> {
        let row = self.p.elaboration.rows.get(&self.key(node)).map(|x| x.row);
        let (Some(row), Some(rows), Some(pattern)) = (row, &x.rows, &x.pattern) else {
            return gap("`subtests` whose rows the checker did not record");
        };
        let table = self.expr(rows)?;
        let pattern = self.pattern(pattern)?;
        let name = match x.name.as_deref() {
            None => None,
            Some(name) => Some((self.expr(name)?, text(name))),
        };
        Ok(StmtKind::Subtests(Box::new(Subtests {
            text: text(rows),
            row: self.typed(row),
            rows: table,
            pattern,
            name,
            body: self.block(&x.body)?,
        })))
    }

    fn binding(&mut self, node: &'a Node, x: &'a ast::Binding) -> Result<StmtKind> {
        let value = self.expr(&x.value)?;
        let name = &*x.name;
        let local = self.bind(node.head.pos, name);
        let stages = match self.asserted.contains(&name) {
            true => pipe_texts(&x.value),
            false => Vec::new(),
        };
        self.bound.insert(local, &x.value);
        let ty = match x.type_annotation.as_deref() {
            Some(written) => self.world.written(&self.p, self.file, written)?,
            None => self.locals[local.0 as usize].ty,
        };
        Ok(StmtKind::Bind(Bind {
            local: (!name.starts_with('_') || name.starts_with("__")).then_some(local),
            ty,
            annotated: x.type_annotation.is_some(),
            value,
            stages,
        }))
    }

    /// What the name an assertion is about was bound to in this test.
    fn defined(&self, node: &'a Node) -> Option<Defined> {
        let NodeKind::Ident(x) = &node.kind else {
            return None;
        };
        let local = self.local_read(node.head.pos)?;
        Some(Defined {
            name: (&*x.name).into(),
            text: text(self.bound.get(&local)?),
            local,
        })
    }

    pub(super) fn assertion(
        &mut self,
        keyword: Keyword,
        pos: Point,
        node: &'a Node,
        stages: Vec<Str>,
    ) -> Result<ExprKind> {
        let value = self.expr(node)?;
        Ok(ExprKind::Assert(Box::new(Assertion {
            keyword,
            pos,
            value,
            text: text(node),
            defined: self.defined(node),
            stages,
        })))
    }

    fn otherwise(&mut self, other: &'a Syntax<ast::BindingElse>) -> Result<(Point, Otherwise)> {
        let made = match other.kind.block.as_deref() {
            None => Otherwise::Arms(self.arms(&other.kind.arms, true)?),
            Some(block) => Otherwise::Block(self.arm(block)?),
        };
        Ok((place(&other.head).pos, made))
    }

    // --- functions ----------------------------------------------------------

    pub(super) fn params_of(&mut self, at: At<'a>, types: &[Ty]) -> Result<Vec<BodyParam>> {
        let written = signature(at).map_or(&[][..], |x| x.params);
        self.params(written, types)
    }

    fn params(&mut self, written: &'a [ast::Param], types: &[Ty]) -> Result<Vec<BodyParam>> {
        let mut out = Vec::new();
        for (i, param) in written.iter().enumerate() {
            let local = self.bind(param.pos, &param.name);
            if let Some(&ty) = types.get(i) {
                self.locals[local.0 as usize].ty = ty;
            }
            let pattern = match param.destructure.as_deref() {
                None => None,
                Some(pattern) => Some(self.pattern(pattern)?),
            };
            out.push(BodyParam { local, pattern });
        }
        Ok(out)
    }

    fn inner_function(&mut self, node: &'a Node, x: &'a ast::FuncDef) -> Result<StmtKind> {
        let Some(decl) = self.world.declared_at(self.key(node)) else {
            return gap("a function in a body the checker did not record");
        };
        let ty = match self.p.meaning(decl) {
            Meaning::Function(of) => self.typed(of.ty),
            _ => return gap("a function in a body with no type"),
        };
        let id = self.local(&x.name, ty, place(&node.head).pos);
        self.functions.insert(decl, id);
        let Type::Func(types, result) = &*self.tables().kind(ty) else {
            return gap("a function in a body with no type");
        };
        let Some(body) = x.body.as_deref() else {
            return gap("a function with no body");
        };
        let mut lambda = self.closure((&node.head, false), &x.params, body, types, *result)?;
        lambda.itself = self.read.contains(&id).then_some(id);
        lambda.type_params = x.type_params.iter().map(|x| (&*x.name).into()).collect();
        Ok(StmtKind::Func(id, Rc::new(lambda)))
    }

    /// The function at `head`, a lambda or one with a name, that is used as
    /// one of `types`.
    pub(super) fn closure(
        &mut self,
        (head, lambda): (&'a Head, bool),
        written: &'a [ast::Param],
        body: &'a Syntax<ast::Block>,
        types: &[Ty],
        result: Ty,
    ) -> Result<Lambda> {
        let of = place(head);
        let mut params = self.params(written, types)?;
        // One that is used as a function of fewer works the rest out itself.
        let mut own = Vec::new();
        for (i, param) in params.drain(types.len().min(params.len())..).enumerate() {
            let Some(default) = written[types.len() + i].default.as_deref() else {
                return gap("a lambda that takes more than its type says");
            };
            let value = self.expr(default)?;
            let kind = match param.pattern {
                None => StmtKind::Bind(Bind {
                    local: Some(param.local),
                    ty: self.locals[param.local.0 as usize].ty,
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
                pos: of.pos,
                mark: None,
                kind,
            });
        }
        let last = written.last().filter(|_| lambda).and_then(|x| point(x.pos));
        let after = last.map(|x| Point {
            col: x.col + 1,
            ..x
        });
        let inside = match body.kind.end.is_known() {
            true => place(&body.head).pos,
            false => after.or(of.start).unwrap_or(of.pos),
        };
        let mut defaults = Vec::new();
        for (i, param) in written.iter().enumerate() {
            defaults.push(match (param.default.as_deref(), types.get(i)) {
                (None, _) | (_, None) => None,
                (Some(value), Some(&ty)) => Some(Rc::new(Lambda {
                    pos: of.pos,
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
            pos: of.pos,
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
}

/// Adds the names that the assertions in `node` are about, of which a call
/// that `is_check` is one.
fn asserted_in<'a>(node: &'a Node, is_check: &dyn Fn(NodeId) -> bool, out: &mut Vec<&'a str>) {
    walk(node.view(), &mut |head, shape| {
        let about = if let Some(x) = cast::<ast::Assertion>(shape) {
            x.expr.as_deref()
        } else if let Some(x) = cast::<ast::PatternDestructure>(shape) {
            Some(&*x.value)
        } else if let Some(x) = cast::<ast::Call>(shape) {
            let checks = head.is_some_and(|x| is_check(x.id));
            x.args.first().filter(|_| checks)
        } else {
            None
        };
        if let Some(NodeKind::Ident(x)) = about.map(|x| &x.kind) {
            out.push(&x.name);
        }
        true
    });
}

pub(super) fn text(node: &Node) -> Str {
    nomi_format::render_node(node).into()
}

/// The text of each part of the pipe `node` is, the whole last. None when it
/// is no pipe.
pub(super) fn pipe_texts(node: &Node) -> Vec<Str> {
    let mut out = Vec::new();
    let mut at = node;
    while let NodeKind::Binary(x) = &at.kind {
        if x.op.0 != "|>" {
            break;
        }
        out.push(text(at));
        at = &x.left;
    }
    if !out.is_empty() {
        out.push(text(at));
    }
    out.reverse();
    out
}
