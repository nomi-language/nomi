//! Functions, interfaces, implementations and the declarations a word opens.

use super::attached::{attach_doc, attach_tests};
use super::comments::{add_leading, ListComments};
use super::type_decl::Above;
use super::*;
use crate::keyword::concurrent_head;

const NO_EXTERN_FN: &str = "runtime-provided declarations use `host fn`, not `extern fn`";

/// Whether a type can start with a `kind`.
fn starts_type(kind: T) -> bool {
    matches!(
        kind,
        T::TypeIdent | T::Ident | T::SelfKw | T::LParen | T::Hash | T::Dot
    )
}

fn has_type_args(ty: &TypeExpr) -> bool {
    match &ty.kind {
        TypeKind::GenericType(t) => !t.params.is_empty(),
        TypeKind::QualifiedType(t) => has_type_args(&t.member),
        _ => false,
    }
}

fn with_article(noun: &str) -> String {
    let article = if noun.starts_with("`impl") { "an" } else { "a" };
    format!("{article} {noun}")
}

impl<'t> Parser<'t> {
    // Functions.

    pub(super) fn func_def(&mut self, visibility: Visibility) -> Parsed<Node> {
        let word = self.next();
        let (name, name_pos) = self.func_name(word, "fn")?;
        let type_params = self.type_params()?;
        if !self.accept(T::LParen) {
            return fail(word.pos, "expected '(' after function name");
        }
        let (params, params_end_trivia) = self.params()?;
        if !self.accept(T::RParen) {
            return fail(word.pos, "expected ')' after parameters");
        }
        let return_type_expr = self.return_type()?;
        let where_clauses = self.where_after_header()?;
        let body = self.end_body(word, "a function's body")?;
        let def = FuncDef {
            attached_tests: Vec::new(),
            name,
            visibility,
            export: false,
            export_pos: Pos::default(),
            type_params,
            params,
            params_end_trivia,
            return_type_expr,
            where_clauses,
            body: Some(Box::new(body)),
            doc: "".into(),
            fn_col: word.pos.col,
        };
        Ok(self.node(def, Pos::new(word.pos.line, name_pos.col)))
    }

    /// Reads a function's name. An error about its absence is at `first`.
    fn func_name(&mut self, first: &Token, keyword: &str) -> Parsed<(Text, Pos)> {
        let is_name = |t: &Token| matches!(t.kind, T::Ident | T::TypeIdent);
        let mut name = self.peek();
        if !is_name(name) {
            if !self.at_end() && self.peek_at(1).kind == T::LParen {
                message::keyword_as_name(name, "a function")?;
            }
            return fail(
                first.pos,
                format!("expected function name after '{keyword}'"),
            );
        }
        self.pos += 1;
        let mut qualified = false;
        while self.accept(T::Dot) {
            name = self.peek();
            if !is_name(name) {
                return fail(
                    first.pos,
                    format!("expected name after '.' in {keyword} header"),
                );
            }
            self.pos += 1;
            qualified = true;
        }
        if qualified {
            return fail(name.pos, format!("qualified implementation function names are not used in source; inside an `impl ... for` block, write plain `{keyword} {}` because the block header already names the interface", name.text));
        }
        Ok(((&*name.text).into(), name.pos))
    }

    fn return_type(&mut self) -> Parsed<Option<Box<TypeExpr>>> {
        if !self.accept(T::Arrow) {
            return Ok(None);
        }
        Ok(Some(Box::new(self.type_annotation()?)))
    }

    pub(super) fn export_func(&mut self) -> Parsed<Node> {
        let word = self.next();
        if self.block_depth > 0 {
            return fail(word.pos, "`export` applies to top-level functions only");
        }
        if self.at_host_func() {
            return fail(word.pos, "a `host fn` is supplied by the host and cannot be exported; an `export fn` has a body");
        }
        if !self.at(T::Fn) {
            return fail(word.pos, "`export` marks a function: `export fn name(...)`");
        }
        let mut func = self.func_def(Visibility::Internal)?;
        if let NodeKind::FuncDef(def) = &mut func.kind {
            def.export = true;
            def.export_pos = word.pos;
        }
        Ok(func)
    }

