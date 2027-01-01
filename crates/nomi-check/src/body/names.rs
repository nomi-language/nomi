//! The names a body sees, and what it defines.

use nomi_syntax::ast::{NodeId, Span};
use nomi_syntax::token::Pos;

use crate::arena::{DeclId, FileId, LocalId, TypeId};
use crate::names::{is_discard, Name};
use crate::program::{self, Binding, DeclKind, FrameStart, Local, LocalKind, Target};

use super::{Checker, Frame, Ty};

/// What a name stands for where a body writes it.
#[derive(Clone, Copy, Debug)]
pub(super) enum Found {
    Local(LocalId),
    Decl(DeclId),
    Module(FileId),
    /// The directory that an import names with this path.
    Directory(Name),
    /// What an import could not find, which has the error.
    Unresolved,
}

impl Checker<'_, '_> {
    /// What `name` stands for here: a local first, then what a block
    /// declares or imports, then the file.
    pub(super) fn find(&self, name: &str) -> Option<Found> {
        let program = &self.declared.program;
        let name = program.names.find(name)?;
        let target = |target| match target {
            Target::Decl(decl) => Some(Found::Decl(decl)),
            Target::Module(file) => Some(Found::Module(file)),
            Target::Directory(spelled) => Some(Found::Directory(spelled)),
            Target::Unresolved => Some(Found::Unresolved),
        };
        let is_seen = |x: &Binding| {
            let decl = x.target.decl();
            !decl.is_some_and(|x| self.later.contains(&x))
        };
        for frame in self.body.frames.iter().rev() {
            match *frame {
                Frame::Local(local, id) if local == name => return Some(Found::Local(id)),
                Frame::Block(scope) => {
                    let found = program.scopes[scope].names.get(&name);
                    let found = found.filter(|x| x.target != Target::Unresolved);
                    if let Some(x) = found.filter(|x| is_seen(x)) {
                        return target(x.target);
                    }
                }
                Frame::Local(..) => {}
            }
        }
        let scope = self.body.env.scope;
        target(program.lookup_value(scope, name, is_seen)?.target)
    }

    /// Runs `check` in a scope of its own, inside `block`'s when it is one
    /// that declares or imports something. The text of `within` sees what the
    /// scope defines. It is unknown for one that defines nothing, and for a
    /// pattern that is a test, whose names no more than the test sees.
    pub(super) fn in_scope<T>(
        &mut self,
        within: Span,
        block: Option<NodeId>,
        check: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let depth = self.body.frames.len();
        let narrowed = self.body.narrowed.len();
        let outer = self.body.env.scope;
        let scope = block.and_then(|id| {
            let blocks = &self.declared.program.blocks;
            blocks.get(&(self.body.env.file, id)).copied()
        });
        if let Some(scope) = scope {
            self.body.frames.push(Frame::Block(scope));
            self.body.env.scope = scope;
            let program = &self.declared.program;
            let names = program.scopes[scope].names.values();
            let own = names.filter_map(|x| x.target.decl());
            // What the block imports is of another scope.
            let own = own.filter(|&x| program.decls[x].scope == scope);
            let functions = own.filter(|&x| program.decls[x].kind == DeclKind::Function);
            self.later.extend(functions);
        }
        self.body.depth += 1;
        let result = check(self);
        self.body.env.scope = outer;
        let own = self.body.frames.drain(depth..);
        let names: Vec<LocalId> = own
            .filter_map(|x| match x {
                Frame::Local(_, id) => Some(id),
                Frame::Block(_) => None,
            })
            .collect();
        if within.is_known() && (scope.is_some() || !names.is_empty()) {
            let frame = program::Frame {
                end: within.end,
                names,
                params: Vec::new(),
                block: scope,
            };
            let (pos, depth) = (within.start, self.body.depth);
            self.body.parts.set(FrameStart { pos, depth }, frame);
        }
        self.body.depth -= 1;
        self.body.narrowed.truncate(narrowed);
        result
    }

    /// Defines `name` for what follows in its scope. `_` defines nothing and
    /// still has a type.
    pub(super) fn define(&mut self, name: &str, pos: Pos, kind: LocalKind, ty: Ty) -> LocalId {
        let discard = is_discard(name);
        let file = self.file();
        if kind == LocalKind::Binding {
            self.snake(file, pos, name, "binding name");
        }
        let name = self.intern(name);
        let local = Local {
            file,
            name,
            pos,
            kind,
            ty,
        };
        let known = self.kept.locals.get(&(file, pos)).copied();
        let id = match known {
            Some(id) => {
                self.program().locals[id] = local;
                id
            }
            None => {
                let id = self.program().add_local(local);
                self.kept.locals.insert((file, pos), id);
                id
            }
        };
        self.body.defined.push(id);
        if !discard {
            self.body.frames.push(Frame::Local(name, id));
        }
        id
    }

    /// The type a local has here, where a pattern or a rule may have proved
    /// more of it than its definition says.
    pub(super) fn local_type(&self, id: LocalId) -> Ty {
        let mut narrowed = self.body.narrowed.iter().rev();
        let narrowed = narrowed.find_map(|x| x.ty.filter(|_| x.local == id));
        narrowed.or(self.declared.program.locals[id].ty)
    }

    /// Whether `decl` is a type an annotation could name.
    pub(super) fn is_type(&self, decl: DeclId) -> bool {
        self.declared.program.decls[decl].kind.is_type()
    }

    pub(super) fn text(&self, name: Name) -> &str {
        self.declared.program.text(name)
    }

    /// What `decl` is called.
    pub(super) fn name_of(&self, decl: DeclId) -> Name {
        self.declared.program.decls[decl].name
    }

    /// `ty` as the declaration it names, with its arguments.
    pub(super) fn named(&mut self, ty: TypeId) -> Option<(DeclId, Vec<TypeId>)> {
        let ty = self.resolved(ty);
        let (decl, args) = self.declared.program.types.as_named(ty)?;
        Some((decl, args.to_vec()))
    }
}
