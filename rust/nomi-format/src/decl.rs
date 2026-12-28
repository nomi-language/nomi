//! Declarations, with their doc comments and the tests in those.

use nomi_syntax::ast::{
    AttachedTest, EnumDef, EnumVariant, FuncDef, ImplBlock, ImplConformance, InterfaceDef,
    InterfaceMethod, Node, NodeKind, OnceBinding, Param, StringLit, StructDef, StructField, Syntax,
    TestDecl, Trivia, TypeAlias, TypeDef, TypeExpr, VariantKind, Visibility, WhereConstraint,
};

use crate::align::{Block, Kind, ONCE};
use crate::control::emit_param;
use crate::doc::{cat, concat, group, join, text, Doc, Hard, Nil, WIDTH};
use crate::emit::{
    close_body, emit, emit_binding, emit_block, emit_members, emit_name, emit_setup,
    emit_statements, emit_string_node, emit_value_after, emit_with_trivia, is_import,
    leading_comments, measured, statement_sequence, subtests_header, wants_blank_between,
    with_trivia_parts, Leading, Statement,
};
use crate::layout::render;
use crate::list::{any_comments, around, keeps_broken_lines, same_line_comment, List};
use crate::pattern::emit_pattern;
use crate::tree::{body, comments, has_comment, has_leading_blank, is_blank, is_comment, Body};
use crate::types::{conjunction, emit_fields, type_doc, type_params};

pub(crate) fn emit_decl(n: &Node) -> Doc<'_> {
    match &n.kind {
        NodeKind::FuncDef(v) => emit_func(n, v),
        NodeKind::StructDef(v) => emit_struct(v),
        NodeKind::EnumDef(v) => emit_enum(v),
        NodeKind::TypeDef(v) => emit_type(v),
        NodeKind::TypeAlias(v) => emit_alias(v),
        NodeKind::InterfaceDef(v) => emit_interface(v),
        NodeKind::ImplBlock(v) => emit_impl(v),
        NodeKind::ImplConformance(v) => emit_conformance(v),
        NodeKind::OnceBinding(v) => emit_once(v),
        NodeKind::ExternFunc(v) => cat![
            docs(&v.doc, &v.attached_tests),
            visibility(v.visibility),
            "host fn ",
            &*v.name,
            type_params(&v.type_params, false),
            params(n.head.pos.line, &v.params, &v.params_end_trivia),
            return_type(v.return_type_expr.as_deref()),
            where_clause(&v.where_clauses),
        ],
        NodeKind::ExternType(v) => cat![
            docs(&v.doc, &v.attached_tests),
            visibility(v.visibility),
            "host type ",
            &*v.name,
            type_params(&v.type_params, false),
            where_clause(&v.where_clauses),
            emit_members(items(Vec::new(), &v.items), &v.end_trivia),
        ],
        NodeKind::KeywordDecl(v) => {
            let params = if v.has_params {
                params(n.head.pos.line, &v.params, &v.params_end_trivia)
            } else {
                Nil
            };
            let body = v
                .body
                .as_deref()
                .map(|body| cat![" ", &*v.body_tag, emit_string_node(body)]);
            cat![
                docs(&v.doc, &[]),
                visibility(v.visibility),
                &*v.keyword,
                " ",
                &*v.name,
                params,
                return_type(v.return_type_expr.as_deref()),
                body.unwrap_or(Nil),
            ]
        }
        NodeKind::EmbedDecl(v) => {
            let body: Option<&Syntax<StringLit>> = v.body.as_deref();
            cat![
                docs(&v.doc, &[]),
                visibility(v.visibility),
                "embed ",
                &*v.name,
                " ",
                body.map_or(Nil, emit_string_node),
            ]
        }
        _ => Nil,
    }
}

fn visibility<'a>(v: Visibility) -> Doc<'a> {
    text(match v {
        Visibility::Internal => "",
        Visibility::Public => "pub ",
        Visibility::Private => "private ",
    })
}

fn opaque<'a>(is_opaque: bool) -> Doc<'a> {
    text(if is_opaque { "opaque " } else { "" })
}

/// The lines of a doc comment.
pub(crate) fn doc_comment(doc: &str) -> impl Iterator<Item = Doc<'_>> {
    let lines = (!doc.is_empty()).then(|| doc.split('\n'));
    let line = |line: &str| match line {
        "" => text("///"),
        _ => text(format!("/// {line}")),
    };
    lines
        .into_iter()
        .flatten()
        .flat_map(move |s| [line(s), Hard])
}

