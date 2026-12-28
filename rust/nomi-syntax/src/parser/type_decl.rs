//! Type declarations and the bodies they share.

use super::attached::{merge_docs, no_tests_on};
use super::types::spelling;
use super::*;
use crate::keyword::is_visibility_modifier;

/// What the errors about a body say of its declaration.
struct BodyKind {
    /// Such as `a struct`.
    article: &'static str,
    /// Such as `the struct`.
    what: String,
    /// The declaration with an empty body, or "" when one is not allowed.
    one_line: String,
    /// Where the `when` rule goes, for a type that takes one.
    rule_at: Option<&'static str>,
}

/// A type's `when` rule.
struct Rule {
    rule: Box<Node>,
    pos: Pos,
    leading: Vec<Trivia>,
    trailing: Vec<Trivia>,
}

#[derive(Default)]
struct TypeBody {
    items: Vec<Node>,
    rule: Option<Rule>,
    end_trivia: Vec<Trivia>,
}

/// What stands above a member of a body.
pub(super) struct Above {
    pub(super) doc: String,
    pub(super) tests: Vec<Syntax<AttachedTest>>,
    pub(super) leading: Vec<Trivia>,
}

/// A type declaration's name and what follows it.
struct Header {
    name: String,
    name_pos: Pos,
    type_params: Vec<TypeParam>,
    where_clauses: Vec<WhereConstraint>,
}

/// The token an error at `pos` alone points at.
fn at(pos: Pos) -> Token<'static> {
    Token::new(T::Illegal, "", pos)
}

fn where_text(clauses: &[WhereConstraint]) -> String {
    let mut out = String::new();
    for (i, clause) in clauses.iter().enumerate() {
        out.push_str(if i == 0 { " where " } else { ", " });
        let bounds: Vec<String> = clause.bounds.iter().map(spelling).collect();
        out.push_str(&format!("{}: {}", clause.name, bounds.join(" and ")));
    }
    out
}

fn default_on_variant<X>(eq: Pos, variant: &EnumVariant) -> Parsed<X> {
    let name = &variant.name;
    let message = match variant.kind {
        VariantKind::Positional => {
            let payload = variant.data_type_expr.as_deref().map(spelling);
            let payload = payload.unwrap_or_else(|| "T".into());
            format!("a positional variant payload can't have a default; name the field to give it one: `{name} {{<name>: {payload} = <value>}}`")
        }
        VariantKind::Bare => {
            format!("enum variant `{name}` carries no value, so it can't be assigned one")
        }
        _ => "enum variants can't have defaults; give a struct-shaped variant's fields defaults instead".into(),
    };
    fail(eq, message)
}

impl<'t> Parser<'t> {
    /// Whether the next token is on the line of the one before it.
    fn goes_on_line(&self) -> bool {
        !self.at_end() && self.peek().pos.line == self.previous_line()
    }

    /// Whether what was read on this line ends here.
    pub(super) fn member_ends(&self) -> bool {
        !self.goes_on_line() || matches!(self.kind(), T::End | T::Newline | T::Semicolon)
    }

    /// Reads a type's name after `keyword`.
    pub(super) fn type_decl_name(&mut self, keyword: &str) -> Parsed<(String, Pos)> {
        let is_name = |t: &Token| matches!(t.kind, T::TypeIdent | T::Ident);
        let first = self.peek();
        if !is_name(first) {
            let line = if self.at_end() { 0 } else { first.pos.line };
            return self.error_on_line(line, format!("expected type name after '{keyword}'"));
        }
        self.pos += 1;
        let mut name = first.text.to_string();
        while self.at(T::Dot) && !self.at_struct_open(0) {
            self.pos += 1;
            let t = self.peek();
            if !is_name(t) {
                return fail(first.pos, "expected type name after '.'");
            }
            self.pos += 1;
            name.push('.');
            name.push_str(&t.text);
        }
        Ok((name, first.pos))
    }

    fn type_header(&mut self, keyword: &str) -> Parsed<Header> {
        self.pos += 1;
        let (name, name_pos) = self.type_decl_name(keyword)?;
        Ok(Header {
            name,
            name_pos,
            type_params: self.type_params()?,
            where_clauses: self.where_after_header()?,
        })
    }