    /// Rejects an `extern`.
    pub(super) fn extern_decl(&mut self) -> Parsed<Node> {
        let word = self.next();
        let next = self.peek();
        if matches!(next.kind, T::Fn | T::Type) {
            let what = &next.text;
            return fail(
                word.pos,
                format!("runtime-provided declarations use `host {what}`, not `extern {what}`"),
            );
        }
        fail(
            word.pos,
            "unexpected 'extern'; runtime-provided declarations use `host`",
        )
    }

    fn at_host_func(&self) -> bool {
        self.peek().is_word("host") && self.peek_at(1).kind == T::Fn
    }

    pub(super) fn host_decl(&mut self, visibility: Visibility) -> Parsed<Node> {
        let host = self.next();
        match self.kind() {
            T::Fn => self.host_func(host, visibility),
            T::Type => self.host_type(host, visibility),
            _ => fail(host.pos, "expected 'fn' or 'type' after 'host'"),
        }
    }

    fn host_func(&mut self, host: &Token, visibility: Visibility) -> Parsed<Node> {
        self.pos += 1;
        let (name, name_pos) = self.func_name(host, "host fn")?;
        let type_params = self.type_params()?;
        if !self.accept(T::LParen) {
            return fail(name_pos, "expected '(' after function name");
        }
        let mut params: Vec<Param> = Vec::new();
        let mut params_end_trivia = Vec::new();
        let mut list = ListComments::default();
        self.list_gap(&mut list);
        if self.at(T::RParen) {
            params_end_trivia = list.end(&mut params);
        } else if !self.at_end() {
            loop {
                let t = self.peek();
                if t.kind != T::Ident {
                    self.doubled_comma()?;
                    return fail(t.pos, "expected parameter name");
                }
                self.pos += 1;
                let mut param = params::param_of(&t.text, t.pos);
                if self.accept(T::Colon) {
                    param.type_annotation = Some(Box::new(self.type_annotation()?));
                }
                self.param_default(&mut param)?;
                list.item(params.len(), &mut param);
                params.push(param);
                self.list_gap(&mut list);
                if !self.accept(T::Comma) {
                    break;
                }
                self.list_gap(&mut list);
                if self.at(T::RParen) {
                    break;
                }
            }
            list.close(&mut params);
        }
        if !self.accept(T::RParen) {
            return fail(host.pos, "expected ')' after parameters");
        }
        let return_type_expr = self.return_type()?;
        self.skip_separators();
        let func = ExternFunc {
            name,
            visibility,
            attached_tests: Vec::new(),
            type_params,
            params,
            params_end_trivia,
            return_type_expr,
            where_clauses: self.optional_where()?,
            doc: "".into(),
        };
        Ok(self.node(func, name_pos))
    }

    // `where`.

    pub(super) fn where_clause(&mut self) -> Parsed<Vec<WhereConstraint>> {
        self.pos += 1;
        let mut clauses = Vec::new();
        loop {
            self.doubled_comma()?;
            let t = self.peek();
            let line = if self.at_end() { 0 } else { t.pos.line };
            let name = match t.kind {
                T::SelfKw => "self",
                T::TypeIdent | T::Ident => &*t.text,
                _ => {
                    return self
                        .error_on_line(line, "expected a type variable name in `where` clause")
                }
            };
            self.pos += 1;
            if !self.accept(T::Colon) {
                return self.error_on_line(
                    line,
                    format!("expected ':' after `{name}` in `where` clause"),
                );
            }
            let mut bounds = Vec::new();
            loop {
                bounds.push(self.single_type()?);
                if self.at(T::Or) {
                    return fail(self.peek().pos, "`where` bounds combine with `and`: a type parameter bounded by one interface or another could call neither's functions; declare an interface both implement, or bound on one");
                }
                if !self.accept(T::And) {
                    break;
                }
            }
            clauses.push(WhereConstraint {
                name: name.into(),
                bounds,
                pos: t.pos,
            });
            if !self.accept(T::Comma) {
                return Ok(clauses);
            }
        }
    }

    /// Reads a `where` and the line ends after it, when one is next.
    fn optional_where(&mut self) -> Parsed<Vec<WhereConstraint>> {
        if !self.at(T::Where) {
            return Ok(Vec::new());
        }
        let clauses = self.where_clause()?;
        self.skip_separators();
        Ok(clauses)
    }

