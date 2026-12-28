//! Parameters, type parameters and lambdas.

use super::comments::ListComments;
use super::literal::set_enum;
use super::*;
use crate::shape::{cast, walk, Field};

const NO_BAR: &str = "'|' separator in function params is not supported; read app fields as `AppEnv.field` in the body";

/// Whether every name in `ty` starts with a capital letter, as a type's does.
fn is_spelled_as_type(ty: &TypeExpr) -> bool {
    let mut named = true;
    walk(ty.view(), &mut |_, shape| {
        let name = if let Some(t) = cast::<SimpleType>(shape) {
            Some(&t.name)
        } else {
            cast::<GenericType>(shape).map(|t| &t.name)
        };
        if let Some(name) = name {
            named &= name
                .split('.')
                .all(|segment| segment.starts_with(char::is_uppercase));
        }
        named
    });
    named
}

/// Whether `ty`, which starts at `first`, is a type and could not be a
/// pattern.
fn is_only_a_type(ty: &TypeExpr, first: &Token) -> bool {
    is_spelled_as_type(ty)
        && match &ty.kind {
            TypeKind::SimpleType(_) | TypeKind::SelfType(_) => false,
            TypeKind::QualifiedType(t) => match &t.member.kind {
                TypeKind::GenericType(_) => true,
                TypeKind::SimpleType(member) => {
                    first.kind != T::TypeIdent && !member.name.contains('.')
                }
                _ => false,
            },
            _ => true,
        }
}

pub(super) fn param_of(name: &str, pos: Pos) -> Param {
    Param {
        name: name.into(),
        destructure: None,
        type_annotation: None,
        default: None,
        type_only: false,
        comments: ItemComments::default(),
        pos,
    }
}

impl<'t> Parser<'t> {
    /// Reads `<A, B>` after a declaration's name, when it is there.
    pub(super) fn type_params(&mut self) -> Parsed<Vec<TypeParam>> {
        let mut params: Vec<TypeParam> = Vec::new();
        if !self.accept(T::Lt) {
            return Ok(params);
        }
        let mut list = ListComments::default();
        loop {
            self.list_after(&mut list);
            self.doubled_comma()?;
            let token = self.peek();
            if !matches!(token.kind, T::TypeIdent | T::Ident) {
                let line = if self.at_end() { 0 } else { token.pos.line };
                return self.error_on_line(line, "expected type parameter name");
            }
            self.pos += 1;
            let name = &token.text;
            if self.at(T::Colon) {
                return fail(self.peek().pos, format!("inline generic bounds are not supported; declare type parameters as `<{name}>` and add a `where {name}: ...` clause after the signature"));
            }
            let default = if self.accept(T::Eq) {
                Some(Box::new(self.type_annotation()?))
            } else {
                None
            };
            if let Some(before) = params.last().filter(|p| p.default.is_some()) {
                if default.is_none() {
                    return fail(token.pos, format!("type parameter `{name}` has no default, so it can't follow `{}`, which has one", before.name));
                }
            }
            let mut param = TypeParam {
                name: (&**name).into(),
                bounds: Vec::new(),
                default,
                comments: ItemComments::default(),
                pos: token.pos,
            };
            list.item(params.len(), &mut param);
            params.push(param);
            self.list_after(&mut list);
            if !self.accept(T::Comma) {
                break;
            }
        }
        list.close(&mut params);
        self.skip_breaks_before(T::Gt);
        if !self.accept(T::Gt) {
            return fail(
                self.peek().pos,
                "expected '>' to close type parameters",
            );
        }
        Ok(params)
    }

    /// Reads the parameters of a function up to the `)`, which is left, and
    /// answers them with the comments of a list that has none.
    pub(super) fn params(&mut self) -> Parsed<(Vec<Param>, Vec<Trivia>)> {
        let mut params: Vec<Param> = Vec::new();
        let mut list = ListComments::default();
        self.list_gap(&mut list);
        if self.at(T::RParen) {
            let end = list.end(&mut params);
            return Ok((params, end));
        }
        loop {
            if self.at(T::Bar) {
                return fail(self.peek().pos, NO_BAR);
            }
            if self.at_end() {
                return fail(self.peek().pos, "expected parameter");
            }
            let mut param = self.param(false)?;
            list.item(params.len(), &mut param);
            params.push(param);
            self.list_gap(&mut list);
            if self.at(T::Bar) {
                return fail(self.peek().pos, NO_BAR);
            }
            if !self.accept(T::Comma) {
                break;
            }
            self.list_gap(&mut list);
            if self.at(T::RParen) {
                break;
            }
        }
        list.close(&mut params);
        Ok((params, Vec::new()))
    }

