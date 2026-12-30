//! The hovers of a module, a directory and a package, at an import and where
//! the name is used, and of the files that an `embed` holds.

use nomi_check::arena::{DeclId, FileId};
use nomi_check::made::Given;
use nomi_check::program::{Means, Program, Target};
use nomi_check::source::{Need, Source, Sources};
use nomi_query::{self as query, Named};
use nomi_syntax::ast::{EmbedDecl, ImportBlock, ImportStmt, Node, NodeKind, Visibility};
use nomi_syntax::shape::{cast, Shape, View};
use nomi_syntax::token::Pos;

use crate::{add, fence, At, Hover};

/// Where the site has a page for each module of std.
const REFERENCE: &str = "https://nomi-lang.org/reference/";

/// How many names of a directory a hover shows.
const LISTED: usize = 8;

/// How many files of an `embed` a hover shows.
const EMBEDDED: usize = 10;

/// The hover of `name`, which means a module or a directory.
pub(crate) fn hover(at: At, named: Named, name: &str) -> String {
    let source = &at.sources[at.file];
    let path = query::nodes_at(source, named.pos);
    let around = path.iter().find_map(|x| cast::<ImportStmt>(x.shape));
    match around {
        Some(import) => {
            let at_segment = import.module_path.iter().position(|x| x.pos() == named.pos);
            let last = file_path(import).len().saturating_sub(1);
            match at_segment.filter(|x| *x < last) {
                Some(i) => above(at, import, i),
                None => imported(at, named, import, "", at_segment.is_some()),
            }
        }
        None => used(at, named, name),
    }
}

/// The names of the path to the file that `import` names.
fn file_path(import: &ImportStmt) -> Vec<&str> {
    let all = import.module_path.iter().map(segment);
    match import.file_segments {
        0 => all.collect(),
        n => all.take(n as usize).collect(),
    }
}

fn segment(of: &Node) -> &str {
    match &of.kind {
        NodeKind::Ident(x) => &x.name,
        NodeKind::TypeIdent(x) => &x.name,
        _ => "",
    }
}

/// What a segment above the last names.
fn above(at: At, import: &ImportStmt, i: usize) -> String {
    let path = &file_path(import)[..=i];
    match package(at, path).filter(|_| i == 0) {
        Some(line) if path == ["std"] => format!("{line}\n\nMore in the [reference]({REFERENCE})"),
        Some(line) => line,
        None => format!("directory `{}`", path.join("::")),
    }
}

/// What `import` names, or the file at `below` under it. The name of a
/// package's own module is the package in its path, `is_path`, and the module
/// where the import takes names from it.
fn imported(at: At, named: Named, import: &ImportStmt, below: &str, is_path: bool) -> String {
    let path = file_path(import);
    let spelled = path.join("::");
    let alias = match &import.module_alias {
        Some(x) if import.names.is_empty() && below.is_empty() => {
            format!(", imported as `{}`", segment(x))
        }
        _ => String::new(),
    };
    let line = package(at, &path).filter(|_| path.len() == 1 && below.is_empty());
    let line = line.filter(|_| is_path || import.names.is_empty());
    let Means::Module(file) = named.means else {
        let mut out = line.unwrap_or_else(|| format!("directory `{spelled}`{alias}"));
        add(&mut out, &listing(at.sources, at.file, &path));
        return out;
    };
    let mut out = line.unwrap_or_else(|| format!("module `{spelled}{below}`{alias}"));
    add(&mut out, &first_paragraph(&module_doc(&at.sources[file])));
    add(&mut out, &reference(at.program, at.sources, file));
    out
}