    pub(super) fn struct_def(&mut self, visibility: Visibility, opaque: bool) -> Parsed<Node> {
        let line = self.peek().pos.line;
        let header = self.type_header("struct")?;
        let name = header.name;
        let pos = Pos::new(line, header.name_pos.col);
        let kind = BodyKind {
            article: "a struct",
            what: "the struct".into(),
            one_line: String::new(),
            rule_at: Some("after its fields"),
        };
        let mut fields: Vec<Syntax<StructField>> = Vec::new();
        let body = self.type_body(&at(pos), &kind, &mut |p, body, above| {
            fields.push(p.struct_field(&name, body, above)?);
            if p.member_ends() || p.at(T::Comma) {
                return Ok(());
            }
            fail(
                p.peek().pos,
                "struct fields are newline- or semicolon-separated",
            )
        })?;
        let (rule, rule_pos, rule_leading, rule_trailing) = rule_parts(body.rule);
        let def = StructDef {
            attached_tests: Vec::new(),
            name: name.into(),
            visibility,
            opaque,
            type_params: header.type_params,
            where_clauses: header.where_clauses,
            fields,
            end_trivia: body.end_trivia,
            rule,
            rule_pos,
            rule_leading,
            rule_trailing,
            items: body.items,
            doc: "".into(),
        };
        Ok(self.node(def, pos))
    }

    fn struct_field(
        &mut self,
        name: &str,
        body: &TypeBody,
        above: Above,
    ) -> Parsed<Syntax<StructField>> {
        let start = self.pos;
        let t = self.peek();
        let before_colon = self.peek_at(1).kind == T::Colon;
        if !body.items.is_empty() && (t.kind == T::Ident || before_colon) {
            return fail(t.pos, "a struct's fields come before its functions");
        }
        if let Some(rule) = &body.rule {
            return fail(rule.pos, "a struct's `when` rule comes after every field");
        }
        if t.kind == T::TypeIdent {
            return fail(
                t.pos,
                "variants are not allowed in a struct body — variants belong in an enum body",
            );
        }
        if t.kind != T::Ident {
            if t.kind == T::When || before_colon {
                message::keyword_as_name(t, "a field")?;
            }
            return fail(
                t.pos,
                format!(
                    "expected field name in struct `{name}` body, got {}",
                    message::shown(t)
                ),
            );
        }
        if let Some(test) = above.tests.first() {
            return no_tests_on(test, "a struct field");
        }
        self.pos += 1;
        let (ty, default) = self.field_decl_rest(t)?;
        let span = self.span_since(start);
        let line = self.previous_line();
        let trailing = self.comment_on_line(line).into_iter().collect();
        let mut field = self.field_decl(t, ty, default, above.leading, trailing);
        field.head.span = span;
        field.kind.doc = above.doc.into();
        Ok(field)
    }

    /// Reads a declared field's `: Type` and its `= default`.
    pub(super) fn field_decl_rest(
        &mut self,
        name: &Token,
    ) -> Parsed<(Option<TypeExpr>, Option<Node>)> {
        let ty = if self.accept(T::Colon) {
            Some(self.type_annotation()?)
        } else if self.at(T::Eq) {
            None
        } else {
            return fail(
                self.peek().pos,
                format!("expected ':' after field name '{}'", name.text),
            );
        };
        let default = if self.accept(T::Eq) {
            Some(self.expr(1)?)
        } else {
            None
        };
        Ok((ty, default))
    }

    pub(super) fn enum_def(&mut self, visibility: Visibility, opaque: bool) -> Parsed<Node> {
        let line = self.peek().pos.line;
        let header = self.type_header("enum")?;
        let name = header.name;
        let pos = Pos::new(line, header.name_pos.col);
        let no_variant = || format!("enum `{name}` must have at least one variant");
        if self.at_empty_body() {
            return self.error_on_line(line, no_variant());
        }
        let kind = BodyKind {
            article: "an enum",
            what: "the enum".into(),
            one_line: String::new(),
            rule_at: None,
        };
        let mut variants: Vec<Syntax<EnumVariant>> = Vec::new();
        let body = self.type_body(&at(pos), &kind, &mut |p, body, above| {
            let t = p.peek();
            if t.kind != T::TypeIdent && !t.is_word("embeds") {
                if t.kind == T::Ident && p.peek_at(1).kind == T::Colon {
                    return fail(
                        t.pos,
                        "fields are not allowed in an enum body — fields belong in a struct body",
                    );
                }
                let got = message::shown(t);
                return fail(
                    t.pos,
                    format!("expected variant name or 'embeds' in enum `{name}` body, got {got}"),
                );
            }
            if !body.items.is_empty() {
                return fail(t.pos, "an enum's variants come before its functions");
            }
            if let Some(test) = above.tests.first() {
                return no_tests_on(test, "an enum variant");
            }
            let start = p.pos;
            let mut variant = p.enum_variant()?;
            p.record_span(&mut variant, start);
            variant.kind.leading_comments = above.leading;
            variant.kind.doc = above.doc.into();
            let line = p.previous_line();
            variant.kind.trailing = p.comment_on_line(line).into_iter().collect();
            let next = p.peek();
            if !p.at_end() && next.pos.line == variant.head.pos.line {
                match next.kind {
                    T::Eq => return default_on_variant(next.pos, &variant.kind),
                    T::End | T::Newline | T::Semicolon | T::Comma => {}
                    _ => {
                        return fail(
                            next.pos,
                            "enum variants are newline- or semicolon-separated",
                        )
                    }
                }
            }
            variants.push(variant);
            Ok(())
        })?;
        if variants.is_empty() {
            return self.error_on_line(line, no_variant());
        }
        let def = EnumDef {
            attached_tests: Vec::new(),
            name: name.into(),
            visibility,
            opaque,
            type_params: header.type_params,
            where_clauses: header.where_clauses,
            variants,
            items: body.items,
            end_trivia: body.end_trivia,
            doc: "".into(),
        };
        Ok(self.node(def, pos))
    }

