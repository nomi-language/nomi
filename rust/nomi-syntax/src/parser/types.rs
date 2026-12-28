//! Type annotations.

use super::comments::ListComments;
use super::*;

/// `ty` as a message writes it, on one line.
pub(super) fn spelling(ty: &TypeExpr) -> String {
    let list = |types: &[TypeExpr], between: &str| {
        types
            .iter()
            .map(spelling)
            .collect::<Vec<_>>()
            .join(between)
    };
    match &ty.kind {
        TypeKind::SimpleType(t) => t.name.to_string(),
        TypeKind::QualifiedType(t) => format!("{}.{}", t.module, spelling(&t.member)),
        TypeKind::GenericType(t) => format!("{}<{}>", t.name, list(&t.params, ", ")),
        TypeKind::FuncType(t) => {
            let params = list(&t.params, ", ");
            match &t.ret {
                Some(ret) => format!("({params}) -> {}", spelling(ret)),
                None => format!("({params})"),
            }
        }
        TypeKind::ConjunctionType(t) => list(&t.members, " and "),
        TypeKind::SelfType(_) => "self".into(),
        TypeKind::AnonStructType(t) => {
            let field = |f: &Syntax<StructField>| {
                let ty = f.kind.type_annotation.as_deref().map(spelling);
                format!("{}: {}", f.kind.name, ty.unwrap_or_default())
            };
            let fields: Vec<String> = t.fields.iter().map(field).collect();
            format!("{{{}}}", fields.join(", "))
        }
        TypeKind::DotVariantType(t) => format!(".{}", t.name),
    }
}

