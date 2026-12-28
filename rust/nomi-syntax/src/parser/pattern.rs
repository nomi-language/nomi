//! Patterns.

use nomi_text::quote::quote;

use super::comments::{add_leading, unlist, ListComments};
use super::*;

/// Whether a pattern can start with a `kind`.
pub(super) fn starts_pattern(kind: T) -> bool {
    matches!(
        kind,
        T::Ident
            | T::Underscore
            | T::SelfKw
            | T::LBracket
            | T::LParen
            | T::Hash
            | T::PercentSign
            | T::TypeIdent
            | T::Dot
            | T::Int
            | T::Float
            | T::Decimal
            | T::Percent
            | T::CodepointLit
            | T::Minus
            | T::StringLit
            | T::TripleStringLit
            | T::RawStringLit
            | T::RawTripleStringLit
    )
}

/// The error for a field written as its name alone. `head` is how the type
/// in front of the braces is written, or "".
pub(super) fn bare_pun(field: &Token, head: &str) -> ParseError {
    let name = &field.text;
    let end = field.pos.right(name.len());
    ParseError::new(
        field.pos,
        format!("a field is written `{name}: value`, or `{name}:` for `{name}: {name}`"),
    )
    .hint(format!("write `{head}{{{name}:}}`"))
    .fix(Fix::replace(format!("Write `{name}:`"), end, end, ":"))
}

impl<'t> Parser<'t> {
    pub(super) fn can_start_pattern(&self) -> bool {
        let t = self.peek();
        starts_pattern(t.kind) || t.kind == T::LBrace || !t.problem().is_empty()
    }

    pub(super) fn single_pattern(&mut self) -> Parsed<Node> {
        self.nested(|p| {
            let start = p.pos;
            let first = p.pattern_atom()?;
            let either = p.pattern_or(first, start)?;
            let mut pattern = p.pattern_as(either, start)?;
            p.record_span(&mut pattern, start);
            Ok(pattern)
        })
    }

    /// Reads the `or`s after `first`, a pattern that starts at token
    /// `start`.
    pub(super) fn pattern_or(&mut self, mut first: Node, start: usize) -> Parsed<Node> {
        if !self.at(T::Or) {
            return Ok(first);
        }
        self.record_span(&mut first, start);
        let mut alternatives = Vec::new();
        let mut parens = Vec::new();
        // An `or` in parentheses is part of this one.
        let mut add = |node: Node, comments: Vec<Trivia>| {
            let from = alternatives.len();
            match node.kind {
                NodeKind::OrPattern(inner) => {
                    parens.extend(node.head.comments().item.parens.iter().cloned());
                    alternatives.extend(inner.alternatives);
                }
                kind => alternatives.push(Syntax {
                    head: node.head,
                    kind,
                }),
            }
            if let Some(added) = alternatives.get_mut(from) {
                add_leading(added, comments);
            }
        };
        add(first, Vec::new());
        while self.at(T::Or) {
            let or = self.next();
            let mut comments = Vec::new();
            while self.at(T::Comment) {
                comments.push(self.next_comment());
            }
            if !self.can_start_pattern() {
                return fail(or.pos, "expected a pattern after `or`; `A or B` matches a value either pattern matches");
            }
            let from = self.pos;
            let mut next = self.nested(|p| p.pattern_atom())?;
            self.record_span(&mut next, from);
            add(next, comments);
        }
        let mut either = self.node(OrPattern { alternatives }, self.tokens[start].pos);
        if !parens.is_empty() {
            either.head.comments_mut().item.parens = parens;
        }
        self.record_span(&mut either, start);
        Ok(either)
    }

    /// Reads the `as name`s after `pattern`, which starts at token `start`.
    pub(super) fn pattern_as(&mut self, mut pattern: Node, start: usize) -> Parsed<Node> {
        while self.at(T::As) {
            self.record_span(&mut pattern, start);
            let word = self.next();
            let name = self.peek();
            if name.kind != T::Ident {
                let got = match name.kind {
                    T::Eof => "end of input".to_string(),
                    T::Newline | T::BlankLine => "end of line".to_string(),
                    _ => quote(&name.text),
                };
                return fail(word.pos, format!("expected a binding name after `as` in a pattern, got {got}; `P as name` binds the whole matched value to name"));
            }
            self.pos += 1;
            let named = AsPattern {
                pattern: Box::new(pattern),
                name: (&*name.text).into(),
                name_pos: name.pos,
            };
            pattern = self.node(named, self.tokens[start].pos);
            if self.at(T::Or) {
                return fail(self.peek().pos, format!("an `as` names the whole `or` pattern, so it goes after the last alternative; to name one alternative, parenthesize it: `(P as {}) or ...`", name.text));
            }
        }
        Ok(pattern)
    }

