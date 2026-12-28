//! The tests of the file a program starts in: which there are, what each is
//! called, and what its groups do before it. The text says all of it.

use nomi_build::input::*;
use nomi_check::scope::head_name;
use nomi_syntax::ast::{
    self, AttachedTest, Block, GroupSubtests, Node, NodeKind, Syntax, TestDecl,
};

use crate::texts::ungrouped;
use crate::world::World;

/// The row of a group's table that a test runs under.
#[derive(Clone, Copy)]
pub struct Row<'a> {
    pub table: &'a Syntax<GroupSubtests>,
    pub value: &'a Node,
}

/// What a test runs, or what a group gives its `boot`.
#[derive(Clone, Copy)]
pub enum Runs<'a> {
    Block(&'a Syntax<Block>),
    Value(&'a Node),
}

/// Where a test is, by the lines of its file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Place {
    pub line: u32,
    /// The last line that a selection finds the test by: its first, but for a
    /// test in a comment.
    pub through: u32,
    pub last: u32,
    /// The line of each group around it, and of the group's table.
    pub groups: Vec<u32>,
}

/// The tests in `tree` in the order it has them, by name.
pub fn listed(tree: &[Node]) -> Vec<(String, Place)> {
    let (tests, _) = of(tree);
    tests.into_iter().map(|x| (x.name, x.at)).collect()
}

/// The tests that are on `line`, or on the next one, or else those of the
/// group that starts there.
pub fn on_line(all: Vec<(String, Place)>, line: i64) -> Vec<(String, Place)> {
    for line in [line, line.saturating_add(1)] {
        let is_on =
            |x: &&(String, Place)| i64::from(x.1.line) <= line && line <= i64::from(x.1.through);
        let of_group = |x: &&(String, Place)| x.1.groups.iter().any(|x| i64::from(*x) == line);
        for found in [
            all.iter().filter(is_on).cloned().collect::<Vec<_>>(),
            all.iter().filter(of_group).cloned().collect(),
        ] {
            if !found.is_empty() {
                return found;
            }
        }
    }
    Vec::new()
}

/// The line nearest to `line` that a test or a group starts on.
pub fn nearest(all: &[(String, Place)], line: i64) -> Option<u32> {
    let places = all.iter();
    let lines = places.flat_map(|x| std::iter::once(x.1.line).chain(x.1.groups.iter().copied()));
    lines.min_by_key(|&x| (i64::from(x).abs_diff(line), x))
}

/// Whether `tree` declares a test.
pub fn declares(tree: &[Node]) -> bool {
    use nomi_syntax::shape::{cast, walk, Field};
    let mut found = false;
    for node in tree {
        walk(node.view(), &mut |_, shape| {
            found |= cast::<TestDecl>(shape).is_some() || cast::<AttachedTest>(shape).is_some();
            !found
        });
    }
    found
}

#[derive(Clone)]
pub struct Case<'a> {
    pub name: String,
    pub at: Place,
    pub runs: Runs<'a>,
    /// The `setup` of each group around it, the outermost first.
    pub setups: Vec<&'a Node>,
    pub row: Option<Row<'a>>,
    pub context: Option<&'a Node>,
    /// It is in the comment of a declaration.
    pub in_comment: bool,
    virtual_clock: bool,
    /// The innermost group's `boot`, and the place of what it is given among
    /// the startups.
    boot: Option<(&'a TestDecl, &'a Node, u32)>,
}

impl Case<'_> {
    pub fn head(&self, world: &World<'_>) -> Result<TestHead> {
        let boot = match self.boot {
            None => None,
            Some((group, call, startup)) => {
                let func = world.called(world.entry_file(), call)?;
                Some(TestBoot {
                    func,
                    startup,
                    line: group.boot_pos.line,
                    text: format!("boot {}", nomi_format::render_node(call)).into(),
                })
            }
        };
        Ok(TestHead {
            name: (&*self.name).into(),
            virtual_clock: self.virtual_clock,
            boot,
        })
    }
}

