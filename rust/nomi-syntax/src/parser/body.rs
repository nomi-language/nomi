//! Bodies: the statements after a header, up to `end`.

use super::*;
use crate::keyword::is_visibility_modifier;

/// What ends a body.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Stop {
    /// Only `end`.
    End,
    /// `else` or `end`: the branch of an `if`.
    Else,
    /// `end` or the next arm. `has_value` says whether the `case` has a value,
    /// whose arms start with patterns.
    Arm { has_value: bool },
}

impl<'t> Parser<'t> {
    pub(super) fn at_empty_body(&self) -> bool {
        self.at(T::End) && self.peek().pos.line == self.last_real().finish().line
    }

    /// Requires `what`'s header to end its line.
    pub(super) fn header_ends(&self, what: &str) -> Parsed<()> {
        if self.at_line_end() {
            return Ok(());
        }
        let next = self.peek();
        fail(
            next.pos,
            format!(
                "unexpected {}: {what} starts on the line after its header and ends at `end`",
                message::shown(next)
            ),
        )
    }

    /// Reads a body up to what ends it, which is left. `open` is the token an
    /// error about a missing `end` points at.
    pub(super) fn body(&mut self, open: &Token, what: &str, stop: Stop) -> Parsed<Syntax<Block>> {
        self.header_ends(what)?;
        let start = self.last_real().finish();
        let mut stmts = Vec::new();
        let mut end_trivia = Vec::new();
        loop {
            let before = self.pos;
            let leading = self.leading_trivia();
            if matches!(self.kind(), T::Eof | T::End)
                || stop == Stop::Else && self.at(T::Else)
                || self.resilient && self.at_column_one_decl()
            {
                end_trivia = leading;
                break;
            }
            if let Stop::Arm { has_value } = stop {
                if self.starts_case_arm(has_value) {
                    self.pos = before;
                    break;
                }
            }
            if self.stray_body_marker() {
                continue;
            }
            self.block_depth += 1;
            let start = self.pos;
            let stmt = self.deeper(BODY_DEPTH, |p| p.statement());
            self.block_depth -= 1;
            self.body_statement(start, stmt, leading, &mut stmts)?;
        }
        let end = match self.kind() {
            _ if matches!(stop, Stop::Arm { .. }) => self.last_real().finish(),
            T::End | T::Else => self.peek().pos,
            _ if !self.resilient => return self.missing_end(open, what),
            _ => {
                self.recoveries += 1;
                self.previous().map_or(open.pos, plain_end)
            }
        };
        let mut block = self.one(Block { stmts, end }, start);
        if !end_trivia.is_empty() {
            block.head.comments_mut().trailing = end_trivia;
        }
        Ok(block)
    }

    /// Adds a statement read from token `start` to a body, or passes over it
    /// when it has an error and the parse is resilient.
    pub(super) fn body_statement(
        &mut self,
        start: usize,
        stmt: Parsed<stmt::Stmt>,
        leading: Vec<Trivia>,
        stmts: &mut Vec<Node>,
    ) -> Parsed<()> {
        let mut stmt = match stmt {
            Ok(stmt) => stmt,
            Err(e) if !self.resilient => return Err(e),
            Err(e) => {
                let passed = self.pass_over(start, e);
                stmts.push(passed);
                return Ok(());
            }
        };
        self.attach_trivia(&mut stmt.node, leading);
        attached::attach_doc(&mut stmt.node, stmt.doc);
        stmts.push(stmt.node);
        match self.statement_ends() {
            Err(e) if self.resilient => {
                let passed = self.pass_over(self.pos, e);
                stmts.push(passed);
                Ok(())
            }
            ended => ended,
        }
    }

    fn missing_end<X>(&self, open: &Token, what: &str) -> Parsed<X> {
        fail(open.pos, format!("expected `end` to close {what}"))
    }

    /// Reads `end`. A resilient parse answers the last token read when there
    /// is none.
    pub(super) fn expect_end(&mut self, open: &Token, what: &str) -> Parsed<&'t Token<'t>> {
        if self.at(T::End) {
            return Ok(self.next());
        }
        if self.resilient {
            return Ok(self.last_real());
        }
        self.missing_end(open, what)
    }

