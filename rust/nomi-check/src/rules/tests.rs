//! How tests are named and what their tables may hold.

use std::collections::HashMap;

use nomi_syntax::ast::{
    Assertion, FuncDef, GroupSubtests, Lambda, Node, NodeKind, PatternDestructure, Subtests,
    Syntax, TestDecl, TryOp,
};
use nomi_syntax::shape::cast;
use nomi_syntax::token::Pos;

use crate::arena::TypeId;
use crate::body::syntax::starts_at;
use crate::diagnostic::Problem;
use crate::known::Item;
use crate::program::Program;
use crate::types::TypeKind;

use super::{at_block, bare, is_value, walk_at, walk_tree, At, Rules};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mistested {
    EmptyName {
        group: bool,
    },
    /// A test whose name, with its groups', the one on `line` has.
    Repeated {
        name: Box<str>,
        line: u32,
    },
    /// A table in the `setup` of a group.
    InSetup,
    /// A table whose rows cannot fail.
    CannotFail,
    /// The name of a row that is no `String`.
    RowName {
        ty: TypeId,
        /// Whether the table is a group's.
        group: bool,
    },
    /// `clock`, where nothing is called `Clock`.
    NoClock,
    NotAClock {
        ty: TypeId,
    },
    /// The rows of a group's table that are written nowhere, or not as values.
    RowsNotWritten,
    RowNotLiteral,
    RowTries,
    /// The name of a group's row that is no column of it.
    NotAColumn,
}

impl Mistested {
    pub(crate) fn code(&self) -> &'static str {
        match self {
            Mistested::Repeated { .. } => "duplicate-test-name",
            _ => "",
        }
    }

    pub(crate) fn args(&self) -> Vec<String> {
        match self {
            Mistested::Repeated { name, .. } => vec![name.to_string()],
            _ => Vec::new(),
        }
    }

    pub(crate) fn message(&self, program: &Program) -> String {
        match self {
            Mistested::EmptyName { group: false } => {
                "a test name must not be empty; name the test for what it checks, such as `test \
                 \"parses a date\"`"
                    .into()
            }
            Mistested::EmptyName { .. } => {
                "a `group` name must not be empty; name the group for what its tests share, such \
                 as `group \"dates\"`"
                    .into()
            }
            Mistested::Repeated { name, line } => {
                format!("duplicate test name {name:?}; first declared at line {line}")
            }
            Mistested::InSetup => "`subtests` cannot be used in a `setup`: a setup builds the \
                                   value each test binds"
                .into(),
            Mistested::CannotFail => "`subtests` body must contain an assert or refute, or end \
                                      each row with a Result<_, AssertionFailure>"
                .into(),
            Mistested::RowName { ty, .. } => format!(
                "the name of a `subtests` row must be a String, got {}",
                program.display(*ty)
            ),
            Mistested::NoClock => "clock needs the Clock type in scope — add \
                                   `std/testing.Clock` to your imports"
                .into(),
            Mistested::NotAClock { ty } => format!(
                "clock must be a Clock, got {} — write `clock Clock.Virtual` or `clock \
                 Clock.System`",
                program.display(*ty)
            ),
            Mistested::RowsNotWritten => {
                "the rows of a `subtests` block in a `group` are a list literal, such as \
                 `[\"memory\", \"sqlite\"]`: each row's tests are named and counted when the \
                 tests are collected, before anything runs"
                    .into()
            }
            Mistested::RowNotLiteral => "a row of a `subtests` block in a `group` is a literal \
                                         value, read when the tests are collected: a String, a \
                                         number, True or False, or a tuple of them"
                .into(),
            Mistested::RowTries => "`try` cannot be used in a row of a `subtests` block in a \
                                    `group`: the rows are literal values, read when the tests \
                                    are collected"
                .into(),
            Mistested::NotAColumn => {
                "the name of a row of a `subtests` block in a `group` is a String column its \
                 pattern binds, such as `subtests [(\"memory\", 1)], (store, workers), store`"
                    .into()
            }
        }
    }

    pub(crate) fn hints(&self) -> Vec<String> {
        let hint = match self {
            Mistested::InSetup => "move the rows into a test of the group",
            Mistested::CannotFail => {
                "assert something about each row, or end the body with a call that returns \
                 Result<_, AssertionFailure>, as a helper that asserts does"
            }
            Mistested::RowName { group: false, .. } => {
                "build a String from the row's values, as in `\"${input}\"`"
            }
            Mistested::RowsNotWritten => {
                "write the rows in place; a test that needs computed rows runs a `subtests` \
                 statement in its body"
            }
            Mistested::RowNotLiteral => {
                "compute the value in the boot line, the setup or the test from the row"
            }
            _ => return Vec::new(),
        };
        vec![hint.to_string()]
    }
}

