//! Whether two texts mean the same.

use std::collections::BTreeMap;

use nomi_syntax::ast::{
    AttachedTest, AttachedTestAfter, Binary, CaseBranch, EnumPattern, GroupedExpr, ImportStmt,
    Node, NodeKind, PatternBinding, StringInterp, StringLit, StructFieldVal, StructPatternField,
    Unwrap,
};
use nomi_syntax::lexer::lex;
use nomi_syntax::parser::parse_file;
use nomi_syntax::shape::{cast, Shape, View};
use nomi_syntax::token::TokenKind;

use crate::import::{normalize_imports, unwrap_single_blocks};
use crate::pipe::ends_in_lambda;
use crate::rewrite::rewrite;

/// How `formatted`, what [`crate::format`] writes for `source`, means
/// something else than `source`, when it does. It is what the formatter is
/// held to.
///
/// `formatted` is to parse, and its tree is to be that of `source` with what
/// the formatter changes in one. What does not matter is where things are,
/// blank lines, parentheses, and which node a comment is on. Both texts are to
/// have the same comments. One without text is layout, as a blank line is.
pub fn same_meaning(source: &str, formatted: &str) -> Result<(), String> {
    let parsed = |text: &str| parse_file(&lex(text.as_bytes())).map(|file| file.nodes);
    let mut before = parsed(source).map_err(|e| format!("the source does not parse: {e}"))?;
    normalize_imports(&mut before);
    rewrite(&mut before);
    unwrap_single_blocks(&mut before);
    let after = parsed(formatted).map_err(|e| format!("the formatted text does not parse: {e}"))?;
    let shown = |nodes: &[Node]| Shown::List(nodes.iter().map(of_node).collect());
    if let Err(why) = same(&shown(&before), &shown(&after)) {
        return Err(format!("the syntax tree changed at file{why}"));
    }
    match changed_comments(source, formatted) {
        changed if changed.is_empty() => Ok(()),
        changed => Err(format!("the comments changed: {changed}")),
    }
}

/// What a part of a tree means.
#[derive(PartialEq)]
enum Shown {
    Nothing,
    Leaf(String),
    Of(&'static str, Vec<(&'static str, Shown)>),
    List(Vec<Shown>),
}

/// Where and how `after` is not `before`.
fn same(before: &Shown, after: &Shown) -> Result<(), String> {
    match (before, after) {
        (Shown::Of(x, _), Shown::Of(y, _)) if x != y => Err(format!(": {x} became {y}")),
        (Shown::Of(name, x), Shown::Of(_, y)) => x.iter().zip(y).try_for_each(|(x, y)| {
            let at = |why: String| format!(".{name}.{}{why}", x.0);
            same(&x.1, &y.1).map_err(at)
        }),
        (Shown::List(x), Shown::List(y)) if x.len() != y.len() => {
            Err(format!(": {} elements became {}", x.len(), y.len()))
        }
        (Shown::List(x), Shown::List(y)) => {
            let mut both = x.iter().zip(y).enumerate();
            both.try_for_each(|(i, (x, y))| same(x, y).map_err(|why| format!("[{i}]{why}")))
        }
        _ if before == after => Ok(()),
        _ => Err(format!(": {} became {}", before.brief(), after.brief())),
    }
}

impl Shown {
    fn brief(&self) -> String {
        match self {
            Shown::Nothing => "nothing".into(),
            Shown::Leaf(text) => text.clone(),
            Shown::Of(name, _) => name.to_string(),
            Shown::List(items) => format!("a list of {}", items.len()),
        }
    }
}

fn of_node(node: &Node) -> Shown {
    of_shape(node.kind.inner())
}