impl Parser<'_> {
    pub(super) fn type_annotation(&mut self) -> Parsed<TypeExpr> {
        let start = self.pos;
        let first = self.single_type()?;
        if !self.at(T::And) {
            return Ok(first);
        }
        let pos = first.head.pos;
        let mut members = vec![first];
        while self.accept(T::And) {
            members.push(self.single_type()?);
        }
        let mut both = self.type_node(ConjunctionType { members }, pos);
        self.record_span(&mut both, start);
        Ok(both)
    }

    /// Reads a type without `and`.
    pub(super) fn single_type(&mut self) -> Parsed<TypeExpr> {
        self.nested(|p| {
            let start = p.pos;
            let t = p.peek();
            let mut ty = match t.kind {
                T::LParen => {
                    let mut ty = p.parenthesized_type()?;
                    if matches!(ty.kind, TypeKind::FuncType(_)) && ty.head.pos == t.pos {
                        p.record_span(&mut ty, start);
                    }
                    return Ok(ty);
                }
                T::Dot if p.at_struct_open(0) => return Err(literal::dot_before_brace(t).into()),
                T::LBrace => p.anon_struct_type()?,
                T::Hash if p.peek_at(1).kind == T::LParen => {
                    return Err(literal::tuple_with_hash(t).into())
                }
                T::Hash if p.peek_at(1).kind == T::LBrace => {
                    return Err(ParseError::new(
                        t.pos,
                        "an anonymous struct type is written without `#`: `{name: Type}`",
                    )
                    .fix(literal::drop_mark(t))
                    .into())
                }
                _ => p.named_type()?,
            };
            p.record_span(&mut ty, start);
            Ok(ty)
        })
    }

    fn named_type(&mut self) -> Parsed<TypeExpr> {
        let t = self.peek();
        if self.at_end() {
            return Err(Failure::Unplaced("expected type annotation"));
        }
        if self.accept(T::SelfKw) {
            return Ok(self.type_node(SelfType {}, t.pos));
        }
        if t.kind != T::TypeIdent && !paths::is_qualifier(t) {
            self.doubled_comma()?;
            if t.kind == T::ColonColon {
                return paths::stray_separator(t);
            }
            return fail(
                t.pos,
                format!("expected type name, got {}", message::shown(t)),
            );
        }
        self.pos += 1;
        if t.kind == T::Path && !self.at(T::Dot) {
            return paths::path_alone(t);
        }
        let mut members: Vec<&str> = Vec::new();
        let mut member_pos = t.pos;
        while self.at(T::Dot) && !self.at_struct_open(0) {
            let member = self.peek_at(1);
            if !matches!(member.kind, T::TypeIdent | T::Ident) {
                return fail(t.pos, "expected type name after '.'");
            }
            if members.is_empty() {
                member_pos = member.pos;
            }
            members.push(&member.text);
            self.pos += 2;
        }
        let is_qualified = !members.is_empty();
        let name: Text = if is_qualified {
            members.join(".").into()
        } else {
            (&*t.text).into()
        };
        let ty = if self.accept(T::Lt) {
            let params = self.type_args()?;
            if !self.accept(T::Gt) {
                return fail(t.pos, "expected '>' to close type parameters");
            }
            self.type_node(GenericType { name, params }, member_pos)
        } else {
            self.type_node(SimpleType { name }, member_pos)
        };
        if !is_qualified {
            return Ok(ty);
        }
        let qualified = QualifiedType {
            module: (&*t.text).into(),
            path: paths::segments(t),
            member: Box::new(ty),
        };
        Ok(self.type_node(qualified, t.pos))
    }

    /// Reads types up to a `>`, which is left.
    pub(super) fn type_args(&mut self) -> Parsed<Vec<TypeExpr>> {
        let mut args: Vec<TypeExpr> = Vec::new();
        let mut list = ListComments::default();
        loop {
            self.list_after(&mut list);
            let mut arg = self.type_annotation()?;
            list.item(args.len(), &mut arg);
            args.push(arg);
            self.list_after(&mut list);
            if !self.accept(T::Comma) {
                break;
            }
        }
        list.close(&mut args);
        self.skip_breaks_before(T::Gt);
        Ok(args)
    }

    /// Reads a function's type, a tuple's, or a type in parentheses.
    fn parenthesized_type(&mut self) -> Parsed<TypeExpr> {
        let open = self.next();
        let no_arrow = std::mem::take(&mut self.paren_type_no_arrow);
        let mut params: Vec<TypeExpr> = Vec::new();
        let mut list = ListComments::default();
        self.list_after(&mut list);
        while !self.at_end() && !self.at(T::RParen) {
            if !params.is_empty() {
                if !self.accept(T::Comma) {
                    return fail(self.peek().pos, "expected ',' or ')' in type");
                }
                self.list_after(&mut list);
                if params.len() == 1 && self.at(T::RParen) {
                    return fail(open.pos, "a tuple type has at least two elements; `(T)` is grouping. Use a struct or distinct type if you need a wrapper");
                }
            }
            let mut param = self.type_annotation()?;
            list.item(params.len(), &mut param);
            params.push(param);
            self.list_after(&mut list);
        }
        let mut end_trivia = Vec::new();
        if params.is_empty() {
            end_trivia = list.end(&mut params);
        } else {
            list.close(&mut params);
        }
        if !self.accept(T::RParen) {
            return fail(self.peek().pos, "expected ')' in type");
        }
        let (arrow, next) = (self.peek(), self.peek_at(1));
        let has_return = !no_arrow
            && arrow.kind == T::Arrow
            && next.pos.line == arrow.pos.line
            && !matches!(next.kind, T::Newline | T::Comment | T::End);
        if has_return {
            self.pos += 1;
            let ret = Some(Box::new(self.type_annotation()?));
            let ty = FuncType {
                params,
                ret,
                end_trivia,
            };
            return Ok(self.type_node(ty, open.pos));
        }
        if params.is_empty() {
            return Err(ParseError::new(
                arrow.pos,
                "expected '->' after `()`: `() -> T` is a function of no parameters",
            )
            .hint("there is no empty tuple; the type with one value is `Unit`")
            .into());
        }
        if params.len() == 1 {
            return Ok(params.remove(0));
        }
        let ty = FuncType {
            params,
            ret: None,
            end_trivia: Vec::new(),
        };
        Ok(self.type_node(ty, open.pos))
    }

    fn anon_struct_type(&mut self) -> Parsed<TypeExpr> {
        let open = self.next();
        while matches!(self.kind(), T::Newline | T::Semicolon) {
            self.pos += 1;
        }
        let mut fields: Vec<Syntax<StructField>> = Vec::new();
        let mut end_trivia = Vec::new();
        while !self.at_end() && !self.at(T::RBrace) {
            let leading = self.field_trivia();
            if self.at(T::RBrace) {
                end_trivia = leading;
                break;
            }
            let name = self.peek();
            if name.kind != T::Ident {
                return fail(
                    name.pos,
                    format!(
                        "expected field name in anonymous struct type, got {}",
                        message::shown(name)
                    ),
                );
            }
            self.pos += 1;
            if !self.accept(T::Colon) {
                return fail(
                    name.pos,
                    "expected ':' after field name in anonymous struct type",
                );
            }
            let ty = self.type_annotation()?;
            if self.at(T::Eq) {
                return fail(self.peek().pos, "anonymous struct types cannot have field defaults — defaults are runtime data, attached to nominal struct declarations only");
            }
            let (trailing, separated) = self.field_decl_end();
            fields.push(self.field_decl(name, Some(ty), None, leading, trailing));
            let next = self.peek();
            if !separated
                && !matches!(
                    next.kind,
                    T::Eof | T::RBrace | T::Comment | T::BlankLine
                )
            {
                return fail(
                    next.pos,
                    format!(
                        "expected ',' or newline between fields in anonymous struct type, got {}",
                        message::shown(next)
                    ),
                );
            }
        }
        if !self.accept(T::RBrace) {
            return fail(
                open.pos,
                "expected '}' to close anonymous struct type",
            );
        }
        if fields.is_empty() {
            return fail(open.pos, literal::EMPTY_ANON_STRUCT);
        }
        Ok(self.type_node(AnonStructType { fields, end_trivia }, open.pos))
    }

    pub(super) fn field_decl(
        &mut self,
        name: &Token,
        ty: Option<TypeExpr>,
        default: Option<Node>,
        leading_comments: Vec<Trivia>,
        trailing: Vec<Trivia>,
    ) -> Syntax<StructField> {
        let field = StructField {
            name: (&*name.text).into(),
            type_annotation: ty.map(Box::new),
            default: default.map(Box::new),
            leading_comments,
            trailing,
            doc: "".into(),
        };
        self.one(field, name.pos)
    }

    /// Reads the comment on a declared field's last line and the separators
    /// after it, and answers whether there was any of either.
    pub(super) fn field_decl_end(&mut self) -> (Vec<Trivia>, bool) {
        let line = self.previous_line();
        let mut trailing: Vec<Trivia> = self.comment_on_line(line).into_iter().collect();
        let mut separated = !trailing.is_empty();
        loop {
            if matches!(self.kind(), T::Comma | T::Newline | T::Semicolon) {
                self.pos += 1;
                separated = true;
                continue;
            }
            if !trailing.is_empty() {
                break;
            }
            match self.comment_on_line(line) {
                Some(t) => trailing.push(t),
                None => break,
            }
        }
        (trailing, separated)
    }
}
