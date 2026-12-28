//! Expressions: operands and the operators between them.

use super::attached::last_line;
use super::comments::add_leading;
use super::confusion::{is_mark, misplaced_mark};
use super::*;
use crate::precedence::{self, Side, INFIX_OPERATORS, NOT_OPERAND};

/// The names that read a tuple's items.
const ORDINALS: [&str; 20] = [
    "first",
    "second",
    "third",
    "fourth",
    "fifth",
    "sixth",
    "seventh",
    "eighth",
    "ninth",
    "tenth",
    "eleventh",
    "twelfth",
    "thirteenth",
    "fourteenth",
    "fifteenth",
    "sixteenth",
    "seventeenth",
    "eighteenth",
    "nineteenth",
    "twentieth",
];

/// How long an expression a message repeats can be.
const MAX_SHOWN: usize = 24;

const SHIFT_RIGHT: &str = ">>>";

/// The operator a token of `kind` is written with.
fn op_of(kind: T) -> Op {
    let op = INFIX_OPERATORS.iter().find(|op| op.kind == Some(kind));
    Op(op.map_or("", |op| op.text))
}

/// Whether `kind` can start the operand after an operator or a keyword.
pub(super) fn can_start_operand(kind: T) -> bool {
    !matches!(
        kind,
        T::RParen
            | T::RBracket
            | T::RBrace
            | T::Comma
            | T::Semicolon
            | T::Newline
            | T::Eof
            | T::Colon
            | T::Pipe
            | T::And
            | T::Or
            | T::Is
            | T::In
            | T::EqEq
            | T::BangEq
            | T::Lt
            | T::Gt
            | T::LtEq
            | T::GtEq
            | T::BitAnd
            | T::BitOr
            | T::BitXor
            | T::Shl
            | T::DotDot
            | T::DotDotEq
            | T::Comment
            | T::BlankLine
            | T::End
            | T::Else
            | T::Then
    )
}

fn is_comparison(node: &Node) -> bool {
    matches!(&node.kind, NodeKind::Binary(b) if matches!(b.op.0, "==" | "!=" | "<" | ">" | "<=" | ">="))
}

/// Whether `node` ends with an `is` test, not in parentheses.
fn ends_with_is(node: &Node) -> bool {
    match &node.kind {
        NodeKind::Is(_) => true,
        NodeKind::Binary(b) if matches!(b.op.0, "and" | "or") => ends_with_is(&b.right),
        NodeKind::Unary(u) if u.op.0 == "not" => ends_with_is(&u.right),
        _ => false,
    }
}

/// Whether type arguments can follow `node`, in a call.
fn takes_type_args(node: &Node) -> bool {
    matches!(
        node.kind,
        NodeKind::Ident(_) | NodeKind::FieldAccess(_) | NodeKind::TypeIdent(_)
    )
}

/// The names `node` is made of, or "".
fn receiver_spelling(node: &Node) -> String {
    match &node.kind {
        NodeKind::Ident(n) => n.name.to_string(),
        NodeKind::FieldAccess(n) => match receiver_spelling(&n.object) {
            object if object.is_empty() => object,
            object => format!("{object}.{}", n.field.kind.name),
        },
        _ => String::new(),
    }
}

/// The source text of `tokens`, when it is short, on one line and holds no
/// string.
fn shown_tokens(tokens: &[Token]) -> Option<String> {
    let first = tokens.first()?;
    let mut out = String::new();
    let mut end = first.pos;
    for t in tokens {
        if t.text.is_empty()
            || t.pos.line != first.pos.line
            || matches!(t.kind, T::Illegal | T::CodepointLit)
            || message::shown(t).starts_with("a ")
        {
            return None;
        }
        if t.pos.col != end.col {
            out.push(' ');
        }
        out.push_str(&t.text);
        end = t.finish();
        if out.len() > MAX_SHOWN {
            return None;
        }
    }
    Some(out)
}

impl<'t> Parser<'t> {
    /// Reads an expression whose operators bind at `min` or tighter.
    pub(super) fn expr(&mut self, min: u8) -> Parsed<Node> {
        self.expr_stop(min, false)
    }

