//! What a body says of its values that is no error, and the paths that two
//! places of an update read one value by.

use nomi_syntax::ast::{self, Node, NodeId, NodeKind, TypeExpr};
use nomi_syntax::token::{DollarRef, Pos};

use crate::arena::TypeId;
use crate::aside::Aside;
use crate::diagnostic::{Edit, Fix, Problem};
use crate::known::Item;
use crate::misshapen::Misshapen;
use crate::names::Name;
use crate::print::spelled;
use crate::program::{Meaning, Means};
use crate::source::Extent;

use super::block::ungrouped;
use super::names::Found;
use super::syntax::{is_old, path_text};
use super::{Checker, Old, Ty};

/// A name and the fields read of it, `ada.address.geo`. Two equal ones read
/// one value.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct ReadPath {
    root: Means,
    fields: Vec<Name>,
}

impl ReadPath {
    pub(super) fn field(&self, name: Name) -> ReadPath {
        let mut out = self.clone();
        out.fields.push(name);
        out
    }
}

/// The changes that a call of `Struct.update` writes.
#[derive(Clone)]
pub(super) struct Patch {
    /// The literal that writes them.
    pub at: NodeId,
    /// What they are changes of.
    pub of: Option<ReadPath>,
}

/// A string's text, and where it starts when it is on one line.
pub(super) struct Quoted<'n> {
    pub source: &'n str,
    pub pos: Pos,
}

