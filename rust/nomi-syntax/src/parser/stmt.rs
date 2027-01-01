//! Statements: what stands on a line of its own, at the top of a file or in
//! a body.

use super::attached::attach_tests;
use super::comments::ListComments;
use super::expr::can_start_operand;
use super::*;
use crate::keyword::is_visibility_modifier;

/// A statement, and the doc comment among the tests above it.
pub(super) struct Stmt {
    pub(super) node: Node,
    pub(super) doc: String,
}

/// Whether `t` opens a `group` of tests.
pub(super) fn is_group_start(t: &Token, next: &Token) -> bool {
    t.is_word("group")
        && next.pos.line == t.pos.line
        && matches!(
            next.kind,
            T::StringLit | T::StringStart | T::Newline | T::Eof
        )
}

impl<'t> Parser<'t> {
    pub(super) fn at_group_start(&self) -> bool {
        is_group_start(self.peek(), self.peek_at(1))
    }

    /// Reads a statement and the tests above it.
    pub(super) fn statement(&mut self) -> Parsed<Stmt> {
        self.reject_decorator()?;
        let (tests, doc) = self.attached_tests()?;
        self.reject_decorator()?;
        let start = self.pos;
        let mut node = self.bare_statement()?;
        self.record_span(&mut node, start);
        attach_tests(&mut node, tests, "this declaration kind")?;
        Ok(Stmt { node, doc })
    }

    /// Rejects an `@name`, which other languages put above a declaration.
    pub(super) fn reject_decorator(&self) -> Parsed<()> {
        let (at, name) = (self.peek(), self.peek_at(1));
        if at.kind != T::At {
            return Ok(());
        }
        let is_word = !name.text.is_empty()
            && name
                .text
                .char_indices()
                .all(|(i, c)| c == '_' || c.is_alphabetic() || i > 0 && c.is_numeric());
        match &*name.text {
            "derive" => fail(name.pos, "`@derive` is not supported; declare a derived conformance with `derive Iface for Type`"),
            "impl" => fail(name.pos, "`@impl` is not supported; write implementation functions inside `impl Interface for Type` blocks"),
            word if name.pos.line == at.pos.line && is_word => fail(
                at.pos,
                format!("`@{word}` is not supported: Nomi has no decorators"),
            ),
            _ => fail(at.pos, "unexpected '@': Nomi has no decorators"),
        }
    }

    /// Reads the visibility a declaration starts with, but leaves its word.
    pub(super) fn visibility_modifier(&self) -> Option<Visibility> {
        let t = self.peek();
        is_visibility_modifier(t, self.peek_at(1)).then_some(if t.kind == T::Pub {
            Visibility::Public
        } else {
            Visibility::Private
        })
    }

    pub(super) fn at_host_decl(&self) -> bool {
        self.peek().is_word("host") && matches!(self.peek_at(1).kind, T::Fn | T::Type)
    }

    fn bare_statement(&mut self) -> Parsed<Node> {
        self.confused_stmt()?;
        let t = self.peek();
        if self.peek_at(1).kind == T::Eq {
            message::keyword_as_name(t, "a binding")?;
        }
        if let Some(visibility) = self.visibility_modifier() {
            return self.visible_decl(visibility);
        }
        let top_level = self.block_depth == 0;
        let internal = Visibility::Internal;
        match t.kind {
            T::Export => return self.export_func(),
            T::Extern => return self.extern_decl(),
            T::Fn if top_level && !self.starts_lambda() || !top_level && self.starts_func() => {
                return self.func_def(internal)
            }
            T::Impl => return self.impl_block(),
            T::Import => return self.import(None),
            T::Interface => return self.interface_def(internal),
            T::Once => return self.once_binding(internal),
            T::Opaque => return self.opaque_decl(internal, t, "'opaque'"),
            T::Struct | T::Enum | T::Type | T::Subtype => {
                return self.type_decl(internal, false);
            }
            T::TypeAlias => return self.type_alias(internal),
            T::Return => return self.return_stmt(),
            T::Break => return self.break_stmt(),
            T::Continue => return self.continue_stmt(),
            T::Defer => return self.defer(),
            T::With => return self.with(),
            T::Test => {
                if !top_level {
                    self.soft_error(ParseError::new(t.pos, "a `test` is declared at the top level of a file or in a `group`; it cannot be nested inside a body"));
                }
                return self.test_decl();
            }
            T::Assert | T::Refute => return self.assertion(),
            T::Ident => {
                if self.at_host_decl() {
                    return self.host_decl(internal);
                }
                if t.text == "implements" {
                    return fail(
                        t.pos,
                        "interface implementation uses `impl`, not `implements`",
                    );
                }
                if t.text == "derive" {
                    return self.derive_decl();
                }
                if top_level && self.starts_keyword_decl() {
                    return self.keyword_decl(internal);
                }
                if self.at_group_start() {
                    if top_level {
                        return self.test_decl();
                    }
                    if self.peek_at(1).kind != T::Newline {
                        self.soft_error(ParseError::new(t.pos, "a `group` is declared at the top level of a file; it cannot be nested inside a body"));
                        return self.test_decl();
                    }
                }
            }
            _ => {}
        }
        if let Some(node) = self.try_subtests()? {
            return Ok(node);
        }
        let start = self.pos;
        let destructured = match t.kind {
            T::LBrace => self.struct_binding()?,
            T::LParen => self.tuple_binding()?,
            _ => None,
        };
        if let Some(node) = destructured {
            return Ok(node);
        }
        self.pos = start;
        if matches!(t.kind, T::Ident | T::Underscore)
            && matches!(self.peek_at(1).kind, T::Eq | T::Colon)
        {
            let binding = self.name_binding(false)?;
            return self.with_binding_else(start, binding, false);
        }
        if self.can_start_pattern() {
            if let Some(node) = self.try_pattern_binding()? {
                return Ok(node);
            }
        }
        let outer = std::mem::replace(&mut self.stmt_expr, start + 1);
        let expr = self.expr(1);
        self.stmt_expr = outer;
        let expr = expr?;
        if matches!(expr.kind, NodeKind::Subtests(_)) {
            return Ok(expr);
        }
        let line = Pos::new(expr.head.pos.line, 0);
        let expr = Box::new(expr);
        Ok(self.node(ExprStmt { expr }, line))
    }

