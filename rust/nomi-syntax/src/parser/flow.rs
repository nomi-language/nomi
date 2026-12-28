//! What decides which code runs: `if`, `case`, the jumps, and the statements
//! that change how a body runs.

use super::comments::add_leading;
use super::*;
use crate::diagnostic::Failure;
use crate::keyword::{concurrent_head, ConcurrentHead};
use body::Stop;

/// The code of the error for a `|>` after an `if` on one line.
pub const INLINE_IF_PIPE_CODE: &str = "inline-if-pipe";

/// The branch of `node` written last, where it is a block.
fn last_branch(node: &If) -> Option<(Pos, &Block)> {
    match &node.otherwise {
        None => Some((node.then.head.pos, &node.then.kind)),
        Some(other) => match &other.kind {
            NodeKind::Block(block) => Some((other.head.pos, block)),
            NodeKind::If(next) => last_branch(next),
            _ => None,
        },
    }
}

/// The first `|>` of the pipeline `branch` is, outside parentheses.
fn first_pipe(branch: &Node) -> Option<Pos> {
    let mut node = match &branch.kind {
        NodeKind::ExprStmt(stmt) => &*stmt.expr,
        _ => branch,
    };
    let mut first = None;
    loop {
        node = match &node.kind {
            NodeKind::Ascription(n) => &n.value,
            NodeKind::Binary(n) if n.op.0 == "|>" => {
                first = Some(node.head.pos);
                &n.left
            }
            _ => return first,
        };
    }
}

impl<'t> Parser<'t> {
    pub(super) fn if_expr(&mut self) -> Parsed<Node> {
        let start = self.pos;
        let keyword = self.next();
        let (cond, pattern) = self.if_condition()?;
        let node = self.if_branches(keyword, Some(cond), pattern, false)?;
        self.check_inline_if_pipe(&node, start);
        Ok(node.up())
    }

    /// Reads a condition, or `pattern = value`.
    fn if_condition(&mut self) -> Parsed<(Node, Option<Node>)> {
        if self.can_start_pattern() {
            let mark = self.mark();
            if let Ok(pattern) = self.single_pattern() {
                if self.accept(T::Eq) {
                    return Ok((self.expr(1)?, Some(pattern)));
                }
            }
            self.rewind(mark);
        }
        Ok((self.expr(1)?, None))
    }

    /// Reads an `if` from its `then`. `chained` says that it is the `else if`
    /// of one over several lines, which holds the `end`.
    pub(super) fn if_branches(
        &mut self,
        keyword: &Token,
        cond: Option<Node>,
        cond_pattern: Option<Node>,
        chained: bool,
    ) -> Parsed<Syntax<If>> {
        let then_word = self.peek();
        if then_word.kind != T::Then {
            let at = match then_word.kind {
                T::Eof | T::Newline => self.last_real(),
                _ => then_word,
            };
            return fail(at.pos, "expected `then` after the `if` condition");
        }
        self.pos += 1;
        let inline = !self.at_line_end();
        if inline && chained {
            return fail(self.peek().pos, "an `else if` in an `if` written over several lines ends its line at `then`, with its branch below");
        }
        let (then, otherwise) = if inline {
            let then = self.inline_branch()?;
            let then = self.inline_block(then_word.pos, then);
            (then, self.inline_else()?)
        } else {
            let then = self.body(keyword, "an `if` branch", Stop::Else)?;
            let otherwise = self.block_else(keyword)?;
            if !chained {
                self.expect_end(keyword, "the `if`")?;
            }
            (then, otherwise)
        };
        let node = If {
            cond: cond.map(Box::new),
            cond_pattern: cond_pattern.map(Box::new),
            then: Box::new(then),
            otherwise: otherwise.map(Box::new),
            stage_prefix: false,
            inline,
        };
        Ok(self.one(node, keyword.pos))
    }