    /// Reads a pattern without `or` and `as`.
    pub(super) fn pattern_atom(&mut self) -> Parsed<Node> {
        self.pattern_atom_in("pattern")
    }

    /// Reads the pattern an arm starts with, without `or` and `as`.
    pub(super) fn arm_pattern(&mut self) -> Parsed<Node> {
        let t = self.peek();
        if matches!(t.kind, T::Ident | T::Path | T::TypeIdent) {
            let mut i = 1;
            while self.peek_at(i).kind == T::Dot
                && matches!(self.peek_at(i + 1).kind, T::TypeIdent | T::Ident)
            {
                i += 2;
            }
            if self.peek_at(i).kind == T::Dot && (i > 1 || t.kind == T::TypeIdent) {
                return fail(t.pos, "expected variant name after '.'");
            }
        }
        self.pattern_atom_in("case pattern")
    }

    fn pattern_atom_in(&mut self, whereabouts: &str) -> Parsed<Node> {
        let t = self.peek();
        match t.kind {
            T::Underscore => {
                self.pos += 1;
                Ok(self.node(WildcardPattern {}, t.pos))
            }
            T::LParen => self.tuple_pattern(),
            T::Hash | T::PercentSign => self.sigil_error(true),
            T::Int | T::Float | T::Decimal | T::Percent | T::CodepointLit => {
                self.pos += 1;
                self.literal(t, "", t.pos)
            }
            T::Minus => {
                let number = self.peek_at(1);
                if !number.problem().is_empty() {
                    return Err(message::problem(number).into());
                }
                if !matches!(number.kind, T::Int | T::Float | T::Decimal | T::Percent) {
                    return fail(t.pos, "expected number after '-' in pattern");
                }
                self.pos += 2;
                self.literal(number, "-", t.pos)
            }
            T::StringLit | T::TripleStringLit | T::RawStringLit | T::RawTripleStringLit => {
                self.string_pattern()
            }
            T::Ident | T::Path => {
                let has_member = self.peek_at(1).kind == T::Dot
                    && matches!(self.peek_at(2).kind, T::TypeIdent | T::Ident);
                if has_member {
                    self.pos += 1;
                    let ty = self.dotted_type(t, true);
                    return self.headed_pattern(ty, t.pos);
                }
                if t.kind == T::Path {
                    return paths::path_alone(t);
                }
                self.pos += 1;
                let name = (&*t.text).into();
                Ok(self.node(IdentPattern { name }, t.pos))
            }
            T::LBrace if self.brace_opens_map(0) => self.map_pattern(None, t.pos),
            T::LBrace => self.struct_pattern(None, t.pos),
            T::Dot => {
                if self.at_struct_open(0) {
                    return Err(literal::dot_before_brace(t).into());
                }
                if self.peek_at(1).kind != T::TypeIdent {
                    return fail(t.pos, "expected variant name after '.'");
                }
                let ty = self.literal_name();
                self.headed_pattern(ty, t.pos)
            }
            T::TypeIdent => {
                self.pos += 1;
                let ty = self.dotted_type(t, true);
                self.headed_pattern(ty, t.pos)
            }
            T::LBracket => self.list_pattern(None, t.pos),
            T::SelfKw => {
                self.pos += 1;
                if !self.at(T::LParen) {
                    return fail(
                        t.pos,
                        "`self` in a pattern takes the wrapped value apart: write `self(x)`",
                    );
                }
                let ty = self.type_node(SelfType {}, t.pos);
                self.payload_pattern(ty, t.pos)
            }
            _ => {
                if !t.problem().is_empty() {
                    return Err(message::problem(t).into());
                }
                self.doubled_comma()?;
                message::keyword_as_name(t, "a binding")?;
                fail(
                    t.pos,
                    format!("unexpected {} in {whereabouts}", message::shown(t)),
                )
            }
        }
    }