    /// Reads a variant, or `embeds Enum`.
    fn enum_variant(&mut self) -> Parsed<Syntax<EnumVariant>> {
        let first = self.next();
        let mut name = first;
        if first.kind != T::TypeIdent {
            name = self.peek();
            if name.kind != T::TypeIdent {
                return fail(name.pos, "expected type name after 'embeds'");
            }
            self.pos += 1;
        }
        let mut variant = EnumVariant {
            name: (&*name.text).into(),
            kind: VariantKind::Bare,
            data_type_expr: None,
            fields: Vec::new(),
            embedded_type_expr: None,
            end_trivia: Vec::new(),
            leading_comments: Vec::new(),
            trailing: Vec::new(),
            doc: "".into(),
        };
        if first.kind != T::TypeIdent {
            let name = (&*name.text).into();
            let ty = self.type_node(SimpleType { name }, self.tokens[self.pos - 1].pos);
            variant.kind = VariantKind::Embedded;
            variant.embedded_type_expr = Some(Box::new(ty));
        } else {
            match self.kind() {
                T::Eof | T::RBrace | T::Newline | T::Semicolon | T::Comma | T::Comment | T::Eq => {}
                T::LBrace => {
                    variant.kind = VariantKind::Struct;
                    self.pos += 1;
                    self.variant_fields(&mut variant)?;
                }
                _ => {
                    variant.kind = VariantKind::Positional;
                    variant.data_type_expr = Some(Box::new(self.type_annotation()?));
                }
            }
        }
        Ok(self.one(variant, name.pos))
    }

    fn variant_fields(&mut self, variant: &mut EnumVariant) -> Parsed<()> {
        self.skip_separators();
        while !self.at_end() && !self.at(T::RBrace) {
            let mut leading = Vec::new();
            if matches!(self.kind(), T::Comment | T::BlankLine) {
                leading = self.leading_trivia();
                if self.at(T::RBrace) {
                    variant.end_trivia = leading;
                    break;
                }
            }
            let name = self.peek();
            if name.kind != T::Ident {
                message::keyword_as_name(name, "a field")?;
                return fail(name.pos, "expected field name in struct variant");
            }
            self.pos += 1;
            let (ty, default) = self.field_decl_rest(name)?;
            let mut field = self.field_decl(name, ty, default, leading, Vec::new());
            field.kind.trailing = self.field_decl_end().0;
            variant.fields.push(field);
        }
        if !self.accept(T::RBrace) {
            return fail(self.peek().pos, "expected '}' to close struct variant");
        }
        Ok(())
    }

