//! Forms of other languages a reader of them writes, each with what Nomi
//! writes instead.

use super::*;

fn ends_statement(t: &Token, line: u32) -> bool {
    t.pos.line != line || matches!(t.kind, T::Eof | T::Newline)
}

impl<'t> Parser<'t> {
    /// Rejects a statement that starts as another language's.
    pub(super) fn confused_stmt(&self) -> Parsed<()> {
        let (t, n1, n2) = (self.peek(), self.peek_at(1), self.peek_at(2));
        let line = t.pos.line;
        if t.kind == T::Hash {
            if ends_statement(n1, line) || n1.kind == T::Ident && n2.kind != T::Dot {
                return Err(
                    ParseError::new(t.pos, "a Nomi comment starts with `//`, not `#`")
                        .fix(Fix::replace("Write `//`", t.pos, t.pos.right(1), "//"))
                        .into(),
                );
            }
            return Ok(());
        }
        if t.kind != T::Ident {
            return Ok(());
        }
        let (name, op) = (&t.text, &n1.text);
        match &**name {
            "let" | "var" | "const" | "val" | "mut" => return self.confused_let(t),
            "def" | "defp" | "func" | "function" | "fun"
                if n1.kind == T::Ident && n1.pos.line == line && n2.kind == T::LParen =>
            {
                return Err(ParseError::new(
                    t.pos,
                    format!("Nomi declares a function with `fn`, not `{name}`"),
                )
                .hint(format!("write `fn {op}(...) -> Type`"))
                .fix(Fix::replace("Write `fn`", t.pos, t.finish(), "fn"))
                .into());
            }
            _ => {}
        }
        let same_line = n1.pos.line == line && n1.pos.right(1) == n2.pos;
        let end = n2.pos.right(1);
        if n1.kind == T::Colon && n2.kind == T::Eq && same_line {
            return Err(ParseError::new(
                n1.pos,
                format!("Nomi binds a name with `=`, not `:=`: write `{name} = ...`"),
            )
            .fix(Fix::replace("Write `=`", n1.pos, end, "="))
            .into());
        }
        if matches!(n1.kind, T::Plus | T::Minus) && n2.kind == n1.kind && t.touches(n1) && same_line
        {
            let after = self.peek_at(3);
            if ends_statement(after, line) || after.kind == T::RBrace {
                let rewrite = format!("{name} = {name} {op} 1");
                return Err(ParseError::new(
                    t.pos,
                    format!("values are immutable, so Nomi has no `{op}{op}`: bind the name again, `{rewrite}`"),
                )
                .fix(Fix::replace("Bind it again", t.pos, end, rewrite))
                .into());
            }
        }
        if matches!(n1.kind, T::Plus | T::Minus | T::Star | T::Slash)
            && n2.kind == T::Eq
            && same_line
        {
            return Err(ParseError::new(
                n1.pos,
                format!("values are immutable, so Nomi has no `{op}=`: bind the name again, `{name} = {name} {op} ...`"),
            )
            .fix(Fix::replace("Bind it again", n1.pos, end, format!("= {name} {op}")))
            .into());
        }
        Ok(())
    }

    /// Rejects `let x = …` and its kin, which `t` starts.
    fn confused_let(&self, t: &Token) -> Parsed<()> {
        let next = self.peek_at(1);
        let is_mut = next.is_word("mut") && next.pos.line == t.pos.line;
        let i = 1 + usize::from(is_mut);
        let (name, after) = (self.peek_at(i), self.peek_at(i + 1));
        if name.kind != T::Ident
            || name.pos.line != t.pos.line
            || !matches!(after.kind, T::Eq | T::Colon)
        {
            return Ok(());
        }
        let spelled = format!("{}{}", t.text, if is_mut { " mut" } else { "" });
        let name_text = &name.text;
        let e = if self.block_depth == 0 {
            ParseError::new(
                t.pos,
                format!("Nomi has no `{spelled}`: a file-level value is `once {name_text} = ...`"),
            )
            .hint("a `once` is computed on its first read and kept")
            .fix(Fix::replace("Write `once`", t.pos, name.pos, "once "))
        } else {
            ParseError::new(
                t.pos,
                format!("Nomi has no `{spelled}`: a binding is `{name_text} = ...`"),
            )
            .hint(format!(
                "values are immutable; a later `{name_text} = ...` binds the name again"
            ))
            .fix(Fix::replace(
                format!("Remove `{spelled}`"),
                t.pos,
                name.pos,
                "",
            ))
        };
        Err(e.into())
    }