    /// Reads a string, or `"prefix" + rest`.
    fn string_pattern(&mut self) -> Parsed<Node> {
        let start = self.pos;
        let t = self.next();
        let string = StringLit {
            end: Pos::default(),
            dollars: Vec::new(),
            source: "".into(),
            ..literal::string_of(t)
        };
        let mut string = self.node(string, t.pos);
        self.record_span(&mut string, start);
        let rest = self.peek_at(1);
        if !self.at(T::Plus) || rest.kind != T::Ident {
            return Ok(string);
        }
        self.pos += 2;
        let name = (&*rest.text).into();
        let rest = self.node(IdentPattern { name }, rest.pos);
        let both = Binary {
            left: Box::new(string),
            op: Op("+"),
            right: Box::new(rest),
        };
        Ok(self.node(both, t.pos))
    }

    /// Reads `(a, b)`, or a pattern in parentheses.
    fn tuple_pattern(&mut self) -> Parsed<Node> {
        let open = self.next();
        let mut patterns: Vec<Node> = Vec::new();
        let mut list = ListComments::default();
        loop {
            self.list_after(&mut list);
            let mut pattern = self.single_pattern()?;
            list.item(patterns.len(), &mut pattern);
            patterns.push(pattern);
            self.list_after(&mut list);
            if self.at_end() {
                return fail(open.pos, "expected ')' in tuple pattern");
            }
            if self.accept(T::RParen) {
                break;
            }
            if !self.accept(T::Comma) {
                return fail(
                    self.peek().pos,
                    "expected ',' or ')' in tuple pattern",
                );
            }
        }
        list.close(&mut patterns);
        if patterns.len() == 1 {
            let mut only = patterns.remove(0);
            unlist(&mut only);
            return Ok(only);
        }
        let tuple = TuplePattern {
            patterns,
            flat: false,
        };
        Ok(self.node(tuple, open.pos))
    }

    /// Reads what follows a type's or a variant's name in a pattern.
    fn headed_pattern(&mut self, ty: TypeExpr, pos: Pos) -> Parsed<Node> {
        let open = self.peek();
        match open.kind {
            T::LBrace if open.pos.line == self.previous_line() => {
                if self.brace_opens_map(0) && self.peek_at(1).kind != T::RBrace {
                    self.map_pattern(Some(ty), pos)
                } else {
                    self.struct_pattern(Some(ty), pos)
                }
            }
            T::LParen => self.payload_pattern(ty, pos),
            T::LBracket => self.list_pattern(Some(ty), pos),
            _ => Ok(self.enum_pattern(ty, None, pos)),
        }
    }

    fn enum_pattern(&mut self, variant: TypeExpr, payload: Option<Node>, pos: Pos) -> Node {
        let pattern = EnumPattern {
            variant: Box::new(variant),
            binding: "".into(),
            binding_col: 0,
            payload: payload.map(Box::new),
        };
        self.node(pattern, pos)
    }

    /// Reads the payload in parentheses after `variant`.
    fn payload_pattern(&mut self, variant: TypeExpr, pos: Pos) -> Parsed<Node> {
        let open = self.next();
        let first = self.peek();
        if self.peek_at(1).kind == T::RParen {
            if first.kind == T::Ident {
                self.pos += 2;
                let pattern = EnumPattern {
                    variant: Box::new(variant),
                    binding: (&*first.text).into(),
                    binding_col: first.pos.col,
                    payload: None,
                };
                return Ok(self.node(pattern, pos));
            }
            if first.kind == T::Underscore {
                self.pos += 2;
                let any = self.node(WildcardPattern {}, first.pos);
                return Ok(self.enum_pattern(variant, Some(any), pos));
            }
        }
        let mut patterns: Vec<Node> = Vec::new();
        let mut list = ListComments::default();
        loop {
            self.list_after(&mut list);
            let mut pattern = self.single_pattern()?;
            list.item(patterns.len(), &mut pattern);
            patterns.push(pattern);
            self.list_after(&mut list);
            if !self.accept(T::Comma) {
                break;
            }
        }
        list.close(&mut patterns);
        if !self.accept(T::RParen) {
            return fail(open.pos, "expected ')' in enum pattern");
        }
        let payload = if patterns.len() == 1 {
            patterns.remove(0)
        } else {
            let tuple = TuplePattern {
                patterns,
                flat: true,
            };
            self.node(tuple, open.pos)
        };
        Ok(self.enum_pattern(variant, Some(payload), pos))
    }