    /// Reads an expression, which with `stop_at_pipe` ends before a `|>`.
    pub(super) fn expr_stop(&mut self, min: u8, stop_at_pipe: bool) -> Parsed<Node> {
        self.nested(|p| p.operators(min, stop_at_pipe))
    }

    fn operators(&mut self, min: u8, stop_at_pipe: bool) -> Parsed<Node> {
        let start = self.pos;
        let mut left = if self.at(T::Not) && min <= NOT_OPERAND {
            self.not(stop_at_pipe)?
        } else {
            self.prefix_stop(stop_at_pipe)?
        };
        loop {
            self.record_span(&mut left, start);
            if self.at_end() {
                return Ok(left);
            }
            let goes_on = |p: &Self, i: usize| {
                p.precedence_at(i) >= min && !(stop_at_pipe && p.kind_is(i, T::Pipe))
            };
            let mut leading = Vec::new();
            if let Some((comments, pipe)) = self.comments_before_pipe(self.pos) {
                if goes_on(self, pipe) {
                    leading = comments;
                    self.pos = pipe;
                }
            }
            if self.at(T::Comment) {
                let mut next = self.pos + 1;
                if let Some((_, pipe)) = self.comments_before_pipe(next) {
                    next = pipe;
                }
                if goes_on(self, next) {
                    self.comment_inside(&mut left, next);
                    continue;
                }
            }
            let op = self.peek();
            if let Some(before) = self.previous() {
                if is_mark(op) && last_line(before) == op.pos.line && ends_marked(before.kind) {
                    return misplaced_mark(before, op, self.peek_at(1), left.head.span.start);
                }
            }
            if op.kind == T::Illegal && !op.problem().is_empty() {
                return Err(message::problem(op).into());
            }
            self.subscript(start)?;
            if op.kind == T::Lt && takes_type_args(&left) {
                if let Some(type_args) = self.type_args_of_call() {
                    left = self.call(left, type_args)?;
                    continue;
                }
                self.type_owner_call(&left)?;
            }
            if stop_at_pipe && op.kind == T::Pipe {
                return Ok(left);
            }
            self.confused_operator()?;
            if op.kind == T::LParen && self.previous().is_some_and(|b| last_line(b) != op.pos.line)
            {
                return Ok(left);
            }
            if self.precedence_at(self.pos) < min {
                return Ok(left);
            }
            left = match op.kind {
                T::Dot => self.field(left)?,
                T::LParen => self.call(left, Vec::new())?,
                T::DotDot | T::DotDotEq => self.range(left, stop_at_pipe)?,
                T::Pipe => {
                    self.pos += 1;
                    if self.at_subtests_stage() {
                        return self.subtests_stage(left, start, leading);
                    }
                    self.pipe_right(left, op, leading)?
                }
                T::As => self.ascription(left)?,
                T::Is => self.is_test(left)?,
                T::In => {
                    let node = self.membership(left, leading, stop_at_pipe)?;
                    self.in_ends()?;
                    node
                }
                _ => self.binary(left, leading, stop_at_pipe)?,
            };
        }
    }

    /// Reads the comment here, which stands inside an expression: the
    /// operator at token `next` goes on with it.
    fn comment_inside(&mut self, left: &mut Node, next: usize) {
        let is_type_args = self.kind_is(next, T::Lt) && takes_type_args(left) && {
            let saved = std::mem::replace(&mut self.pos, next);
            let found = self.type_args_of_call().is_some();
            self.pos = saved;
            found
        };
        let comment = self.next_comment();
        if is_type_args {
            return;
        }
        let of = match &mut left.kind {
            NodeKind::Binary(b) if b.op.0 == "|>" && self.kind_is(next, T::Pipe) => &mut *b.right,
            _ => left,
        };
        of.head.comments_mut().trailing.push(comment);
    }