    /// Reads the `else` of an `if` over several lines, when there is one.
    fn block_else(&mut self, keyword: &Token) -> Parsed<Option<Node>> {
        if !self.at(T::Else) {
            return Ok(None);
        }
        let word = self.next();
        let next = self.peek();
        if next.kind == T::If && next.pos.line == word.pos.line {
            return Ok(Some(self.deeper(1, |p| p.else_if(true))?.up()));
        }
        if !self.at_line_end() {
            return fail(next.pos, "`else` ends its line in an `if` written over several lines, with its branch below; an inline `if c then a else b` stands on one line");
        }
        let block = self.body(keyword, "an `else` branch", Stop::End)?;
        Ok(Some(block.up()))
    }

    /// Reads the `else` of an `if` on one line, when there is one.
    fn inline_else(&mut self) -> Parsed<Option<Node>> {
        let word = self.peek();
        if word.kind != T::Else || word.pos.line != self.last_real().finish().line {
            return Ok(None);
        }
        self.pos += 1;
        if self.at_line_end() {
            return fail(word.pos, "an inline `if`'s `else` is followed by its value on the same line: `if c then a else b`");
        }
        let next = self.peek();
        if next.kind != T::If {
            let value = self.inline_branch()?;
            return Ok(Some(self.inline_block(word.pos, value).up()));
        }
        let node = self.deeper(1, |p| p.else_if(false))?;
        if !node.kind.inline {
            return fail(next.pos, "an inline `if`'s `else if` is inline too, with its value after `then` on the same line");
        }
        Ok(Some(node.up()))
    }

    fn else_if(&mut self, chained: bool) -> Parsed<Syntax<If>> {
        let start = self.pos;
        let keyword = self.next();
        let (cond, pattern) = self.if_condition()?;
        let mut node = self.if_branches(keyword, Some(cond), pattern, chained)?;
        self.record_span(&mut node, start);
        Ok(node)
    }

    /// Rejects a pipeline as the last branch of `node`, an `if` on one line
    /// that starts at token `start`, since it reads as a pipe from the `if`.
    pub(super) fn check_inline_if_pipe(&mut self, node: &Syntax<If>, start: usize) {
        let Some((at, branch)) = last_branch(&node.kind).filter(|_| node.kind.inline) else {
            return;
        };
        let [only] = &branch.stmts[..] else {
            return;
        };
        let Some(pipe) = first_pipe(only) else {
            return;
        };
        let word_at = self.token_at(start, at);
        let pipe_at = self.token_at(word_at, pipe);
        let word = &self.tokens[word_at];
        let stages = self.tokens_text(pipe_at, self.pos, "|> ...");
        let head = self.tokens_text(word_at + 1, pipe_at, "...");
        let word_text = &word.text;
        let grouped = format!("`{word_text} ({head} {stages})`");
        let hint = if word.kind == T::Then {
            format!(
                "write {grouped} to pipe the branch; an `if` with no `else` has no value to pipe"
            )
        } else {
            let mut whole = self.tokens_text(start, pipe_at, "if ... else ...");
            if node.kind.cond.is_none() {
                whole.insert_str(0, "... |> ");
            }
            format!("write `({whole}) {stages}` to pipe the `if`, or {grouped} to pipe the branch")
        };
        let message =
            format!("a `|>` after an inline `{word_text}` pipes only the `{word_text}` branch");
        self.soft_error(
            ParseError::new(pipe, message)
                .code(INLINE_IF_PIPE_CODE)
                .hint(hint),
        );
    }

    /// The token at `pos` among those from `from` to the next one, or
    /// `from`.
    fn token_at(&self, from: usize, pos: Pos) -> usize {
        let read = self.tokens.get(from..self.pos).unwrap_or(&[]);
        from + read.iter().position(|t| t.pos == pos).unwrap_or(0)
    }