    /// Rejects an operand that starts as another language's.
    pub(super) fn confused_operand(&self) -> Parsed<()> {
        let (t, n1, n2) = (self.peek(), self.peek_at(1), self.peek_at(2));
        let e = match t.kind {
            T::Ident
                if matches!(&*t.text, "match" | "switch")
                    && n1.pos.line == t.pos.line
                    && matches!(
                        n1.kind,
                        T::Ident | T::TypeIdent | T::Int | T::StringLit | T::Hash
                    ) =>
            {
                ParseError::new(
                    t.pos,
                    format!("Nomi matches with `case`, not `{}`: write `case x` with arms such as `pattern -> value`", t.text),
                )
                .hint("each arm is `pattern -> value`, one per line")
                .fix(Fix::replace("Write `case`", t.pos, t.finish(), "case"))
            }
            T::Ident
                if t.is_word("vec")
                    && n1.kind == T::Illegal
                    && n1.text == "!"
                    && n2.kind == T::LBracket
                    && t.touches(n1)
                    && n1.pos.right(1).col == n2.pos.col =>
            {
                ParseError::new(t.pos, "Nomi has no macros: a list is `[1, 2]`, and a vector `[1, 2]` where one is expected, else `Vector[1, 2]`")
                    .fix(Fix::replace("Write a list literal", t.pos, n2.pos, ""))
            }
            T::LBrace if n1.kind == T::DotDot || n1.kind == T::Ident && n2.kind == T::Colon => {
                return Ok(())
            }
            T::LBrace if n1.kind == T::StringLit && n2.kind == T::Colon => {
                let edits = self.colons_at_depth_one().into_iter();
                ParseError::new(
                    t.pos,
                    "a map literal is `{\"k\" => v}`: `=>` joins each key to its value",
                )
                .fix(Fix {
                    title: "Write a map literal".into(),
                    edits: edits
                        .map(|pos| Edit {
                            start: pos,
                            end: pos.right(1),
                            text: " =>".into(),
                        })
                        .collect(),
                    ..Fix::default()
                })
            }
            T::LBrace if self.at_comma_list() => ParseError::new(t.pos, "a `{` opens a struct, whose fields are `name: value`, or a map, whose entries are `key => value`: a tuple is `(a, b)`, and a set is `[a, b]` where one is expected, else `Set[a, b]`")
                .hint("a list is `[a, b]`"),
            T::PercentSign => {
                let named = n1.kind == T::TypeIdent;
                let (before, open) = if named { (n1, n2) } else { (t, n1) };
                if open.kind != T::LBrace
                    || open.pos.col != before.finish().col
                    || !self.field_starts_at(2 + usize::from(named))
                {
                    return Ok(());
                }
                let name = &n1.text;
                if named {
                    ParseError::new(
                        t.pos,
                        format!("a struct literal is its name and its fields: write `{name}{{...}}`, with no `%`"),
                    )
                    .fix(Fix::replace(format!("Write `{name}{{`"), t.pos, t.pos.right(1), ""))
                } else {
                    ParseError::new(t.pos, "a brace literal is written without `%`: `{x: 1}` for a struct with field `x`, `{\"x\" => 1}` for a map")
                        .fix(Fix::replace("Write a struct literal `{`", t.pos, t.pos.right(1), ""))
                }
            }
            _ => return Ok(()),
        };
        Err(e.into())
    }