/// The rows of a group's table, when they are written in place.
fn rows_of(table: &GroupSubtests) -> Option<&[Node]> {
    match &table.rows.kind {
        NodeKind::ListLit(x) if x.type_name.is_none() => Some(&x.items),
        _ => None,
    }
}

/// The first part of `row` that is no value written out.
fn not_literal(row: &Node) -> Option<&Node> {
    let number = |x: &Node| matches!(x.kind, NodeKind::IntLit(_) | NodeKind::FloatLit(_));
    match &row.kind {
        NodeKind::StringLit(_) => None,
        NodeKind::Unary(x) if x.op.0 == "-" && number(&x.right) => None,
        NodeKind::TypeIdent(x) if matches!(&*x.name, "True" | "False") => None,
        NodeKind::TupleLit(x) => x.items.iter().find_map(not_literal),
        NodeKind::GroupedExpr(x) => not_literal(&x.expr),
        _ => (!number(row)).then_some(row),
    }
}

/// Which part of a row its name is.
enum Column {
    Whole,
    Item(usize),
}

fn column(table: &GroupSubtests) -> Option<Column> {
    let NodeKind::Ident(name) = &table.name.as_ref()?.kind else {
        return None;
    };
    let binds = |x: &Node| match &x.kind {
        NodeKind::IdentPattern(x) => x.name == name.name,
        NodeKind::Ident(x) => x.name == name.name,
        _ => false,
    };
    let pattern = table.pattern.as_deref()?;
    match &pattern.kind {
        NodeKind::TuplePattern(x) => x.patterns.iter().position(binds).map(Column::Item),
        _ => binds(pattern).then_some(Column::Whole),
    }
}

/// What each row of a table is called in the names of its tests.
fn labels(table: &GroupSubtests) -> Vec<String> {
    let column = column(table);
    let rows = rows_of(table).unwrap_or_default().iter().enumerate();
    rows.map(|(i, row)| {
        let cell = match (not_literal(row), &column, &bare(row).kind) {
            (Some(_), ..) => None,
            (_, Some(Column::Item(at)), NodeKind::TupleLit(x)) => x.items.get(*at).map(bare),
            (_, Some(Column::Item(_)), _) => None,
            _ => Some(bare(row)),
        };
        match cell.map(|x| (x, &x.kind)) {
            None => format!("row {i}"),
            Some((_, NodeKind::StringLit(x))) => x.value.to_string(),
            Some((cell, _)) => shown(cell),
        }
    })
    .collect()
}

/// A literal as the name of a test shows it.
fn shown(literal: &Node) -> String {
    match &bare(literal).kind {
        NodeKind::StringLit(x) => quoted(&x.value),
        NodeKind::IntLit(x) => x.value.to_string(),
        NodeKind::FloatLit(x) => float(x.value),
        NodeKind::Unary(x) => format!("-{}", shown(&x.right)),
        NodeKind::TypeIdent(x) => x.name.to_string(),
        NodeKind::TupleLit(x) => {
            let items: Vec<String> = x.items.iter().map(shown).collect();
            format!("({})", items.join(", "))
        }
        _ => "?".into(),
    }
}

fn quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The shortest text that reads back as `value`, with an exponent below
/// 0.0001 and from a million up.
fn float(value: f64) -> String {
    let science = format!("{value:e}");
    let Some((digits, power)) = science.split_once('e') else {
        return science;
    };
    match power.parse::<i32>() {
        Ok(at) if (-4..21).contains(&at) && value.abs() < 1e6 || value == 0.0 => {
            format!("{value:?}")
        }
        Ok(at) => format!("{digits}e{}{:02}", if at < 0 { '-' } else { '+' }, at.abs()),
        Err(_) => science,
    }
}

