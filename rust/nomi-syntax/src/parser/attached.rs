//! What stands above a declaration: doc comments and `//!` tests.

use super::*;
use crate::keyword::is_visibility_modifier;

/// The errors for `//!` lines that do not start their line, which the lexer
/// yields as comments.
fn stray_prompts(tokens: &[Token]) -> impl Iterator<Item = ParseError> + use<'_> {
    tokens
        .iter()
        .filter(|t| t.kind == T::Comment && t.text.starts_with("//!"))
        .map(|t| ParseError::new(t.pos, "a `//!` attached test must start its own line, above the declaration it tests; write `//` for a comment after code"))
}

/// The first in the source of `failure` and the stray prompts.
pub(super) fn first_with_stray_prompt(
    tokens: &[Token],
    failure: Option<Failure>,
) -> Option<Failure> {
    match (stray_prompts(tokens).next(), failure) {
        (None, failure) => failure,
        (Some(stray), Some(Failure::At(e))) if e.pos < stray.pos => Some(Failure::At(e)),
        (Some(stray), _) => Some(stray.into()),
    }
}

/// `errors` with the stray prompts among them.
pub(super) fn with_stray_prompts(tokens: &[Token], errors: Vec<ParseError>) -> Vec<ParseError> {
    let mut errors = errors;
    let before = errors.len();
    errors.extend(stray_prompts(tokens));
    if errors.len() > before {
        sort_errors(&mut errors);
    }
    errors
}

pub(super) fn merge_docs(before: String, after: String) -> String {
    if before.is_empty() {
        after
    } else if after.is_empty() {
        before
    } else {
        before + "\n" + &after
    }
}

/// Gives `node` its doc comment, and answers whether it takes one.
pub(super) fn attach_doc(node: &mut Node, doc: String) -> bool {
    if doc.is_empty() {
        return true;
    }
    let place = match &mut node.kind {
        NodeKind::FuncDef(n) => &mut n.doc,
        NodeKind::ExternFunc(n) => &mut n.doc,
        NodeKind::StructDef(n) => &mut n.doc,
        NodeKind::EnumDef(n) => &mut n.doc,
        NodeKind::TypeDef(n) => &mut n.doc,
        NodeKind::ExternType(n) => &mut n.doc,
        NodeKind::TypeAlias(n) => &mut n.doc,
        NodeKind::InterfaceDef(n) => &mut n.doc,
        NodeKind::ImplBlock(n) => &mut n.doc,
        NodeKind::OnceBinding(n) => &mut n.doc,
        NodeKind::KeywordDecl(n) => &mut n.doc,
        NodeKind::EmbedDecl(n) => &mut n.doc,
        _ => return false,
    };
    *place = doc.into();
    true
}

/// The error for a doc comment above `node`, which takes none. `doc` is the
/// token read before it.
pub(super) fn stray_doc_comment(doc: &Token, node: &Node) -> ParseError {
    let pos = if doc.kind == T::DocComment {
        doc.pos
    } else {
        Pos::new(node.head.pos.line, 1)
    };
    ParseError::new(pos, "a `///` doc comment must be followed by a declaration it documents; use `//` for an ordinary comment or `//#` for file-level text")
}

/// Gives `node` the tests written above it, or fails for a kind of node that
/// takes none, which the message calls `context`.
pub(super) fn attach_tests(
    node: &mut Node,
    tests: Vec<Syntax<AttachedTest>>,
    context: &str,
) -> Parsed<()> {
    let Some(first) = tests.first() else {
        return Ok(());
    };
    let place = match &mut node.kind {
        NodeKind::FuncDef(n) => &mut n.attached_tests,
        NodeKind::ExternFunc(n) => &mut n.attached_tests,
        NodeKind::StructDef(n) => &mut n.attached_tests,
        NodeKind::EnumDef(n) => &mut n.attached_tests,
        NodeKind::TypeDef(n) => &mut n.attached_tests,
        NodeKind::ExternType(n) => &mut n.attached_tests,
        NodeKind::TypeAlias(n) => &mut n.attached_tests,
        NodeKind::InterfaceDef(n) => &mut n.attached_tests,
        NodeKind::ImplBlock(n) => &mut n.attached_tests,
        NodeKind::ImplConformance(n) => &mut n.attached_tests,
        NodeKind::OnceBinding(n) => &mut n.attached_tests,
        _ => return no_tests_on(first, context),
    };
    *place = tests;
    Ok(())
}

/// The error for `test` above something that takes no tests.
pub(super) fn no_tests_on<X>(test: &Syntax<AttachedTest>, context: &str) -> Parsed<X> {
    fail(
        test.head.pos,
        format!("attached test prompt is not supported on {context}"),
    )
}