    fn map_pattern(&mut self, type_name: Option<TypeExpr>, pos: Pos) -> Parsed<Node> {
        self.pos += 1;
        let mut list = ListComments::default();
        self.list_after(&mut list);
        while matches!(self.kind(), T::Newline | T::Semicolon) {
            self.pos += 1;
        }
        let mut keys: Vec<Node> = Vec::new();
        let mut values = Vec::new();
        while !self.at_end() && !self.at(T::RBrace) {
            let mut key = self.expr(1)?;
            list.item(keys.len(), &mut key);
            keys.push(key);
            if !self.accept(T::FatArrow) {
                return fail(self.peek().pos, "expected '=>' in map pattern");
            }
            values.push(self.single_pattern()?);
            let end = self.pos;
            self.list_separators(&mut list)?;
            if !self.comma_since(end) && !self.at_end() && !self.at(T::RBrace) {
                return fail(
                    self.peek().pos,
                    "expected `,` or `}` after the map entry",
                );
            }
        }
        if !self.accept(T::RBrace) {
            return self.error_on_line(pos.line, "expected '}' in map pattern");
        }
        let end_trivia = list.end(&mut keys);
        let entries = keys.into_iter().zip(values);
        let pattern = MapPattern {
            type_name: type_name.map(Box::new),
            entries: entries
                .map(|(key, pattern)| MapPatternEntry {
                    key: Box::new(key),
                    pattern: Box::new(pattern),
                })
                .collect(),
            end_trivia,
        };
        Ok(self.node(pattern, pos))
    }

    fn struct_pattern(&mut self, type_name: Option<TypeExpr>, pos: Pos) -> Parsed<Node> {
        let open = self.next();
        let head = type_name.as_ref().map(types::spelling).unwrap_or_default();
        // The comments around each field and the `..`.
        let mut comments: Vec<ItemComments> = Vec::new();
        let mut list = ListComments::default();
        self.list_after(&mut list);
        while matches!(self.kind(), T::Newline | T::Semicolon) {
            self.pos += 1;
        }
        let mut fields: Vec<StructPatternField> = Vec::new();
        let mut rest: Option<(usize, Pos)> = None;
        let (mut separated, mut after_rest, mut is_misplaced) = (true, false, false);
        while !self.at_end() && !self.at(T::RBrace) {
            let t = self.peek();
            if !separated && matches!(t.kind, T::Ident | T::DotDot) {
                return match fields.last() {
                    Some(field) if !after_rest => fail(
                        t.pos,
                        format!("expected `,` or `}}` after the field `{}`", field.name),
                    ),
                    _ => fail(t.pos, "expected `,` or `}` after `..`"),
                };
            }
            after_rest = t.kind == T::DotDot;
            let index = if after_rest {
                self.pos += 1;
                let index = match rest {
                    None => comments.len(),
                    Some((index, _)) => {
                        self.soft_error(
                            ParseError::new(t.pos, "a struct pattern takes one `..`").fix(
                                Fix::replace(
                                    "Drop the second `..`",
                                    t.pos,
                                    t.pos.right(2),
                                    "",
                                ),
                            ),
                        );
                        index
                    }
                };
                rest.get_or_insert((index, t.pos));
                let name = self.peek();
                if matches!(name.kind, T::Ident | T::Underscore) {
                    let text = &name.text;
                    self.soft_error(
                        ParseError::new(
                            name.pos,
                            "the `..` of a struct pattern binds nothing; write `..` alone",
                        )
                        .fix(Fix::replace(
                            format!("Drop `{text}`"),
                            name.pos,
                            name.pos.right(text.len()),
                            "",
                        )),
                    );
                    self.pos += 1;
                }
                index
            } else {
                if let Some((_, at)) = rest {
                    if !std::mem::replace(&mut is_misplaced, true) {
                        self.soft_error(ParseError::new(
                            at,
                            "`..` goes last in a struct pattern",
                        ));
                    }
                }
                fields.push(self.field_pattern(&head)?);
                comments.len()
            };
            if index == comments.len() {
                comments.push(ItemComments::default());
            }
            list.item(index, &mut comments[index]);
            let end = self.pos;
            self.list_separators(&mut list)?;
            separated = self.comma_since(end);
        }
        if !self.at(T::RBrace) {
            return self.error_on_line(open.pos.line, "expected '}' in struct pattern");
        }
        if type_name.is_none() && fields.is_empty() && rest.is_none() {
            return fail(pos, literal::EMPTY_ANON_STRUCT);
        }
        list.close(&mut comments);
        self.pos += 1;
        let rest_comments = rest.map(|(index, _)| comments.remove(index));
        for (field, comments) in fields.iter_mut().zip(comments) {
            field.comments = comments;
        }
        let pattern = StructPattern {
            type_name: type_name.map(Box::new),
            fields,
            rest: rest.is_some(),
            rest_pos: rest.map(|(_, at)| at).unwrap_or_default(),
            rest_comments: rest_comments.unwrap_or_default(),
        };
        Ok(self.node(pattern, pos))
    }