    /// Reads a `type` or a `subtype`.
    pub(super) fn type_def(&mut self, visibility: Visibility, opaque: bool) -> Parsed<Node> {
        let word = self.next();
        let subtype = word.kind == T::Subtype;
        let (keyword, article) = if subtype {
            ("subtype", "a subtype")
        } else {
            ("type", "a type")
        };
        let (name, name_pos) = self.type_decl_name(keyword)?;
        let type_params = self.type_params()?;
        let next = self.peek();
        if self.goes_on_line() {
            if next.kind == T::Eq {
                return fail(next.pos, "a type has no `=`: write `type X T end`");
            }
            if next.kind == T::LBrace {
                return fail(next.pos, format!("a type over an anonymous struct is a struct: write `struct {name}` with one field per line and `end`"));
            }
        }
        let mut inner = None;
        if self.goes_on_line() && matches!(next.kind, T::TypeIdent | T::Ident | T::LParen | T::Hash)
        {
            inner = Some(self.type_annotation()?);
        }
        let next = self.peek();
        if next.kind == T::LBrace && self.goes_on_line() {
            return fail(next.pos, format!("a `{keyword}` declaration has no braces: its `when` rule and its functions go on the lines below its header, then `end`"));
        }
        let mut header = format!("{keyword} {name}");
        if !type_params.is_empty() {
            let names: Vec<&str> = type_params.iter().map(|p| &*p.name).collect();
            header.push_str(&format!("<{}>", names.join(", ")));
        }
        let mut where_clauses = Vec::new();
        if let Some(inner) = &inner {
            header.push(' ');
            header.push_str(&spelling(inner));
            if next.kind == T::Where && self.goes_on_line() {
                if type_params.is_empty() {
                    return fail(
                        next.pos,
                        format!(
                            "`where` bounds a type parameter, and `{keyword} {name}` declares none"
                        ),
                    );
                }
                where_clauses = self.where_clause()?;
                header.push_str(&where_text(&where_clauses));
            }
        } else if subtype {
            return fail(
                name_pos,
                format!("`subtype {name}` names the type it narrows: `subtype {name} Int end`"),
            );
        } else if let Some(first) = type_params.first() {
            return fail(first.pos, format!("zero-sized `type {name}` takes no type parameters: it has no value for them to describe"));
        }
        if self.at(T::When) && self.goes_on_line() {
            return fail(self.peek().pos, format!("a `when` rule is the first line of its type's body: write `{header}` on its own line, the rule on the line below it and `end` after the body"));
        }
        let kind = BodyKind {
            article,
            what: format!("{keyword} `{name}`"),
            one_line: header + " end",
            rule_at: Some("on the line below its header"),
        };
        let body = self.type_body(word, &kind, &mut |p, _, _| p.no_members(&kind))?;
        if let (Some(rule), None) = (&body.rule, &inner) {
            return fail(rule.pos, format!("zero-sized `type {name}` has no value for a `when` rule to check: a validated type names the type it wraps, `type {name} String`"));
        }
        let mut more_parents = Vec::new();
        if subtype {
            inner = inner.map(|ty| match ty.kind {
                TypeKind::ConjunctionType(mut both) if both.members.len() > 1 => {
                    more_parents = both.members.split_off(1);
                    both.members.remove(0)
                }
                _ => ty,
            });
        }
        let (rule, rule_pos, rule_leading, rule_trailing) = rule_parts(body.rule);
        let def = TypeDef {
            attached_tests: Vec::new(),
            name: name.into(),
            visibility,
            opaque,
            type_params,
            inner_type_expr: inner.map(Box::new),
            subtype,
            more_parents,
            where_clauses,
            rule,
            rule_pos,
            rule_leading,
            rule_trailing,
            items: body.items,
            end_trivia: body.end_trivia,
            doc: "".into(),
        };
        Ok(self.node(def, Pos::new(word.pos.line, name_pos.col)))
    }

    /// Reads a `host type`, whose `host` was `host`.
    pub(super) fn host_type(&mut self, host: &Token, visibility: Visibility) -> Parsed<Node> {
        let header = self.type_header("host type")?;
        let name = header.name;
        if self.at(T::LBrace) && self.goes_on_line() {
            return fail(self.peek().pos, "a `host type` declaration has no braces: its functions go on the lines below its header, then `end`");
        }
        let kind = BodyKind {
            article: "a host type",
            what: format!("host type `{name}`"),
            one_line: format!("host type {name} end"),
            rule_at: None,
        };
        let body = self.type_body(host, &kind, &mut |p, _, _| p.no_members(&kind))?;
        let def = ExternType {
            name: name.into(),
            visibility,
            type_params: header.type_params,
            where_clauses: header.where_clauses,
            attached_tests: Vec::new(),
            items: body.items,
            end_trivia: body.end_trivia,
            doc: "".into(),
        };
        Ok(self.node(def, header.name_pos))
    }

