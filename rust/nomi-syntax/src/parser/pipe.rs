//! Pipe stages: what stands to the right of a `|>`.

use super::comments::add_leading;
use super::confusion::{is_mark, misplaced_mark};
use super::expr::can_start_operand;
use super::*;
use crate::precedence::{self, STAGE_OPERAND};

/// The names a stage calls by, without parentheses.
fn stage_name(node: &Node) -> Option<String> {
    match &node.kind {
        NodeKind::GroupedExpr(n) => stage_name(&n.expr),
        NodeKind::Ident(Ident { name }) | NodeKind::TypeIdent(TypeIdent { name }) => {
            Some(name.to_string())
        }
        NodeKind::FieldAccess(n) => {
            Some(format!("{}.{}", stage_name(&n.object)?, n.field.kind.name))
        }
        _ => None,
    }
}

fn takes_function<X>(keyword: &Token, hint: Option<String>) -> Parsed<X> {
    let message = if keyword.kind == T::Tap {
        "`tap` takes a function: write `tap f` or `tap fn v -> ...`"
    } else {
        "`then` takes a lambda: write `then fn v -> ...`"
    };
    let mut e = ParseError::new(keyword.pos, message);
    e.hints.extend(hint);
    Err(e.into())
}

fn bare_failing_stage<X>(keyword: &Token) -> Parsed<X> {
    let word = &keyword.text;
    fail(
        keyword.pos,
        format!("`{word}` goes in front of the stage that can fail, a call: `|> {word} parse()`"),
    )
}

impl<'t> Parser<'t> {
    /// The node for `left |> right`, whose span is its operands'.
    pub(super) fn pipe(&mut self, left: Node, right: Node, pos: Pos) -> Node {
        let (first, last) = (left.head.span, right.head.span);
        let (left, right) = (Box::new(left), Box::new(right));
        let op = Op("|>");
        let mut node = self.node(Binary { left, op, right }, pos);
        if first.is_known() && last.is_known() {
            node.head.span = Span {
                start: first.start,
                end: last.end,
            };
        }
        node
    }

    /// Reads a stage that is an expression.
    fn stage_expr(&mut self) -> Parsed<Node> {
        self.expr(precedence::operand("|>", precedence::Side::Right))
    }

    /// Reads the stage after `pipe`, with the comments `leading` above it.
    pub(super) fn pipe_right(
        &mut self,
        left: Node,
        pipe: &Token,
        leading: Vec<Trivia>,
    ) -> Parsed<Node> {
        match self.kind() {
            T::Assert | T::Refute | T::Dbg => self.value_keyword_stage(left, pipe, leading),
            T::If => self.if_stage(left, pipe, leading),
            T::Case => self.case_stage(left, pipe, leading),
            T::Then | T::Tap => self.lambda_stage(left, pipe, leading),
            T::Not => {
                let mut stage = self.not_stage()?;
                add_leading(&mut stage, leading);
                Ok(self.pipe(left, stage, pipe.pos))
            }
            T::Try | T::Must => self.failing_stage(left, pipe, leading),
            _ => {
                let mut stage = self.stage_expr()?;
                add_leading(&mut stage, leading);
                Ok(self.pipe(left, stage, pipe.pos))
            }
        }
    }

    /// Reads `not f()`.
    fn not_stage(&mut self) -> Parsed<Node> {
        let start = self.pos;
        let pos = self.next().pos;
        let right = if self.at(T::Not) {
            self.not_stage()?
        } else {
            self.stage_expr()?
        };
        if matches!(right.kind, NodeKind::TryOp(_)) {
            return Err(ParseError::new(right.head.pos, "a `not` stage cannot hold `try`: the `try` would propagate the call's failure, not the negation's")
                .hint("propagate in a stage of its own and negate after it: `|> try f() |> then fn ok -> not ok`")
                .into());
        }
        let right = Box::new(right);
        let op = Op("not");
        let mut stage = self.node(Unary { op, right }, pos);
        self.record_span(&mut stage, start);
        Ok(stage)
    }