/// The doc comment of a declaration and the tests in it.
fn docs<'a>(doc: &'a str, tests: &'a [Syntax<AttachedTest>]) -> Doc<'a> {
    // The tree has the text after a test in the declaration's doc too.
    let after: Vec<&str> = tests
        .iter()
        .map(|t| &*t.kind.doc_after)
        .filter(|doc| !doc.is_empty())
        .collect();
    let after = after.join("\n");
    let before = match doc.strip_suffix(&after) {
        Some(before) if before.is_empty() || after.is_empty() => before,
        Some(before) => before.strip_suffix('\n').unwrap_or(doc),
        None => doc,
    };
    let text_lines = before.trim_end_matches('\n');
    // A doc of blank lines alone has one more than it has line breaks.
    let mut blanks = before.len() - text_lines.len();
    if text_lines.is_empty() && !before.is_empty() {
        blanks += 1;
    }
    let mut parts: Vec<Doc> = doc_comment(text_lines).collect();
    for _ in 0..blanks {
        parts.extend([text("//"), Hard]);
    }
    for (i, test) in tests.iter().enumerate() {
        parts.push(emit_attached(&test.kind));
        parts.push(Hard);
        after_attached(test, i + 1 < tests.len(), &mut parts);
    }
    concat(parts)
}

/// A test in a doc comment. Its body is laid out as a file's is, and then
/// each line is prefixed.
fn emit_attached(test: &AttachedTest) -> Doc<'_> {
    let body = render(&emit_statements(&test.body.kind.stmts, false), WIDTH);
    let body = body.strip_suffix('\n').unwrap_or(&body);
    let mut lines = Vec::new();
    if !body.is_empty() {
        let text_from = body.trim_start_matches('\n');
        lines.extend(std::iter::repeat_n(
            text("//"),
            body.len() - text_from.len(),
        ));
        lines.extend(text_from.split('\n').map(|line| match line {
            "" => text("//!"),
            _ => text(format!("//! {line}")),
        }));
    }
    let blanks = test.trailing_prompt_blanks as usize;
    lines.extend(std::iter::repeat_n(text("//"), blanks));
    join(&Hard, lines)
}

/// What stands between a test and the next, or the declaration.
fn after_attached<'a>(test: &'a Syntax<AttachedTest>, more: bool, out: &mut Vec<Doc<'a>>) {
    let after = &test.kind.after;
    if after.is_empty() {
        out.extend(doc_comment(&test.kind.doc_after));
        out.extend(leading_comments(&test.head.comments().leading));
        return;
    }
    // The blank lines after the last text are `//`, and those between texts
    // are `///`.
    let texts = after
        .iter()
        .rposition(|a| a.is_doc && !a.doc.is_empty())
        .map_or(0, |i| i + 1);
    for (i, item) in after.iter().enumerate() {
        if !item.is_doc {
            out.extend(leading_comments(&item.trivia));
        } else if !item.doc.is_empty() {
            out.extend(doc_comment(&item.doc));
        } else {
            let blank = if more || i >= texts { "//" } else { "///" };
            out.extend([text(blank), Hard]);
        }
    }
}

fn emit_func<'a>(n: &'a Node, v: &'a FuncDef) -> Doc<'a> {
    cat![
        docs(&v.doc, &v.attached_tests),
        if v.export { "export " } else { "" },
        visibility(v.visibility),
        "fn ",
        &*v.name,
        type_params(&v.type_params, true),
        params(n.head.pos.line, &v.params, &v.params_end_trivia),
        return_type(v.return_type_expr.as_deref()),
        where_clause(&v.where_clauses),
        v.body.as_deref().map_or(Nil, |b| emit_block(body(b))),
    ]
}

/// The parameters of a function whose name is on line `open`.
fn params<'a>(open: u32, params: &'a [Param], end: &'a [Trivia]) -> Doc<'a> {
    let block = Block::new(Kind::Values);
    // The type of a parameter with a name is a column.
    let docs: Vec<Doc> = params.iter().map(|p| emit_param(p, block.item())).collect();
    let around = around(params.iter().map(|p| &p.comments));
    let commented = any_comments(&around) || has_comment(end);
    let first = params.first().map_or(0, |p| p.pos.line);
    let broken = keeps_broken_lines(open, first, &docs);
    let list = List::new("(", ")", docs);
    if commented {
        list.commented(around, end)
    } else if broken {
        list.broken()
    } else {
        list
    }
    .doc()
}

fn return_type(ty: Option<&TypeExpr>) -> Doc<'_> {
    ty.map_or(Nil, |ty| cat![" -> ", type_doc(ty)])
}

