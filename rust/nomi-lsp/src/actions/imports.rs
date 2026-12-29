//! The changes of a file's imports: a name that nothing reads goes, one that
//! only std has comes, and all of them get their one form.

use std::collections::HashSet;

use nomi_check::arena::ScopeId;
use nomi_check::diagnostic::{Diagnostic, Problem};
use nomi_check::rules::unused::Unused;
use nomi_complete::Import;
use nomi_query::names_at;
use nomi_syntax::ast::{
    FieldAccess, GenericType, ImportStmt, Node, NodeKind, SimpleType, TaggedString, TypeIdent,
};
use nomi_syntax::shape::{cast, walk, Field};
use nomi_syntax::token::Pos;
use serde_json::Value;

use super::{Action, Doc, Shown, FIX_ALL, ORGANIZE, QUICK_FIX};
use crate::import_edit::{added, end_of, import_edit, merged};
use crate::links::{imports, name};

/// The fix of each import that nothing reads, or that the prelude has.
pub fn removals<'r>(doc: &Doc<'r>, shown: &[Shown<'r>]) -> Vec<Action<'r>> {
    let dead = doc.dead();
    let fixes = shown.iter().filter_map(|shown| {
        let title = match shown.code {
            Some("redundant-prelude-import") => "Remove redundant prelude import",
            Some("unused-import") | None => "Remove unused import",
            Some(_) => return None,
        };
        let pos = *dead.iter().find(|x| shown.covers(**x))?;
        let all = doc.nodes.iter().flat_map(imports);
        let edit = { all }.find_map(|x| without(doc, x, pos))?;
        Some(doc.fix(title, shown, vec![edit]))
    });
    fixes.collect()
}

/// The edit that takes what `import` has at `pos` out of it. It leaves the rest
/// as it is written.
fn without(doc: &Doc, import: &ImportStmt, pos: Pos) -> Option<Value> {
    let place = place(doc, import)?;
    let dead = HashSet::from([pos]);
    let Some(kept) = pruned(import, &dead) else {
        return Some(doc.edit(doc.whole_lines(place), ""));
    };
    let has_self = pos == import.self_pos && import.include_parent;
    let at = import.names.iter().zip(&import.aliases);
    let item = { at }.find(|x| is_at(x.0, x.1.as_ref(), pos));
    let (start, end) = match (item, has_self) {
        (_, true) => (pos, pos.right("self".len())),
        (Some((written, alias)), _) => {
            // One name is written without braces.
            let is_last = kept.names.is_empty();
            if is_last || kept.names.len() == 1 && !kept.include_parent {
                return Some(doc.edit(place, nomi_format::render_import(&kept)));
            }
            let last = alias.as_ref().unwrap_or(written);
            (written.pos(), last.pos().right(name(last).len()))
        }
        _ => return None,
    };
    let (start, end) = (doc.lines.offset(start), doc.lines.offset(end));
    let blank = [' ', '\t'];
    // The comma before it goes, or else the one after.
    let before = doc.text[..start].trim_end_matches(blank);
    let after = doc.text[end..].trim_start_matches(blank);
    Some(match (before.strip_suffix(','), after.strip_prefix(',')) {
        (Some(before), _) => doc.edit(before.len()..end, ""),
        (None, Some(after)) => {
            let rest = after.trim_start_matches(blank).len();
            doc.edit(start..doc.text.len() - rest, "")
        }
        (None, None) => doc.edit(start..end, ""),
    })
}

fn is_at(written: &Node, alias: Option<&Node>, pos: Pos) -> bool {
    written.pos() == pos || alias.is_some_and(|x| x.pos() == pos)
}

/// The bytes of an import, without its keyword.
fn place(doc: &Doc, import: &ImportStmt) -> Option<std::ops::Range<usize>> {
    let start = doc.lines.offset(import.module_path.first()?.pos());
    let end = doc.lines.offset(end_of(doc.text, import)?);
    Some(start..end.max(start))
}

/// `import` without what it has at the places `dead`. None when nothing is
/// left.
fn pruned(import: &ImportStmt, dead: &HashSet<Pos>) -> Option<ImportStmt> {
    let mut out = import.clone();
    if import.names.is_empty() && !import.include_parent {
        let mut path = import
            .module_path
            .iter()
            .chain(import.module_alias.as_deref());
        return (!path.any(|x| dead.contains(&x.pos()))).then_some(out);
    }
    let aliases = import.aliases.iter().map(Option::as_ref);
    let aliases = aliases.chain(std::iter::repeat(None));
    let items = import.names.iter().zip(aliases);
    let items = items.filter(|x| !dead.iter().any(|&pos| is_at(x.0, x.1, pos)));
    (out.names, out.aliases) = items.map(|x| (x.0.clone(), x.1.cloned())).unzip();
    out.include_parent &= !dead.contains(&import.self_pos);
    (!out.names.is_empty() || out.include_parent).then_some(out)
}

/// An import that would give a name its meaning.
struct Missing {
    /// Where the name is.
    pos: Pos,
    import: Import,
}

/// The fix of each name that a module of std has and nothing here does. A type
/// that two modules have is offered from each.
pub fn additions<'r>(doc: &Doc<'r>, shown: &[Shown<'r>]) -> Vec<Action<'r>> {
    let missing = doc.missing();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for shown in shown {
        for missing in missing.iter().filter(|x| shown.covers(x.pos)) {
            let spec = missing.import.text();
            if seen.contains(&spec) {
                continue;
            }
            let edit = import_edit(doc.text, doc.lines, doc.nodes, &missing.import);
            let Some(edit) = edit else {
                continue;
            };
            let mut fix = doc.fix(format!("Add import {spec}"), shown, vec![edit]);
            fix.is_preferred = None;
            out.push(fix);
            seen.insert(spec);
        }
    }
    out
}

/// The action that takes out the imports that nothing reads and gives the rest
/// their one form.
pub fn organize<'r>(doc: &Doc<'r>) -> Option<Action<'r>> {
    let edit = doc.organized(false)?;
    Some(whole(doc, "Organize imports", ORGANIZE, vec![edit]))
}