    /// Reads the `where` on the next line, or on this one.
    pub(super) fn where_after_header(&mut self) -> Parsed<Vec<WhereConstraint>> {
        let start = self.pos;
        self.skip_separators();
        if !self.at(T::Where) {
            self.pos = start;
        }
        self.optional_where()
    }

    // Interfaces.

    pub(super) fn interface_def(&mut self, visibility: Visibility) -> Parsed<Node> {
        let word = self.next();
        let name = self.peek();
        if !matches!(name.kind, T::TypeIdent | T::Ident) {
            return fail(word.pos, "expected interface name after 'interface'");
        }
        self.pos += 1;
        let mut def = InterfaceDef {
            attached_tests: Vec::new(),
            name: (&*name.text).into(),
            visibility,
            type_params: self.type_params()?,
            where_clauses: self.where_after_header()?,
            methods: Vec::new(),
            end_trivia: Vec::new(),
            doc: "".into(),
            end: Pos::default(),
        };
        if self.at_empty_body() {
            def.end = self.next().pos;
        } else {
            self.header_ends("an interface's functions")?;
            self.interface_methods(&mut def)?;
            def.end = self.expect_end(word, "the interface")?.pos;
        }
        Ok(self.node(def, Pos::new(word.pos.line, name.pos.col)))
    }

    fn interface_methods(&mut self, def: &mut InterfaceDef) -> Parsed<()> {
        self.skip_separators();
        while !self.at_end() && !self.at(T::End) {
            let mut leading = Vec::new();
            if matches!(self.kind(), T::Comment | T::BlankLine) {
                leading = self.leading_trivia();
                if self.at(T::End) {
                    def.end_trivia = leading;
                    return Ok(());
                }
            }
            let doc = self.doc_comments();
            let t = self.peek();
            if t.is_word("field") {
                return self.field_in_interface();
            }
            if t.kind != T::Fn && !t.is_word("open") && !self.at_host_func() {
                if self.visibility_modifier().is_some() {
                    let word = &t.text;
                    return fail(t.pos, format!("'{word}' is not allowed on interface methods — a method's visibility is the interface's; drop '{word}' (it becomes a default), or use 'host fn' for a host-backed default"));
                }
                return fail(
                    t.pos,
                    format!(
                        "expected 'fn', 'open fn' or 'host fn' inside interface body, got {}",
                        message::shown(t)
                    ),
                );
            }
            let start = self.pos;
            let mut method = self.interface_method()?;
            method.head.span = self.span_since(start);
            add_leading(&mut method, leading);
            let line = self.previous_line();
            if let Some(t) = self.comment_on_line(line) {
                method.head.comments_mut().trailing.push(t);
            }
            method.kind.doc = doc.into();
            def.methods.push(method);
            if !self.member_ends() {
                return fail(
                    self.peek().pos,
                    "interface functions are newline- or semicolon-separated",
                );
            }
            self.skip_separators();
        }
        Ok(())
    }

    fn interface_method(&mut self) -> Parsed<Syntax<InterfaceMethod>> {
        let first = self.peek();
        let open = first.is_word("open");
        if open {
            self.pos += 1;
        }
        let is_host = self.peek().is_word("host");
        if is_host {
            self.pos += 1;
        } else if self.at(T::Extern) {
            return fail(self.peek().pos, NO_EXTERN_FN);
        }
        if !self.accept(T::Fn) {
            return fail(
                self.peek().pos,
                "expected 'fn' before method name in interface",
            );
        }
        let name = self.peek();
        if !matches!(name.kind, T::Ident | T::TypeIdent) {
            return fail(name.pos, "expected method name after 'fn' in interface");
        }
        self.pos += 1;
        let line = name.pos.line;
        let type_params = self.type_params()?;
        if !self.accept(T::LParen) {
            return self.error_on_line(line, "expected '(' after method name");
        }
        let (params, params_end_trivia) = self.params()?;
        if !self.accept(T::RParen) {
            return self.error_on_line(line, "expected ')'");
        }
        let return_type_expr = self.return_type()?;
        let where_clauses = self.where_after_header()?;
        let mut body = None;
        if !is_host && self.interface_body_follows() {
            let block = self.end_body(name, "an interface function's default body")?;
            body = Some(Box::new(block.up()));
        }
        if open && body.is_none() && !is_host {
            return fail(first.pos, format!("'open' modifier is only valid on interface default methods (those with a body or 'host'); '{}' has no default", name.text));
        }
        let method = InterfaceMethod {
            name: (&*name.text).into(),
            type_params,
            params,
            params_end_trivia,
            return_type_expr,
            body,
            open,
            is_extern: is_host,
            doc: "".into(),
            where_clauses,
        };
        Ok(self.one(method, name.pos))
    }

