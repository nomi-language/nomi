//! Imports: their one order and grouping, and how they are written.

use std::collections::{HashMap, HashSet};

use nomi_syntax::ast::{
    Block, FuncDef, Head, If, ImportBlock, ImportStmt, Lambda, Node, NodeKind, StructLit, Syntax,
    TestDecl, Trivia,
};
use nomi_syntax::lexer::lex;
use nomi_syntax::shape::{cast_mut, Field, Shape};
use nomi_syntax::token::TokenKind;

use crate::doc::{
    cat, concat, group, indent, join, line, line_or_empty, text, Doc, Hard, UNBOUNDED,
};
use crate::emit::{end_trivia, is_import, with_trivia_parts, Leading};
use crate::layout::render;
use crate::list::{any_comments, around_nodes, Around, List};
use crate::tree::{has_comment, is_blank, is_comment, name_of};

/// Puts the imports of the file, and of each body in it, in their one form:
/// at the top, one sorted block for each run between comments, with the
/// imports of one file joined.
pub(crate) fn normalize_imports(nodes: &mut Vec<Node>) {
    arrange(nodes);
    for n in nodes {
        normalize_nested(n.kind.inner_mut());
    }
}

/// The kinds of node a body is looked for in. A function in a type's or an
/// `impl`'s body is not reached.
const HOLD_BODIES: &[&str] = &[
    "Ascription",
    "Assertion",
    "Binary",
    "Binding",
    "BindingElse",
    "Call",
    "Case",
    "CaseBranch",
    "ConcurrentBlock",
    "Dbg",
    "Defer",
    "ExprStmt",
    "FieldAccess",
    "GroupedExpr",
    "Is",
    "ListLit",
    "MapLit",
    "NamedArg",
    "PatternBinding",
    "PatternDestructure",
    "Return",
    "Subtests",
    "Tap",
    "Then",
    "TryOp",
    "TupleLit",
    "Unary",
    "Unwrap",
    "With",
];

fn normalize_nested(shape: &mut dyn Shape) {
    let visit = &mut |_: &mut Head, shape: &mut dyn Shape| normalize_nested(shape);
    if let Some(v) = cast_mut::<Block>(shape) {
        move_to_top(&mut v.stmts);
        arrange(&mut v.stmts);
        v.stmts.nodes_mut(visit);
    } else if let Some(v) = cast_mut::<FuncDef>(shape) {
        v.body.nodes_mut(visit);
    } else if let Some(v) = cast_mut::<Lambda>(shape) {
        v.body.nodes_mut(visit);
    } else if let Some(v) = cast_mut::<If>(shape) {
        // The condition is passed over.
        v.then.nodes_mut(visit);
        v.otherwise.nodes_mut(visit);
    } else if let Some(v) = cast_mut::<TestDecl>(shape) {
        v.boot.nodes_mut(visit);
        v.setup.nodes_mut(visit);
        v.body.nodes_mut(visit);
    } else if let Some(v) = cast_mut::<StructLit>(shape) {
        v.spread.nodes_mut(visit);
        v.fields.nodes_mut(visit);
    } else if HOLD_BODIES.contains(&shape.name()) {
        shape.nodes_mut(visit);
    }
}

fn leading(n: &mut Head) -> &mut Vec<Trivia> {
    &mut n.comments_mut().leading
}

/// Drops the blank lines at the start of `trivia`.
fn trim_blanks(trivia: &mut Vec<Trivia>) {
    let blanks = trivia.iter().take_while(|t| is_blank(t)).count();
    trivia.drain(..blanks);
}

/// [`trim_blanks`] for trivia without a comment.
fn trim_bare_blanks(trivia: &mut Vec<Trivia>) {
    if !has_comment(trivia) {
        trim_blanks(trivia);
    }
}

fn move_to_top(stmts: &mut Vec<Node>) {
    let (mut imports, rest): (Vec<Node>, Vec<Node>) =
        std::mem::take(stmts).into_iter().partition(is_import);
    if let (Some(first), false) = (imports.first_mut(), rest.is_empty()) {
        trim_blanks(leading(&mut first.head));
    }
    imports.extend(rest);
    *stmts = imports;
}