/// A module or a directory where its name is used, `users` in
/// `admin::users.count()`.
fn used(at: At, named: Named, name: &str) -> String {
    // A completion offers a module by a path: the end of its import's, or one
    // that starts with the name of an import.
    let below = format!("::{name}");
    let mut modules = at.program.files[at.file].modules.iter();
    let whole = modules.find(|x| *x.spelled == *name || x.spelled.ends_with(&below));
    let whole = whole.filter(|_| name.contains("::"));
    if let Some(import) = whole.and_then(|x| import_of(&at.sources[at.file], x.node)) {
        return imported(at, named, import, "", false);
    }
    let line = at.sources[at.file].line(named.pos.line).unwrap_or_default();
    let after = line
        .get(named.pos.col as usize - 1 + name.len()..)
        .unwrap_or_default();
    let has_more = after.starts_with("::");
    let before = line.get(..named.pos.col as usize - 1).unwrap_or_default();
    let in_path = |x: char| x.is_ascii_alphanumeric() || x == '_' || x == ':';
    let from = before.trim_end_matches(in_path).len();
    let mut names = before[from..].split("::").filter(|x| !x.is_empty());
    let first = names.next();
    if first.is_some() && has_more {
        return format!("directory `{name}`");
    }
    // The first name of a path says what the whole path is.
    if has_more {
        let of_path = |x: char| x.is_ascii_alphanumeric() || x == '_' || x == ':';
        let rest = &after[..after.len() - after.trim_start_matches(of_path).len()];
        let last = rest.rsplit("::").next().unwrap_or_default();
        let pos = named.pos.right(name.len() + rest.len() - last.len());
        let whole = query::meaning_at(at.program, at.sources, at.file, pos);
        if let Some(whole) = whole.filter(|x| matches!(x.means, Means::Module(_))) {
            return used(at, whole, last);
        }
    }
    let (first, name) = match name.split_once("::") {
        Some((of, rest)) if first.is_none() => (Some(of), rest),
        _ => (first, name),
    };
    let import = || {
        // A block may give the name to a module of its own.
        if let Some(import) = in_a_block(at, named.pos, first.unwrap_or(name)) {
            return Some(import);
        }
        let bound = at.program.names.find(first.unwrap_or(name))?;
        let mut all = at.program.files[at.file].modules.iter();
        let node = all.find(|x| x.bound == bound)?.node;
        import_of(&at.sources[at.file], node)
    };
    let below = match first {
        Some(_) => names.chain([name]).map(|x| format!("::{x}")).collect(),
        None => String::new(),
    };
    match (import(), named.means) {
        (_, Means::Directory(_)) if first.is_some() => format!("directory `{name}`"),
        (Some(import), _) => imported(at, named, import, &below, false),
        (None, Means::Module(file)) => {
            let mut out = format!("module `{name}`");
            add(&mut out, &first_paragraph(&module_doc(&at.sources[file])));
            add(&mut out, &reference(at.program, at.sources, file));
            out
        }
        (None, _) => format!("directory `{name}`"),
    }
}

/// The hover of the name of a module that no file is, in its import or where
/// it is used.
pub(crate) fn missing(at: At) -> Option<Hover> {
    let source = &at.sources[at.file];
    let (start, name) = query::name_at(source, at.pos)?;
    let imports = source.tree.iter().flat_map(|x| match &x.kind {
        NodeKind::ImportStmt(import) => vec![&**import],
        NodeKind::ImportBlock(block) => block.entries.iter().map(|x| &x.kind).collect(),
        _ => Vec::new(),
    });
    let is_module = |x: &&ImportStmt| {
        let is_here = x.module_path.last().is_some_and(|x| x.pos() == start);
        let bound = x.module_alias.as_deref().or(x.module_path.last());
        let before = at.sources[at.file].line(start.line);
        let before = before.and_then(|x| x.get(..start.col as usize - 1));
        let is_path = before.is_some_and(|x| x.ends_with(['.', ':']));
        let is_used = x.names.is_empty() && bound.map(segment) == Some(name) && !is_path;
        is_here
            || is_used
                && at.program.files[at.file]
                    .modules
                    .iter()
                    .all(|y| at.program.text(y.bound) != name)
    };
    let import = imports.into_iter().find(is_module)?;
    Some(Hover {
        markdown: format!("module `{}`", file_path(import).join("::")),
        start,
        end: start.right(name.len()),
    })
}

/// The import of a block around `pos` that binds the module name `name`.
fn in_a_block<'a>(at: At<'a>, pos: Pos, name: &str) -> Option<&'a ImportStmt> {
    let binds = |x: &&ImportStmt| {
        let alias = x.module_alias.as_deref();
        x.names.is_empty() && alias.or(x.module_path.last()).map(segment) == Some(name)
    };
    let path = query::nodes_at(&at.sources[at.file], pos);
    path.iter().rev().find_map(|around| {
        let mut found = None;
        around.shape.fields(&mut |_, view| {
            let View::List(list) = view else { return };
            list.each(&mut |view| {
                let View::Node(_, shape) = view else { return };
                let one = cast::<ImportStmt>(shape).filter(binds);
                let of_block = || {
                    let entries = cast::<ImportBlock>(shape)?.entries.iter();
                    entries.map(|x| &x.kind).find(binds)
                };
                found = found.or(one).or_else(of_block);
            });
        });
        found
    })
}

/// The import whose node is `node`.
fn import_of(source: &Source, node: nomi_syntax::ast::NodeId) -> Option<&ImportStmt> {
    source.tree.iter().find_map(|x| match &x.kind {
        NodeKind::ImportStmt(import) if x.head.id == node => Some(&**import),
        NodeKind::ImportBlock(block) => {
            let mut entries = block.entries.iter();
            entries.find(|x| x.head.id == node).map(|x| &x.kind)
        }
        _ => None,
    })
}