/// [`organize`] with the imports that are missing, for an editor to run when it
/// saves. A type that two modules have is left for its reader to choose. A
/// path at a use that an import gives another name gets that name.
pub fn fix_all<'r>(doc: &Doc<'r>) -> Option<Action<'r>> {
    let mut edits: Vec<Value> = doc.organized(true).into_iter().collect();
    for x in doc.problems() {
        if x.problem.code() == "path-at-use" {
            let of = x.fix.iter().flat_map(|x| &x.edits);
            edits.extend(of.map(|x| {
                let place = doc.lines.offset(x.start)..doc.lines.offset(x.end);
                doc.edit(place, &*x.text)
            }));
        }
    }
    let title = "Fix all imports (remove unused, add missing)";
    (!edits.is_empty()).then(|| whole(doc, title, FIX_ALL, edits))
}

fn whole<'r>(doc: &Doc<'r>, title: &str, kind: &'static str, edits: Vec<Value>) -> Action<'r> {
    debug_assert_ne!(kind, QUICK_FIX);
    Action {
        title: title.to_string(),
        kind,
        of: Vec::new(),
        is_preferred: None,
        edit: doc.edits(edits),
    }
}

impl Doc<'_> {
    /// Where the document imports something that it need not.
    fn dead(&self) -> HashSet<Pos> {
        let dead = self.problems().filter(|x| match &x.problem {
            Problem::Unused(x) => !matches!(x, Unused::Local { .. }),
            _ => false,
        });
        dead.map(|x| x.pos).collect()
    }

    /// Whether `pos` sees something called `name`, or an import that says so and
    /// names nothing. What does not parse is not checked, and has no meanings.
    fn is_bound(&self, name: &str, pos: Pos) -> bool {
        let program = &self.view.program;
        let Some(name) = program.names.find(name) else {
            return false;
        };
        let is_in = |scope: ScopeId| program.scopes[scope].names.contains_key(&name);
        // The files of std are outside the prelude, and their doc tests are not.
        let start = self.line_start(self.lines.offset(pos));
        let is_test = self.text[start..].trim_start().starts_with("//!");
        let prelude = program.prelude.filter(|_| is_test);
        let seen = || names_at(program, self.file, pos).into_iter();
        is_in(program.files[self.file].scope)
            || prelude.is_some_and(is_in)
            || seen().any(|x| x.name == name)
    }

    /// What an import from std would give a meaning, in the order of the text.
    fn missing(&self) -> Vec<Missing> {
        let program = &self.view.program;
        // The checker knows what a `derive` is of by its name alone.
        let is_unseen = |x: &&Diagnostic| matches!(x.problem, Problem::DerivedOutOfScope { .. });
        let unseen: HashSet<Pos> = self.problems().filter(is_unseen).map(|x| x.pos).collect();
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for node in self.nodes.iter().filter(|x| imports(x).is_empty()) {
            walk(node.view(), &mut |head, shape| {
                let Some(head) = head else {
                    return true;
                };
                let (pos, of, is_type) = if let Some(x) = cast::<TypeIdent>(shape) {
                    (head.pos, &x.name, true)
                } else if let Some(x) = cast::<SimpleType>(shape) {
                    (head.pos, &x.name, true)
                } else if let Some(x) = cast::<GenericType>(shape) {
                    (head.pos, &x.name, true)
                } else if let Some(x) = cast::<TaggedString>(shape) {
                    // The literal is at its quote, after the tag.
                    let col = head.pos.col.saturating_sub(x.tag.len() as u32).max(1);
                    (Pos::new(head.pos.line, col), &x.tag, true)
                } else if let Some(x) = cast::<FieldAccess>(shape) {
                    let NodeKind::Ident(name) = &x.object.kind else {
                        return true;
                    };
                    (x.object.pos(), &name.name, false)
                } else {
                    return true;
                };
                let means = || program.uses.contains_key(&(self.file, pos));
                if seen.contains(&pos) || !unseen.contains(&pos) && means() {
                    return true;
                }
                let modules = match is_type {
                    true => program.modules_with_type(of),
                    false if program.is_public_in_std(of) => vec![of.to_string()],
                    false => Vec::new(),
                };
                if modules.is_empty() || !seen.insert(pos) || self.is_bound(of, pos) {
                    return true;
                }
                out.extend(modules.into_iter().map(|module| {
                    Missing {
                        pos,
                        import: Import {
                            path: std::iter::once("std")
                                .chain(module.split("::"))
                                .map(str::to_string)
                                .collect(),
                            member: is_type.then(|| of.to_string()),
                        },
                    }
                }));
                true
            });
        }
        out
    }

    /// The edit that writes the imports again, from the first to the last. None
    /// when they are right, or when it would lose something: a comment among
    /// them, or a declaration.
    fn organized(&self, adds: bool) -> Option<Value> {
        let mut missing = match adds {
            true => self.missing(),
            false => Vec::new(),
        };
        let count = |pos: Pos| missing.iter().filter(|x| x.pos == pos).count();
        let mut is_one = missing
            .iter()
            .map(|x| count(x.pos) == 1)
            .collect::<Vec<_>>()
            .into_iter();
        missing.retain(|_| is_one.next().unwrap_or_default());
        let mut seen = HashSet::new();
        missing.retain(|x| seen.insert(x.import.text()));

        let is_import = |x: &&Node| !imports(x).is_empty();
        let own = || self.nodes.iter().filter(is_import);
        let ends = own().map(|x| self.lines.offset(x.head.span.end));
        let Some(end) = ends.max() else {
            return self.first_imports(&missing);
        };
        let start = own().map(|x| self.lines.offset(x.pos())).min()?;
        let mut place = self.whole_lines(start..end);
        if self.text[place.clone()].ends_with('\n') {
            place.end -= 1;
        }
        let region = &self.text[place.clone()];
        let others = self.nodes.iter().filter(|x| !is_import(x));
        let mut others = others.map(|x| self.lines.offset(Pos::new(x.pos().line, 1)));
        if region.contains("//") || others.any(|x| place.start <= x && x <= place.end) {
            return None;
        }
        let dead = self.dead();
        let kept = own().filter_map(|x| {
            let mut x = x.clone();
            match &mut x.kind {
                NodeKind::ImportStmt(import) => **import = pruned(import, &dead)?,
                NodeKind::ImportBlock(block) => {
                    block.entries.retain_mut(|x| match pruned(&x.kind, &dead) {
                        Some(kept) => {
                            x.kind = kept;
                            true
                        }
                        None => false,
                    });
                    if block.entries.is_empty() {
                        return None;
                    }
                }
                _ => {}
            }
            Some(x)
        });
        let mut kept: Vec<Node> = kept.collect();
        for missing in &missing {
            add(&mut kept, &missing.import);
        }
        let text = nomi_format::render_imports(kept);
        (text != region).then(|| self.edit(place, text))
    }

    /// The edit that gives a file without an import those that are `missing`.
    fn first_imports(&self, missing: &[Missing]) -> Option<Value> {
        let all: Vec<Node> = missing.iter().map(|x| added(&x.import).up()).collect();
        if all.is_empty() {
            return None;
        }
        let text = nomi_format::render_imports(all) + "\n\n";
        let at = match self.text.starts_with("#!") {
            true => self.text.find('\n').map_or(self.text.len(), |x| x + 1),
            false => 0,
        };
        Some(self.edit(at..at, text))
    }
}

/// Adds `import` to the imports `nodes`: to the one of its module, and else to
/// the first block, and else as one of its own. One with `pub` stays as it is.
fn add(nodes: &mut Vec<Node>, import: &Import) {
    let is_it = |x: &ImportStmt| {
        let path = x.module_path.iter().map(name);
        !x.public && path.eq(import.path.iter().map(|x| &**x))
    };
    let member = import.member.as_deref();
    for node in nodes.iter_mut() {
        let of = match &mut node.kind {
            NodeKind::ImportStmt(x) => Some(&mut **x).filter(|x| is_it(x)),
            NodeKind::ImportBlock(x) if !x.public => {
                let mut entries = x.entries.iter_mut().map(|x| &mut x.kind);
                entries.find(|x| is_it(x))
            }
            _ => None,
        };
        if let Some(of) = of {
            // Without a change it has the name already.
            if let Some(with) = merged(of, member) {
                *of = with;
            }
            return;
        }
    }
    let new = added(import);
    let block = nodes.iter_mut().find_map(|x| match &mut x.kind {
        NodeKind::ImportBlock(x) if !x.public => Some(x),
        _ => None,
    });
    match block {
        Some(block) => block.entries.push(new),
        None => nodes.push(new.up()),
    }
}
