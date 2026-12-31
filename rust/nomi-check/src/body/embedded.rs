//! A path written in a call of std's `Files`, held to the files of the `embed`
//! it is read from (internal/analysis, embed_paths.go).
//!
//! The tree is known when it is named by its declaration, or is a
//! `Files.sub` of one with a directory that is written too. A path under a
//! directory that is not there yet is not checked, since the pattern has a
//! warning that says so.

use std::collections::BTreeSet;

use nomi_syntax::ast::{Node, NodeKind};
use nomi_text::suggest::distance;

use crate::arena::DeclId;
use crate::diagnostic::Problem;
use crate::known::Item;
use crate::made::Given;
use crate::program::Means;

use super::block::ungrouped;
use super::call::{Arg, Callee};
use super::select::site_of;
use super::syntax::argument;
use super::Checker;

/// Why a path names nothing that its call takes. `tree` is as a message names
/// it: `` `site` ``.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotEmbedded {
    FromTheRoot { path: Box<str> },
    Outside { path: Box<str> },
    IsDirectory { path: Box<str>, tree: Box<str> },
    IsFile { path: Box<str>, tree: Box<str> },
    NoDirectory { path: Box<str>, tree: Box<str> },
    Nothing { path: Box<str>, tree: Box<str> },
}

impl NotEmbedded {
    pub(crate) fn message(&self) -> String {
        match self {
            NotEmbedded::FromTheRoot { path } => format!(
                "`{path}` is not an embedded path: an embedded path is relative to the root of \
                 the embedded tree"
            ),
            NotEmbedded::Outside { path } => {
                format!("`{path}` is not an embedded path: the path leaves the embedded tree")
            }
            NotEmbedded::IsDirectory { path, tree } => {
                format!("`{path}` is a directory in {tree}, not a file")
            }
            NotEmbedded::IsFile { path, tree } => {
                format!("`{path}` is a file in {tree}, not a directory")
            }
            NotEmbedded::NoDirectory { path, tree } => {
                format!("`{path}` is not an embedded directory of {tree}")
            }
            NotEmbedded::Nothing { path, tree } => format!("`{path}` is not embedded in {tree}"),
        }
    }
}

/// What the path of a call must name.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Wants {
    File,
    Directory,
    Either,
}

/// What the function `name` of `Files` takes a path to. One that answers for
/// any path has none.
fn wants(name: &str) -> Option<Wants> {
    match name {
        "read" | "read_text" => Some(Wants::File),
        "list" | "walk" | "sub" => Some(Wants::Directory),
        "metadata" => Some(Wants::Either),
        _ => None,
    }
}

/// `path` without its `.`s, its `..`s and its empty names. The root is `.`.
fn cleaned(path: &str) -> Result<String, NotEmbedded> {
    if path.starts_with('/') {
        return Err(NotEmbedded::FromTheRoot { path: path.into() });
    }
    let mut names = Vec::new();
    for name in path.split('/') {
        match name {
            "" | "." => {}
            ".." if names.pop().is_none() => {
                return Err(NotEmbedded::Outside { path: path.into() });
            }
            ".." => {}
            _ => names.push(name),
        }
    }
    Ok(match names.is_empty() {
        true => ".".to_string(),
        false => names.join("/"),
    })
}

/// The files that a value of `Files` is known to hold.
struct Tree {
    name: String,
    files: BTreeSet<String>,
    directories: BTreeSet<String>,
    /// The directories that were not there when the program was compiled.
    missing: Vec<String>,
}

impl Tree {
    fn new(name: String, files: BTreeSet<String>, missing: Vec<String>) -> Tree {
        let mut directories = BTreeSet::from([".".to_string()]);
        let above = |path: &str| -> Vec<String> {
            let ends = path.match_indices('/');
            ends.map(|x| path[..x.0].to_string()).collect()
        };
        directories.extend(files.iter().flat_map(|x| above(x)));
        directories.extend(missing.iter().flat_map(|x| above(x)));
        directories.extend(missing.iter().cloned());
        Tree {
            name,
            files,
            directories,
            missing,
        }
    }

    /// What of the tree is under `directory`, one of its own.
    fn sub(self, directory: &str) -> Tree {
        if directory == "." {
            return self;
        }
        let below = |x: &str| {
            let rest = x.strip_prefix(directory)?.strip_prefix('/')?;
            Some(rest.to_string())
        };
        let missing = self.missing.iter().filter_map(|x| {
            let is_above = is_under(directory, x);
            below(x).or_else(|| is_above.then(|| ".".to_string()))
        });
        Tree::new(
            format!("`{directory}` of {}", self.name),
            self.files.iter().filter_map(|x| below(x)).collect(),
            missing.collect(),
        )
    }