    pub(super) fn type_alias(&mut self, visibility: Visibility) -> Parsed<Node> {
        let word = self.next();
        let (name, name_pos) = self.type_decl_name("typealias")?;
        let type_params = self.type_params()?;
        if self.at(T::Eq) {
            return fail(
                self.peek().pos,
                "a typealias has no `=`: write `typealias X T`",
            );
        }
        let mut bounds = vec![self.single_type()?];
        while self.accept(T::And) {
            bounds.push(self.single_type()?);
        }
        let texts: Vec<String> = bounds.iter().map(spelling).collect();
        let target = texts.join(" and ");
        let mut where_clauses = Vec::new();
        if self.at(T::Where) && self.goes_on_line() {
            if type_params.is_empty() {
                return fail(
                    self.peek().pos,
                    format!(
                        "`where` bounds a type parameter, and `typealias {name}` declares none"
                    ),
                );
            }
            where_clauses = self.where_clause()?;
        }
        if self.at(T::When) && self.goes_on_line() {
            return fail(self.peek().pos, format!("a typealias has no rule, since it is its target under another name: for the values of {target} that satisfy a rule, declare `subtype {name} {target}` with a `when` rule as the first line of its body"));
        }
        let target = if bounds.len() == 1 {
            bounds.pop()
        } else {
            None
        };
        let alias = TypeAlias {
            attached_tests: Vec::new(),
            name: name.into(),
            visibility,
            target_type_expr: target.map(Box::new),
            bounds,
            type_params,
            where_clauses,
            doc: "".into(),
        };
        Ok(self.node(alias, Pos::new(word.pos.line, name_pos.col)))
    }

    // Bodies.

    /// Reads a type's body and its `end`. `member` reads what is neither a
    /// function nor the `when` rule.
    fn type_body(
        &mut self,
        open: &Token,
        kind: &BodyKind,
        member: &mut dyn FnMut(&mut Self, &TypeBody, Above) -> Parsed<()>,
    ) -> Parsed<TypeBody> {
        let mut body = TypeBody::default();
        if self.at_empty_body() {
            self.pos += 1;
            self.no_rule_after_end(kind)?;
            return Ok(body);
        }
        self.header_ends(&format!("{}'s body", kind.article))?;
        self.skip_separators();
        while !self.at_end() && !self.at(T::End) {
            let mark = self.pos;
            let Some(above) = self.above_member(None, &mut body.end_trivia)? else {
                break;
            };
            let (t, next) = (self.peek(), self.peek_at(1));
            if self.at_column_one_decl()
                || t.pos.col == 1 && (t.kind == T::Impl || self.at_foreign_item())
            {
                if self.resilient {
                    self.pos = mark;
                    break;
                }
                return self.unclosed(open, kind);
            }
            if matches!(t.kind, T::Fn | T::Once | T::Export)
                || is_visibility_modifier(t, next) && next.kind != T::Impl
                || self.at_host_decl()
            {
                let item = self.body_item(above, true, "type's body")?;
                body.items.push(item);
            } else if self.at_foreign_item() {
                return self.foreign_item();
            } else if t.kind == T::When && next.kind != T::Colon {
                self.type_rule(&mut body, kind, above)?;
            } else {
                member(self, &body, above)?;
            }
            self.skip_separators();
        }
        if !self.at(T::End) && !self.resilient {
            return self.unclosed(open, kind);
        }
        self.expect_end(open, &kind.what)?;
        self.no_rule_after_end(kind)?;
        Ok(body)
    }

    /// Reads the comments, the doc comment and the tests above a member of a
    /// body. When only comments stand before the body's `end`, they go to
    /// `end_trivia`. `impl_noun` is what an error calls an `impl` block.
    pub(super) fn above_member(
        &mut self,
        impl_noun: Option<&str>,
        end_trivia: &mut Vec<Trivia>,
    ) -> Parsed<Option<Above>> {
        let mut leading = Vec::new();
        if matches!(self.kind(), T::Comment | T::BlankLine) {
            leading = self.leading_trivia();
            if self.at(T::End) {
                *end_trivia = leading;
                return Ok(None);
            }
        }
        let doc = self.doc_comments();
        if let Some(noun) = impl_noun {
            if self.at(T::At) && self.peek_at(1).kind == T::Impl {
                return fail(self.peek().pos, format!("methods inside an {noun} are plain `fn` items — the block header names the interface, so no `@impl` tag"));
            }
        }
        self.reject_decorator()?;
        let (tests, after) = self.attached_tests()?;
        Ok(Some(Above {
            doc: merge_docs(doc, after),
            tests,
            leading,
        }))
    }