    /// Reads a declaration after its visibility.
    fn visible_decl(&mut self, visibility: Visibility) -> Parsed<Node> {
        let modifier = self.peek();
        let word = if visibility == Visibility::Public {
            "pub"
        } else {
            "private"
        };
        if self.block_depth > 0 {
            return fail(
                modifier.pos,
                format!("`{word}` applies to top-level declarations only"),
            );
        }
        self.pos += 1;
        if self.at_end() {
            return fail(modifier.pos, format!("expected 'fn', 'struct', 'enum', 'type', 'opaque', 'interface', 'typealias', 'once', or 'host' after '{word}'"));
        }
        if self.visibility_modifier().is_some() {
            return fail(
                modifier.pos,
                "a declaration has one visibility: write `pub` or `private`, not both",
            );
        }
        let t = self.peek();
        match t.kind {
            T::Fn => self.func_def(visibility),
            T::Struct | T::Enum | T::Type | T::Subtype => self.type_decl(visibility, false),
            T::Opaque => self.opaque_decl(visibility, modifier, &format!("'{word} opaque'")),
            T::Interface => self.interface_def(visibility),
            T::TypeAlias => self.type_alias(visibility),
            T::Once => self.once_binding(visibility),
            T::Import if visibility == Visibility::Private => fail(modifier.pos, "an import takes no `private`: it binds its names in this file only; write `import`"),
            T::Import => self.import(Some(modifier)),
            T::Export => fail(
                modifier.pos,
                format!("an exported function takes no `{word}`: write `export fn`"),
            ),
            T::Ident if t.text == "host" => self.host_decl(visibility),
            T::Ident if self.starts_keyword_decl() => self.keyword_decl(visibility),
            T::Ident if self.peek_at(1).kind == T::TypeIdent => fail(
                t.pos,
                format!("`{}` declares nothing: a type is declared with `struct`, `enum` or `type`", t.text),
            ),
            T::Extern => fail(
                modifier.pos,
                "runtime-provided declarations use `host`, not `extern`",
            ),
            _ => fail(
                modifier.pos,
                format!("'{word}' is not valid before {}", message::shown(t)),
            ),
        }
    }

    /// Reads an `opaque` declaration. An error is at `first` and calls what
    /// was written `shown`.
    fn opaque_decl(&mut self, visibility: Visibility, first: &Token, shown: &str) -> Parsed<Node> {
        self.pos += 1;
        match self.kind() {
            T::Struct | T::Enum | T::Type | T::Subtype => self.type_decl(visibility, true),
            _ => fail(
                first.pos,
                format!("{shown} must be followed by 'struct', 'enum', or 'type'"),
            ),
        }
    }

    fn type_decl(&mut self, visibility: Visibility, opaque: bool) -> Parsed<Node> {
        match self.kind() {
            T::Struct => self.struct_def(visibility, opaque),
            T::Enum => self.enum_def(visibility, opaque),
            _ => self.type_def(visibility, opaque),
        }
    }