/// Combines each run of imports at the top of `nodes`. A comment starts a
/// run.
fn arrange(nodes: &mut Vec<Node>) {
    let end = nodes.iter().take_while(|n| is_import(n)).count();
    if end == 0 {
        return;
    }
    let rest = nodes.split_off(end);
    let mut runs: Vec<Vec<Node>> = Vec::new();
    for n in nodes.drain(..) {
        match runs.last_mut() {
            Some(run) if !has_comment(&n.head.comments().leading) => run.push(n),
            _ => runs.push(vec![n]),
        }
    }
    nodes.extend(runs.into_iter().flat_map(combine));
    sort_within(nodes);
    nodes.extend(rest);
}

/// Sorts the entries of each block and the names of each import.
fn sort_within(nodes: &mut [Node]) {
    for n in nodes {
        match &mut n.kind {
            NodeKind::ImportStmt(v) => sort_names(v),
            NodeKind::ImportBlock(v) => {
                v.entries.sort_by_cached_key(|e| order(&e.kind));
                if let Some(first) = v.entries.first_mut() {
                    trim_blanks(leading(&mut first.head));
                }
                for entry in &mut v.entries {
                    sort_names(&mut entry.kind);
                }
            }
            _ => {}
        }
    }
}

/// Sorts `nodes`, which are all imports, without joining any two of them. A
/// blank line starts another run, and a block keeps its place.
pub(crate) fn sort_runs(nodes: &mut [Node]) {
    sort_within(nodes);
    let starts = |x: &Node| x.head.comments().leading.iter().any(is_blank);
    for run in nodes.chunk_by_mut(|_, next| !starts(next)) {
        let is_one = |x: &Node| matches!(x.kind, NodeKind::ImportStmt(_));
        let places: Vec<usize> = (0..run.len()).filter(|&i| is_one(&run[i])).collect();
        let mut sorted: Vec<Node> = places.iter().map(|&i| run[i].clone()).collect();
        sorted.sort_by_cached_key(|x| match &x.kind {
            NodeKind::ImportStmt(x) => Some(order(x)),
            _ => None,
        });
        for (i, node) in places.into_iter().zip(sorted) {
            run[i] = node;
        }
    }
}

/// Where an import goes among others.
fn order(v: &ImportStmt) -> (bool, bool, String) {
    (v.public, !is_std(v), path_key(v))
}

fn is_std(v: &ImportStmt) -> bool {
    v.module_path.first().is_some_and(|n| name_of(n) == "std")
}

fn path_key(v: &ImportStmt) -> String {
    let names: Vec<&str> = v.module_path.iter().map(name_of).collect();
    names.join("/")
}

/// The names of an import as they are before `as`, sorted.
pub(crate) fn sort_names(v: &mut ImportStmt) {
    let mut aliases = std::mem::take(&mut v.aliases).into_iter();
    let names = std::mem::take(&mut v.names).into_iter();
    let mut both: Vec<_> = names.map(|name| (name, aliases.next().flatten())).collect();
    both.sort_by(|a, b| name_of(&a.0).cmp(name_of(&b.0)));
    (v.names, v.aliases) = both.into_iter().unzip();
}

