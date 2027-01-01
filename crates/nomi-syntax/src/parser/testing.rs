//! Tests: `test`, `group`, `subtests`, and the assertions.

use super::attached::asserts;
use super::comments::add_leading;
use super::expr::can_start_operand;
use super::literal::set_enum;
use super::pattern::starts_pattern;
use super::*;

const SUBTESTS_ALONE: &str = "a `group` with a `subtests` block holds nothing else: its clock, boot, setup and tests go inside the block, which runs them once per row";

impl<'t> Parser<'t> {
    /// Reads a `test` or a `group`.
    pub(super) fn test_decl(&mut self) -> Parsed<Node> {
        let keyword = self.next();
        let group = keyword.kind != T::Test;
        let mut decl = TestDecl {
            name: "".into(),
            group,
            subtests: None,
            clock: None,
            clock_pos: Pos::default(),
            clock_leading: Vec::new(),
            clock_trailing: Vec::new(),
            boot: None,
            setup: None,
            context_pattern: None,
            body: None,
            name_pos: Pos::default(),
            boot_pos: Pos::default(),
            setup_pos: Pos::default(),
        };
        if group && self.at_line_end() {
            self.soft_error(ParseError::new(keyword.pos, "a `group` needs a name; name the group for what its tests share, such as `group \"dates\"`"));
        } else if self.at(T::StringLit) {
            let name = self.next();
            decl.name = (&*name.text).into();
            decl.name_pos = name.pos;
        } else if group {
            return fail(keyword.pos, "expected group name string after `group`");
        } else {
            return fail(keyword.pos, "expected test name string after `test`");
        }
        if !group && self.accept(T::Comma) {
            decl.context_pattern = Some(Box::new(self.single_pattern()?));
        }
        let recoveries = self.recoveries;
        let body = if group {
            self.group_body(keyword, &mut decl)?
        } else {
            self.end_body(keyword, "a test's body")?
        };
        let has_assertion = body.kind.stmts.iter().any(|stmt| match &stmt.kind {
            NodeKind::TestDecl(test) if group => {
                let body = test.body.iter().flat_map(|b| &b.kind.stmts);
                body.into_iter().any(asserts)
            }
            _ => !group && asserts(stmt),
        });
        if !has_assertion && self.recoveries == recoveries {
            let what = if group { "group" } else { "test" };
            return fail(
                keyword.pos,
                format!("{what} block must contain at least one assert or refute"),
            );
        }
        decl.body = Some(Box::new(body));
        Ok(self.node(decl, keyword.pos))
    }

    fn group_body(&mut self, keyword: &Token, group: &mut TestDecl) -> Parsed<Syntax<Block>> {
        self.header_ends("a group's body")?;
        let start = self.last_real().finish();
        let mut stmts = Vec::new();
        let end_trivia = self.group_items(group, &mut stmts, false)?;
        let end = self.expect_end(keyword, "the group")?.pos;
        let mut block = self.one(Block { stmts, end }, start);
        if !end_trivia.is_empty() {
            block.head.comments_mut().trailing = end_trivia;
        }
        Ok(block)
    }