    /// Rejects an operator other languages have.
    fn confused_operator(&self) -> Parsed<()> {
        let (op, next, after) = (self.peek(), self.peek_at(1), self.peek_at(2));
        let on_line = self.previous_line() == op.pos.line;
        let doubled = next.kind == op.kind && op.pos.right(1) == next.pos;
        match op.kind {
            T::Bar if on_line && doubled => fail(
                op.pos,
                "Nomi spells logical or `or`: write `a or b`, not `a || b`",
            ),
            T::Plus
                if on_line
                    && doubled
                    && after.pos.line == op.pos.line
                    && !matches!(after.kind, T::Eof | T::Newline) =>
            {
                Err(ParseError::new(
                    op.pos,
                    "Nomi joins two lists, or two strings, with `+`: write `a + b`, not `a ++ b`",
                )
                .fix(Fix::replace("Write `+`", op.pos, op.pos.right(2), "+"))
                .into())
            }
            T::Gt if on_line && doubled && !self.at_shift_right(self.pos) => fail(
                op.pos,
                "Nomi spells shift right `>>>`: write `a >>> n`, not `a >> n`",
            ),
            T::PercentSign if self.previous().is_some_and(|b| last_line(b) == op.pos.line) => {
                Err(message::remainder(op).into())
            }
            T::Not if on_line && next.kind == T::In => {
                Err(ParseError::new(op.pos, "`not in` is not an operator")
                    .hint(
                        "to test that a collection does not hold a value, write `not x in xs`",
                    )
                    .into())
            }
            _ => Ok(()),
        }
    }

    /// Whether three `>` stand here together.
    pub(super) fn at_shift_right(&self, i: usize) -> bool {
        match self.tokens.get(i..i + 3) {
            Some([a, b, c]) => {
                [a, b, c].iter().all(|t| t.kind == T::Gt) && a.touches(b) && b.touches(c)
            }
            _ => false,
        }
    }

    /// The binding level of the operator at token `i`, or 0.
    fn precedence_at(&self, i: usize) -> u8 {
        if self.at_shift_right(i) {
            return precedence::of(SHIFT_RIGHT);
        }
        self.tokens.get(i).map_or(0, |t| precedence::infix(t.kind))
    }

    /// Reads `.name` after `left`.
    fn field(&mut self, left: Node) -> Parsed<Node> {
        let dot = self.next();
        let name = self.peek();
        match name.kind {
            T::Int | T::Float => return self.numbered_field(left, dot),
            T::LBrace if dot.touches(name) => fail(dot.pos, "a field name follows `.` after a value; `{` starts a struct literal of its own, written where a value starts"),
            T::Ident | T::TypeIdent => {
                self.pos += 1;
                Ok(self.field_access(left, &name.text, name.pos, dot.pos))
            }
            _ => fail(dot.pos, "expected field name after '.'"),
        }
    }

    /// The node for `object.name`, with the name at `name_pos` and the dot at
    /// `pos`.
    pub(super) fn field_access(
        &mut self,
        object: Node,
        name: &str,
        name_pos: Pos,
        pos: Pos,
    ) -> Node {
        let field = Box::new(self.one(Ident { name: name.into() }, name_pos));
        let object = Box::new(object);
        self.node(FieldAccess { object, field }, pos)
    }

    /// Reads `.0`, or the `.0.1` the lexer reads as a number, with an error
    /// that names the ordinals.
    fn numbered_field(&mut self, left: Node, dot: &Token) -> Parsed<Node> {
        let number = self.peek();
        let parts: Vec<&str> = number.text.split('.').collect();
        let mut names = Vec::new();
        for part in &parts {
            let is_index = part.bytes().all(|b| b.is_ascii_digit())
                && (part.len() == 1 || !part.starts_with('0'));
            let index = part.parse::<i64>().ok().filter(|_| is_index);
            let Some(index) = index.filter(|_| parts.len() <= 2) else {
                return fail(number.pos, "expected field name after '.'");
            };
            let name = usize::try_from(index).ok().and_then(|i| ORDINALS.get(i));
            let Some(name) = name else {
                return Err(ParseError::new(
                    number.pos,
                    format!("tuple items are read by ordinal name, `.first` to `.{}`, and item {} has none", ORDINALS[ORDINALS.len() - 1], index.wrapping_add(1)),
                )
                .hint("bind the items with a pattern, `(a, b, ...)`, or make the tuple a struct with named fields")
                .into());
            };
            names.push(*name);
        }
        let written = names.join(".");
        self.soft_error(
            ParseError::new(
                number.pos,
                format!(
                    "tuple items are read by ordinal name, not by number: write `{}.{written}`",
                    receiver_spelling(&left)
                ),
            )
            .hint(format!(
                "a tuple's items are `.first`, `.second`, `.third`, ... up to `.{}`",
                ORDINALS[ORDINALS.len() - 1]
            ))
            .fix(Fix::replace(
                format!("Write `.{written}`"),
                number.pos,
                number.pos.right(number.text.len()),
                written.as_str(),
            )),
        );
        self.pos += 1;
        let mut left = left;
        let (mut dot, mut at) = (dot.pos, number.pos);
        for (name, part) in names.iter().zip(&parts) {
            left = self.field_access(left, name, at, dot);
            dot = at.right(part.len());
            at = dot.right(1);
        }
        Ok(left)
    }

