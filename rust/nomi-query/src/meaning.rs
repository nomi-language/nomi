//! What a name stands for, and where else it is written.

use nomi_check::arena::{DeclId, FileId, ImplId, TypeId};
use nomi_check::program::{Label, Meaning, Means, Program, Shape, Use};
use nomi_check::source::Sources;
use nomi_syntax::token::Pos;

use crate::place::name_at;
use crate::scope::target;

/// A name in the text, and what it stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Named {
    /// Where it starts.
    pub pos: Pos,
    pub means: Means,
    /// The type at this place, when it is not the one that what it stands for
    /// has everywhere.
    pub ty: Option<TypeId>,
    /// Whether the name is where it is defined.
    pub defines: bool,
}

/// What the name at `pos` stands for. A name that both uses and defines
/// something, as an import's does, stands for what it uses.
pub fn meaning_at(program: &Program, sources: &Sources, file: FileId, pos: Pos) -> Option<Named> {
    let (pos, name) = name_at(&sources[file], pos)?;
    if let Some(&Use { means, ty }) = program.uses.get(&(file, pos)) {
        let defines = definition(program, means) == Some((file, pos));
        return Some(Named {
            pos,
            means,
            ty,
            defines,
        });
    }
    let (means, defines) = match defined_at(program, file, pos, name) {
        Some(means) => (means, true),
        None => {
            let mut imported = program.files[file].imported.iter();
            (target(imported.find(|x| x.pos == pos)?.target)?, false)
        }
    };
    let ty = None;
    Some(Named {
        pos,
        means,
        ty,
        defines,
    })
}

/// What the name at `pos` says as a label: the field of a punned `Point{x:}`,
/// where [`meaning_at`] gives the value, and the parameter of `f(size: 2)`.
pub fn label_at(program: &Program, sources: &Sources, file: FileId, pos: Pos) -> Option<Label> {
    let (pos, _) = name_at(&sources[file], pos)?;
    program.labels.get(&(file, pos)).copied()
}

/// What the name `name`, which starts at `pos`, defines there. A name that the
/// checker makes stands at the text it is made for, which is another.
pub fn defined_at(program: &Program, file: FileId, pos: Pos, name: &str) -> Option<Means> {
    let name = program.names.find(name)?;
    let place = (file, pos);
    let mut decls = program.decls.iter().filter(|x| x.1.node.is_some());
    if let Some((id, _)) = decls.find(|(_, x)| (x.file, x.pos, x.name) == (file, pos, name)) {
        return Some(Means::Decl(id));
    }
    // A body that is checked twice defines its names twice, and the last are
    // the ones its uses name.
    let locals = program.locals.iter();
    if let Some((id, _)) = locals.filter(|(_, x)| (x.file, x.pos) == place).last() {
        return Some(Means::Local(id));
    }
    let mut params = program.types.params.iter();
    let is_param = params.find(|(_, x)| (x.file, x.pos, x.name) == (file, pos, name));
    if let Some((id, _)) = is_param {
        return Some(Means::Param(id));
    }
    let owners = program.decls.iter().filter(|x| x.1.file == file);
    let fields = owners.flat_map(|(id, _)| match program.meaning(id) {
        Meaning::Variant(x) => &x.fields[..],
        Meaning::Type(x) => match &x.shape {
            Shape::Struct { fields, .. } => &fields[..],
            _ => &[],
        },
        _ => &[],
    });
    fields.into_iter().find(|x| x.pos == pos)?;
    Some(Means::Field { file, name, pos })
}

/// Where what `means` names is defined. A module is at the start of its file.
/// A field of a record is at a place that writes it. A directory, `_` and
/// `old` are nowhere.
pub fn definition(program: &Program, means: Means) -> Option<(FileId, Pos)> {
    match means {
        Means::Decl(decl) => Some((program.decls[decl].file, program.decls[decl].pos)),
        Means::Module(file) => Some((file, Pos::new(1, 1))),
        Means::Param(param) => {
            let of = &program.types.params[param];
            Some((of.file, of.pos))
        }
        Means::Local(id) => Some((program.locals[id].file, program.locals[id].pos)),
        Means::Field { file, pos, .. } => Some((file, pos)),
        Means::Directory(_) | Means::Wildcard | Means::Old => None,
    }
}

/// Every name that stands for `of`, in the order of the files and their text:
/// the punned labels among them, and the names in imports. Where it is defined
/// is not one of them. A body that was not checked has none.
pub fn uses_of(program: &Program, of: Means) -> Vec<(FileId, Pos)> {
    let place = definition(program, of);
    // The names of one local are the ones defined at its place, however often
    // its body was checked.
    let is_same = |x: Means| match (x, of) {
        (Means::Local(_), Means::Local(_)) => definition(program, x) == place,
        _ => x == of,
    };
    let uses = program.uses.iter().map(|(&at, x)| (at, x.means));
    let labels = program.labels.iter().filter_map(|(&at, x)| match x {
        Label::Field(x) => Some((at, x.means)),
        Label::Parameter { .. } => None,
    });
    let imports = program.files.iter().flat_map(|(file, x)| {
        let names = x.imported.iter();
        names.filter_map(move |x| Some(((file, x.pos), target(x.target)?)))
    });
    let all = uses.chain(labels).chain(imports);
    let same = all.filter(|x| is_same(x.1) && Some(x.0) != place);
    let mut out: Vec<(FileId, Pos)> = same.map(|x| x.0).collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// The impls of `interface`, whatever wrote them. `Program::heads` has the
/// type that each is for.
pub fn impls_of(program: &Program, interface: DeclId) -> Vec<ImplId> {
    let all = program.impls.iter();
    let of = all.filter(|x| x.1.interface == Some(interface));
    of.map(|x| x.0).collect()
}
