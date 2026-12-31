//! The edit that adds an import to a file.

use nomi_complete::Import;
use nomi_syntax::ast::{Head, ImportStmt, Node, NodeId, NodeKind, Syntax, TypeIdent};
use nomi_syntax::token::Pos;
use serde_json::{json, Value};

use crate::links::{imports, name};
use crate::position::Lines;

/// The edit of `text`, whose declarations are `nodes`, that adds `import`. An
/// import of the module that is there gets the name, and a file with a block
/// of imports gets a line in it. One that passes on what it names, with `pub`,
/// is left as it is. None when the file has the import already.
pub fn import_edit(text: &str, lines: &Lines, nodes: &[Node], import: &Import) -> Option<Value> {
    let edit = |start: Pos, end: Pos, text: String| json!({"range": lines.range(start, end).json(), "newText": text});
    let insert = |at: Pos, text: String| Some(edit(at, at, text));
    let own = nodes.iter().flat_map(imports).filter(|x| !x.public);
    for of in own {
        let path = of.module_path.iter().map(name);
        if !path.eq(import.path.iter().map(|x| &**x)) {
            continue;
        }
        let merged = merged(of, import.member.as_deref())?;
        let start = of.module_path.first()?.pos();
        let end = end_of(text, of)?;
        return Some(edit(start, end, nomi_format::render_import(&merged)));
    }
    let added = import.text();
    let block = nodes.iter().find_map(|x| match &x.kind {
        NodeKind::ImportBlock(block) if !block.public => Some((x.head.span, block)),
        _ => None,
    });
    if let Some((span, block)) = block {
        let first = block.entries.first();
        let first = first.and_then(|x| x.kind.module_path.first());
        // The formatter's indentation is 4.
        let indent = first.map_or(4, |x| x.pos().col as usize - 1).max(1);
        let line = Pos::new(span.end.line, 1);
        return insert(line, format!("{}{added}\n", " ".repeat(indent)));
    }
    let own = nodes.iter().filter(|x| !imports(x).is_empty());
    let last = own.map(|x| x.head.span.end.line).max();
    let count = text.split('\n').count() as u32;
    match last {
        Some(last) if last < count => insert(Pos::new(last + 1, 1), format!("import {added}\n")),
        Some(last) => insert(Pos::new(last, u32::MAX), format!("\nimport {added}\n")),
        None if text.starts_with("#!") && count > 1 => {
            insert(Pos::new(2, 1), format!("import {added}\n\n"))
        }
        None if text.starts_with("#!") => {
            insert(Pos::new(1, u32::MAX), format!("\nimport {added}\n"))
        }
        None => insert(Pos::new(1, 1), format!("import {added}\n\n")),
    }
}

/// The statement that `import` is, at no place.
pub(crate) fn added(import: &Import) -> Syntax<ImportStmt> {
    let of = |name: &str| Syntax {
        head: Head::new(NodeId(u32::MAX), Pos::default()),
        kind: NodeKind::from(TypeIdent { name: name.into() }),
    };
    let names: Vec<Node> = import.member.iter().map(|x| of(x)).collect();
    let stmt = ImportStmt {
        module_path: import.path.iter().map(|x| of(x)).collect(),
        file_segments: import.path.len() as u32,
        aliases: vec![None; names.len()],
        names,
        module_alias: None,
        public: false,
        braced: false,
        include_parent: false,
        self_pos: Pos::default(),
        path_uses: Vec::new(),
    };
    Syntax {
        head: Head::new(NodeId(u32::MAX), Pos::default()),
        kind: stmt,
    }
}

/// `import` with one more name, or with the module itself.
pub(crate) fn merged(import: &ImportStmt, member: Option<&str>) -> Option<ImportStmt> {
    let mut out = import.clone();
    let Some(member) = member else {
        out.include_parent = true;
        let has_it = import.names.is_empty() || import.include_parent;
        return (!has_it).then_some(out);
    };
    let names = import.names.iter().enumerate();
    let mut bound = names.map(|(i, x)| match import.aliases.get(i) {
        Some(Some(alias)) => name(alias),
        _ => name(x),
    });
    if bound.any(|x| x == member) {
        return None;
    }
    let ident = TypeIdent {
        name: member.into(),
    };
    out.include_parent |= import.names.is_empty();
    out.aliases.resize(out.names.len(), None);
    out.aliases.push(None);
    out.names.push(Syntax {
        head: Head::new(NodeId(u32::MAX), Pos::default()),
        kind: ident.into(),
    });
    Some(out)
}

/// Where an import ends: after its last name, and after the `}` of a list.
pub(crate) fn end_of(text: &str, import: &ImportStmt) -> Option<Pos> {
    let names = import.names.iter().chain(&import.module_path);
    let names = names.chain(import.aliases.iter().flatten());
    let names = names.chain(import.module_alias.as_deref());
    let ends = names.map(|x| x.pos().right(name(x).len()));
    let own = import.include_parent.then(|| import.self_pos.right(4));
    let end = ends.chain(own).max_by_key(|x| (x.line, x.col))?;
    if import.names.is_empty() && !import.include_parent {
        return Some(end);
    }
    let line = text.split('\n').nth(end.line as usize - 1)?;
    let rest = line.get(end.col as usize - 1..)?;
    if let Some(close) = rest.find('}') {
        return Some(end.right(close + 1));
    }
    // The list is broken over lines, with its `}` on one of its own.
    let next = text.split('\n').nth(end.line as usize)?;
    let blanks = next.len() - next.trim_start().len();
    let closes = import.braced && next.trim_start().starts_with('}');
    Some(match closes {
        true => Pos::new(end.line + 1, blanks as u32 + 2),
        false => end,
    })
}