    pub(super) fn case_expr(&mut self) -> Parsed<Node> {
        let keyword = self.next();
        let value = if self.at_line_end() || self.at(T::End) {
            None
        } else {
            Some(Box::new(self.expr(1)?))
        };
        let (branches, end_trivia) = self.case_body(keyword, value.is_some(), "case")?;
        let case = Case {
            value,
            branches,
            stage_prefix: false,
        };
        let mut node = self.node(case, keyword.pos);
        if !end_trivia.is_empty() {
            node.head.comments_mut().trailing = end_trivia;
        }
        Ok(node)
    }

    /// Reads the arms of the `case` that `keyword` starts and its `end`, and
    /// answers them with the comments after the last.
    pub(super) fn case_body(
        &mut self,
        keyword: &Token,
        has_value: bool,
        word: &str,
    ) -> Parsed<(Vec<Syntax<CaseBranch>>, Vec<Trivia>)> {
        if self.at_empty_body() {
            self.pos += 1;
            return Ok((Vec::new(), Vec::new()));
        }
        self.header_ends("a `case`'s arms")?;
        let arms = self.case_arms(has_value, word)?;
        self.expect_end(keyword, &format!("the `{word}`"))?;
        Ok(arms)
    }

    fn case_arms(
        &mut self,
        has_value: bool,
        word: &str,
    ) -> Parsed<(Vec<Syntax<CaseBranch>>, Vec<Trivia>)> {
        let mut arms = Vec::new();
        loop {
            let leading = self.leading_trivia();
            if matches!(self.kind(), T::Eof | T::End) {
                return Ok((arms, leading));
            }
            if self.stray_body_marker() {
                continue;
            }
            let mut arm = self.case_arm(has_value, word)?;
            add_leading(&mut arm, leading);
            if let Some(t) = self.trailing_comment(self.last_real().pos.line) {
                arm.head.comments_mut().trailing.push(t);
            }
            arms.push(arm);
            if !self.at_line_end() && !self.at(T::End) {
                let next = self.peek();
                return fail(
                    next.pos,
                    format!(
                        "unexpected {} after a `{word}` arm: each arm stands on its own line",
                        message::shown(next)
                    ),
                );
            }
        }
    }

    fn case_arm(&mut self, has_value: bool, word: &str) -> Parsed<Syntax<CaseBranch>> {
        let pos = self.peek().pos;
        let (pattern, guard) = self.arm_head(has_value)?;
        let arrow = self.peek();
        if arrow.kind != T::Arrow {
            return fail(arrow.pos, "expected '->' in case branch");
        }
        self.pos += 1;
        let body = if self.at_line_end() {
            let what = format!("a `{word}` arm's body");
            let block = self.body(arrow, &what, Stop::Arm { has_value })?;
            if block.kind.stmts.is_empty() {
                return fail(
                    arrow.pos,
                    "expected the arm's body after `->`, on its line or on the lines below",
                );
            }
            body::single_body(block)
        } else {
            self.inline_branch()?
        };
        let arm = CaseBranch {
            pattern: Box::new(pattern),
            guard: guard.map(Box::new),
            body: Box::new(body),
            end: self.last_real().finish(),
        };
        Ok(self.one(arm, pos))
    }

    /// Whether an arm starts at the next token.
    pub(super) fn starts_case_arm(&mut self, has_value: bool) -> bool {
        let (pos, recoveries, errors) = (self.pos, self.recoveries, self.errors.len());
        let found = self.arm_head(has_value).is_ok() && self.at(T::Arrow);
        self.pos = pos;
        self.recoveries = recoveries;
        self.errors.truncate(errors);
        found
    }

    /// Reads an arm's pattern, or its condition in a `case` without a value,
    /// and its guard.
    fn arm_head(&mut self, has_value: bool) -> Parsed<(Node, Option<Node>)> {
        let start = self.pos;
        let mut pattern = if has_value {
            let first = self.arm_pattern()?;
            let either = self.pattern_or(first, start)?;
            self.pattern_as(either, start)?
        } else if self.at(T::Underscore) {
            let pos = self.next().pos;
            self.node(WildcardPattern {}, pos)
        } else {
            self.expr(1)?
        };
        self.record_span(&mut pattern, start);
        let guard = if self.accept(T::When) {
            Some(self.expr(1)?)
        } else {
            None
        };
        Ok((pattern, guard))
    }