    /// Rejects `field name: Type` in an interface.
    fn field_in_interface<X>(&mut self) -> Parsed<X> {
        let field = self.peek();
        let (mut name, mut ty) = ("name", "String".to_string());
        if self.peek_at(1).kind == T::Ident && self.peek_at(2).kind == T::Colon {
            name = &self.peek_at(1).text;
            let start = self.pos;
            self.pos += 3;
            if let Ok(read) = self.type_annotation() {
                ty = types::spelling(&read);
            }
            self.pos = start;
        }
        let mut func = name.strip_suffix('?').unwrap_or(name).to_string();
        if ty == "Bool" {
            func.push('?');
        }
        fail(field.pos, format!("interfaces declare functions only; replace `field {name}: {ty}` with a function requirement such as `fn {func}(value: self) -> {ty}`"))
    }

    // Implementations.

    pub(super) fn impl_block(&mut self) -> Parsed<Node> {
        let word = self.next();
        let generics = self.type_params()?;
        let head = self.single_type()?;
        let mut block = ImplBlock {
            attached_tests: Vec::new(),
            interface: None,
            receiver: None,
            generics,
            where_clauses: Vec::new(),
            items: Vec::new(),
            end_trivia: Vec::new(),
            doc: "".into(),
            end: Pos::default(),
        };
        if self.accept(T::For) {
            block.interface = Some(Box::new(head));
            block.receiver = Some(Box::new(self.single_type()?));
            block.where_clauses = self.where_after_header()?;
            self.impl_body(&mut block, "`impl Iface for Type` block", false)?;
        } else {
            if !self.at_line_end() && !self.at_empty_body() {
                return fail(word.pos, "expected `for Type` in an interface impl declaration, or the end of the line for an interface's own `impl` block");
            }
            block.receiver = Some(Box::new(head));
            self.impl_body(&mut block, "`impl Interface` block", true)?;
        }
        Ok(self.node(block, word.pos))
    }

    fn impl_body(&mut self, block: &mut ImplBlock, noun: &str, takes_pub: bool) -> Parsed<()> {
        let open = self.last_real();
        if self.at_empty_body() {
            block.end = self.next().pos;
            return Ok(());
        }
        self.header_ends(&format!("an {noun}'s body"))?;
        self.skip_separators();
        while !self.at_end() && !self.at(T::End) {
            let Some(above) = self.above_member(Some(noun), &mut block.end_trivia)? else {
                break;
            };
            let t = self.peek();
            if t.is_word("field") {
                return fail(t.pos, format!("`field` items are not allowed in an {noun}"));
            }
            if self.at_conformance() {
                return fail(t.pos, format!("an {noun} holds no nested conformance line"));
            }
            if t.kind == T::Test || self.at_group_start() {
                return fail(t.pos, "tests are declarations outside impl blocks");
            }
            if !matches!(t.kind, T::Once | T::Export | T::Fn)
                && self.visibility_modifier().is_none()
                && !self.at_host_func()
            {
                let got = message::shown(t);
                return fail(t.pos, format!("an {noun} body holds only `fn` / `host fn` implementation items, got {got}"));
            }
            let item = self.body_item(above, takes_pub, noun)?;
            block.items.push(item);
            self.skip_separators();
        }
        block.end = self.expect_end(open, &format!("the {noun}"))?.pos;
        Ok(())
    }

    /// Whether a word that declares an interface's implementation is next.
    pub(super) fn at_conformance(&self) -> bool {
        let t = self.peek();
        t.kind == T::Impl
            || ["implements", "derive", "derives"]
                .iter()
                .any(|word| t.is_word(word))
    }