/// The text of a doc comment's line.
fn doc_line(t: &Token) -> String {
    let line = t.text.trim_end_matches([' ', '\t', '\r']);
    line.strip_prefix(' ').unwrap_or(line).to_string()
}

/// Whether `kind` starts a declaration or what stands above one.
fn starts_declaration(kind: T) -> bool {
    matches!(
        kind,
        T::DocComment
            | T::TestPrompt
            | T::At
            | T::Extern
            | T::Fn
            | T::Once
            | T::Type
            | T::Struct
            | T::Enum
            | T::TypeAlias
            | T::Subtype
            | T::Interface
            | T::Impl
            | T::Opaque
            | T::Test
    )
}

/// Whether a declaration can start with `t`, which ends the test above it.
fn ends_test(t: &Token, next: &Token) -> bool {
    starts_declaration(t.kind)
        || t.kind == T::Comment
        || is_visibility_modifier(t, next)
        || stmt::is_group_start(t, next)
        || t.is_word("host") && matches!(next.kind, T::Fn | T::Type)
}

/// A test's tokens, without its prompts.
struct TestTokens<'t> {
    tokens: Vec<Token<'t>>,
    /// The last token, or prompt.
    last: &'t Token<'t>,
    /// How many empty prompts end the test.
    blank_prompts: u32,
}

impl<'t> Parser<'t> {
    /// Reads the doc comment before a declaration.
    pub(super) fn doc_comments(&mut self) -> String {
        let mut lines = Vec::new();
        loop {
            let t = self.peek();
            match t.kind {
                T::DocComment => lines.push(doc_line(t)),
                // An empty `//` between two doc comments joins them.
                T::Comment
                    if !lines.is_empty()
                        && t.text.trim() == "//"
                        && self.doc_goes_on_after_comment() =>
                {
                    lines.push(String::new());
                }
                _ => return lines.join("\n"),
            }
            self.pos += 1;
            self.skip_list_breaks();
        }
    }

    /// Whether a declaration's doc comment goes on, or the declaration
    /// starts, after the comment here.
    fn doc_goes_on_after_comment(&self) -> bool {
        let rest = self.tokens.get(self.pos + 1..).unwrap_or(&[]);
        let is_break = |t: &&Token| matches!(t.kind, T::Newline | T::Semicolon | T::BlankLine);
        let breaks = rest.iter().take_while(is_break).count();
        let (t, next) = (self.peek_at(1 + breaks), self.peek_at(2 + breaks));
        is_visibility_modifier(t, next)
            || starts_declaration(t.kind)
            || ["field", "embeds", "open"].iter().any(|w| t.is_word(w))
            || stmt::is_group_start(t, next)
    }

    /// Passes over a doc comment or a test above a statement in a body, with
    /// an error, and answers whether there was one.
    pub(super) fn stray_body_marker(&mut self) -> bool {
        let t = self.peek();
        let message = match t.kind {
            T::DocComment => "a `///` doc comment documents the declaration after it, so it can't go inside a body; use `//` for a comment here",
            T::TestPrompt => "a `//!` attached test goes above the declaration it tests, so it can't go before a statement in a body; use `//` for a comment here",
            _ => return false,
        };
        let (markers, after) = self.marker_run(t.kind);
        if t.kind == T::TestPrompt && self.starts_declaration_at(after) {
            return false;
        }
        self.soft_error(ParseError::new(t.pos, message).fix(Fix {
            markers,
            ..Fix::default()
        }));
        self.pos = after;
        true
    }

    /// The places of the `kind`s that start here, one a line, and the token
    /// after what those lines hold.
    fn marker_run(&self, kind: T) -> (Vec<Pos>, usize) {
        let mut marks = Vec::new();
        // The last line the run covers.
        let mut last = 0;
        for (i, t) in self.tokens.iter().enumerate().skip(self.pos) {
            if t.kind == kind && (last == 0 || t.pos.line == last + 1) {
                marks.push(t.pos);
                last = last_line(t);
            } else if matches!(t.kind, T::Newline | T::Semicolon) {
            } else if t.pos.line <= last && t.kind != T::Eof {
                last = last.max(last_line(t));
            } else {
                return (marks, i);
            }
        }
        (marks, self.tokens.len())
    }

    /// Whether the first token from `i` on that is no comment starts a
    /// declaration.
    fn starts_declaration_at(&self, i: usize) -> bool {
        let rest = self.tokens.get(i..).unwrap_or(&[]);
        let mut rest = rest.iter().skip_while(|t| {
            matches!(
                t.kind,
                T::Newline | T::Semicolon | T::BlankLine | T::Comment
            )
        });
        let (Some(t), next) = (rest.next(), rest.next().unwrap_or(&END)) else {
            return false;
        };
        is_visibility_modifier(t, next)
            || starts_declaration(t.kind)
            || stmt::is_group_start(t, next)
            || t.is_word("host") && matches!(next.kind, T::Fn | T::Type)
    }