/// One run of imports as a block of its imports and then one of its
/// `pub import`s. A run of one import is left as it is.
fn combine(mut run: Vec<Node>) -> Vec<Node> {
    if let [only] = &mut *run {
        trim_bare_blanks(leading(&mut only.head));
        return run;
    }
    /// The entries and the comments before the `end` of one block.
    type Part = (Vec<Syntax<ImportStmt>>, Vec<Trivia>);
    let (mut imports, mut exports): (Part, Part) = Default::default();
    let mut header = Vec::new();
    let mut place = Head::default();
    for (i, n) in run.into_iter().enumerate() {
        let Node { mut head, kind } = n;
        let mut above = std::mem::take(leading(&mut head));
        trim_bare_blanks(&mut above);
        // The comments above the run stay above its first block.
        if i == 0 {
            place = Head::new(head.id, head.pos);
            header = std::mem::take(&mut above);
        }
        match kind {
            NodeKind::ImportStmt(v) => {
                *leading(&mut head) = above;
                let part = if v.public { &mut exports } else { &mut imports };
                part.0.push(Syntax { head, kind: *v });
            }
            NodeKind::ImportBlock(mut v) => {
                let mut end = std::mem::take(&mut v.end_trivia);
                let after = &head.comments().trailing;
                let after = after.iter().filter(|t| is_comment(t)).cloned();
                if let Some(first) = v.entries.first_mut() {
                    leading(&mut first.head).splice(0..0, above);
                } else {
                    end.extend(above.into_iter().filter(is_comment));
                }
                // The comment after the block's `end` goes after its last
                // entry, or on a line of its own when that has one.
                match v.entries.last_mut() {
                    Some(last) if !has_comment(&last.head.comments().trailing) => {
                        if head.comments().trailing.iter().any(is_comment) {
                            last.head.comments_mut().trailing.extend(after);
                        }
                    }
                    _ => end.extend(after),
                }
                let part = if v.public { &mut exports } else { &mut imports };
                part.0.extend(v.entries);
                part.1.extend(end);
            }
            _ => {}
        }
    }
    let mut out: Vec<Node> = Vec::new();
    for (public, (entries, end_trivia)) in [(false, imports), (true, exports)] {
        if entries.is_empty() {
            continue;
        }
        let mut head = place.clone();
        if out.is_empty() {
            *leading(&mut head) = std::mem::take(&mut header);
        }
        let kind = ImportBlock {
            entries: join_files(entries),
            public,
            end_trivia,
        };
        out.push(Syntax { head, kind }.up());
    }
    out
}

/// Joins the imports of one file, each to the first of that file. One with
/// a name of its own for the file is left alone, and so is one that cannot
/// be joined.
fn join_files(entries: Vec<Syntax<ImportStmt>>) -> Vec<Syntax<ImportStmt>> {
    let mut out: Vec<Syntax<ImportStmt>> = Vec::new();
    let mut first = HashMap::new();
    for entry in entries {
        if entry.kind.module_alias.is_none() {
            let at = *first.entry(path_key(&entry.kind)).or_insert(out.len());
            if let Some(first) = out.get_mut(at).filter(|first| can_join(first, &entry)) {
                join_import(first, entry);
                continue;
            }
        }
        out.push(entry);
    }
    out
}

/// Whether an import binds its file's own name.
fn binds_file(v: &ImportStmt) -> bool {
    v.include_parent || v.names.is_empty()
}

/// Whether two imports of one file bind no name twice, which is an error
/// that joining them would hide, and one line can hold the comments after
/// them.
fn can_join(a: &Syntax<ImportStmt>, b: &Syntax<ImportStmt>) -> bool {
    if [a, b]
        .iter()
        .all(|n| has_comment(&n.head.comments().trailing))
    {
        return false;
    }
    let mut bound = HashSet::new();
    [&a.kind, &b.kind].into_iter().all(|v| {
        let mut names = v.names.iter().zip(&v.aliases);
        (!binds_file(v) || bound.insert(""))
            && names.all(|(name, alias)| bound.insert(name_of(alias.as_ref().unwrap_or(name))))
    })
}

fn join_import(a: &mut Syntax<ImportStmt>, b: Syntax<ImportStmt>) {
    let binds = binds_file(&a.kind) || binds_file(&b.kind);
    a.kind.names.extend(b.kind.names);
    a.kind.aliases.extend(b.kind.aliases);
    a.kind.include_parent = !a.kind.names.is_empty() && binds;
    let (leading, trailing) = (&b.head.comments().leading, &b.head.comments().trailing);
    if !leading.is_empty() || !trailing.is_empty() {
        let c = a.head.comments_mut();
        c.leading.extend(leading.iter().cloned());
        c.trailing.extend(trailing.iter().cloned());
    }
}

/// Unwraps each block of one entry that has no comment of its own to hold.
pub(crate) fn unwrap_single_blocks(nodes: &mut [Node]) {
    for n in nodes {
        let NodeKind::ImportBlock(v) = &mut n.kind else {
            continue;
        };
        if v.entries.len() != 1
            || has_comment(&v.end_trivia)
            || has_comment(&n.head.comments().trailing)
        {
            continue;
        }
        if let Some(mut entry) = v.entries.pop() {
            let above = std::mem::take(leading(&mut n.head));
            if !above.is_empty() {
                leading(&mut entry.head).splice(0..0, above);
            }
            *n = entry.up();
        }
    }
}