fn of_view(view: View) -> Shown {
    match view {
        View::Text(x) => Shown::Leaf(format!("{x:?}")),
        View::Flag(x) => Shown::Leaf(x.to_string()),
        View::Count(x) => Shown::Leaf(x.to_string()),
        View::Number(x) => Shown::Leaf(x.to_string()),
        View::Float(x) => Shown::Leaf(format!("{x:?}")),
        View::Record(shape) | View::Node(_, shape) => of_shape(shape),
        View::List(list) => {
            let mut all = Vec::new();
            list.each(&mut |x| {
                // A comment has no place among what a node means.
                if !matches!(x, View::Trivia(_) | View::Dollar(_)) {
                    all.push(of_view(x));
                }
            });
            Shown::List(all)
        }
        View::Absent | View::Pos(_) | View::Trivia(_) | View::Dollar(_) | View::Comments(_) => {
            Shown::Nothing
        }
    }
}

/// The fields that hold what a text says in another way: doc comments, which
/// are compared with the comments, the columns of things, and whether an `if`
/// is on one line and an import has braces.
const NO_MEANING: &[&str] = &[
    "doc",
    "inline",
    "braced",
    "fn_col",
    "binding_col",
    "body_col",
];

fn of_shape(shape: &dyn Shape) -> Shown {
    if let Some(x) = cast::<GroupedExpr>(shape) {
        return of_node(&x.expr);
    }
    if let Some(x) = cast::<PatternBinding>(shape) {
        // `(a) = v` is `a = v`, and `(_) = v` is `_ = v`.
        let name = match &x.pattern.kind {
            NodeKind::IdentPattern(x) => Some(&*x.name),
            NodeKind::WildcardPattern(_) => Some("_"),
            _ => None,
        };
        if let (Some(name), None) = (name, &x.otherwise) {
            let name = of_view(View::Text(name));
            let fields = [("name", name), ("type_annotation", Shown::Nothing)];
            let value = [("value", of_node(&x.value))];
            return Shown::Of("Binding", fields.into_iter().chain(value).collect());
        }
    }
    let has_source = cast::<StringLit>(shape).is_some()
        || cast::<StringInterp>(shape).is_some()
        || cast::<StructFieldVal>(shape).is_some();
    let mut fields = Vec::new();
    shape.fields(&mut |name, view| {
        let is_source = has_source && name == "source";
        if !is_source && !NO_MEANING.contains(&name) {
            fields.push((name, of_field(shape, name, view)));
        }
    });
    Shown::Of(shape.name(), fields)
}

/// The field `name` of `shape`, whose value is `view`.
fn of_field(shape: &dyn Shape, name: &str, view: View) -> Shown {
    if let Some(x) = cast::<CaseBranch>(shape) {
        if name == "body" {
            return of_arm(&x.body);
        }
    }
    if let Some(x) = cast::<Binary>(shape) {
        if name == "right" && x.op.0 == "|>" {
            return of_stage(&x.right);
        }
    }
    if let Some(x) = cast::<ImportStmt>(shape) {
        // `import "Mod"` and `import Mod` name one file.
        if name == "module_path" {
            let segments = x.module_path.iter().map(|x| match &x.kind {
                NodeKind::Ident(x) => of_view(View::Text(&x.name)),
                NodeKind::TypeIdent(x) => of_view(View::Text(&x.name)),
                _ => of_node(x),
            });
            return Shown::List(segments.collect());
        }
    }
    if let Some(x) = cast::<AttachedTest>(shape) {
        match name {
            "trailing_prompt_blanks" => return Shown::Nothing,
            "after" => return of_after(&x.after),
            _ => {}
        }
    }
    // `Some((n))` binds what `Some(n)` does, and `{x: (n)}` what `{x: n}` does.
    let held = cast::<EnumPattern>(shape).map(|x| (&x.binding, x.payload.as_deref()));
    let field = cast::<StructPatternField>(shape);
    let held = held.or(field.map(|x| (&x.binding, x.pattern.as_deref())));
    if let Some((binding, Some(pattern))) = held {
        if let (true, NodeKind::IdentPattern(x)) = (binding.is_empty(), &pattern.kind) {
            match name {
                "binding" => return of_view(View::Text(&x.name)),
                "payload" | "pattern" => return Shown::Nothing,
                _ => {}
            }
        }
    }
    of_view(view)
}