    /// What is wrong with `written` where a call `wants` something, and the
    /// one path that is close to it.
    fn refuses(&self, written: &str, wants: Wants) -> Option<(NotEmbedded, Option<String>)> {
        let clean = match cleaned(written) {
            Ok(clean) => clean,
            Err(why) => return Some((why, None)),
        };
        if self.missing.iter().any(|x| is_under(&clean, x)) {
            return None;
        }
        let is_file = self.files.contains(&clean);
        let is_directory = self.directories.contains(&clean);
        let (path, tree) = (written.into(), self.name.as_str().into());
        let why = match wants {
            Wants::File | Wants::Either if is_file => return None,
            Wants::Directory | Wants::Either if is_directory => return None,
            Wants::File if is_directory => NotEmbedded::IsDirectory { path, tree },
            Wants::Directory if is_file => NotEmbedded::IsFile { path, tree },
            Wants::Directory => NotEmbedded::NoDirectory { path, tree },
            Wants::File | Wants::Either => NotEmbedded::Nothing { path, tree },
        };
        let is_wrong_kind = is_file || is_directory;
        let files = self.files.iter().filter(|_| wants != Wants::Directory);
        let directories = self.directories.iter().filter(|_| wants != Wants::File);
        let near = (!is_wrong_kind).then(|| closest(&clean, files.chain(directories)));
        Some((why, near.flatten()))
    }
}

/// Whether `path` is `directory` or under it.
fn is_under(path: &str, directory: &str) -> bool {
    let rest = path.strip_prefix(directory);
    directory == "." || rest.is_some_and(|x| x.is_empty() || x.starts_with('/'))
}

/// The one of `among` that is at most a third of `path` away from it.
fn closest<'n>(path: &str, among: impl Iterator<Item = &'n String>) -> Option<String> {
    let limit = (path.chars().count() / 3).max(1);
    let near = among.filter(|x| *x != ".").map(|x| (distance(path, x), x));
    let mut near: Vec<_> = near.filter(|x| x.0 <= limit).collect();
    near.sort();
    match &near[..] {
        [first, second, ..] if first.0 == second.0 => None,
        [first, ..] => Some(first.1.clone()),
        [] => None,
    }
}

impl<'a> Checker<'_, 'a> {
    /// Holds the path of a call of `callee`, when it is written and `callee`
    /// is a function of `Files`, to the tree that the call reads.
    pub(super) fn embedded_path(&mut self, callee: &Callee<'a>, args: &[Arg<'a>]) {
        let Some(name) = callee.decl.and_then(|x| self.of_files(x)) else {
            return;
        };
        let nodes: Vec<&Node> = args.iter().map(|x| x.node).collect();
        let (Some(wants), Some((files, path))) = (wants(&name), read_from(&nodes)) else {
            return;
        };
        let NodeKind::StringLit(written) = &path.kind else {
            return;
        };
        let tree = self.tree_of(files);
        if let Some((why, near)) = tree.and_then(|x| x.refuses(&written.value, wants)) {
            let help = near.map(|x| format!("did you mean `{x}`?"));
            self.problem_helped(path, Problem::NotEmbedded(Box::new(why)), help, None);
        }
    }

    /// The name of `decl` when it is a function of `Files`.
    fn of_files(&self, decl: DeclId) -> Option<String> {
        let found = self.declared.program.std_function(decl);
        let (_, name) = found.filter(|x| x.0 == Item::Files)?;
        Some(name.to_string())
    }

    /// The tree that `node` names.
    fn tree_of(&self, node: &Node) -> Option<Tree> {
        let node = ungrouped(node);
        match &node.kind {
            NodeKind::Ident(_) | NodeKind::FieldAccess(_) => {
                let Means::Decl(decl) = self.meaning_at(site_of(node))? else {
                    return None;
                };
                let program = &self.declared.program;
                let Given::Embed { files, missing } = program.given.get(&decl)? else {
                    return None;
                };
                Some(Tree::new(
                    format!("`{}`", program.text(program.decls[decl].name)),
                    files.iter().map(|x| x.path.to_string()).collect(),
                    missing.iter().map(|x| x.to_string()).collect(),
                ))
            }
            NodeKind::Unwrap(x) => self.sub_tree(None, &x.expr),
            NodeKind::TryOp(x) => self.sub_tree(None, x.expr.as_deref()?),
            // `site |> must Files.sub("static")`
            NodeKind::Binary(x) if x.op.0 == "|>" => match &x.right.kind {
                NodeKind::Unwrap(stage) => self.sub_tree(Some(&x.left), &stage.expr),
                _ => None,
            },
            _ => None,
        }
    }

    /// The tree of `Files.sub`, which `call` calls, with `piped` before its
    /// arguments.
    fn sub_tree(&self, piped: Option<&Node>, call: &Node) -> Option<Tree> {
        let NodeKind::Call(x) = &ungrouped(call).kind else {
            return None;
        };
        let Means::Decl(decl) = self.meaning_at(site_of(&x.func))? else {
            return None;
        };
        self.of_files(decl).filter(|x| x == "sub")?;
        let args: Vec<&Node> = piped.into_iter().chain(&x.args).collect();
        let (files, path) = read_from(&args)?;
        let NodeKind::StringLit(written) = &path.kind else {
            return None;
        };
        let tree = self.tree_of(files)?;
        let directory = cleaned(&written.value).ok()?;
        let is_there = tree.directories.contains(&directory);
        is_there.then(|| tree.sub(&directory))
    }
}

/// The files and the path that a call of a function of `Files` has as `args`.
fn read_from<'n>(args: &[&'n Node]) -> Option<(&'n Node, &'n Node)> {
    let &[first, second] = args else {
        return None;
    };
    let is_files = |x: &Node| matches!(&x.kind, NodeKind::NamedArg(x) if &*x.name == "files");
    let (files, path) = match is_files(second) {
        true => (second, first),
        false => (first, second),
    };
    Some((argument(files), ungrouped(argument(path))))
}