fn keyword(public: bool) -> &'static str {
    if public {
        "pub import"
    } else {
        "import"
    }
}

pub(crate) fn emit_import(v: &ImportStmt) -> Doc<'_> {
    cat![keyword(v.public), " ", emit_body(v)]
}

/// An import without its keyword.
pub(crate) fn emit_body(v: &ImportStmt) -> Doc<'_> {
    let names: Vec<&str> = v.module_path.iter().map(name_of).collect();
    let (file, owners) = names.split_at((v.file_segments as usize).min(names.len()));
    let path = file.join("::");
    if v.names.is_empty() && !v.include_parent {
        return match &v.module_alias {
            Some(alias) => cat![path, " as ", name_of(alias)],
            None => text(path),
        };
    }
    let parent = v.include_parent.then(|| "self".to_string());
    let names = v.names.iter().zip(&v.aliases).map(|(name, alias)| {
        let name = name_of(name);
        match alias {
            Some(alias) => format!("{name} as {}", name_of(alias)),
            None => name.to_string(),
        }
    });
    let items: Vec<String> = parent.into_iter().chain(names).collect();
    let owners = owners.join(".");
    let around = around_nodes(&v.names);
    if any_comments(&around) {
        let owner = if owners.is_empty() { "" } else { "." };
        let parent = v.include_parent.then(Around::default);
        let around = parent.into_iter().chain(around).collect();
        return List::new(
            format!("{path}{owner}{owners}.{{"),
            "}",
            items.into_iter().map(text).collect(),
        )
        .commented(around, &[])
        .doc();
    }
    let aliased = v.aliases.iter().any(Option::is_some);
    let single = items.len() == 1 && !v.include_parent;
    // The names of an owner, or `self` and the names beside it, are one
    // selector and never break.
    let selectors = if owners.is_empty() && !v.include_parent {
        items
    } else if single && !aliased {
        vec![format!("{owners}.{}", items[0])]
    } else {
        let owner = if owners.is_empty() { "" } else { "." };
        vec![format!("{owners}{owner}{{{}}}", items.join(", "))]
    };
    if let [selector] = &*selectors {
        // Without its braces a name with a `.` would read as more of the
        // path.
        let dotted = v.names.first().is_some_and(|n| name_of(n).contains('.'));
        if selector.contains('{') || !dotted {
            return text(format!("{path}.{selector}"));
        }
    }
    let selectors = join(
        &cat![",", line()],
        selectors.into_iter().map(text).collect(),
    );
    group(cat![
        path,
        ".{",
        indent(cat![line_or_empty(), selectors]),
        line_or_empty(),
        "}"
    ])
}

/// A block of imports, one to a line.
pub(crate) fn emit_import_block(v: &ImportBlock) -> Doc<'_> {
    if v.entries.is_empty() && !has_comment(&v.end_trivia) {
        return cat![keyword(v.public), " end"];
    }
    let mut lines = Vec::with_capacity(v.entries.len() * 2 + 1);
    for (i, entry) in v.entries.iter().enumerate() {
        let c = entry.head.comments();
        // After a path that ends in a word that continues the line the lexer
        // reads no blank line, so none is written.
        let drops_blank =
            i > 0 && c.leading.iter().any(is_blank) && !ends_line(&v.entries[i - 1].kind);
        let above = if drops_blank {
            Leading::WithoutBlanks
        } else {
            Leading::Kept
        };
        lines.push(Hard);
        lines.push(with_trivia_parts(
            emit_body(&entry.kind),
            above.of(&c.leading),
            &c.trailing,
        ));
    }
    lines.push(end_trivia(&v.end_trivia));
    cat![keyword(v.public), indent(concat(lines)), Hard, "end"]
}

/// Whether the lexer ends a statement after an entry.
fn ends_line(v: &ImportStmt) -> bool {
    let source = render(&emit_body(v), UNBOUNDED) + "\n\nx";
    lex(source.as_bytes())
        .iter()
        .any(|t| t.kind == TokenKind::BlankLine)
}