    /// Reads `name:`, `name: binding` or `name: pattern`.
    fn field_pattern(&mut self, head: &str) -> Parsed<StructPatternField> {
        let name = self.peek();
        if name.kind != T::Ident {
            self.doubled_comma()?;
            message::keyword_as_name(name, "a field")?;
            return fail(name.pos, "expected field name in struct pattern");
        }
        self.pos += 1;
        let mut field = StructPatternField {
            name: (&*name.text).into(),
            name_pos: name.pos,
            binding: (&*name.text).into(),
            binding_pos: name.pos,
            pattern: None,
            comments: ItemComments::default(),
        };
        if self.field_colon(name, head)? || self.pun_colon_ends(T::RBrace) {
            return Ok(field);
        }
        let value = self.peek();
        if value.kind == T::Ident && !matches!(self.peek_at(1).kind, T::Or | T::Dot) {
            self.pos += 1;
            field.binding = (&*value.text).into();
            field.binding_pos = value.pos;
        } else {
            field.pattern = Some(Box::new(self.single_pattern()?));
            field.binding = "".into();
            field.binding_pos = Pos::default();
        }
        Ok(field)
    }

    fn list_pattern(&mut self, type_name: Option<TypeExpr>, pos: Pos) -> Parsed<Node> {
        let open = self.next();
        let mut list = ListComments::default();
        self.list_after(&mut list);
        let mut all: Vec<Node> = Vec::new();
        // The index and the position of the `..`.
        let mut rest: Option<(usize, Pos)> = None;
        let mut bare_rest = false;
        let end_trivia = loop {
            self.skip_list_breaks();
            self.list_after(&mut list);
            self.skip_list_breaks();
            if self.accept(T::RBracket) {
                break list.end(&mut all);
            }
            let dots = self.peek();
            let is_rest = dots.kind == T::DotDot;
            let mut item = if is_rest {
                if rest.is_some() {
                    return fail(dots.pos, "a list pattern takes one `..`");
                }
                self.pos += 1;
                self.skip_newlines();
                rest = Some((all.len(), dots.pos));
                bare_rest = matches!(self.kind(), T::RBracket | T::Comma);
                if self.at(T::Underscore) {
                    return fail(
                        self.peek().pos,
                        "write `..` to ignore the rest of a list pattern, not `.._`",
                    );
                }
                if bare_rest {
                    self.node(WildcardPattern {}, dots.pos)
                } else {
                    self.single_pattern()?
                }
            } else {
                self.single_pattern()?
            };
            let is_name = matches!(
                item.kind,
                NodeKind::IdentPattern(_) | NodeKind::WildcardPattern(_)
            );
            list.item(all.len(), &mut item);
            all.push(item);
            self.list_after(&mut list);
            self.skip_list_breaks();
            if self.accept(T::RBracket) {
                if is_rest {
                    list.close(&mut all);
                    break Vec::new();
                }
                break list.end(&mut all);
            }
            if self.at_end() || is_rest && !self.at(T::Comma) {
                return fail(open.pos, "expected ']' in list pattern");
            }
            if is_rest && !is_name {
                return fail(dots.pos, "a list pattern's `..` takes a name or nothing when elements follow it");
            }
            if !self.accept(T::Comma) {
                return fail(self.peek().pos, "expected ',' or ']' in list pattern");
            }
        };
        let mut heads = all;
        let (mut tail_spread, mut tails) = (None, Vec::new());
        if let Some((index, _)) = rest {
            tails = heads.split_off(index);
            tail_spread = Some(Box::new(tails.remove(0)));
        }
        let pattern = ListPattern {
            type_name: type_name.map(Box::new),
            heads,
            tail_spread,
            tails,
            bare_rest,
            spread_pos: rest.map(|(_, at)| at).unwrap_or_default(),
            end_trivia,
        };
        Ok(self.node(pattern, pos))
    }
}