    fn unclosed<X>(&self, open: &Token, kind: &BodyKind) -> Parsed<X> {
        let what = &kind.what;
        let mut message = format!("expected `end` to close {what}");
        if !kind.one_line.is_empty() {
            message.push_str(&format!(": a type declaration ends with `end`, on its header's line when its body is empty (`{}`)", kind.one_line));
        }
        fail(open.pos, message)
    }

    fn no_rule_after_end(&self, kind: &BodyKind) -> Parsed<()> {
        let Some(place) = kind.rule_at else {
            return Ok(());
        };
        if !self.at(T::When) || !self.goes_on_line() {
            return Ok(());
        }
        fail(
            self.peek().pos,
            format!(
                "{}'s `when` rule goes inside its body, {place}",
                kind.article
            ),
        )
    }

    /// Reads `when rule`.
    fn type_rule(&mut self, body: &mut TypeBody, kind: &BodyKind, above: Above) -> Parsed<()> {
        let when = self.peek();
        let article = kind.article;
        let wrong = if kind.rule_at.is_none() {
            " takes no `when` rule"
        } else if !body.items.is_empty() {
            "'s `when` rule comes before its functions"
        } else if body.rule.is_some() {
            " has one `when` rule"
        } else if !above.doc.is_empty() {
            "'s `when` rule takes no doc comment: document the declaration"
        } else {
            ""
        };
        if !wrong.is_empty() {
            return fail(when.pos, format!("{article}{wrong}"));
        }
        if let Some(test) = above.tests.first() {
            return no_tests_on(test, &format!("{article}'s `when` rule"));
        }
        self.pos += 1;
        if !self.goes_on_line() || matches!(self.kind(), T::Newline | T::Semicolon) {
            return fail(when.pos, "`when` on a type declaration takes the rule its values satisfy, a function to Bool: `when fn x -> x > 0` or `when valid?`");
        }
        let rule = Box::new(self.expr(1)?);
        let line = self.previous_line();
        body.rule = Some(Rule {
            rule,
            pos: when.pos,
            leading: above.leading,
            trailing: self.comment_on_line(line).into_iter().collect(),
        });
        if self.member_ends() {
            return Ok(());
        }
        fail(
            self.peek().pos,
            format!("{article}'s `when` rule ends its line"),
        )
    }

    /// Rejects anything but a function in a body that holds no more.
    fn no_members(&self, kind: &BodyKind) -> Parsed<()> {
        let t = self.peek();
        let article = kind.article;
        if t.kind == T::Ident && self.peek_at(1).kind == T::Colon {
            return fail(
                t.pos,
                format!("{article} has no fields: a type with fields is a `struct`"),
            );
        }
        let holds = if kind.rule_at.is_some() {
            "its `when` rule and its functions"
        } else {
            "its functions"
        };
        fail(
            t.pos,
            format!("{article}'s body holds {holds}, got {}", message::shown(t)),
        )
    }

    /// Whether a declaration starts here that no type's body holds.
    fn at_foreign_item(&self) -> bool {
        let (t, next) = (self.peek(), self.peek_at(1));
        t.kind == T::Test
            || self.at_group_start()
            || self.at_conformance()
            || is_visibility_modifier(t, next) && next.kind == T::Impl
    }

    fn foreign_item<X>(&self) -> Parsed<X> {
        let (t, next) = (self.peek(), self.peek_at(1));
        let message = if t.is_word("derives") {
            "a derived interface conformance is `derive Iface for Type`; `derives` is not a conformance keyword"
        } else if t.is_word("implements") {
            "interface conformance uses `impl`, not `implements`"
        } else if t.kind == T::Impl {
            "interface implementations are written as `impl Iface for Type` blocks outside the type body"
        } else if t.is_word("derive") && next.kind == T::Impl {
            "a derived interface conformance is `derive Iface for Type`; `derive impl` is not a conformance keyword"
        } else if t.is_word("derive") {
            "derive declarations are written outside the type body as `derive Iface for Type`"
        } else if next.kind == T::Impl && is_visibility_modifier(t, next) {
            return fail(t.pos, format!("implementation functions do not take `{}` — visibility comes from the implemented interface", t.text));
        } else {
            "tests are declarations outside type bodies"
        };
        fail(t.pos, message)
    }
}

type RuleParts = (Option<Box<Node>>, Pos, Vec<Trivia>, Vec<Trivia>);

fn rule_parts(rule: Option<Rule>) -> RuleParts {
    match rule {
        Some(r) => (Some(r.rule), r.pos, r.leading, r.trailing),
        None => (None, Pos::default(), Vec::new(), Vec::new()),
    }
}