    /// Whether a struct literal's `name: value` starts `offset` tokens on.
    fn field_starts_at(&self, offset: usize) -> bool {
        let (name, colon, value) = (
            self.peek_at(offset),
            self.peek_at(offset + 1),
            self.peek_at(offset + 2),
        );
        if name.kind != T::Ident
            || colon.kind != T::Colon
            || colon.pos.line != name.pos.line
            || value.pos.line != name.pos.line
        {
            return false;
        }
        match value.kind {
            T::Int
            | T::Float
            | T::Decimal
            | T::Percent
            | T::StringLit
            | T::StringStart
            | T::LBracket
            | T::Minus
            | T::CodepointLit => true,
            T::Ident => self.peek_at(offset + 3).kind != T::Dot,
            _ => false,
        }
    }

    /// The place of each colon directly inside the brackets that open here,
    /// or none when they do not close.
    fn colons_at_depth_one(&self) -> Vec<Pos> {
        let mut out = Vec::new();
        let mut depth = 0;
        for t in &self.tokens[self.pos..] {
            match t.kind {
                T::LBrace | T::LParen | T::LBracket => depth += 1,
                T::RBrace | T::RParen | T::RBracket => {
                    depth -= 1;
                    if depth == 0 {
                        return out;
                    }
                }
                T::Colon if depth == 1 => out.push(t.pos),
                T::Eof => break,
                _ => {}
            }
        }
        Vec::new()
    }

    /// Whether the brackets that open here hold items with commas between
    /// them, and close on the same line.
    fn at_comma_list(&self) -> bool {
        let line = self.peek().pos.line;
        let (mut depth, mut comma) = (0, false);
        for t in &self.tokens[self.pos..] {
            if t.pos.line != line {
                return false;
            }
            match t.kind {
                T::Eof => return false,
                T::LBrace | T::LParen | T::LBracket => depth += 1,
                T::RBrace | T::RParen | T::RBracket => {
                    depth -= 1;
                    if depth == 0 {
                        return comma;
                    }
                }
                T::Comma if depth == 1 => comma = true,
                T::Arrow | T::FatArrow | T::Colon | T::Eq if depth == 1 => return false,
                _ => {}
            }
        }
        false
    }

    /// Rejects `Type<Args>.f(…)`, `Type<Args>[…]` and `Type<Args>{…}`, which
    /// read as two comparisons, where the next token is the `<` after `left`.
    pub(super) fn type_owner(&mut self, left: &Node) -> Parsed<()> {
        let Some((owner, start)) = owner_named(left) else {
            return Ok(());
        };
        let saved = self.pos;
        let found = self.type_owner_error(&owner, start);
        self.pos = saved;
        match found {
            Some(e) => Err(e.into()),
            None => Ok(()),
        }
    }

    fn type_owner_error(&mut self, owner: &str, start: Pos) -> Option<ParseError> {
        let open = self.next();
        let args_start = self.pos;
        loop {
            self.type_annotation().ok()?;
            self.skip_breaks_before(T::Gt);
            if !self.accept(T::Comma) {
                break;
            }
        }
        if !self.at(T::Gt) {
            return None;
        }
        let type_args = self.text_between(args_start, self.pos);
        self.pos += 1;
        let literal = match self.peek().kind {
            T::LBracket => Some("[...]"),
            T::LBrace => Some("{...}"),
            _ => None,
        };
        if let Some(literal) = literal {
            let ty = format!("{owner}<{type_args}>");
            // A list and a map have no name in front of their literal.
            let name = match owner {
                "List" | "Map" => "",
                _ => owner,
            };
            let e = ParseError::new(
                open.pos,
                format!("`{ty}{literal}` names a type with arguments before a literal, which Nomi reads as comparisons"),
            );
            return Some(e.hint(format!("write `{name}{literal}`, and annotate the result as `{ty}` if the arguments are not inferred")));
        }
        let (dot, name, paren) = (self.peek(), self.peek_at(1), self.peek_at(2));
        if (dot.kind, name.kind, paren.kind) != (T::Dot, T::Ident, T::LParen) {
            return None;
        }
        let method = &name.text;
        let call_args = match self.closing_paren(self.pos + 2) {
            Some(end) => self.text_between(self.pos + 3, end),
            None => "...".to_string(),
        };
        let ty = format!("{owner}<{type_args}>");
        let e = ParseError::new(
            open.pos,
            format!("`{ty}.{method}(...)` names a type with arguments as a call's owner, which Nomi reads as comparisons"),
        );
        if method != "from_json" {
            return Some(e.hint(format!("name the type without its arguments, `{owner}.{method}({call_args})`, and annotate the result as `{ty}` if they are not inferred")));
        }
        let e = e.hint(format!("name the target as a type argument, `FromJson.from_json<{ty}>({call_args})`, or annotate the result: `value: Result<{ty}, Json.ShapeError> = FromJson.from_json({call_args})`"));
        if type_args == "..." {
            return Some(e);
        }
        Some(e.fix(Fix::replace(
            format!("Write `FromJson.from_json<{ty}>`"),
            start,
            name.finish(),
            format!("FromJson.from_json<{ty}>"),
        )))
    }