    fn param(&mut self, in_lambda: bool) -> Parsed<Param> {
        let first = self.peek();
        if first.kind != T::SelfKw {
            message::keyword_as_name(first, "a parameter")?;
        }
        if let Some(ty) = self.type_only_param(in_lambda) {
            let mut param = param_of("_", ty.head.pos);
            param.type_annotation = Some(Box::new(ty));
            param.type_only = true;
            return Ok(param);
        }
        let pattern = self.single_pattern()?;
        let mut param = self.param_of_pattern(pattern);
        if self.accept(T::Colon) {
            let start = self.pos;
            let mut ty = self.type_annotation();
            if in_lambda
                && self.tokens.get(start).is_some_and(|t| t.kind == T::LParen)
                && !self.ends_lambda_param(&ty)
            {
                let after = std::mem::replace(&mut self.pos, start);
                self.paren_type_no_arrow = true;
                let retry = self.type_annotation();
                self.paren_type_no_arrow = false;
                if retry.is_ok() && self.kind_past_breaks() == T::Arrow {
                    ty = retry;
                } else {
                    self.pos = after;
                }
            }
            param.type_annotation = Some(Box::new(ty?));
        }
        self.param_default(&mut param)?;
        Ok(param)
    }

    /// Reads `= default`, when it is there.
    pub(super) fn param_default(&mut self, param: &mut Param) -> Parsed<()> {
        if self.accept(T::Eq) {
            let mut default = self.expr(1)?;
            match param.type_annotation.as_deref().map(|ty| &ty.kind) {
                Some(TypeKind::SimpleType(t)) => set_enum(&mut default, &t.name),
                Some(TypeKind::GenericType(t)) => set_enum(&mut default, &t.name),
                _ => {}
            }
            param.default = Some(Box::new(default));
        }
        Ok(())
    }

    /// The parameter `pattern` binds.
    fn param_of_pattern(&self, pattern: Node) -> Param {
        let pos = pattern.head.pos;
        let parens = pattern.head.comments().item.parens.clone();
        let mut param = match pattern.kind {
            NodeKind::IdentPattern(p) => param_of(&p.name, pos),
            NodeKind::WildcardPattern(_) => param_of("_", pos),
            NodeKind::EnumPattern(p)
                if p.payload.is_none()
                    && p.binding.is_empty()
                    && matches!(p.variant.kind, TypeKind::SimpleType(_))
                    && !self.at(T::Colon) =>
            {
                let mut param = param_of("_", pos);
                param.type_annotation = Some(p.variant);
                param.type_only = true;
                param
            }
            kind => {
                // The column of a literal is its line, as in Go.
                let has_col = matches!(
                    kind,
                    NodeKind::TuplePattern(_)
                        | NodeKind::StructPattern(_)
                        | NodeKind::EnumPattern(_)
                        | NodeKind::MapPattern(_)
                        | NodeKind::ListPattern(_)
                        | NodeKind::AsPattern(_)
                        | NodeKind::OrPattern(_)
                );
                let col = if has_col { pos.col } else { pos.line };
                let mut param = param_of("", Pos::new(pos.line, col));
                param.destructure = Some(Box::new(Syntax {
                    head: pattern.head,
                    kind,
                }));
                return param;
            }
        };
        param.comments.parens = parens;
        param
    }

    /// Reads a parameter that is a type alone, or answers none and reads
    /// nothing.
    fn type_only_param(&mut self, in_lambda: bool) -> Option<TypeExpr> {
        let first = self.peek();
        let is_type = match first.kind {
            T::TypeIdent | T::LParen | T::LBrace => true,
            T::Ident | T::Path => self.peek_at(1).kind == T::Dot,
            _ => false,
        };
        if !is_type {
            return None;
        }
        let start = self.pos;
        self.paren_type_no_arrow |= in_lambda && first.kind == T::LParen;
        let ty = self.type_annotation();
        self.paren_type_no_arrow = false;
        if let Ok(ty) = ty {
            let ends = match self.kind_past_breaks() {
                T::Comma => true,
                T::RParen => !in_lambda,
                T::Arrow => in_lambda,
                _ => false,
            };
            if ends && is_only_a_type(&ty, first) {
                return Some(ty);
            }
        }
        self.pos = start;
        None
    }