    /// Whether the `else` of a binding follows it, on its line or, with
    /// `next_line`, at the start of the next one, whose line end is then
    /// read.
    pub(super) fn at_binding_else(&mut self, next_line: bool) -> bool {
        if self.at(T::Else) && self.peek().pos.line == self.last_real().pos.line {
            return true;
        }
        let found = next_line && self.at(T::Newline) && self.peek_at(1).kind == T::Else;
        if found {
            self.pos += 1;
        }
        found
    }

    pub(super) fn binding_else(&mut self) -> Parsed<Syntax<BindingElse>> {
        let word = self.next();
        let mut node = BindingElse {
            block: None,
            arms: Vec::new(),
            end: Pos::default(),
        };
        if !self.at_line_end() && !self.at_empty_body() {
            let value = self.inline_branch()?;
            node.block = Some(Box::new(self.inline_block(word.pos, value)));
            return Ok(self.one(node, word.pos));
        }
        if !self.binding_else_has_arms() {
            node.block = Some(Box::new(self.end_body(word, "a binding's `else`")?));
            return Ok(self.one(node, word.pos));
        }
        let (arms, end_trivia) = self.case_arms(true, "else")?;
        node.arms = arms;
        node.end = self.expect_end(word, "the `else`")?.pos;
        let mut node = self.one(node, word.pos);
        if !end_trivia.is_empty() {
            node.head.comments_mut().trailing = end_trivia;
        }
        Ok(node)
    }

    fn binding_else_has_arms(&mut self) -> bool {
        let mark = self.mark();
        while matches!(self.kind(), T::Newline | T::Comment | T::BlankLine) {
            self.pos += 1;
        }
        let found = self.can_start_pattern()
            && self.single_pattern().is_ok()
            && matches!(self.kind(), T::Arrow | T::When);
        self.rewind(mark);
        found
    }

    /// Reads `pattern = value` and its `else`, or answers none and reads
    /// nothing.
    pub(super) fn try_pattern_binding(&mut self) -> Parsed<Option<Node>> {
        let pos = self.peek().pos;
        let mark = self.mark();
        let pattern = match self.single_pattern() {
            Ok(pattern) if self.accept(T::Eq) => Box::new(pattern),
            _ => {
                self.rewind(mark);
                return Ok(None);
            }
        };
        let value = Box::new(self.expr(1)?);
        let otherwise = if self.at_binding_else(true) {
            Some(Box::new(self.binding_else()?))
        } else {
            None
        };
        let binding = PatternBinding {
            pattern,
            value,
            otherwise,
        };
        Ok(Some(self.node(binding, pos)))
    }

    /// Reads the value after a jump's keyword, when there is one.
    fn jump_value(&mut self) -> Parsed<Option<Box<Node>>> {
        if matches!(
            self.kind(),
            T::Eof
                | T::Newline
                | T::Semicolon
                | T::RBrace
                | T::Comment
                | T::BlankLine
                | T::End
                | T::Else
                | T::RParen
                | T::RBracket
                | T::Comma
        ) {
            return Ok(None);
        }
        Ok(Some(Box::new(self.expr(1)?)))
    }

    pub(super) fn return_stmt(&mut self) -> Parsed<Node> {
        let pos = self.next().pos;
        let value = self.jump_value()?;
        Ok(self.node(Return { value }, pos))
    }

    pub(super) fn break_stmt(&mut self) -> Parsed<Node> {
        let pos = self.next().pos;
        let value = self.jump_value()?;
        Ok(self.node(Break { value }, pos))
    }

    pub(super) fn continue_stmt(&mut self) -> Parsed<Node> {
        let pos = self.next().pos;
        let value = self.jump_value()?;
        Ok(self.node(Continue { value }, pos))
    }