    /// Reads a call's arguments after `func`.
    fn call(&mut self, func: Node, type_args: Vec<TypeExpr>) -> Parsed<Node> {
        let open = self.next();
        let (args, end_trivia) = self.args()?;
        let call = Call {
            func: Box::new(func),
            args,
            end_trivia,
            type_args,
        };
        Ok(self.node(call, open.pos))
    }

    /// Reads arguments and the `)` after them, and answers them with the
    /// comments of a list that has none.
    fn args(&mut self) -> Parsed<(Vec<Node>, Vec<Trivia>)> {
        let mut args: Vec<Node> = Vec::new();
        let mut list = comments::ListComments::default();
        self.list_after(&mut list);
        if self.accept(T::RParen) {
            let end = list.end(&mut args);
            return Ok((args, end));
        }
        let mut seen_named = false;
        loop {
            let first = self.peek();
            let mut arg = if first.kind == T::Ident && self.peek_at(1).kind == T::Colon {
                self.pos += 2;
                seen_named = true;
                let name: Text = (&*first.text).into();
                let value = if self.pun_colon_ends(T::RParen) {
                    let name = name.clone();
                    self.node(Ident { name }, first.pos)
                } else {
                    self.expr(1)?
                };
                let value = Box::new(value);
                self.node(NamedArg { name, value }, first.pos)
            } else {
                let arg = self.expr(1)?;
                let next = self.kind_past_comments(0);
                let closes = next == T::RParen
                    || next == T::Comma && self.kind_past_comments(1) == T::RParen;
                if seen_named && !closes {
                    return self
                        .error_on_line(first.pos.line, "positional argument after named argument");
                }
                arg
            };
            list.item(args.len(), &mut arg);
            args.push(arg);
            self.list_after(&mut list);
            if self.at_end() {
                return Err(Failure::Unplaced("expected ')' after arguments"));
            }
            if !self.at(T::RParen) {
                if !self.accept(T::Comma) {
                    return fail(self.peek().pos, "expected ',' or ')' in argument list");
                }
                self.list_after(&mut list);
                self.skip_list_breaks();
            }
            if self.accept(T::RParen) {
                list.close(&mut args);
                return Ok((args, Vec::new()));
            }
        }
    }

    /// Reads `<Types>` before a call's `(`, or answers none and reads
    /// nothing.
    fn type_args_of_call(&mut self) -> Option<Vec<TypeExpr>> {
        let saved = self.pos;
        self.pos += 1;
        let args = self.type_args().ok();
        if args.is_some() && self.accept(T::Gt) && self.at(T::LParen) {
            return args;
        }
        self.pos = saved;
        None
    }

    fn range(&mut self, left: Node, stop_at_pipe: bool) -> Parsed<Node> {
        let op = self.next();
        if !can_start_operand(self.kind()) {
            return fail(op.pos, "range requires a right-hand operand; open-ended ranges have been removed — use `Range.from(N)` for unbounded ascending from N");
        }
        let min = precedence::operand(&op.text, Side::Right);
        let end = self.expr_stop(min, stop_at_pipe)?;
        let range = RangeLit {
            start: Some(Box::new(left)),
            end: Some(Box::new(end)),
            inclusive: op.kind == T::DotDotEq,
        };
        Ok(self.node(range, op.pos))
    }

