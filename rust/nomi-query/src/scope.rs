//! The names that a place sees.

use std::collections::HashSet;

use nomi_check::arena::{FileId, ScopeId};
use nomi_check::names::Name;
use nomi_check::program::{Frame, FrameStart, Means, Program, Target};
use nomi_syntax::token::Pos;

/// A name that a place sees.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Visible {
    /// As the place writes it, which for an import may not be the name of the
    /// declaration.
    pub name: Name,
    pub means: Means,
}

/// The parts of a file with names of their own that `pos` is in, the
/// innermost first. A frame starts after its first byte and ends after its
/// last, so that a cursor on either side of a block's `end` is in the block.
pub fn frames_at(program: &Program, file: FileId, pos: Pos) -> Vec<&Frame> {
    let Some(frames) = program.frames.get(&file) else {
        return Vec::new();
    };
    let last = FrameStart { pos, depth: 0 };
    let around = frames.range(..last).rev();
    around.filter(|x| pos <= x.1.end).map(|x| x.1).collect()
}

/// The names that `pos` sees, the nearest first: what the frames around it
/// define, what the file does, and what every file starts with. A name is
/// there once, for what it means at `pos`. A local that is defined after `pos`
/// is left out, and a declaration in a block is not, since the whole block
/// sees that.
pub fn names_at(program: &Program, file: FileId, pos: Pos) -> Vec<Visible> {
    let mut names = Seen::default();
    for frame in frames_at(program, file, pos) {
        for &id in frame.names.iter().rev() {
            let local = program.locals[id];
            if local.pos < pos {
                names.add(local.name, Means::Local(id));
            }
        }
        for &param in &frame.params {
            let name = program.types.params[param].name;
            names.add(name, Means::Param(param));
        }
        if let Some(block) = frame.block {
            names.add_scope(program, block);
        }
    }
    // A file's scope is inside the prelude's, and std's files have none.
    let mut at = Some(program.files[file].scope);
    while let Some(scope) = at {
        names.add_scope(program, scope);
        at = program.scopes[scope].parent;
    }
    names.out
}

#[derive(Default)]
struct Seen {
    names: HashSet<Name>,
    out: Vec<Visible>,
}

impl Seen {
    fn add(&mut self, name: Name, means: Means) {
        if self.names.insert(name) {
            self.out.push(Visible { name, means });
        }
    }

    /// Adds what `scope` binds, in the order of the text.
    fn add_scope(&mut self, program: &Program, scope: ScopeId) {
        let names = &program.scopes[scope].names;
        let mut names: Vec<_> = names.iter().map(|(&name, x)| (x.pos, name, x)).collect();
        names.sort_by(|a, b| (a.0, program.text(a.1)).cmp(&(b.0, program.text(b.1))));
        for (_, name, binding) in names {
            if let Some(means) = target(binding.target) {
                self.add(name, means);
            }
        }
    }
}

/// What a binding's name means. Nothing for an import that names what no file
/// declares.
pub(crate) fn target(target: Target) -> Option<Means> {
    match target {
        Target::Decl(decl) => Some(Means::Decl(decl)),
        Target::Module(file) => Some(Means::Module(file)),
        Target::Directory(name) => Some(Means::Directory(name)),
        Target::Unresolved => None,
    }
}