impl<'a> Rules<'_, 'a> {
    /// Reports what the names and the tables of the file's tests do wrong.
    pub(super) fn tests(&mut self) {
        let mut out = Vec::new();
        walk_tree(self.tree(), &mut |at| {
            if let Some(x) = cast::<TestDecl>(at.shape) {
                if x.name_pos.is_known() && x.name.trim().is_empty() {
                    out.push((x.name_pos, Mistested::EmptyName { group: x.group }));
                }
                if let Some(table) = &x.subtests {
                    self.written_rows(&table.kind, &mut out);
                }
            } else if let Some(x) = cast::<Subtests>(at.shape) {
                if !asserts(at_block(&x.body)) && self.cannot_fail(at_block(&x.body)) {
                    out.push((at.pos(), Mistested::CannotFail));
                }
            }
            true
        });
        self.named_twice(self.tree(), "", &mut HashMap::new(), &mut out);
        for (pos, what) in out {
            self.report(pos, Problem::Mistested(what));
        }
    }

    fn written_rows(&self, table: &GroupSubtests, out: &mut Vec<(Pos, Mistested)>) {
        match rows_of(table) {
            None => out.push((starts_at(&table.rows), Mistested::RowsNotWritten)),
            Some(rows) => out.extend(rows.iter().filter_map(|row| {
                let mut tries = None;
                walk_at(At::node(row), &mut |at| {
                    let is = tries.is_none() && cast::<TryOp>(at.shape).is_some();
                    tries = tries.or(is.then(|| at.pos()));
                    tries.is_none()
                });
                let other = || Some((starts_at(not_literal(row)?), Mistested::RowNotLiteral));
                tries.map(|x| (x, Mistested::RowTries)).or_else(other)
            })),
        }
        if let (Some(name), None) = (&table.name, column(table)) {
            out.push((starts_at(name), Mistested::NotAColumn));
        }
    }

    /// Reports each test that has the name of one before it. A group with a
    /// table names its tests once for each row.
    fn named_twice(
        &self,
        tests: &'a [Node],
        before: &str,
        first: &mut HashMap<String, u32>,
        out: &mut Vec<(Pos, Mistested)>,
    ) {
        for node in tests {
            let NodeKind::TestDecl(x) = &node.kind else {
                continue;
            };
            let Some(body) = &x.body else {
                continue;
            };
            let table: Option<&Syntax<GroupSubtests>> = x.subtests.as_deref();
            let name = format!("{before}{}", x.name);
            let within = match table {
                Some(table) => labels(&table.kind)
                    .into_iter()
                    .map(|label| format!("{name} [{label}] / "))
                    .collect(),
                None if x.group => vec![format!("{name} / ")],
                None => {
                    match first.get(&name) {
                        Some(&line) => {
                            let name = name.into();
                            out.push((x.name_pos, Mistested::Repeated { name, line }));
                        }
                        None => {
                            first.insert(name, node.head.pos.line);
                        }
                    }
                    continue;
                }
            };
            for before in within {
                self.named_twice(&body.kind.stmts, &before, first, out);
            }
        }
    }

    /// Whether what a row ends with is never what an assertion fails with.
    fn cannot_fail(&self, at: At<'a>) -> bool {
        use nomi_syntax::ast::{Block, Case, ExprStmt, If};
        if let Some(x) = cast::<Block>(at.shape) {
            return x.stmts.last().is_none_or(|x| self.cannot_fail(At::node(x)));
        }
        if let Some(x) = cast::<ExprStmt>(at.shape) {
            return self.cannot_fail(At::node(&x.expr));
        }
        if let Some(x) = cast::<If>(at.shape) {
            let other = x.otherwise.as_deref();
            return self.cannot_fail(at_block(&x.then))
                && other.is_none_or(|x| self.cannot_fail(At::node(x)));
        }
        if let Some(x) = cast::<Case>(at.shape) {
            let mut arms = x.branches.iter();
            return arms.all(|x| self.cannot_fail(At::node(&x.kind.body)));
        }
        let program = self.program();
        let ty = at
            .head()
            .and_then(|x| program.values.get(&(self.file, x.id)));
        let Some(&ty) = ty else {
            return !is_value(at);
        };
        if let TypeKind::Param(_) | TypeKind::Var(_) | TypeKind::Unknown = program.types.kind(ty) {
            return false;
        }
        match program.types.as_named(ty) {
            Some((decl, &[_, error])) if program.known.is(decl, Item::Result) => {
                !program.is_item(error, Item::AssertionFailure)
            }
            Some((decl, _)) => !program.known.is(decl, Item::Infallible),
            None => true,
        }
    }
}

/// Whether `at` fails the row it is in by an assertion of its own.
fn asserts(at: At<'_>) -> bool {
    let mut found = false;
    walk_at(at, &mut |x| {
        found |= cast::<Assertion>(x.shape).is_some();
        found |= cast::<PatternDestructure>(x.shape).is_some();
        let own = cast::<Lambda>(x.shape).is_some()
            || cast::<FuncDef>(x.shape).is_some()
            || cast::<Subtests>(x.shape).is_some();
        !found && !own
    });
    found
}