/// The body of an arm. `p -> e`, and `p ->` with `e` on the line below, are the
/// same arm, and the second is a block when `e` has a comment.
fn of_arm(body: &Node) -> Shown {
    if let NodeKind::Block(block) = &body.kind {
        if let [only] = &block.stmts[..] {
            match &only.kind {
                // The block in a block is a statement of its own.
                NodeKind::ExprStmt(x) if !matches!(x.expr.kind, NodeKind::Block(_)) => {
                    return of_node(&x.expr);
                }
                NodeKind::Break(_)
                | NodeKind::Continue(_)
                | NodeKind::Return(_)
                | NodeKind::Assertion(_) => return of_node(only),
                _ => {}
            }
        }
    }
    of_node(body)
}

/// A stage of a pipe. `x |> (f())` pipes `x` into what `f()` gives, so the
/// parentheses mean something, but for those around a stage that ends in a
/// lambda, which is a value with them and without them.
fn of_stage(stage: &Node) -> Shown {
    let shown = of_node(stage);
    let held = match &stage.kind {
        NodeKind::Unwrap(Unwrap { expr }) => expr,
        _ => stage,
    };
    let mut inside = held;
    while let NodeKind::GroupedExpr(x) = &inside.kind {
        inside = &x.expr;
    }
    match matches!(held.kind, NodeKind::GroupedExpr(_)) && !ends_in_lambda(inside) {
        true => Shown::Of("(a stage in parentheses)", vec![("expr", shown)]),
        false => shown,
    }
}

/// What is between a test in a doc comment and the declaration. A comment
/// without text ends the test's prompt, and so does an empty doc comment with
/// no more doc after it.
fn of_after(after: &[AttachedTestAfter]) -> Shown {
    let has_text = |x: &AttachedTestAfter| match (&x.trivia, x.is_doc) {
        (_, true) => !x.doc.is_empty(),
        (Some(x), _) => !x.text.trim_start_matches("//").trim().is_empty(),
        (None, _) => false,
    };
    let last = after.iter().rposition(|x| x.is_doc && has_text(x));
    let kept = after.iter().enumerate();
    let kept = kept.filter(|(i, x)| has_text(x) || x.is_doc && last.is_some_and(|last| *i < last));
    Shown::List(kept.map(|(_, x)| of_shape(x)).collect())
}

/// Each comment that `formatted` lacks, with the tokens it was between, and
/// each that it has more than `source`.
fn changed_comments(source: &str, formatted: &str) -> String {
    let mut have: BTreeMap<String, usize> = BTreeMap::new();
    for comment in comments(formatted) {
        *have.entry(comment.text).or_default() += 1;
    }
    let mut out = Vec::new();
    for Comment { text, between } in comments(source) {
        match have.get_mut(&text) {
            Some(count) if *count > 0 => *count -= 1,
            _ => out.push(format!("lost {text:?} between {between}")),
        }
    }
    for (text, count) in have {
        out.extend((0..count).map(|_| format!("added {text:?}")));
    }
    out.join("; ")
}

struct Comment {
    text: String,
    between: String,
}

/// The comments of `text` that say something, a doc comment with the slashes.
fn comments(text: &str) -> Vec<Comment> {
    use TokenKind::{BlankLine, Comment as Line, DocComment, Newline};
    let tokens = lex(text.as_bytes());
    let code =
        |x: &&nomi_syntax::token::Token| !matches!(x.kind, Line | DocComment | Newline | BlankLine);
    let mut out = Vec::new();
    for (i, token) in tokens.iter().enumerate() {
        let said = token.text.trim_end_matches([' ', '\t', '\r']);
        let text = match token.kind {
            Line if said != "//" => said.to_string(),
            DocComment if !said.trim().is_empty() => {
                format!("///{}", said.strip_prefix(' ').unwrap_or(said))
            }
            _ => continue,
        };
        let before = tokens[..i].iter().rev().find(code);
        let after = tokens[i..].iter().find(code);
        let shown =
            |x: Option<&nomi_syntax::token::Token>| x.map_or(String::new(), |x| x.text.to_string());
        let between = format!("`{}` and `{}`", shown(before), shown(after));
        out.push(Comment { text, between });
    }
    out
}