fn where_clause(clauses: &[WhereConstraint]) -> Doc<'_> {
    if clauses.is_empty() {
        return Nil;
    }
    let clauses = clauses.iter().map(|c| {
        let colon = if c.bounds.is_empty() { "" } else { ": " };
        cat![&*c.name, colon, conjunction(&c.bounds)]
    });
    cat![" where ", join(&text(", "), clauses.collect())]
}

/// `head`, a field's name and type, and the field's default.
pub(crate) fn emit_field_value<'a>(f: &'a StructField, head: Doc<'a>) -> Doc<'a> {
    match f.default.as_deref() {
        Some(default) => emit_value_after(cat![head, " ="], Nil, default),
        None => head,
    }
}

fn emit_struct(v: &StructDef) -> Doc<'_> {
    let block = Block::new(Kind::Fields);
    let fields = v.fields.iter().map(|f| {
        let f = &f.kind;
        let item = block.item();
        let ty = f.type_annotation.as_deref();
        let ty = ty.map_or(Nil, |ty| cat![": ", item.column(0), type_doc(ty)]);
        let field = item.wrap(emit_field_value(f, cat![&*f.name, ty]));
        member(&f.leading_comments, &f.doc, field, &f.trailing)
    });
    let mut members: Vec<Doc> = fields.collect();
    members.extend(rule(
        &members,
        v.rule.as_deref(),
        &v.rule_leading,
        &v.rule_trailing,
    ));
    cat![
        docs(&v.doc, &v.attached_tests),
        visibility(v.visibility),
        opaque(v.opaque),
        "struct ",
        &*v.name,
        type_params(&v.type_params, false),
        where_clause(&v.where_clauses),
        emit_members(items(members, &v.items), &v.end_trivia),
    ]
}

/// A field or a variant between its comments.
fn member<'a>(
    leading: &'a [Trivia],
    doc: &'a str,
    member: Doc<'a>,
    trailing: &'a [Trivia],
) -> Doc<'a> {
    let above = leading_comments(leading).chain(doc_comment(doc));
    let after = comments(trailing).map(same_line_comment);
    concat(above.chain([member]).chain(after).collect())
}

/// The `when` rule of a type, below its `fields`.
fn rule<'a>(
    fields: &[Doc],
    rule: Option<&'a Node>,
    leading: &'a [Trivia],
    trailing: &'a [Trivia],
) -> Option<Doc<'a>> {
    let rule = cat!["when ", emit(rule?)];
    let blanks = leading.iter().take_while(|t| is_blank(t)).count();
    let rule = member(&leading[blanks..], "", rule, trailing);
    Some(if fields.is_empty() {
        rule
    } else {
        cat![Hard, rule]
    })
}

/// `members` and the functions below them, each after a blank line.
fn items<'a>(mut members: Vec<Doc<'a>>, items: &'a [Node]) -> Vec<Doc<'a>> {
    for (i, item) in items.iter().enumerate() {
        let apart = match i.checked_sub(1) {
            None => !members.is_empty(),
            Some(prev) => wants_blank_between(&items[prev], item),
        };
        let doc = emit_with_trivia(item);
        members.push(if apart && !has_leading_blank(&item.head) {
            cat![Hard, doc]
        } else {
            doc
        });
    }
    members
}

fn emit_variant(v: &EnumVariant) -> Doc<'_> {
    match v.kind {
        VariantKind::Bare => text(&*v.name),
        VariantKind::Positional => {
            let ty = v.data_type_expr.as_deref();
            cat![&*v.name, " ", ty.map_or(Nil, type_doc)]
        }
        VariantKind::Struct => cat![&*v.name, " ", emit_fields(&v.fields, &v.end_trivia)],
        VariantKind::Embedded => {
            let ty = v.embedded_type_expr.as_deref();
            cat!["embeds ", ty.map_or(Nil, type_doc)]
        }
    }
}

fn emit_enum(v: &EnumDef) -> Doc<'_> {
    let variants = v.variants.iter().map(|v| {
        let v = &v.kind;
        member(&v.leading_comments, &v.doc, emit_variant(v), &v.trailing)
    });
    cat![
        docs(&v.doc, &v.attached_tests),
        visibility(v.visibility),
        opaque(v.opaque),
        "enum ",
        &*v.name,
        type_params(&v.type_params, false),
        where_clause(&v.where_clauses),
        emit_members(items(variants.collect(), &v.items), &v.end_trivia),
    ]
}