    /// The index of the parenthesis that closes the one at `open`.
    fn closing_paren(&self, open: usize) -> Option<usize> {
        let mut depth = 0;
        for (i, t) in self.tokens.iter().enumerate().skip(open) {
            match t.kind {
                T::LParen => depth += 1,
                T::RParen => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(i);
                    }
                }
                T::Eof => return None,
                _ => {}
            }
        }
        None
    }

    /// The source text of the tokens from `from` up to `to`, or `...` when it
    /// is over several lines or holds more than names and numbers.
    fn text_between(&self, from: usize, to: usize) -> String {
        let mut out = String::new();
        let mut before: Option<&Token> = None;
        for t in &self.tokens[from..to] {
            let is_simple = matches!(
                t.kind,
                T::Ident
                    | T::TypeIdent
                    | T::Int
                    | T::Dot
                    | T::Comma
                    | T::Lt
                    | T::Gt
                    | T::LParen
                    | T::RParen
            );
            if !is_simple || before.is_some_and(|b| b.pos.line != t.pos.line) {
                return "...".to_string();
            }
            if before.is_some_and(|b| t.pos > b.finish()) {
                out.push(' ');
            }
            out.push_str(&t.text);
            before = Some(t);
        }
        out
    }
}

/// The type `left` names, and where it starts.
fn owner_named(left: &Node) -> Option<(String, Pos)> {
    match &left.kind {
        NodeKind::TypeIdent(n) => Some((n.name.to_string(), left.head.pos)),
        NodeKind::FieldAccess(n) => {
            let NodeKind::Ident(file) = &n.object.kind else {
                return None;
            };
            let name = &n.field.kind.name;
            name.starts_with(|c: char| c.is_ascii_uppercase())
                .then(|| (format!("{}.{name}", file.name), n.object.head.pos))
        }
        _ => None,
    }
}

/// Whether `t` is a `?` or a `!` written as an operator.
pub(super) fn is_mark(t: &Token) -> bool {
    t.kind == T::Illegal && matches!(&*t.text, "?" | "!")
}

/// The error for the `mark` after an operand, which `front` starts and
/// `before` ends, with `next` after it.
pub(super) fn misplaced_mark<X>(
    before: &Token,
    mark: &Token,
    next: &Token,
    front: Pos,
) -> Parsed<X> {
    let keyword = if mark.text == "!" { "must" } else { "try" };
    let e = ParseError::new(
        mark.pos,
        format!("a `{}` after an expression is not an operator: write `{keyword}` in front of it, as in `{keyword} parse(text)`", mark.text),
    );
    if !front.is_known() {
        return Err(e.into());
    }
    let goes_on = matches!(next.kind, T::Dot | T::LParen | T::LBracket) && mark.touches(next);
    let (open, close) = if goes_on {
        (format!("({keyword} "), ")")
    } else {
        (format!("{keyword} "), "")
    };
    Err(e
        .fix(Fix {
            title: format!("Write `{keyword}` in front"),
            edits: vec![
                Edit {
                    start: front,
                    end: front,
                    text: open,
                },
                Edit {
                    start: before.finish(),
                    end: mark.finish(),
                    text: close.into(),
                },
            ],
            ..Fix::default()
        })
        .into())
}