    /// Reads `{a, b: c} = value`, or answers none.
    fn struct_binding(&mut self) -> Parsed<Option<Node>> {
        let start = self.pos;
        let pos = self.next().pos;
        let mut list = ListComments::default();
        self.list_gap(&mut list);
        let mut fields: Vec<StructPatternField> = Vec::new();
        let mut bare = Vec::new();
        loop {
            let name = self.peek();
            if name.kind != T::Ident {
                return Ok(None);
            }
            self.pos += 1;
            if !self.at(T::Colon) {
                if !self.bare_field_ends() {
                    return Ok(None);
                }
                bare.push(name);
            }
            let mut field = StructPatternField {
                name: (&*name.text).into(),
                name_pos: name.pos,
                binding: (&*name.text).into(),
                binding_pos: name.pos,
                pattern: None,
                comments: ItemComments::default(),
            };
            if self.at(T::Colon) && !self.pun_colon_ends_at(0, T::RBrace) {
                self.pos += 1;
                let Some((binding, parens)) = self.destructured_name() else {
                    return Ok(None);
                };
                if binding.kind != T::Ident {
                    return Ok(None);
                }
                field.comments.parens = parens;
                field.binding = (&*binding.text).into();
                field.binding_pos = binding.pos;
            }
            self.accept(T::Colon);
            list.item(fields.len(), &mut field);
            fields.push(field);
            self.list_after(&mut list);
            let end = self.pos;
            if matches!(self.kind(), T::Comma | T::Newline) {
                self.pos += 1;
                self.list_gap(&mut list);
            }
            if self.at(T::RBrace) {
                break;
            }
            if !self.comma_since(end) {
                return Ok(None);
            }
        }
        list.close(&mut fields);
        self.pos += 1;
        if !self.at(T::Eq) {
            return Ok(None);
        }
        for name in bare {
            self.soft_error(pattern::bare_pun(name, ""));
        }
        let pattern = StructPattern {
            type_name: None,
            fields,
            rest: false,
            rest_pos: Pos::default(),
            rest_comments: ItemComments::default(),
        };
        let mut pattern = self.node(pattern, pos);
        self.record_span(&mut pattern, start);
        self.binding_of(start, pattern).map(Some)
    }

    /// Reads `(a, b) = value`, or answers none.
    fn tuple_binding(&mut self) -> Parsed<Option<Node>> {
        let start = self.pos;
        let pos = self.next().pos;
        let mut patterns: Vec<Node> = Vec::new();
        let mut list = ListComments::default();
        self.list_after(&mut list);
        loop {
            let Some((name, parens)) = self.destructured_name() else {
                return Ok(None);
            };
            let mut part = if name.kind == T::Ident {
                let name_text = (&*name.text).into();
                let mut part = self.node(IdentPattern { name: name_text }, name.pos);
                list.item(patterns.len(), &mut part);
                part
            } else {
                list.bare_item();
                self.node(WildcardPattern {}, name.pos)
            };
            if !parens.is_empty() {
                part.head.comments_mut().item.parens = parens;
            }
            patterns.push(part);
            self.list_after(&mut list);
            if self.accept(T::RParen) {
                break;
            }
            if !self.accept(T::Comma) {
                return Ok(None);
            }
            self.list_after(&mut list);
        }
        list.close(&mut patterns);
        if patterns.len() < 2 || !self.at(T::Eq) {
            return Ok(None);
        }
        let pattern = TuplePattern {
            patterns,
            flat: false,
        };
        let pattern = self.node(pattern, pos);
        self.binding_of(start, pattern).map(Some)
    }

    /// Reads the `= value` of a binding of `pattern`, which starts at token
    /// `start`.
    fn binding_of(&mut self, start: usize, pattern: Node) -> Parsed<Node> {
        self.pos += 1;
        let value = Box::new(self.expr(1)?);
        let pos = pattern.head.pos;
        let binding = PatternBinding {
            pattern: Box::new(pattern),
            value,
            otherwise: None,
        };
        let binding = self.node(binding, pos);
        self.with_binding_else(start, binding, false)
    }

    /// Reads a name or `_`, in any number of parentheses, and the comments
    /// inside them.
    fn destructured_name(&mut self) -> Option<(&'t Token<'t>, Vec<Trivia>)> {
        let mut comments = Vec::new();
        let mut take = |p: &mut Self| {
            let (same, own) = p.boundary_comments();
            comments.extend(same.into_iter().chain(own));
        };
        let mut depth = 0;
        while self.accept(T::LParen) {
            depth += 1;
            take(self);
        }
        if !matches!(self.kind(), T::Ident | T::Underscore) {
            return None;
        }
        let name = self.next();
        for _ in 0..depth {
            take(self);
            if !self.accept(T::RParen) {
                return None;
            }
        }
        Some((name, comments))
    }