    /// Reads `try` or `must` and the stage it is in front of. `try` stands
    /// after that stage in the tree, as a stage of its own.
    fn failing_stage(
        &mut self,
        left: Node,
        pipe: &Token,
        leading: Vec<Trivia>,
    ) -> Parsed<Node> {
        let start = self.pos;
        let keyword = self.next();
        let next = self.peek();
        let is_must = keyword.kind == T::Must;
        let is_call = match next.kind {
            _ if next.pos.line != keyword.pos.line => return bare_failing_stage(keyword),
            T::Then | T::Case | T::If => false,
            T::Ident | T::TypeIdent | T::LParen => true,
            T::Tap => {
                let word = &keyword.text;
                let act = if is_must { "unwrap" } else { "propagate" };
                return Err(ParseError::new(
                    keyword.pos,
                    format!("`tap` passes its input on unchanged, so there is no result for `{word}` to {act}"),
                )
                .hint(format!("handle the failure inside the lambda, or use `|> {word} then fn v -> ...` to replace the value"))
                .into());
            }
            _ => return bare_failing_stage(keyword),
        };
        let (above_must, above_stage) = if is_must {
            (leading, Vec::new())
        } else {
            (Vec::new(), leading)
        };
        let piped = self.pipe_right(left, pipe, above_stage)?;
        let Syntax {
            head,
            kind: NodeKind::Binary(mut stage),
        } = piped
        else {
            return Ok(piped);
        };
        if is_call
            && !matches!(
                stage.right.kind,
                NodeKind::Call(_) | NodeKind::GroupedExpr(_)
            )
        {
            return bare_failing_stage(keyword);
        }
        if is_must {
            let mut must = self.node(Unwrap { expr: stage.right }, keyword.pos);
            self.record_span(&mut must, start);
            add_leading(&mut must, above_must);
            stage.right = Box::new(must);
        }
        let piped = Syntax {
            head,
            kind: stage.into(),
        };
        if is_must {
            return Ok(piped);
        }
        Ok(self.try_stage(piped, keyword.pos))
    }

    /// The pipe `left |> try`, for a `try` written at `pos`.
    fn try_stage(&mut self, left: Node, pos: Pos) -> Node {
        let mut stage = self.node(TryOp { expr: None }, pos);
        stage.head.span = Span {
            start: pos,
            end: pos.right("try".len()),
        };
        self.pipe(left, stage, pos)
    }

    /// Reads `then` or `tap` and its function.
    fn lambda_stage(&mut self, left: Node, pipe: &Token, leading: Vec<Trivia>) -> Parsed<Node> {
        let start = self.pos;
        let keyword = self.next();
        let is_tap = keyword.kind == T::Tap;
        let next = self.peek();
        if is_mark(next) && next.pos.line == keyword.pos.line {
            return misplaced_mark(keyword, next, self.peek_at(1), keyword.pos);
        }
        let mut stage = match next.kind {
            T::Ident | T::TypeIdent | T::LParen => {
                let from = self.pos;
                let mut function = self.expr(STAGE_OPERAND)?;
                self.record_span(&mut function, from);
                let name = stage_name(&function);
                while let NodeKind::GroupedExpr(inner) = function.kind {
                    function = *inner.expr;
                }
                if !is_tap {
                    return takes_function(
                        keyword,
                        name.map(|f| format!("write `|> {f}()` for a function by name")),
                    );
                }
                if name.is_none() {
                    let called = match &function.kind {
                        NodeKind::Call(call) => stage_name(&call.func),
                        _ => None,
                    };
                    return takes_function(keyword, called.map(|f| format!("write `tap {f}` to call it with the piped value, or a lambda such as `tap fn v -> {f}(v, ...)` to pass more arguments")));
                }
                let tap = Tap {
                    lambda: None,
                    name: Some(Box::new(function)),
                };
                self.node(tap, keyword.pos)
            }
            T::Fn => {
                let from = self.pos;
                let mut lambda = self.lambda(true)?;
                self.record_span(&mut lambda, from);
                let lambda = Box::new(lambda);
                if is_tap {
                    let tap = Tap {
                        lambda: Some(lambda),
                        name: None,
                    };
                    self.node(tap, keyword.pos)
                } else {
                    self.node(Then { lambda }, keyword.pos)
                }
            }
            _ => return takes_function(keyword, None),
        };
        self.record_span(&mut stage, start);
        add_leading(&mut stage, leading);
        Ok(self.pipe(left, stage, pipe.pos))
    }