    /// Reads the items of a group, or with `in_rows` those of its `subtests`
    /// block, and answers the comments after them.
    fn group_items(
        &mut self,
        group: &mut TestDecl,
        tests: &mut Vec<Node>,
        in_rows: bool,
    ) -> Parsed<Vec<Trivia>> {
        let mut is_first = true;
        loop {
            let leading = self.leading_trivia();
            if matches!(self.kind(), T::Eof | T::End) {
                return Ok(leading);
            }
            self.declaration_ends();
            let word = self.peek();
            let next = self.peek_at(1);
            if !in_rows && group.subtests.is_some() {
                return fail(word.pos, SUBTESTS_ALONE);
            }
            let was_first = std::mem::replace(&mut is_first, false);
            let name = if word.kind == T::Ident {
                &*word.text
            } else {
                ""
            };
            let example = match name {
                "subtests" if self.at_group_subtests() => {
                    if in_rows {
                        return fail(word.pos, "`subtests` in a group cannot hold another `subtests`: each row of the outer one boots the group once");
                    }
                    if !was_first {
                        return fail(word.pos, SUBTESTS_ALONE);
                    }
                    let rows = self.group_subtests(group, tests, leading)?;
                    group.subtests = Some(Box::new(rows));
                    continue;
                }
                "clock" => "expected a clock after `clock`, such as `clock Clock.Virtual`",
                "boot" if next.pos.line == word.pos.line => "expected a call to an entry's boot after `boot`, such as `boot server.boot(Startup.new())`",
                "setup" => "expected setup expression",
                _ => {
                    if word.kind == T::Fn && next.text == "boot" {
                        return fail(word.pos, "a `group` does not define `fn boot`; it names an entry's boot on a `boot` line, such as `boot server.boot(Startup.new())`");
                    }
                    if self.at_group_start() {
                        return fail(word.pos, "a `group` cannot contain another `group`; write a sibling group instead");
                    }
                    if word.kind != T::Test {
                        return fail(word.pos, "a group body may contain only clock, boot, setup, subtests and test declarations");
                    }
                    let start = self.pos;
                    let mut test = self.test_decl()?;
                    self.record_span(&mut test, start);
                    self.attach_trivia(&mut test, leading);
                    tests.push(test);
                    continue;
                }
            };
            let is_repeated = match name {
                "clock" => group.clock.is_some(),
                "boot" => group.boot.is_some(),
                _ => group.setup.is_some(),
            };
            if is_repeated {
                return fail(word.pos, format!("a `group` has at most one `{name}` line"));
            }
            self.pos += 1;
            if self.peek().pos.line != word.pos.line || !can_start_operand(self.kind()) {
                return fail(word.pos, example);
            }
            let mut value = self.expr(1)?;
            match name {
                "clock" => {
                    set_enum(&mut value, "Clock");
                    let line = value.head.pos.line;
                    group.clock = Some(Box::new(value));
                    group.clock_pos = word.pos;
                    group.clock_leading = leading;
                    group.clock_trailing = self.trailing_comment(line).into_iter().collect();
                }
                "boot" => {
                    self.attach_trivia(&mut value, leading);
                    group.boot = Some(Box::new(value));
                    group.boot_pos = word.pos;
                }
                _ => {
                    if !matches!(value.kind, NodeKind::Block(_)) {
                        let expr = Box::new(value);
                        let stmts = vec![self.node(ExprStmt { expr }, word.pos)];
                        let end = Pos::default();
                        value = self.node(Block { stmts, end }, word.pos);
                    }
                    self.attach_trivia(&mut value, leading);
                    group.setup = Some(Box::new(value));
                    group.setup_pos = word.pos;
                }
            }
        }
    }

    /// Whether `subtests` stands here as a word of its own, with an operand
    /// after it.
    fn at_group_subtests(&self) -> bool {
        let (word, next) = (self.peek(), self.peek_at(1));
        word.is_word("subtests")
            && next.pos.line == word.pos.line
            && !word.touches(next)
            && can_start_operand(next.kind)
    }

    fn group_subtests(
        &mut self,
        group: &mut TestDecl,
        tests: &mut Vec<Node>,
        leading: Vec<Trivia>,
    ) -> Parsed<Syntax<GroupSubtests>> {
        let start = self.pos;
        let keyword = self.next();
        let rows = Box::new(self.expr(1)?);
        let comma = self.peek();
        if !self.accept(T::Comma) {
            return fail(keyword.pos, "expected a comma and a pattern after the rows in `subtests`, such as `subtests [\"memory\", \"sqlite\"], store`");
        }
        if self.peek().pos.line != comma.pos.line || !self.can_start_pattern() {
            return fail(keyword.pos, "expected a pattern after the rows in `subtests`, such as `subtests [\"memory\", \"sqlite\"], store`");
        }
        let pattern = Some(Box::new(self.single_pattern()?));
        let name = self.subtests_name(keyword)?;
        self.header_ends("a `subtests` block")?;
        let end_trivia = self.group_items(group, tests, true)?;
        let end = self.expect_end(keyword, "the `subtests` block")?.pos;
        let rows = GroupSubtests {
            rows,
            pattern,
            name,
            end_trivia,
            end,
        };
        let mut rows = self.one(rows, keyword.pos);
        add_leading(&mut rows, leading);
        self.record_span(&mut rows, start);
        Ok(rows)
    }