fn emit_type(v: &TypeDef) -> Doc<'_> {
    let inner = v.inner_type_expr.as_deref();
    let more = v.more_parents.iter().map(|ty| cat![" and ", type_doc(ty)]);
    let rule = rule(&[], v.rule.as_deref(), &v.rule_leading, &v.rule_trailing);
    cat![
        docs(&v.doc, &v.attached_tests),
        visibility(v.visibility),
        opaque(v.opaque),
        if v.subtype { "subtype " } else { "type " },
        &*v.name,
        type_params(&v.type_params, false),
        inner.map_or(Nil, |ty| cat![" ", type_doc(ty)]),
        concat(more.collect()),
        where_clause(&v.where_clauses),
        emit_members(items(rule.into_iter().collect(), &v.items), &v.end_trivia),
    ]
}

fn emit_alias(v: &TypeAlias) -> Doc<'_> {
    let target = if v.bounds.is_empty() {
        v.target_type_expr.as_deref().map_or(Nil, type_doc)
    } else {
        conjunction(&v.bounds)
    };
    cat![
        docs(&v.doc, &v.attached_tests),
        visibility(v.visibility),
        "typealias ",
        &*v.name,
        type_params(&v.type_params, false),
        " ",
        target,
        where_clause(&v.where_clauses),
    ]
}

fn emit_method(m: &Syntax<InterfaceMethod>) -> Doc<'_> {
    let v = &m.kind;
    let c = m.head.comments();
    // One with a body may stand apart from the one above it.
    let leading = c
        .leading
        .iter()
        .filter(|t| v.body.is_some() || is_comment(t));
    let signature = cat![
        if v.open { "open " } else { "" },
        if v.is_extern { "host " } else { "" },
        "fn ",
        &*v.name,
        type_params(&v.type_params, false),
        params(m.head.span.start.line, &v.params, &v.params_end_trivia),
        return_type(v.return_type_expr.as_deref()),
        where_clause(&v.where_clauses),
    ];
    let body = v.body.as_deref().and_then(Body::of).map_or(Nil, emit_block);
    let above = leading_comments(leading).chain(doc_comment(&v.doc));
    let after = comments(&c.trailing).map(same_line_comment);
    concat(above.chain([signature, body]).chain(after).collect())
}

fn emit_interface(v: &InterfaceDef) -> Doc<'_> {
    let methods = v.methods.iter().enumerate().map(|(i, m)| {
        if i > 0 && m.kind.body.is_some() && !has_leading_blank(&m.head) {
            cat![Hard, emit_method(m)]
        } else {
            emit_method(m)
        }
    });
    cat![
        docs(&v.doc, &v.attached_tests),
        visibility(v.visibility),
        "interface ",
        &*v.name,
        type_params(&v.type_params, false),
        where_clause(&v.where_clauses),
        emit_members(methods.collect(), &v.end_trivia),
    ]
}

fn emit_impl(v: &ImplBlock) -> Doc<'_> {
    let types = [v.interface.as_deref(), v.receiver.as_deref()];
    let types = types.into_iter().flatten().map(type_doc).collect();
    cat![
        docs(&v.doc, &v.attached_tests),
        "impl",
        type_params(&v.generics, false),
        " ",
        join(&text(" for "), types),
        where_clause(&v.where_clauses),
        emit_members(items(Vec::new(), &v.items), &v.end_trivia),
    ]
}

fn emit_conformance(v: &ImplConformance) -> Doc<'_> {
    let docs = docs(&v.doc, &v.attached_tests);
    let clause = where_clause(&v.where_clauses);
    if !v.derive {
        let interface = v.interface.as_deref().map_or(Nil, type_doc);
        return cat![docs, "impl ", interface, clause];
    }
    let interfaces = v.interfaces.iter().map(|ty| render(&type_doc(ty), WIDTH));
    let receiver = v.receiver.as_deref();
    let options = v.options.as_deref();
    cat![
        docs,
        "derive",
        type_params(&v.generics, false),
        " ",
        interfaces.collect::<Vec<_>>().join(", "),
        receiver.map_or(Nil, |ty| cat![" for ", type_doc(ty)]),
        options.map_or(Nil, |n| cat![" with ", emit(n)]),
        clause,
    ]
}

fn emit_once(v: &OnceBinding) -> Doc<'_> {
    let item = ONCE.item();
    let ty = v.type_annotation.as_deref();
    let target = cat![
        visibility(v.visibility),
        "once ",
        &*v.name,
        ty.map_or(Nil, |ty| cat![": ", type_doc(ty)]),
        item.column(0),
    ];
    cat![
        docs(&v.doc, &v.attached_tests),
        item.wrap(emit_binding(target, &v.value))
    ]
}