    /// Reads the tests above a declaration, and the doc comment among or
    /// after them.
    pub(super) fn attached_tests(&mut self) -> Parsed<(Vec<Syntax<AttachedTest>>, String)> {
        let mut tests = Vec::new();
        loop {
            self.test_prompts(&mut tests)?;
            let Some(last) = tests.last_mut() else {
                return Ok((tests, String::new()));
            };
            let (after, doc) = self.after_tests();
            if !doc.is_empty() {
                last.kind.doc_after = doc.as_str().into();
            }
            last.kind.after = after;
            if !self.at(T::TestPrompt) {
                return Ok((tests, doc));
            }
        }
    }

    fn test_prompts(&mut self, tests: &mut Vec<Syntax<AttachedTest>>) -> Parsed<()> {
        while self.at(T::TestPrompt) {
            let test = self.attached_test()?;
            tests.push(test);
            while matches!(self.kind(), T::Newline | T::Semicolon) {
                self.pos += 1;
            }
            if self.at(T::BlankLine) {
                // A blank line between two tests separates them. Any other
                // is what stands after the last test.
                let next = self.tokens[self.pos..]
                    .iter()
                    .find(|t| !matches!(t.kind, T::Newline | T::Semicolon | T::BlankLine));
                if !next.is_some_and(|t| t.kind == T::TestPrompt) {
                    break;
                }
                self.skip_list_breaks();
            }
        }
        Ok(())
    }

    /// Reads the comments between the tests and their declaration, and the
    /// doc comment among them.
    fn after_tests(&mut self) -> (Vec<AttachedTestAfter>, String) {
        let mut after = Vec::new();
        let mut lines = Vec::new();
        loop {
            match self.kind() {
                T::DocComment => {
                    let line = doc_line(self.next());
                    after.push(AttachedTestAfter {
                        is_doc: true,
                        doc: line.as_str().into(),
                        trivia: None,
                    });
                    lines.push(line);
                }
                T::Comment => after.push(AttachedTestAfter {
                    is_doc: false,
                    doc: "".into(),
                    trivia: Some(self.next_comment()),
                }),
                T::BlankLine | T::Newline | T::Semicolon => self.pos += 1,
                _ => return (after, lines.join("\n")),
            }
        }
    }

    fn attached_test(&mut self) -> Parsed<Syntax<AttachedTest>> {
        let open = self.peek();
        let test = self.test_tokens()?;
        let mut tokens = test.tokens;
        tokens.push(Token::new(T::Eof, "", test.last.pos));
        let joined = paths::join(&tokens);
        let mut p = Parser::new(&joined, self.resilient);
        p.block_depth = 1;
        p.next_id = self.next_id;
        let block = p.test_body(open, test.last);
        self.next_id = p.next_id;
        let block = block?;
        let whole = p.recoveries == 0;
        // A fix in a test would edit the text without its prompts.
        let mut errors = p.errors;
        for e in &mut errors {
            e.fix = None;
        }
        if !self.resilient {
            if let Some(first) = errors.iter().min_by_key(|e| e.pos) {
                return Err(first.clone().into());
            }
        }
        self.recoveries += p.recoveries;
        for e in errors {
            self.soft_error(e);
        }
        if whole && !block.kind.stmts.iter().any(asserts) {
            return fail(
                open.pos,
                "attached test must contain at least one assert or refute",
            );
        }
        let test = AttachedTest {
            inline: false,
            doc_after: "".into(),
            after: Vec::new(),
            trailing_prompt_blanks: test.blank_prompts,
            end: block.kind.end,
            body: block,
        };
        Ok(self.one(test, open.pos))
    }

    /// Reads all the tokens of a test as its body, from its prompt `open` to
    /// its last token.
    fn test_body(&mut self, open: &Token, last: &Token) -> Parsed<Syntax<Block>> {
        let mut stmts = Vec::new();
        let mut end_trivia = Vec::new();
        while !self.at_end() {
            let leading = self.leading_trivia();
            if self.at_end() {
                end_trivia = leading;
                break;
            }
            let start = self.pos;
            let stmt = self.statement();
            self.body_statement(start, stmt, leading, &mut stmts)?;
        }
        let end = last.pos.right(last.text.len());
        let mut block = self.one(Block { stmts, end }, open.pos);
        if !end_trivia.is_empty() {
            block.head.comments_mut().trailing = end_trivia;
        }
        Ok(block)
    }