impl<'a> Checker<'_, 'a> {
    pub(super) fn read_path(&self, node: &Node) -> Option<ReadPath> {
        match &node.kind {
            NodeKind::Ident(x) => {
                let root = match self.find(&x.name)? {
                    Found::Local(x) => Means::Local(x),
                    Found::Decl(x) => Means::Decl(x),
                    Found::Module(x) => Means::Module(x),
                    Found::Directory(_) | Found::Unresolved => return None,
                };
                let fields = Vec::new();
                Some(ReadPath { root, fields })
            }
            NodeKind::FieldAccess(x) => {
                let name = self.declared.program.names.find(&x.field.kind.name)?;
                Some(self.read_path(&x.object)?.field(name))
            }
            _ => None,
        }
    }

    /// Checks the value of a field or a key of an update, where `old` is
    /// what it holds.
    pub(super) fn updating<T>(&mut self, old: Old, check: impl FnOnce(&mut Self) -> T) -> T {
        let outer = self.body.old.replace(old);
        let result = check(self);
        self.body.old = outer;
        result
    }

    /// Reports a `base` that is `old`, which a new value spreads by `..`
    /// alone.
    pub(super) fn spreads_old(&mut self, base: &Node) {
        if !is_old(base) || self.body.old.is_none() || self.find("old").is_some() {
            return;
        }
        let start = base.head.pos;
        let end = start.right("old".len());
        let bare = (start, end, String::new());
        self.misshapen_fix(base, Misshapen::SpreadsOld, "Write `..`".into(), bare);
    }

    /// What the update `node` of `base` is an update of. A `base` that is
    /// the path to what the place of `node` holds already is an error.
    pub(super) fn updated(&mut self, node: &Node, at: Pos, base: &Node) -> Option<ReadPath> {
        let old = self.body.old.as_ref().filter(|x| x.at == node.head.id);
        let held = old.and_then(|x| x.path.clone());
        if let NodeKind::CurrentValue(_) = base.kind {
            return held;
        }
        let path = self.read_path(base)?;
        if held.as_ref() == Some(&path) {
            let spelled = path_text(base).unwrap_or_default().into();
            let field = path.fields.last().copied()?;
            let end = base.head.span.end;
            let at = match end.line == at.line {
                true => Extent { start: at, end },
                false => at.into(),
            };
            let fix = (end.line == at.start.line).then(|| {
                let start = at.start.right("..".len());
                Fix::new(
                    "Write `..`".into(),
                    vec![Edit::new(start, end, String::new())],
                )
            });
            let what = Misshapen::HeldAlready {
                path: spelled,
                field,
            };
            self.problem_helped(at, Problem::Misshapen(what), None, fix);
        }
        Some(path)
    }

    /// Notes a path that `old` writes shorter: `node` reads what the field
    /// that is being updated holds.
    pub(super) fn restates(&mut self, node: &Node, x: &ast::FieldAccess) {
        let Some(held) = self.body.old.as_ref().and_then(|x| x.path.as_ref()) else {
            return;
        };
        let start = super::syntax::starts_at(node);
        let field = &x.field;
        if self.read_path(node).as_ref() != Some(held) || field.head.pos.line != start.line {
            return;
        }
        let Some(&name) = held.fields.last() else {
            return;
        };
        let end = field.head.pos.right(field.kind.name.len());
        let (file, at) = (self.file(), Extent { start, end });
        let what = Aside::OldByPath { field: name };
        self.program().aside(file, at, what, None, None);
    }

    /// Notes the locals that the text of a string names after a `$`.
    pub(super) fn in_text(&mut self, quoted: Quoted<'_>, dollars: &[&DollarRef]) {
        let mut named = Vec::new();
        for of in dollars {
            let value = match self.find(&of.name) {
                Some(Found::Local(local)) => {
                    self.program().in_text.insert(local);
                    true
                }
                Some(Found::Decl(decl)) => {
                    self.program().decls[decl].kind == crate::program::DeclKind::Once
                }
                _ => false,
            };
            if value {
                named.push(*of);
            }
        }
        let Some(first) = named.first() else {
            return;
        };
        let braced = |x: &DollarRef| format!("${{{}}}", x.name);
        let end = |x: &DollarRef| x.pos.right("$".len() + x.name.len());
        let mut names: Vec<String> = Vec::new();
        for x in &named {
            let name = format!("`{}`", braced(x));
            if !names.contains(&name) {
                names.push(name);
            }
        }
        let title = match &names[..] {
            [one] => format!("Write {one}"),
            _ => "Write `${...}`".into(),
        };
        let edits = named.iter().map(|x| Edit::new(x.pos, end(x), braced(x)));
        let fix = Fix::new(title, edits.collect());
        let mut source = quoted.source.to_string();
        for x in named.iter().rev() {
            let at = x.pos.col.saturating_sub(quoted.pos.col) as usize;
            let range = at..at + "$".len() + x.name.len();
            if source.get(range.clone()).is_some() {
                source.replace_range(range, &braced(x));
            }
        }
        let help = match source.is_empty() || source.contains('`') {
            true => names.join(" and "),
            false => format!("`{source}`"),
        };
        let at = Extent {
            start: first.pos,
            end: end(first),
        };
        let name = first.name.as_str().into();
        let (file, what) = (self.file(), Aside::DollarText { name });
        let help = format!("to interpolate, write {help}");
        self.program().aside(file, at, what, Some(help), Some(fix));
    }

    /// Notes a `value as ty` whose value, which nothing asks for a type, is
    /// a `want` by itself.
    pub(super) fn same_type(&mut self, node: &Node, value: &'a Node, ty: &TypeExpr, want: TypeId) {
        let alone = matches!(
            ungrouped(value).kind,
            NodeKind::Ident(_)
                | NodeKind::FieldAccess(_)
                | NodeKind::IntLit(_)
                | NodeKind::FloatLit(_)
                | NodeKind::DecimalLit(_)
                | NodeKind::PercentLit(_)
        );
        if !alone || !node.head.pos.is_known() {
            return;
        }
        let same = self.quietly(|c| {
            let before = c.program().diagnostics.len();
            let have = c.expr(value).map(|x| c.resolved(x));
            have == Some(want) && c.program().diagnostics.len() == before
        });
        if same {
            let ty: Box<str> = spelled(ty).into();
            let start = node.head.pos;
            let end = start.right("as ".len() + ty.len());
            let (file, at) = (self.file(), Extent { start, end });
            self.program()
                .aside(file, at, Aside::SameType { ty }, None, None);
        }
    }

    /// Notes a call `Owner.name(value, …)` with `count` arguments that gives
    /// an `Option` as `result`, where the subtype `value` is of has a `name`
    /// that always gives what the `Option` holds.
    pub(super) fn plainer(&mut self, x: &'a ast::Call, value: &'a Node, count: usize, result: Ty) {
        let NodeKind::FieldAccess(callee) = &x.func.kind else {
            return;
        };
        let typed = matches!(
            callee.object.kind,
            NodeKind::TypeIdent(_) | NodeKind::FieldAccess(_)
        );
        let Some(ty) = self.type_at(value).filter(|_| typed) else {
            return;
        };
        let ty = self.resolved(ty);
        if !self.program().is_subtype(ty) {
            return;
        }
        let Some((subtype, _)) = self.named(ty) else {
            return;
        };
        let Some(result) = result.map(|x| self.resolved(x)) else {
            return;
        };
        let Some(&[payload]) = self.args_of(result, Item::Option) else {
            return;
        };
        let name = self.name_of(subtype);
        if path_text(&callee.object).as_deref() == Some(self.text(name)) {
            return;
        }
        let function = self.intern(&callee.field.kind.name);
        let Some(plain) = self.type_function(subtype, function) else {
            return;
        };
        let program = &self.declared.program;
        let of = &program.decls[plain];
        if !program.sees(self.declared.sources, self.file(), of.visibility, of.file) {
            return;
        }
        let Meaning::Function(of) = program.meaning(plain) else {
            return;
        };
        let Some(of) = program.types.as_func(of.ty) else {
            return;
        };
        let optional = self.args_of(of.ret, Item::Option).is_some();
        if of.params.len() != count || of.defaults != 0 || optional {
            return;
        }
        let what = Aside::Plainer {
            value: path_text(ungrouped(value)).map(Into::into),
            subtype: name,
            function,
            payload: self.shown(payload),
            named: matches!(self.find(self.text(name)), Some(Found::Decl(x)) if x == subtype),
        };
        let at = Extent {
            start: super::syntax::starts_at(&x.func),
            end: x.func.head.span.end,
        };
        let file = self.file();
        self.program().aside(file, at, what, None, None);
    }
}