/// A line of a group of tests. The clock, the boot and the setup are first,
/// in the order they run, wherever the source has them.
struct Line<'a> {
    /// The line without its comments, and what of it is measured.
    doc: Doc<'a>,
    measured: Doc<'a>,
    leading: &'a [Trivia],
    trailing: &'a [Trivia],
    source: u32,
    is_import: bool,
    blank_after: bool,
}

impl<'a> Line<'a> {
    fn new(doc: Doc<'a>, leading: &'a [Trivia], trailing: &'a [Trivia], source: u32) -> Self {
        Line {
            measured: doc.clone(),
            doc,
            leading,
            trailing,
            source,
            is_import: false,
            blank_after: false,
        }
    }

    fn of(doc: Doc<'a>, n: &'a Node, source: u32) -> Self {
        let c = n.head.comments();
        Line::new(doc, &c.leading, &c.trailing, source)
    }
}

pub(crate) fn emit_test(v: &TestDecl) -> Doc<'_> {
    let Some(block) = v.body.as_deref().map(body) else {
        return Nil;
    };
    if !v.group {
        let context = v.context_pattern.as_deref();
        return cat![
            "test ",
            emit_name(&v.name),
            context.map_or(Nil, |p| cat![", ", emit_pattern(p)]),
            emit_block(block)
        ];
    }
    let mut lines = Vec::with_capacity(block.stmts.len() + 3);
    if let Some(clock) = v.clock.as_deref() {
        let doc = group(cat!["clock ", emit(clock)]);
        lines.push(Line {
            blank_after: true,
            ..Line::new(doc, &v.clock_leading, &v.clock_trailing, v.clock_pos.line)
        });
    }
    if let Some(boot) = v.boot.as_deref() {
        let doc = group(cat!["boot ", emit(boot)]);
        lines.push(Line::of(doc, boot, v.boot_pos.line));
    }
    if let Some(setup) = v.setup.as_deref() {
        // The trailing comments of a block that was written are those before
        // its `end`, and of any other setup the one after the line.
        let written = Body::of(setup).is_some_and(|b| b.end.is_known());
        let (end, after) = match &*setup.head.comments().trailing {
            comments if written => (comments, &[][..]),
            comments => (&[][..], comments),
        };
        lines.push(Line {
            trailing: after,
            ..Line::of(emit_setup(setup, end), setup, v.setup_pos.line)
        });
    }
    lines.extend(block.stmts.iter().map(|n| {
        let doc = emit(n);
        Line {
            measured: measured(n, &doc),
            is_import: is_import(n),
            ..Line::of(doc, n, n.head.pos.line)
        }
    }));
    let is_empty = lines.is_empty();
    let statements = statement_sequence(group_statements(lines));
    let Some(subtests) = v.subtests.as_deref() else {
        return cat![
            "group ",
            emit_name(&v.name),
            close_body(is_empty, statements, block.trailing())
        ];
    };
    let rows = &subtests.kind;
    let c = subtests.head.comments();
    let table = cat![
        "subtests ",
        emit(&rows.rows),
        ", ",
        subtests_header(rows.pattern.as_deref(), rows.name.as_deref()),
        close_body(is_empty, statements, &rows.end_trivia)
    ];
    let table = with_trivia_parts(table, Leading::WithoutBlanks.of(&c.leading), &c.trailing);
    cat![
        "group ",
        emit_name(&v.name),
        close_body(false, table, block.trailing())
    ]
}

/// The lines of a group as statements. A blank line the source has above a
/// line stays only when the line before it there is the one before it here,
/// and none stays after the clock, which always has its own.
fn group_statements(lines: Vec<Line<'_>>) -> Vec<Statement<'_>> {
    let before_in_source = |i: usize| {
        let earlier = lines.iter().enumerate();
        let earlier = earlier.filter(|(_, l)| l.source < lines[i].source);
        // The first of those on one line.
        earlier.rev().max_by_key(|(_, l)| l.source).map(|(i, _)| i)
    };
    let kept: Vec<Leading> = (0..lines.len())
        .map(|i| {
            let prev = i.checked_sub(1);
            if prev.is_some_and(|prev| lines[prev].blank_after) {
                Leading::WithoutBlanks
            } else if lines[i].source > 0 && before_in_source(i) != prev {
                Leading::FromComment
            } else {
                Leading::Kept
            }
        })
        .collect();
    lines
        .into_iter()
        .zip(kept)
        .map(|(line, kept)| Statement {
            measured: line.measured,
            has_blank: kept == Leading::Kept && line.leading.first().is_some_and(is_blank),
            full: with_trivia_parts(line.doc, kept.of(line.leading), line.trailing),
            is_import: line.is_import,
            blank_after: line.blank_after,
        })
        .collect()
}