    /// Reads `assert`, `refute` and `dbg`, each a stage of its own, and the
    /// stage they are in front of when there is one.
    fn value_keyword_stage(
        &mut self,
        left: Node,
        pipe: &Token,
        leading: Vec<Trivia>,
    ) -> Parsed<Node> {
        let mut keywords = Vec::new();
        while matches!(self.kind(), T::Assert | T::Refute | T::Dbg) {
            let start = self.pos;
            let keyword = self.next();
            let mut node = match keyword.kind {
                T::Dbg => self.node(Dbg { expr: None }, keyword.pos),
                kind => {
                    let refute = kind == T::Refute;
                    self.node(Assertion { refute, expr: None }, keyword.pos)
                }
            };
            self.record_span(&mut node, start);
            let next = self.peek();
            let on_line = next.pos.line == keyword.pos.line;
            let goes_on = on_line && can_start_operand(next.kind);
            if keyword.kind == T::Dbg && (goes_on || on_line && next.kind == T::Then) {
                return fail(keyword.pos, "a `dbg` in a pipeline is a stage of its own: write it after the stage whose value you want to see, as in `|> f() |> dbg`");
            }
            let word = &keyword.text;
            if on_line && matches!(next.kind, T::Then | T::Tap) {
                let stage = &next.text;
                return fail(
                    next.pos,
                    format!("`{word}` does not prefix a `{stage}` stage: write `|> {stage} fn v -> ...` and `|> {word}` as two stages"),
                );
            }
            if !goes_on {
                if keywords.is_empty() {
                    add_leading(&mut node, leading);
                    return Ok(self.pipe(left, node, pipe.pos));
                }
                return self.error_on_line(
                    keyword.pos.line,
                    format!("keyword-prefixed pipe stage requires an expression after `{word}`"),
                );
            }
            keywords.push(node);
        }
        let mut stage = self.stage_expr()?;
        // `try` in front of the stage is a stage after it.
        let mut tries = Vec::new();
        loop {
            match stage.kind {
                NodeKind::TryOp(TryOp { expr: Some(expr) }) => {
                    tries.push(stage.head.pos);
                    stage = *expr;
                }
                kind => {
                    stage.kind = kind;
                    break;
                }
            }
        }
        add_leading(&mut stage, leading);
        let mut piped = self.pipe(left, stage, pipe.pos);
        for pos in tries.into_iter().rev() {
            piped = self.try_stage(piped, pos);
        }
        for keyword in keywords.into_iter().rev() {
            let line = Pos::new(keyword.head.pos.line, 0);
            piped = self.pipe(piped, keyword, line);
        }
        Ok(piped)
    }

    /// Reads `if then a else b`, which tests the piped value, or
    /// `if f() then a else b`, which tests a stage of its own.
    fn if_stage(&mut self, left: Node, pipe: &Token, leading: Vec<Trivia>) -> Parsed<Node> {
        let start = self.pos;
        let keyword = self.next();
        let condition = if self.at(T::Then) {
            None
        } else {
            Some(self.expr(1)?)
        };
        let mut stage = self.if_branches(keyword, None, None, false)?;
        self.check_inline_if_pipe(&stage, start);
        stage.kind.stage_prefix = condition.is_some();
        self.record_span(&mut stage, start);
        let mut stage = stage.up();
        add_leading(&mut stage, leading);
        Ok(self.split_stage(left, pipe, condition, stage))
    }

    fn case_stage(&mut self, left: Node, pipe: &Token, leading: Vec<Trivia>) -> Parsed<Node> {
        let start = self.pos;
        let keyword = self.next();
        let value = if self.at_line_end() || self.at(T::End) {
            None
        } else {
            Some(self.expr(1)?)
        };
        let (branches, end_trivia) = self.case_body(keyword, true, "case")?;
        let case = Case {
            value: None,
            branches,
            stage_prefix: value.is_some(),
        };
        let mut stage = self.node(case, keyword.pos);
        self.record_span(&mut stage, start);
        add_leading(&mut stage, leading);
        if !end_trivia.is_empty() {
            stage.head.comments_mut().trailing = end_trivia;
        }
        Ok(self.split_stage(left, pipe, value, stage))
    }

    /// `left |> before |> stage`, or `left |> stage` when there is no
    /// `before`.
    fn split_stage(&mut self, left: Node, pipe: &Token, before: Option<Node>, stage: Node) -> Node {
        match before {
            None => self.pipe(left, stage, pipe.pos),
            Some(before) => {
                let left = self.pipe(left, before, pipe.pos);
                let pos = stage.head.pos;
                self.pipe(left, stage, pos)
            }
        }
    }
}