    /// Reads a body and its `end`, which can be on the header's line when the
    /// body is empty.
    pub(super) fn end_body(&mut self, open: &Token, what: &str) -> Parsed<Syntax<Block>> {
        if self.at_empty_body() {
            let start = self.last_real().finish();
            let end = self.next().pos;
            let stmts = Vec::new();
            return Ok(self.one(Block { stmts, end }, start));
        }
        let block = self.body(open, what, Stop::End)?;
        self.expect_end(open, what)?;
        Ok(block)
    }

    /// Reads a branch written on its header's line.
    pub(super) fn inline_branch(&mut self) -> Parsed<Node> {
        match self.kind() {
            T::Break => self.break_stmt(),
            T::Continue => self.continue_stmt(),
            T::Return => self.return_stmt(),
            _ => self.expr(1),
        }
    }

    /// The body with the one statement `node`.
    pub(super) fn inline_block(&mut self, at: Pos, node: Node) -> Syntax<Block> {
        let stmt = match node.kind {
            NodeKind::Return(_) | NodeKind::Break(_) | NodeKind::Continue(_) => node,
            _ => {
                let line = Pos::new(node.head.pos.line, 0);
                let expr = Box::new(node);
                self.node(ExprStmt { expr }, line)
            }
        };
        let block = Block {
            stmts: vec![stmt],
            end: Pos::default(),
        };
        self.one(block, at)
    }

    pub(super) fn begin(&mut self) -> Parsed<Node> {
        let open = self.next();
        let mut block = self.end_body(open, "a `begin` block")?;
        block.head.pos = open.pos;
        Ok(block.up())
    }

    /// Whether a method in an interface has a body, rather than the
    /// interface's next member or its `end`.
    pub(super) fn interface_body_follows(&self) -> bool {
        if self.at_empty_body() {
            return true;
        }
        if !self.at_line_end() {
            return false;
        }
        let rest = &self.tokens[self.pos.min(self.tokens.len())..];
        for (i, t) in rest.iter().enumerate() {
            let next = rest.get(i + 1).unwrap_or(&END);
            if i + 1 < rest.len() && is_visibility_modifier(t, next) {
                return false;
            }
            return match t.kind {
                T::Newline | T::Semicolon | T::Comment | T::BlankLine => continue,
                T::End | T::DocComment | T::TestPrompt | T::Eof => false,
                T::Fn => {
                    let after = rest.get(i + 2).unwrap_or(&END);
                    !(matches!(next.kind, T::Ident | T::TypeIdent)
                        && matches!(after.kind, T::LParen | T::Lt))
                }
                _ => !["open", "field", "host"].iter().any(|w| t.is_word(w)),
            };
        }
        false
    }
}

/// The end of `t`, or its start when it is over several lines.
pub(super) fn plain_end(t: &Token) -> Pos {
    if t.text.contains('\n') {
        t.pos
    } else {
        t.pos.right(t.text.len())
    }
}

/// The body of an arm: its one expression or jump alone, or the block when
/// it holds more, or a comment, or a statement a block is needed for.
pub(super) fn single_body(mut block: Syntax<Block>) -> Node {
    if block.kind.stmts.len() != 1 || !block.head.comments().trailing.is_empty() {
        return block.up();
    }
    let Some(stmt) = block.kind.stmts.pop() else {
        return block.up();
    };
    let has_comment = {
        let c = stmt.head.comments();
        let mut around = c.leading.iter().chain(&c.trailing);
        around.any(|t| t.kind == TriviaKind::Comment)
    };
    let alone = match &stmt.kind {
        NodeKind::ExprStmt(x) => !matches!(x.expr.kind, NodeKind::Block(_)) && !has_comment,
        NodeKind::Binding(_)
        | NodeKind::PatternDestructure(_)
        | NodeKind::PatternBinding(_)
        | NodeKind::With(_)
        | NodeKind::Defer(_)
        | NodeKind::Assertion(_)
        | NodeKind::FuncDef(_)
        | NodeKind::StructDef(_)
        | NodeKind::EnumDef(_)
        | NodeKind::TypeDef(_)
        | NodeKind::TypeAlias(_)
        | NodeKind::InterfaceDef(_)
        | NodeKind::ImplBlock(_)
        | NodeKind::TestDecl(_)
        | NodeKind::Subtests(_)
        | NodeKind::ErrorNode(_) => false,
        _ => true,
    };
    match stmt.kind {
        NodeKind::ExprStmt(x) if alone => *x.expr,
        _ if alone => stmt,
        kind => {
            block.kind.stmts.push(Syntax {
                head: stmt.head,
                kind,
            });
            block.up()
        }
    }
}