    /// Reads `, name` after the pattern of `subtests`, when it is there.
    fn subtests_name(&mut self, keyword: &Token) -> Parsed<Option<Box<Node>>> {
        let comma = self.peek();
        if !self.accept(T::Comma) {
            return Ok(None);
        }
        if self.peek().pos.line != comma.pos.line || !can_start_operand(self.kind()) {
            return fail(keyword.pos, "expected the row's name after the pattern in `subtests`, such as `subtests cases, (description, input), description`");
        }
        Ok(Some(Box::new(self.expr(1)?)))
    }

    /// Reads `subtests rows, pattern` and its body, or answers none and reads
    /// nothing.
    pub(super) fn try_subtests(&mut self) -> Parsed<Option<Node>> {
        let next = self.peek_at(1).kind;
        if self.block_depth == 0
            || !self.at_group_subtests()
            || matches!(next, T::Eq | T::Dot | T::Minus)
        {
            return Ok(None);
        }
        let mark = self.mark();
        let keyword = self.next();
        let rows = self.expr(1);
        let comma = self.peek();
        let rows = match rows {
            Ok(rows) if self.accept(T::Comma) => rows,
            _ => {
                self.rewind(mark);
                return Ok(None);
            }
        };
        if self.peek().pos.line != comma.pos.line || !self.can_start_pattern() {
            return fail(keyword.pos, "expected a pattern after the rows in `subtests`, such as `subtests cases, (input, expected)`");
        }
        let subtests = self.subtests_rest(keyword, rows)?;
        Ok(Some(self.node(subtests, keyword.pos)))
    }

    fn subtests_rest(&mut self, keyword: &Token, rows: Node) -> Parsed<Subtests> {
        let pattern = Some(Box::new(self.single_pattern()?));
        let name = self.subtests_name(keyword)?;
        let body = Box::new(self.end_body(keyword, "a `subtests` body")?);
        Ok(Subtests {
            rows: Some(Box::new(rows)),
            pattern,
            name,
            body,
            piped: false,
            stage_leading: Vec::new(),
        })
    }

    /// Whether the pipe stage `subtests pattern` starts here.
    pub(super) fn at_subtests_stage(&self) -> bool {
        let (word, next) = (self.peek(), self.peek_at(1));
        word.is_word("subtests")
            && next.pos.line == word.pos.line
            && !word.touches(next)
            && (next.kind == T::LBrace || starts_pattern(next.kind) && next.kind != T::Minus)
    }

    /// Reads the stage `subtests pattern` and its body, after the pipeline
    /// `rows` that starts at token `start`.
    pub(super) fn subtests_stage(
        &mut self,
        rows: Node,
        start: usize,
        leading: Vec<Trivia>,
    ) -> Parsed<Node> {
        let keyword = self.peek();
        if self.block_depth == 0 || self.stmt_expr != start + 1 {
            return fail(keyword.pos, "a `|> subtests` stage has no value, so its pipeline must be a statement of its own");
        }
        self.pos += 1;
        let mut subtests = self.subtests_rest(keyword, rows)?;
        subtests.piped = true;
        subtests.stage_leading = leading;
        let mut node = self.node(subtests, keyword.pos);
        self.record_span(&mut node, start);
        let rest = &self.tokens[self.pos.min(self.tokens.len())..];
        let next = rest
            .iter()
            .find(|t| !matches!(t.kind, T::Comment | T::BlankLine | T::Newline));
        match next {
            Some(pipe) if pipe.kind == T::Pipe => fail(
                pipe.pos,
                "`|> subtests` must be the last stage of its pipeline: it has no value to pass on",
            ),
            _ => Ok(node),
        }
    }

    /// Reads `assert` or `refute`, and `assert pattern = value`.
    pub(super) fn assertion(&mut self) -> Parsed<Node> {
        let keyword = self.next();
        let refute = keyword.kind == T::Refute;
        let on_line = self.peek().pos.line == keyword.pos.line;
        if !refute && on_line && self.can_start_pattern() {
            let mark = self.mark();
            match self.single_pattern() {
                Ok(pattern) if self.accept(T::Eq) => {
                    let value = Box::new(self.expr(1)?);
                    let node = PatternDestructure {
                        pattern: Box::new(pattern),
                        value,
                        assert_pos: keyword.pos,
                    };
                    return Ok(self.node(node, keyword.pos));
                }
                _ => self.rewind(mark),
            }
        }
        let expr = if on_line && can_start_operand(self.kind()) {
            Some(Box::new(self.expr(1)?))
        } else {
            None
        };
        Ok(self.node(Assertion { refute, expr }, keyword.pos))
    }
}