    pub(super) fn with(&mut self) -> Parsed<Node> {
        let keyword = self.next();
        let first = self.peek();
        if self.at_end() || first.pos.line != keyword.pos.line {
            return fail(keyword.pos, "expected an application field override after `with`, such as `with MyApp.logger = Silent`");
        }
        let target = Box::new(self.with_target()?);
        if !self.accept(T::Eq) {
            return fail(
                first.pos,
                "expected '=' after the application field in `with`",
            );
        }
        self.skip_newlines();
        if self.at_end() {
            return fail(keyword.pos, "expected a value after '=' in `with`");
        }
        let value = Box::new(self.expr(1)?);
        if self.at(T::Comma) {
            return fail(
                self.peek().pos,
                "a `with` statement replaces one field; write one `with` line per field",
            );
        }
        Ok(self.node(With { target, value }, keyword.pos))
    }

    /// Reads `App.field`.
    fn with_target(&mut self) -> Parsed<Syntax<FieldAccess>> {
        let start = self.pos;
        let first = self.next();
        let name = (&*first.text).into();
        let mut left = match first.kind {
            T::TypeIdent => self.node(TypeIdent { name }, first.pos),
            T::Ident => self.node(Ident { name }, first.pos),
            _ => return no_app_field(first),
        };
        while self.at(T::Dot) {
            let dot = self.next();
            let name = self.next();
            if !matches!(name.kind, T::Ident | T::TypeIdent) {
                return fail(dot.pos, "expected field name after '.'");
            }
            left = self.field_access(left, &name.text, name.pos, dot.pos);
            self.record_span(&mut left, start);
        }
        match left.kind {
            NodeKind::FieldAccess(kind) => Ok(Syntax {
                head: left.head,
                kind,
            }),
            _ => no_app_field(first),
        }
    }

    pub(super) fn defer(&mut self) -> Parsed<Node> {
        let keyword = self.next();
        let (on, error) = (self.peek(), self.peek_at(1));
        let on_error = on.is_word("on")
            && error.is_word("error")
            && on.pos.line == keyword.pos.line
            && error.pos.line == on.pos.line;
        let mut on_pos = Pos::default();
        if on_error {
            on_pos = on.pos;
            self.pos += 2;
            if matches!(self.kind(), T::Eof | T::Newline) {
                return self.error_on_line(error.pos.line, "expected call after `defer on error`");
            }
        }
        self.skip_newlines();
        if self.at_end() {
            return self.error_on_line(keyword.pos.line, "expected call after `defer`");
        }
        let call = Box::new(self.expr(1)?);
        let defer = Defer {
            call,
            on_error,
            on_pos,
        };
        Ok(self.node(defer, keyword.pos))
    }

    /// How the word here opens a `concurrent` block, when it does.
    pub(super) fn concurrent_head(&self) -> Option<ConcurrentHead> {
        let head = concurrent_head(self.tokens, self.pos)?;
        let width = match head {
            ConcurrentHead::Bare => 1,
            ConcurrentHead::Named => 2,
        };
        (self.peek_at(width).kind != T::Eof).then_some(head)
    }

    pub(super) fn concurrent(&mut self, head: ConcurrentHead) -> Parsed<Node> {
        let keyword = self.next();
        let scope = match head {
            ConcurrentHead::Bare => None,
            ConcurrentHead::Named => {
                let name = self.next();
                let ident = Ident {
                    name: (&*name.text).into(),
                };
                Some(Box::new(self.one(ident, name.pos)))
            }
        };
        let body = Box::new(self.end_body(keyword, "a `concurrent` block")?);
        Ok(self.node(ConcurrentBlock { scope, body }, keyword.pos))
    }
}

fn no_app_field<X>(at: &Token) -> Result<X, Failure> {
    fail(
        at.pos,
        "expected an application field such as `MyApp.logger` after `with`",
    )
}