/// That the first name of `path` is a package's, or None when it is not.
fn package(at: At, path: &[&str]) -> Option<String> {
    let of = at.sources.package_named(at.file, path)?;
    let name = *path.first()?;
    let line = format!("package `{name}`");
    let own = at.sources.package(at.file);
    let need = own.and_then(|x| x.needs.get(name));
    Some(match of {
        "std" => line + ", the standard library",
        _ if *of == *at.sources[at.file].package => line + ", the package this file is in",
        _ => match need {
            None => line,
            Some(Need { from, version }) => {
                let version = match &**version {
                    "" => String::new(),
                    x => format!(" at `{x}`"),
                };
                format!("{line}, from `{from}`{version} (nomi.toml)")
            }
        },
    })
}

/// What a directory holds that an import can name.
fn listing(sources: &Sources, from: FileId, path: &[&str]) -> String {
    if path.first() == Some(&"std") {
        return String::new();
    }
    let of = sources.listing(from, path);
    let files = of.files.iter().map(|x| format!("`{x}.nomi`"));
    let directories = of.directories.iter().map(|x| format!("`{x}/`"));
    let names: Vec<String> = files.chain(directories).collect();
    match names.len() {
        0 => "Holds no files.".to_string(),
        n if n > LISTED => {
            let shown = names[..LISTED].join(", ");
            format!("Holds {shown} and {} more.", n - LISTED)
        }
        _ => format!("Holds {}.", crate::names::joined(&names)),
    }
}

/// The link to the page of a module of std that a program can import.
fn reference(program: &Program, sources: &Sources, file: FileId) -> String {
    let module = &sources[file].module;
    match module.strip_prefix("std/") {
        Some(name) if sources.is_std(file) && is_public(program, file) => {
            format!("More in the [reference]({REFERENCE}{name}/)")
        }
        _ => String::new(),
    }
}

/// Whether a module declares something public.
fn is_public(program: &Program, file: FileId) -> bool {
    let mut names = program.module_scope(file).names.values();
    names.any(|x| {
        let is_own = |x: DeclId| program.decls[x].file == file;
        x.visibility == Visibility::Public && matches!(x.target, Target::Decl(decl) if is_own(decl))
    })
}

/// The `//#` comment of a file.
fn module_doc(source: &Source) -> String {
    let comments = source.tree.iter().flat_map(|x| &x.head.comments().leading);
    let lines = comments.filter_map(|x| {
        let text = x.text.strip_prefix("//#")?;
        Some(text.strip_prefix(' ').unwrap_or(text))
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// The first paragraph of a doc comment, past its headings and code.
pub fn first_paragraph(doc: &str) -> String {
    let is_break = |x: &&str| x.trim().is_empty() || x.starts_with('#') || x.starts_with("```");
    let lines = doc.split('\n').skip_while(is_break);
    lines
        .take_while(|x| !is_break(x))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The hover of an `embed`'s name: what it holds.
pub(crate) fn embed(at: At, decl: DeclId, shape: &dyn Shape) -> Option<String> {
    let of = cast::<EmbedDecl>(shape)?;
    let patterns = of
        .patterns
        .iter()
        .map(|x| match x.text.contains([' ', '\t']) {
            true => format!("\"{}\"", x.text),
            false => x.text.to_string(),
        });
    let patterns = patterns.collect::<Vec<_>>().join(" ");
    let mut out = fence(&format!("embed {} `{patterns}`: Files", of.name));
    add(&mut out, &of.doc);
    if let Some(Given::Embed { files, .. }) = at.program.given.get(&decl) {
        let files_text = if files.len() == 1 { "file" } else { "files" };
        let total = files.iter().map(|x| x.size).sum();
        let mut held = format!(
            "{} {files_text}, {}, embedded when the program is compiled",
            files.len(),
            size(total)
        );
        for file in files.iter().take(EMBEDDED) {
            held.push_str(&format!("\n- `{}` ({})", file.path, size(file.size)));
        }
        if files.len() > EMBEDDED {
            held.push_str(&format!("\n- and {} more", files.len() - EMBEDDED));
        }
        add(&mut out, &held);
    }
    Some(out)
}

/// `512 B`, `1.5 KiB`, `3.2 MiB`.
fn size(bytes: u64) -> String {
    let of = |unit: u32| bytes as f64 / 1024f64.powi(unit as i32);
    match bytes {
        0..1024 => format!("{bytes} B"),
        1024..0x10_0000 => format!("{:.1} KiB", of(1)),
        0x10_0000..0x4000_0000 => format!("{:.1} MiB", of(2)),
        _ => format!("{:.1} GiB", of(3)),
    }
}