/// The tests in `tree` in the order it has them, and what its groups give
/// their `boot`.
pub fn of<'a>(tree: &'a [Node]) -> (Vec<Case<'a>>, Vec<Case<'a>>) {
    let (mut out, mut startups) = (Vec::new(), Vec::new());
    for node in tree {
        let (own, name, tests) = attached(node);
        add(tests, own, "", &mut out);
        let items = match &node.kind {
            NodeKind::ImplBlock(x) => &x.items[..],
            NodeKind::StructDef(x) => &x.items,
            NodeKind::EnumDef(x) => &x.items,
            NodeKind::TypeDef(x) => &x.items,
            NodeKind::ExternType(x) => &x.items,
            _ => &[],
        };
        for item in items {
            let (own, _, tests) = attached(item);
            add(tests, own, &name, &mut out);
        }
        if let NodeKind::TestDecl(test) = &node.kind {
            let around = Case {
                name: String::new(),
                at: Place::default(),
                runs: Runs::Value(node),
                setups: Vec::new(),
                row: None,
                context: None,
                in_comment: false,
                virtual_clock: false,
                boot: None,
            };
            in_group(test, node.head.pos.line, &around, &mut out, &mut startups);
        }
    }
    let holds = |x: &Case<'_>| match x.runs {
        Runs::Block(block) => !block.kind.stmts.is_empty(),
        Runs::Value(_) => true,
    };
    out.retain(holds);
    (out, startups)
}

/// What a declaration's tests are named by, the type its functions' are, and
/// the tests in its comment.
fn attached(node: &Node) -> (&str, String, &[Syntax<AttachedTest>]) {
    let (own, of, tests): (&str, &str, &[_]) = match &node.kind {
        NodeKind::FuncDef(x) => (&x.name, "", &x.attached_tests),
        NodeKind::ExternFunc(x) => (&x.name, "", &x.attached_tests),
        NodeKind::StructDef(x) => (&x.name, &x.name, &x.attached_tests),
        NodeKind::EnumDef(x) => (&x.name, &x.name, &x.attached_tests),
        NodeKind::TypeDef(x) => (&x.name, &x.name, &x.attached_tests),
        NodeKind::ExternType(x) => (&x.name, &x.name, &x.attached_tests),
        NodeKind::TypeAlias(x) => (&x.name, "", &x.attached_tests),
        NodeKind::InterfaceDef(x) => (&x.name, "", &x.attached_tests),
        NodeKind::OnceBinding(x) => (&x.name, "", &x.attached_tests),
        NodeKind::ImplConformance(x) => ("impl", "", &x.attached_tests),
        NodeKind::ImplBlock(x) => {
            let receiver = x.receiver.as_deref().and_then(head_name);
            let receiver = receiver.map_or_else(String::new, |x| x.1);
            return ("impl", receiver, &x.attached_tests);
        }
        _ => ("declaration", "", &[][..]),
    };
    (own, of.to_string(), tests)
}

fn add<'a>(tests: &'a [Syntax<AttachedTest>], own: &str, of: &str, out: &mut Vec<Case<'a>>) {
    for test in tests {
        let owner = match of.is_empty() {
            true => own.to_string(),
            false => format!("{of}.{own}"),
        };
        let (first, last) = (test.head.pos.line, test.kind.end.line);
        let lines = match last > first {
            true => format!("lines {first}-{last}"),
            false => format!("line {first}"),
        };
        out.push(Case {
            name: format!("{owner} //! test {lines}"),
            at: Place {
                line: first,
                through: last.max(first),
                last: last.max(first),
                groups: Vec::new(),
            },
            runs: Runs::Block(&test.kind.body),
            setups: Vec::new(),
            row: None,
            context: None,
            in_comment: true,
            virtual_clock: false,
            boot: None,
        });
    }
}