    /// Reads `name = value` or `name: Type = value`.
    pub(super) fn name_binding(&mut self, stop_at_pipe: bool) -> Parsed<Node> {
        let name = self.next();
        let mut type_annotation = None;
        if self.accept(T::Colon) {
            type_annotation = Some(Box::new(self.type_annotation()?));
        }
        if !self.at(T::Eq) {
            let got = self.peek();
            let after = if type_annotation.is_some() {
                " (after type annotation)"
            } else {
                ""
            };
            return fail(
                got.pos,
                format!(
                    "expected `=` after binding name{after}, got {}",
                    message::shown(got)
                ),
            );
        }
        self.pos += 1;
        let value = Box::new(self.expr_stop(1, stop_at_pipe)?);
        let binding = Binding {
            name: (&*name.text).into(),
            type_annotation,
            value,
        };
        Ok(self.node(binding, name.pos))
    }

    /// Reads the `else` after `binding`, whose tokens start at `start`, when
    /// there is one.
    pub(super) fn with_binding_else(
        &mut self,
        start: usize,
        binding: Node,
        next_line: bool,
    ) -> Parsed<Node> {
        if !self.at_binding_else(next_line) {
            return Ok(binding);
        }
        let after = self.pos;
        self.pos = start;
        let pattern = Box::new(self.single_pattern()?);
        if !self.at(T::Eq) {
            return fail(
                self.tokens[after].pos,
                "this pattern always matches; remove the else",
            );
        }
        self.pos = after;
        let otherwise = Some(Box::new(self.binding_else()?));
        let pos = binding.head.pos;
        let value = match binding.kind {
            NodeKind::Binding(b) => b.value,
            NodeKind::PatternBinding(b) => b.value,
            NodeKind::PatternDestructure(b) => b.value,
            _ => return Ok(binding),
        };
        let binding = PatternBinding {
            pattern,
            value,
            otherwise,
        };
        Ok(self.node(binding, pos))
    }

    pub(super) fn starts_func(&self) -> bool {
        self.peek_at(1).kind == T::Ident && matches!(self.peek_at(2).kind, T::LParen | T::Lt)
    }

    /// Whether the `fn` here starts a lambda.
    fn starts_lambda(&self) -> bool {
        let after = self.peek_at(2).kind;
        match self.peek_at(1).kind {
            T::Arrow
            | T::Hash
            | T::PercentSign
            | T::LBracket
            | T::LBrace
            | T::Underscore
            | T::Dot => true,
            T::LParen => after != T::Ident || self.peek_at(3).kind != T::Colon,
            T::Ident => matches!(after, T::Comma | T::Colon | T::Eq | T::Arrow | T::As),
            T::TypeIdent => after == T::LBracket,
            _ => false,
        }
    }

    /// [`Parser::statement_ends`] after a declaration in a declaration's body,
    /// which is read on, since an error would cost the whole outer one.
    pub(super) fn declaration_ends(&mut self) {
        if let Err(e) = self.statement_ends() {
            let e = e.at(self.peek().pos);
            self.soft_error(e);
        }
    }

    /// Rejects what follows a statement on its line, where only a comment or
    /// what closes its body can stand. Every body and the top of a file read
    /// their statements one at a time and ask this after each.
    pub(super) fn statement_ends(&self) -> Parsed<()> {
        let next = self.peek();
        if self.at_line_end() || !can_start_statement(next.kind) {
            return Ok(());
        }
        let touching = self.previous().filter(|t| t.finish() == next.pos);
        let is_tag = |t: &&Token| t.kind == T::Ident && literal::is_string_start(next.kind);
        if let Some(before) = touching.filter(is_tag) {
            let name = &before.text;
            let (first, rest) = name.split_at(1);
            return fail(
                before.pos,
                format!("a typed literal starts with a type name, and `{name}` is not one: a type name starts with a capital letter, as in `{}{rest}\"...\"`", first.to_uppercase()),
            );
        }
        fail(
            next.start(),
            format!(
                "unexpected {} after a statement: each statement stands on its own line",
                message::shown(next)
            ),
        )
    }
}

/// Whether a statement can start with a `kind`. Read as one, a token of any
/// other kind is an error that says what is wrong with it.
fn can_start_statement(kind: T) -> bool {
    can_start_operand(kind)
        && !matches!(
            kind,
            T::Illegal
                | T::DocComment
                | T::ColonColon
                | T::Arrow
                | T::FatArrow
                | T::Eq
                | T::Bar
                | T::Caret
                | T::At
                | T::Hash
                | T::PercentSign
                | T::When
                | T::Where
                | T::As
                | T::For
                | T::Tap
        )
}