    fn ascription(&mut self, left: Node) -> Parsed<Node> {
        let op = self.peek();
        if let NodeKind::Ascription(before) = &left.kind {
            return Err(ParseError::new(
                op.pos,
                "`as` can't follow another `as`: an expression has one ascribed type",
            )
            .hint(format!(
                "keep the type the value needs: `... as {}`, or drop this one",
                types::spelling(&before.ty)
            ))
            .into());
        }
        self.pos += 1;
        if matches!(self.kind(), T::Newline | T::Eof) {
            return fail(op.pos, "expected a type after `as`: `value as Type`");
        }
        let ty = Box::new(self.single_type()?);
        let value = Box::new(left);
        Ok(self.node(Ascription { value, ty }, op.pos))
    }

    fn is_test(&mut self, left: Node) -> Parsed<Node> {
        let op = self.peek();
        if is_comparison(&left) {
            return Err(
                ParseError::new(op.pos, "`is` does not chain with a comparison")
                    .hint("put one side in parentheses: `(a == b) is True`, or `a == (b is P)`")
                    .into(),
            );
        }
        self.pos += 1;
        let not = self.peek();
        if not.kind == T::Not {
            return Err(ParseError::new(not.pos, "`is not` is not an operator")
                .hint("to test that a value does not match, write `not x is P`")
                .into());
        }
        if !self.can_start_pattern() {
            return fail(
                op.pos,
                "expected a pattern after `is`, as a `case` arm writes one: `x is Some(_)`",
            );
        }
        let pattern = self.nested(|p| {
            let start = p.pos;
            let mut pattern = p.pattern_atom()?;
            p.record_span(&mut pattern, start);
            let mut pattern = p.pattern_as(pattern, start)?;
            p.record_span(&mut pattern, start);
            Ok(pattern)
        })?;
        self.is_ends()?;
        let (value, pattern) = (Box::new(left), Box::new(pattern));
        Ok(self.node(Is { value, pattern }, op.pos))
    }

    /// Rejects an operator after an `is` test that would take the test as its
    /// operand.
    fn is_ends(&self) -> Parsed<()> {
        let t = self.peek();
        let shifts = self.at_shift_right(self.pos);
        let (message, hint) = match t.kind {
            T::Is => (
                "`is` does not chain with another `is`".to_string(),
                "join two tests with `and`: `x is P and y is Q`".to_string(),
            ),
            T::In => (
                "`is` does not chain with `in`".to_string(),
                "put the test in parentheses: `(x is P) in flags`".to_string(),
            ),
            T::EqEq | T::BangEq | T::Lt | T::Gt | T::LtEq | T::GtEq if !shifts => (
                format!("`is` does not chain with `{}`", t.text),
                "put the test in parentheses: `(x is P) == b`".to_string(),
            ),
            _ if self.precedence_at(self.pos) > precedence::infix(T::Is) => {
                let op = if shifts { SHIFT_RIGHT } else { &t.text };
                (
                    format!("an `is` test's pattern ends before `{op}`"),
                    format!("to use the test's value, put the test in parentheses: `(x is P) {op} ...`"),
                )
            }
            _ => return Ok(()),
        };
        Err(ParseError::new(t.pos, message).hint(hint).into())
    }

    fn membership(
        &mut self,
        left: Node,
        leading: Vec<Trivia>,
        stop_at_pipe: bool,
    ) -> Parsed<Node> {
        let op = self.peek();
        if is_comparison(&left) {
            return Err(
                ParseError::new(op.pos, "`in` does not chain with a comparison")
                    .hint("put one side in parentheses: `(a == b) in flags`, or `a == (b in xs)`")
                    .into(),
            );
        }
        if !can_start_operand(self.peek_at(1).kind) {
            return fail(op.pos, "expected a collection after `in`: `x in xs`");
        }
        self.operation(left, op_of(T::In), 1, leading, stop_at_pipe)
    }

    fn in_ends(&self) -> Parsed<()> {
        let t = self.peek();
        let e = match t.kind {
            T::In => ParseError::new(t.pos, "`in` does not chain with another `in`")
                .hint("join two tests with `and`: `x in xs and x in ys`"),
            T::Gt if self.at_shift_right(self.pos) => return Ok(()),
            T::EqEq | T::BangEq | T::Lt | T::Gt | T::LtEq | T::GtEq | T::Is => ParseError::new(
                t.pos,
                format!("`in` does not chain with `{}`", t.text),
            )
            .hint(format!(
                "put the test in parentheses: `(x in xs) {} ...`",
                t.text
            )),
            _ => return Ok(()),
        };
        Err(e.into())
    }