/// The tests of `test`, which is on `line`: itself, or a group's.
fn in_group<'a>(
    test: &'a TestDecl,
    line: u32,
    around: &Case<'a>,
    out: &mut Vec<Case<'a>>,
    startups: &mut Vec<Case<'a>>,
) {
    let named = |name: &str| match around.name.is_empty() {
        true => name.to_string(),
        false => format!("{} / {name}", around.name),
    };
    let Some(body) = test.body.as_deref() else {
        return;
    };
    if !test.group {
        out.push(Case {
            name: named(&test.name),
            at: Place {
                line,
                through: line,
                last: body.kind.end.line.max(line),
                groups: around.at.groups.clone(),
            },
            runs: Runs::Block(body),
            context: test.context_pattern.as_deref(),
            ..around.clone()
        });
        return;
    }
    let mut inner = around.clone();
    inner.at.groups.push(line);
    let table = test.subtests.as_deref();
    inner.at.groups.extend(table.map(|x| x.head.pos.line));
    inner.setups.extend(test.setup.as_deref());
    if let Some(clock) = test.clock.as_deref() {
        inner.virtual_clock = match &clock.kind {
            NodeKind::DotVariant(x) => &*x.name == "Virtual",
            NodeKind::FieldAccess(x) => &*x.field.kind.name == "Virtual",
            _ => false,
        };
    }
    let rows: Vec<(String, Option<Row<'a>>)> = match table {
        None => vec![(named(&test.name), inner.row)],
        Some(table) => labels(&table.kind)
            .into_iter()
            .map(|(label, value)| {
                let name = named(&format!("{} [{label}]", test.name));
                (name, Some(Row { table, value }))
            })
            .collect(),
    };
    for (name, row) in rows {
        let mut inner = Case {
            name,
            row,
            ..inner.clone()
        };
        if let Some(boot) = test.boot.as_deref() {
            if let NodeKind::Call(call) = &boot.kind {
                if let Some(given) = call.args.first() {
                    inner.boot = Some((test, boot, startups.len() as u32));
                    startups.push(Case {
                        runs: Runs::Value(given),
                        ..inner.clone()
                    });
                }
            }
        }
        for stmt in &body.kind.stmts {
            if let NodeKind::TestDecl(test) = &stmt.kind {
                in_group(test, stmt.head.pos.line, &inner, out, startups);
            }
        }
    }
}

/// Each row of a group's table with what its tests are named by: the column
/// that the table's name reads, or the whole row.
fn labels(table: &GroupSubtests) -> Vec<(String, &Node)> {
    let NodeKind::ListLit(list) = &ungrouped(&table.rows).kind else {
        return Vec::new();
    };
    let name = match table.name.as_deref().map(|x| &x.kind) {
        Some(NodeKind::Ident(x)) => Some(&x.name),
        _ => None,
    };
    let column = name.and_then(|name| match &table.pattern.as_deref()?.kind {
        NodeKind::TuplePattern(x) => x.patterns.iter().position(|x| match &x.kind {
            NodeKind::IdentPattern(x) => x.name == *name,
            _ => false,
        }),
        _ => None,
    });
    let label = |row: &Node| {
        let mut cell = ungrouped(row);
        if let (Some(column), NodeKind::TupleLit(x)) = (column, &cell.kind) {
            cell = x.items.get(column).map_or(cell, ungrouped);
        }
        match &cell.kind {
            NodeKind::StringLit(x) => x.value.to_string(),
            _ => literal(cell),
        }
    };
    list.items.iter().map(|x| (label(x), x)).collect()
}

/// A literal row as the report of a failure writes its value.
fn literal(node: &Node) -> String {
    match &ungrouped(node).kind {
        NodeKind::StringLit(x) => {
            let mut out = String::from("\"");
            for c in x.value.chars() {
                match c {
                    '"' => out.push_str("\\\""),
                    '\\' => out.push_str("\\\\"),
                    '\n' => out.push_str("\\n"),
                    '\t' => out.push_str("\\t"),
                    '\r' => out.push_str("\\r"),
                    c => out.push(c),
                }
            }
            out + "\""
        }
        NodeKind::IntLit(x) => x.value.to_string(),
        NodeKind::FloatLit(x) => nomi_num::float::format_float(x.value),
        NodeKind::Unary(x) => format!("-{}", literal(&x.right)),
        NodeKind::TypeIdent(x) => x.name.to_string(),
        NodeKind::TupleLit(x) => {
            let items: Vec<String> = x.items.iter().map(literal).collect();
            format!("({})", items.join(", "))
        }
        _ => "?".into(),
    }
}

/// The first value that a `return` in `node` answers for it.
pub fn returned(node: &Node) -> Option<&Node> {
    returns_in(node).into_iter().flatten().next()
}

/// The value of each `return` in `node` that is for it.
pub fn returns_in(node: &Node) -> Vec<Option<&Node>> {
    use nomi_syntax::shape::{cast, walk, Field};
    let mut out = Vec::new();
    walk(node.view(), &mut |_, shape| {
        if let Some(x) = cast::<ast::Return>(shape) {
            out.push(x.value.as_deref());
        }
        cast::<ast::Lambda>(shape).is_none() && cast::<ast::FuncDef>(shape).is_none()
    });
    out
}