    /// Reads a function or a `once` in the body `noun` names, with what
    /// stands above it.
    pub(super) fn body_item(&mut self, above: Above, takes_pub: bool, noun: &str) -> Parsed<Node> {
        let t = self.peek();
        let start = self.pos;
        let modifier = self.visibility_modifier();
        let is_once = t.kind == T::Once || modifier.is_some() && self.peek_at(1).kind == T::Once;
        let mut item = if is_once {
            if !takes_pub {
                return fail(t.pos, "interface impl blocks hold only `fn` / `host fn` implementation items; write `once` at file level or in the body of a type's declaration");
            }
            if modifier.is_some() {
                self.pos += 1;
            }
            self.once_binding(modifier.unwrap_or(Visibility::Internal))?
        } else if t.kind == T::Export {
            return fail(t.pos, format!("a function in {} cannot be exported: `export fn` declares a top-level function", with_article(noun)));
        } else {
            self.body_func(modifier, takes_pub, noun)?
        };
        self.record_span(&mut item, start);
        attach_tests(&mut item, above.tests, "this type-body item")?;
        attach_doc(&mut item, above.doc);
        add_leading(&mut item, above.leading);
        let line = self.previous_line();
        if let Some(t) = self.comment_on_line(line) {
            item.head.comments_mut().trailing.push(t);
        }
        Ok(item)
    }

    fn body_func(
        &mut self,
        modifier: Option<Visibility>,
        takes_pub: bool,
        noun: &str,
    ) -> Parsed<Node> {
        if modifier.is_some() {
            let word = self.peek();
            if !takes_pub {
                return fail(word.pos, format!("methods inside an {noun} do not take `{}` — visibility is defined by the interface", word.text));
            }
            self.pos += 1;
            if self.at_end() {
                return fail(
                    self.peek().pos,
                    format!("expected 'fn' or 'host fn' after '{}' in {noun}", word.text),
                );
            }
            if self.visibility_modifier().is_some() {
                return fail(
                    self.peek().pos,
                    "a declaration has one visibility: write `pub` or `private`, not both",
                );
            }
        }
        let visibility = modifier.unwrap_or(Visibility::Internal);
        let t = self.peek();
        if t.kind == T::Fn {
            return self.func_def(visibility);
        }
        if self.at_host_func() {
            return self.host_decl(visibility);
        }
        if t.is_word("host") {
            return fail(
                t.pos,
                "impl block body admits only 'host fn' (not 'host type')",
            );
        }
        if t.kind == T::Extern {
            return fail(t.pos, NO_EXTERN_FN);
        }
        let got = message::shown(t);
        let message = if takes_pub {
            format!("{noun} admits only 'fn' / 'pub fn' / 'host fn' / 'pub host fn' declarations here, got {got}")
        } else {
            format!("impl block body admits only 'fn' / 'host fn' declarations, got {got}")
        };
        fail(t.pos, message)
    }

    pub(super) fn derive_decl(&mut self) -> Parsed<Node> {
        let word = self.next();
        let generics = self.type_params()?;
        let first = self.peek();
        if !starts_type(first.kind) {
            return fail(word.pos, "expected interface name after `derive`");
        }
        let interface = self.single_type()?;
        if has_type_args(&interface) {
            return fail(first.pos, "a `derive` declaration names the interface by base name only — no type argument (`derive Iter for List<T>`, not `derive Iter<T> for List<T>`)");
        }
        if self.at(T::Comma) {
            return fail(self.peek().pos, "derive declarations list one interface at a time — write `derive Iface for Type` on its own line for each interface");
        }
        if !self.accept(T::For) {
            let interface = types::spelling(&interface);
            return fail(word.pos, format!("expected `for` and a receiver type in derive declaration (`derive {interface} for Type`)"));
        }
        if !starts_type(self.kind()) {
            return fail(
                word.pos,
                "expected receiver type after `for` in derive declaration",
            );
        }
        let receiver = self.single_type()?;
        let mut options = None;
        if self.accept(T::With) {
            if self.at_end() {
                return fail(word.pos, "expected derive options expression after `with`");
            }
            options = Some(Box::new(self.expr(1)?));
        }
        let where_clauses = self.where_after_header()?;
        if self.at(T::LBrace) {
            return fail(
                self.peek().pos,
                "a `derive` declaration has no body — the impl is synthesized structurally",
            );
        }
        let conformance = ImplConformance {
            attached_tests: Vec::new(),
            interface: Some(Box::new(interface.clone())),
            interfaces: vec![interface],
            receiver: Some(Box::new(receiver)),
            options,
            generics,
            where_clauses,
            derive: true,
            doc: "".into(),
        };
        Ok(self.node(conformance, word.pos))
    }