    /// Whether `ty`, read for a lambda's parameter, ends where a parameter
    /// can. One that does not took the lambda's own `->` for a function
    /// type's.
    fn ends_lambda_param(&self, ty: &Parsed<TypeExpr>) -> bool {
        let Ok(ty) = ty else {
            return false;
        };
        let TypeKind::FuncType(FuncType { ret: Some(ret), .. }) = &ty.kind else {
            return true;
        };
        match self.kind_past_breaks() {
            T::Comma => is_spelled_as_type(ret),
            T::Arrow | T::Eq => true,
            _ => false,
        }
    }

    /// The kind of the next token that is no line end and no comment.
    fn kind_past_breaks(&self) -> T {
        self.next_past_breaks().map_or(T::Eof, |t| t.kind)
    }

    /// Reads `fn params -> body`. With `stop_at_pipe` a body on the same line
    /// ends before a `|>`.
    pub(super) fn lambda(&mut self, stop_at_pipe: bool) -> Parsed<Syntax<Lambda>> {
        let keyword = self.next();
        let mut params: Vec<Param> = Vec::new();
        if !self.at(T::Arrow) {
            let mut list = ListComments::default();
            self.list_after(&mut list);
            loop {
                if self.at_end() {
                    return fail(keyword.pos, "unterminated lambda parameters");
                }
                let mut param = self.param(true)?;
                list.item(params.len(), &mut param);
                params.push(param);
                self.list_gap(&mut list);
                let next = self.peek();
                match next.kind {
                    T::Arrow => break,
                    T::Comma => self.pos += 1,
                    T::Eof => {
                        return fail(
                            keyword.pos,
                            "unterminated lambda parameters (missing '->')",
                        )
                    }
                    _ => {
                        return fail(
                            next.pos,
                            format!(
                                "expected ',' or '->' after lambda parameter, got {}",
                                message::shown(next)
                            ),
                        )
                    }
                }
                self.list_gap(&mut list);
            }
            list.close(&mut params);
        }
        let arrow_pos = self.next().pos;
        let (body, end) = if self.at_line_end() || self.at_empty_body() {
            let body = self.end_body(keyword, "a lambda's body")?;
            (body, self.last_real().finish())
        } else {
            self.lambda_line(keyword, stop_at_pipe)?
        };
        let lambda = Lambda {
            params,
            body: Box::new(body),
            end,
            arrow_pos,
        };
        Ok(self.one(lambda, keyword.pos))
    }

    /// Reads a lambda's body on the line of its `->`, and answers it with
    /// where it ends.
    fn lambda_line(
        &mut self,
        keyword: &Token,
        stop_at_pipe: bool,
    ) -> Parsed<(Syntax<Block>, Pos)> {
        let start = self.pos;
        let stmt = if self.at(T::Underscore) && self.peek_at(1).kind == T::Eq {
            self.name_binding(stop_at_pipe)
        } else {
            self.expr_stop(1, stop_at_pipe).map(|expr| {
                let line = Pos::new(expr.head.pos.line, 0);
                let expr = Box::new(expr);
                self.node(ExprStmt { expr }, line)
            })
        };
        let (stmt, block_end, end) = match stmt {
            Ok(stmt) => {
                let end = self.previous().map_or(keyword.pos, body::plain_end);
                (stmt, Pos::default(), end)
            }
            Err(e) if !self.resilient => return Err(e),
            Err(e) => {
                let passed = self.pass_over(start, e);
                let end = match &passed.kind {
                    NodeKind::ErrorNode(n) => n.end,
                    _ => passed.head.pos,
                };
                (passed, end, end)
            }
        };
        let at = Pos::new(stmt.head.pos.line, keyword.pos.col);
        let block = Block {
            stmts: vec![stmt],
            end: block_end,
        };
        Ok((self.one(block, at), end))
    }
}
