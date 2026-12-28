//! File paths, such as `db::posts`: the lexer's names and `::`s as one token,
//! and the paths a file writes below each of its imports.

use std::borrow::Cow;
use std::collections::BTreeSet;

use super::*;
use crate::shape::{cast, cast_mut, walk, walk_mut, Field, Shape};

/// What joins the segments of a path.
pub const SEPARATOR: &str = "::";

/// `tokens` with each run of names joined by `::` as one [`T::Path`].
pub(super) fn join<'t>(tokens: &'t [Token<'t>]) -> Cow<'t, [Token<'t>]> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        let end = run_end(tokens, i);
        if end == i {
            if !out.is_empty() {
                out.push(tokens[i].clone());
            }
        } else {
            if out.is_empty() {
                out.reserve(tokens.len());
                out.extend_from_slice(&tokens[..i]);
            }
            let text: String = tokens[i..=end].iter().map(|t| &*t.text).collect();
            let mut path = Token::new(T::Path, text, tokens[i].pos);
            path.end = Some(tokens[end].pos.right(tokens[end].text.len()));
            out.push(path);
        }
        i = end + 1;
    }
    if out.is_empty() {
        Cow::Borrowed(tokens)
    } else {
        Cow::Owned(out)
    }
}

/// The last token of the path that starts at `i`, or `i` when none does.
fn run_end(tokens: &[Token], i: usize) -> usize {
    let mut end = i;
    if tokens[i].kind != T::DotDot && !is_path_word(&tokens[i]) {
        return i;
    }
    while let [last, sep, segment, ..] = &tokens[end..] {
        if sep.kind != T::ColonColon
            || !last.touches(sep)
            || !sep.touches(segment)
            || !is_path_word(segment)
        {
            break;
        }
        end += 2;
    }
    end
}

fn is_path_word(t: &Token) -> bool {
    t.kind != T::DotDot && t.kind != T::StringLit && is_import_segment(t)
}

/// Whether `t` can be a segment of an import's path: a name, a word that is
/// reserved elsewhere, or `..`.
pub(super) fn is_import_segment(t: &Token) -> bool {
    match t.kind {
        T::Ident | T::TypeIdent | T::DotDot => true,
        T::Comment | T::DocComment | T::TestPrompt => false,
        _ => {
            t.text
                .starts_with(|c: char| c == '_' || c.is_ascii_alphabetic())
                && t.text
                    .bytes()
                    .all(|b| b == b'_' || b.is_ascii_alphanumeric())
        }
    }
}

/// The segments of the path `t`, or none when it is no path.
pub(super) fn segments(t: &Token) -> Vec<PathSegment> {
    if t.kind != T::Path {
        return Vec::new();
    }
    let mut pos = t.pos;
    t.text
        .split(SEPARATOR)
        .map(|part| {
            let at = pos;
            pos = pos.right(part.len() + SEPARATOR.len());
            PathSegment {
                name: part.into(),
                pos: at,
            }
        })
        .collect()
}

/// Whether `t` can stand before the `.` of a file's member.
pub(super) fn is_qualifier(t: &Token) -> bool {
    matches!(t.kind, T::Ident | T::Path)
}

pub(super) fn stray_separator<X>(t: &Token) -> Parsed<X> {
    fail(t.pos, "`::` joins the lowercase segments of a file's path, with no space around it, as in `std::io` or `db::posts.post_by_id`")
}

pub(super) fn path_alone<X>(t: &Token) -> Parsed<X> {
    let path = &t.text;
    fail(
        t.pos,
        format!("`{path}` is a file, not a value; name one of its members, as in `{path}.name`"),
    )
}

/// Notes on each import of a file, and of a body, the paths written below it.
pub(super) fn note_uses(nodes: &mut [Node]) {
    note_uses_in(nodes);
    let mut visit = |_: &mut Head, shape: &mut dyn Shape| {
        if let Some(block) = cast_mut::<Block>(shape) {
            note_uses_in(&mut block.stmts);
        }
    };
    for node in nodes {
        node.nodes_mut(&mut |head, shape| walk_mut(head, shape, &mut visit));
    }
}

fn note_uses_in(stmts: &mut [Node]) {
    if !imports_of(stmts).any(|import| binding_of(import).is_some()) {
        return;
    }
    let mut uses: BTreeSet<Vec<Text>> = BTreeSet::new();
    let mut note = |path: &[PathSegment]| {
        if path.len() > 1 {
            uses.insert(path.iter().map(|s| s.name.clone()).collect());
        }
    };
    for stmt in stmts.iter() {
        if matches!(
            stmt.kind,
            NodeKind::ImportStmt(_) | NodeKind::ImportBlock(_)
        ) {
            continue;
        }
        walk(stmt.view(), &mut |_, shape| {
            if let Some(path) = cast::<FilePath>(shape) {
                note(&path.segments);
            } else if let Some(ty) = cast::<QualifiedType>(shape) {
                note(&ty.path);
            }
            true
        });
    }
    for import in imports_of(stmts) {
        let Some(name) = binding_of(import) else {
            continue;
        };
        let mut below: Vec<Text> = uses
            .iter()
            .filter(|path| path[0] == name)
            .map(|path| path[1..].join(SEPARATOR).into())
            .collect();
        below.sort();
        import.path_uses = below;
    }
}

/// The imports among `stmts`.
fn imports_of(stmts: &mut [Node]) -> impl Iterator<Item = &mut ImportStmt> {
    stmts.iter_mut().flat_map(|stmt| {
        let (one, many) = match &mut stmt.kind {
            NodeKind::ImportStmt(import) => (Some(&mut **import), None),
            NodeKind::ImportBlock(block) => (None, Some(&mut block.entries)),
            _ => (None, None),
        };
        let many = many.into_iter().flatten().map(|entry| &mut entry.kind);
        one.into_iter().chain(many)
    })
}

/// The name by which `import` binds a file, which a path can start with.
fn binding_of(import: &ImportStmt) -> Option<Text> {
    let last = import.module_path.last()?;
    let is_file = matches!(last.kind, NodeKind::Ident(_));
    if !(import.names.is_empty() || import.include_parent && is_file) {
        return None;
    }
    match &import.module_alias.as_deref().unwrap_or(last).kind {
        NodeKind::Ident(Ident { name }) | NodeKind::TypeIdent(TypeIdent { name }) => {
            Some(name.clone())
        }
        _ => None,
    }
}