    // Bindings and the declarations a word opens.

    pub(super) fn once_binding(&mut self, visibility: Visibility) -> Parsed<Node> {
        let word = self.next();
        let name = self.peek();
        if !matches!(name.kind, T::Ident | T::TypeIdent) {
            return fail(word.pos, "expected name after 'once'");
        }
        self.pos += 1;
        let mut type_annotation = None;
        if self.accept(T::Colon) {
            type_annotation = Some(Box::new(self.type_annotation()?));
        }
        if !self.accept(T::Eq) {
            return fail(word.pos, "expected '=' after 'once' name");
        }
        let once = OnceBinding {
            attached_tests: Vec::new(),
            name: (&*name.text).into(),
            visibility,
            type_annotation,
            value: Box::new(self.expr(1)?),
            doc: "".into(),
        };
        Ok(self.node(once, Pos::new(word.pos.line, name.pos.col)))
    }

    pub(super) fn starts_keyword_decl(&self) -> bool {
        let t = self.peek();
        if t.kind != T::Ident || concurrent_head(self.tokens, self.pos).is_some() {
            return false;
        }
        match self.peek_at(1).kind {
            T::Ident => true,
            T::TypeIdent => matches!(&*t.text, "phrase" | "noun" | "embed"),
            _ => false,
        }
    }

    pub(super) fn keyword_decl(&mut self, visibility: Visibility) -> Parsed<Node> {
        let word = self.next();
        let name = self.next();
        let keyword = &*word.text;
        if name.kind == T::TypeIdent {
            return fail(
                name.pos,
                format!(
                    "the name of a `{keyword}` is snake_case, not the type name `{}`",
                    name.text
                ),
            );
        }
        if keyword == "embed" {
            return self.embed_decl(word, name, visibility);
        }
        let mut decl = KeywordDecl {
            keyword: keyword.into(),
            name: (&*name.text).into(),
            visibility,
            has_params: false,
            params: Vec::new(),
            params_end_trivia: Vec::new(),
            return_type_expr: None,
            body: None,
            body_tag: "".into(),
            body_col: 0,
            doc: "".into(),
            name_pos: name.pos,
        };
        if self.accept(T::LParen) {
            decl.has_params = true;
            (decl.params, decl.params_end_trivia) = self.params()?;
            if !self.accept(T::RParen) {
                return fail(word.pos, "expected ')' after parameters");
            }
        }
        decl.return_type_expr = self.return_type()?;
        let t = self.peek();
        if literal::is_any_string(t.kind) {
            let at_tag = Pos::new(t.pos.line, t.pos.col.saturating_sub(t.tag().len() as u32));
            let Some((body, body_col)) = self.raw_body() else {
                return fail(at_tag, format!("the body of a `{keyword}` declaration is a raw string: write it between backticks"));
            };
            decl.body = Some(Box::new(body));
            decl.body_col = body_col;
            decl.body_tag = t.tag().into();
            if !t.tag().is_empty() && matches!(keyword, "phrase" | "noun") {
                return fail(
                    at_tag,
                    format!(
                        "a `{keyword}` body is MessageFormat 2 text and takes no tag: remove `{}`",
                        t.tag()
                    ),
                );
            }
        }
        if !self.at_line_break() {
            return message::unexpected_in(
                self.peek(),
                &format!("a `{keyword}` declaration"),
                &format!("; it is `{keyword} name(params) -> Type `body``, each part after the name optional"),
            );
        }
        Ok(self.node(decl, word.pos))
    }

    fn at_line_break(&self) -> bool {
        matches!(
            self.kind(),
            T::Newline | T::Semicolon | T::BlankLine | T::Comment | T::Eof
        )
    }

    /// Reads a string between backticks, and the column a multi-line one's
    /// lines start at. Answers none for a string of another kind.
    fn raw_body(&mut self) -> Option<(Syntax<StringLit>, u32)> {
        let t = self.peek();
        let triple = match t.kind {
            T::RawStringLit | T::RawTaggedStringLit => false,
            T::RawTripleStringLit | T::RawTaggedTripleStringLit => true,
            _ => return None,
        };
        let start = self.pos;
        self.pos += 1;
        let body = StringLit {
            value: (&*t.text).into(),
            triple,
            raw: true,
            end: t.end.filter(|_| triple).unwrap_or_default(),
            dollars: Vec::new(),
            source: "".into(),
        };
        let mut body = self.one(body, t.pos);
        self.record_span(&mut body, start);
        Some((body, if triple { t.indent() + 1 } else { 0 }))
    }