    fn test_tokens(&mut self) -> Parsed<TestTokens<'t>> {
        let mut tokens: Vec<Token<'t>> = Vec::new();
        let mut last = self.peek();
        let mut blank_prompts = 0;
        while self.at(T::TestPrompt) {
            let prompt = self.next();
            last = prompt;
            let mut covered = prompt.pos.line;
            let mut has_body = false;
            while !matches!(self.kind(), T::Eof | T::TestPrompt) {
                let t = self.peek();
                let below = t.pos.line != prompt.pos.line && t.pos.line > covered;
                if t.kind == T::BlankLine || below && ends_test(t, self.peek_at(1)) {
                    return Ok(TestTokens {
                        tokens,
                        last,
                        blank_prompts: blank_prompts + u32::from(!has_body),
                    });
                }
                let ends_line = matches!(t.kind, T::Newline | T::Semicolon);
                if below && !ends_line {
                    return fail(t.pos, "expected `//!` before attached test body line");
                }
                if !has_body && !ends_line {
                    let blank = Token::new(T::BlankLine, "", prompt.pos);
                    tokens.extend(std::iter::repeat_n(blank, blank_prompts as usize));
                    blank_prompts = 0;
                    has_body = true;
                }
                tokens.push(t.clone());
                last = t;
                covered = covered.max(last_line(t));
                self.pos += 1;
            }
            blank_prompts += u32::from(!has_body);
        }
        Ok(TestTokens {
            tokens,
            last,
            blank_prompts,
        })
    }
}

/// The line `t` ends on, when the lexer recorded it, or else its first.
pub(super) fn last_line(t: &Token) -> u32 {
    t.end.map_or(t.pos.line, |end| end.line)
}

fn asserts_any(nodes: &[Node]) -> bool {
    nodes.iter().any(asserts)
}

fn asserts_opt(node: &Option<Box<Node>>) -> bool {
    node.as_deref().is_some_and(asserts)
}

fn arm_asserts(arm: &Syntax<CaseBranch>) -> bool {
    asserts_opt(&arm.kind.guard) || asserts(&arm.kind.body)
}

/// Whether `node` holds an assertion, a destructuring one included.
pub(super) fn asserts(node: &Node) -> bool {
    let block = |b: &Syntax<Block>| asserts_any(&b.kind.stmts);
    match &node.kind {
        NodeKind::Assertion(_) | NodeKind::PatternDestructure(_) | NodeKind::Subtests(_) => true,
        NodeKind::Block(n) => asserts_any(&n.stmts),
        NodeKind::ExprStmt(n) => asserts(&n.expr),
        NodeKind::Binding(n) => asserts(&n.value),
        NodeKind::With(n) => asserts(&n.value),
        NodeKind::Defer(n) => asserts(&n.call),
        NodeKind::PatternBinding(n) => {
            asserts(&n.value)
                || n.otherwise.as_ref().is_some_and(|e| match &e.kind.block {
                    Some(b) => block(b),
                    None => e.kind.arms.iter().any(arm_asserts),
                })
        }
        NodeKind::Binary(n) => asserts(&n.left) || asserts(&n.right),
        NodeKind::Unary(n) => asserts(&n.right),
        NodeKind::GroupedExpr(n) => asserts(&n.expr),
        NodeKind::Call(n) => asserts(&n.func) || asserts_any(&n.args),
        NodeKind::NamedArg(n) => asserts(&n.value),
        NodeKind::FieldAccess(n) => asserts(&n.object),
        NodeKind::ListLit(n) => asserts_any(&n.items) || n.spreads.iter().any(|s| asserts(&s.head)),
        NodeKind::TupleLit(n) => asserts_any(&n.items),
        NodeKind::MapLit(n) => {
            n.spreads.iter().any(|s| asserts(&s.head))
                || n.entries.iter().any(|e| asserts(&e.key) || asserts(&e.value))
        }
        NodeKind::StructLit(n) => n.fields.iter().any(|f| asserts(&f.value)),
        NodeKind::If(n) => asserts_opt(&n.cond) || block(&n.then) || asserts_opt(&n.otherwise),
        NodeKind::Case(n) => asserts_opt(&n.value) || n.branches.iter().any(arm_asserts),
        NodeKind::Lambda(n) => block(&n.body),
        NodeKind::Then(n) => block(&n.lambda.kind.body),
        NodeKind::Tap(n) => match &n.name {
            Some(name) => asserts(name),
            None => n.lambda.as_ref().is_some_and(|l| block(&l.kind.body)),
        },
        NodeKind::TryOp(n) => asserts_opt(&n.expr),
        NodeKind::Unwrap(n) => asserts(&n.expr),
        NodeKind::Dbg(n) => asserts_opt(&n.expr),
        NodeKind::Return(n) => asserts_opt(&n.value),
        NodeKind::Break(n) => asserts_opt(&n.value),
        NodeKind::ConcurrentBlock(n) => block(&n.body),
        _ => false,
    }
}