    fn binary(&mut self, left: Node, leading: Vec<Trivia>, stop_at_pipe: bool) -> Parsed<Node> {
        let op = self.peek();
        let next = self.peek_at(1).kind;
        let starts_pattern =
            next == T::Underscore || next == T::Dot && self.peek_at(2).kind == T::TypeIdent;
        if op.kind == T::Or && starts_pattern && ends_with_is(&left) {
            return Err(ParseError::new(op.pos, "this `or` joins two Bool values, and a pattern cannot be its right operand: `is` takes one pattern")
                .hint("to test several patterns, put them in parentheses: `kind is (.Circle or .Square)`")
                .into());
        }
        if self.at_shift_right(self.pos) {
            return self.operation(left, Op(SHIFT_RIGHT), 3, leading, stop_at_pipe);
        }
        self.operation(left, op_of(op.kind), 1, leading, stop_at_pipe)
    }

    /// Reads `op`, which is `width` tokens, and its right operand, with the
    /// comments `leading` above it.
    fn operation(
        &mut self,
        left: Node,
        op: Op,
        width: usize,
        leading: Vec<Trivia>,
        stop_at_pipe: bool,
    ) -> Parsed<Node> {
        let pos = self.peek().pos;
        self.pos += width;
        let mut right = self.expr_stop(precedence::operand(op.0, Side::Right), stop_at_pipe)?;
        add_leading(&mut right, leading);
        let (left, right) = (Box::new(left), Box::new(right));
        Ok(self.node(Binary { left, op, right }, pos))
    }

    fn not(&mut self, stop_at_pipe: bool) -> Parsed<Node> {
        let pos = self.next().pos;
        let right = Box::new(self.expr_stop(NOT_OPERAND, stop_at_pipe)?);
        Ok(self.node(
            Unary {
                op: Op("not"),
                right,
            },
            pos,
        ))
    }

    /// Rejects `xs[i]`, whose first token is `start`.
    fn subscript(&self, start: usize) -> Parsed<()> {
        let open = self.peek();
        let Some(before) = self.previous().filter(|_| open.kind == T::LBracket) else {
            return Ok(());
        };
        if !matches!(
            before.kind,
            T::Ident | T::SelfKw | T::RParen | T::RBracket
        ) || before.finish() != open.pos
        {
            return Ok(());
        }
        let expr = shown_tokens(&self.tokens[start..self.pos]).unwrap_or("xs".into());
        let inside = &self.tokens[self.pos + 1..];
        let mut depth = 0;
        let close = inside.iter().position(|t| {
            match t.kind {
                T::LBracket | T::LParen | T::LBrace => depth += 1,
                T::RParen | T::RBrace => depth -= 1,
                T::RBracket if depth > 0 => depth -= 1,
                T::RBracket => return true,
                _ => {}
            }
            false
        });
        let index = close
            .and_then(|end| shown_tokens(&inside[..end]))
            .unwrap_or("i".into());
        fail(
            open.pos,
            format!("Nomi has no `{expr}[{index}]`: read an element with `List.get({expr}, {index})`, which returns an Option (`Vector.get`, `Map.get` and `String.at` for those types), or take it apart with a pattern"),
        )
    }

    /// The comments on lines of their own from token `i` up to a `|>`, and
    /// the index of that `|>`.
    fn comments_before_pipe(&self, i: usize) -> Option<(Vec<Trivia>, usize)> {
        let mut comments = Vec::new();
        let mut starts_line = false;
        for (at, t) in self.tokens.iter().enumerate().skip(i) {
            match t.kind {
                T::Newline | T::Semicolon => starts_line = true,
                T::Comment if starts_line => comments.push(comments::comment(t)),
                T::Pipe if !comments.is_empty() => return Some((comments, at)),
                _ => return None,
            }
        }
        None
    }
}

/// Whether a `?` or `!` after a `kind` was meant as an operator on it.
fn ends_marked(kind: T) -> bool {
    kind == T::End || message::ends_operand(kind) && kind != T::SelfKw
}