    fn embed_decl(&mut self, word: &Token, name: &Token, visibility: Visibility) -> Parsed<Node> {
        const SHAPE: &str =
            "it is `embed name `pattern``, with one or more file patterns between the backticks";
        let t = self.peek();
        if self.at_line_break() {
            return fail(
                name.pos.right(name.text.len()),
                format!("an `embed` names the files it holds: {SHAPE}"),
            );
        }
        let at_tag = Pos::new(t.pos.line, t.pos.col.saturating_sub(t.tag().len() as u32));
        if t.kind == T::LParen {
            return fail(t.pos, format!("an `embed` takes no parameters: {SHAPE}"));
        }
        if t.kind == T::Arrow {
            return fail(
                t.pos,
                format!(
                    "an `embed` is an `embed.Files`, so it is written with no `->` type: {SHAPE}"
                ),
            );
        }
        if matches!(t.kind, T::RawTaggedStringLit | T::RawTaggedTripleStringLit) {
            return fail(
                at_tag,
                format!(
                    "an `embed` body is a list of file patterns and takes no tag: remove `{}`",
                    t.tag()
                ),
            );
        }
        let body = self.raw_body();
        if body.is_none() && literal::is_any_string(t.kind) {
            return fail(
                at_tag,
                "the patterns of an `embed` are a raw string: write them between backticks",
            );
        }
        let (Some((body, body_col)), true) = (body, self.at_line_break()) else {
            return message::unexpected_in(
                self.peek(),
                "an `embed` declaration",
                &format!(": {SHAPE}"),
            );
        };
        let decl = EmbedDecl {
            name: (&*name.text).into(),
            visibility,
            patterns: embed_patterns(&body, body_col)?,
            body: Some(Box::new(body)),
            body_col,
            doc: "".into(),
            name_pos: name.pos,
        };
        Ok(self.node(decl, word.pos))
    }
}

/// The file patterns in an `embed`'s body, whose lines start at column
/// `body_col` when it has more than one.
fn embed_patterns(body: &Syntax<StringLit>, body_col: u32) -> Parsed<Vec<EmbedPattern>> {
    let text = &*body.kind.value;
    let is_space = |c: char| matches!(c, ' ' | '\t' | '\n' | '\r');
    let place = |offset: usize| {
        if !body.kind.triple {
            return body.head.pos.right(1 + offset);
        }
        let before = &text[..offset];
        let line = before.matches('\n').count() as u32;
        let in_line = offset - before.rfind('\n').map_or(0, |i| i + 1);
        Pos::new(body.head.pos.line + 1 + line, body_col).right(in_line)
    };
    let mut patterns = Vec::new();
    let mut i = 0;
    loop {
        let rest = text[i..].trim_start_matches(is_space);
        i = text.len() - rest.len();
        if rest.is_empty() {
            break;
        }
        let pos = place(i);
        let (pattern, width) = if let Some(quoted) = rest.strip_prefix('"') {
            let line = quoted.split('\n').next().unwrap_or_default();
            let Some((pattern, _)) = line.split_once('"') else {
                return fail(pos, "this `embed` pattern's `\"` is never closed: a quoted pattern ends with `\"` on its line");
            };
            let width = pattern.len() + 2;
            if rest[width..].starts_with(|c| !is_space(c)) {
                return fail(
                    pos,
                    "a quoted `embed` pattern ends at its closing `\"`: put a space after it",
                );
            }
            if pattern.is_empty() {
                return fail(pos, "an `embed` pattern is empty");
            }
            (pattern, width)
        } else {
            let pattern = rest.split(is_space).next().unwrap_or_default();
            (pattern, pattern.len())
        };
        patterns.push(EmbedPattern {
            text: pattern.into(),
            pos,
            width: width as u32,
        });
        i += width;
    }
    if patterns.is_empty() {
        return fail(
            body.head.pos,
            "an `embed` names at least one file pattern between its backticks",
        );
    }
    Ok(patterns)
}
