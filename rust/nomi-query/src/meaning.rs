//! What a name stands for, and where else it is written.

use nomi_check::arena::{DeclId, FileId, ImplId, LocalId, ParamId, TypeId};
use nomi_check::names::Name;
use nomi_check::program::{
    Decl, Field, ImplOrigin, Label, LocalKind, Meaning, Means, Program, Shape, Use,
};
use nomi_check::source::Sources;
use nomi_syntax::ast::{ImplConformance, Param, TypeKind};
use nomi_syntax::shape::{cast, View};
use nomi_syntax::token::Pos;

use crate::place::{name_at, nodes_at};
use crate::scope::target;

/// Where a name is written: its file, and where it starts.
pub type Place = (FileId, Pos);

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
/// something, as an import's does, stands for what it uses. Of the name of a
/// type `Signal.Level`, which has a dot, the `Signal` that stands for nothing
/// of its own is a part.
pub fn meaning_at(program: &Program, sources: &Sources, file: FileId, pos: Pos) -> Option<Named> {
    let (start, name) = name_at(&sources[file], pos)?;
    let own = meaning_of(program, file, start, name);
    own.or_else(|| {
        let line = sources[file].line(pos.line)?;
        let in_name = |x: char| x.is_ascii_alphanumeric() || x == '_' || x == '.';
        let (before, after) = line.split_at_checked(start.col as usize - 1)?;
        let first = before.len() - before.trim_end_matches(in_name).len();
        let last = after.find(|x| !in_name(x)).unwrap_or(after.len());
        let text = &line[before.len() - first..before.len() + last];
        let mut at = start.col - first as u32;
        text.split('.').find_map(|part| {
            let place = Pos::new(start.line, at);
            at += part.len() as u32 + 1;
            let mut named = meaning_of(program, file, place, part)?;
            let (whole, len) = written(program, sources, (file, place), named.means);
            named.pos = whole;
            (whole <= start && start < whole.right(len)).then_some(named)
        })
    })
}

/// Where the name of `of` that is at `place` starts, and how many bytes it
/// has. The checker notes a type `Signal.Level` at one part of its name, and a
/// module `db::schema` at each.
pub fn written(program: &Program, sources: &Sources, place: Place, of: Means) -> (Pos, usize) {
    let (file, pos) = place;
    let path = || {
        let Means::Module(_) = of else { return None };
        let line = sources[file].line(pos.line)?;
        let in_path = |x: char| x.is_ascii_alphanumeric() || x == '_' || x == ':';
        let (before, after) = line.split_at_checked(pos.col as usize - 1)?;
        let mut at = before.trim_end_matches(in_path).len();
        let end = line.len() - after.trim_start_matches(in_path).len();
        let mut found: Option<(usize, usize)> = None;
        for part in line[at..end].split("::") {
            let place = (file, Pos::new(pos.line, at as u32 + 1));
            if program.uses.get(&place).is_some_and(|x| x.means == of) {
                found = Some((found.map_or(at, |x| x.0), at + part.len()));
            }
            at += part.len() + 2;
        }
        let (start, end) = found?;
        Some((Pos::new(pos.line, start as u32 + 1), end - start))
    };
    let dotted = || {
        let Means::Decl(decl) = of else { return None };
        let whole = program.text(program.decls[decl].name);
        let (owner, _) = whole.rsplit_once('.')?;
        let line = sources[file].line(pos.line)?;
        let starts = [pos.col, pos.col.saturating_sub(owner.len() as u32 + 1)];
        let is_it = |x: &u32| {
            let text = x.checked_sub(1).and_then(|x| line.get(x as usize..));
            text.is_some_and(|x| x.starts_with(whole))
        };
        let start = starts.into_iter().find(is_it)?;
        Some((Pos::new(pos.line, start), whole.len()))
    };
    let own = || {
        let name = name_at(&sources[file], pos).filter(|x| x.0 == pos);
        (pos, name.map_or(1, |x| x.1.len()))
    };
    dotted().or_else(path).unwrap_or_else(own)
}

/// What the name `name`, which starts at `pos`, stands for.
fn meaning_of(program: &Program, file: FileId, pos: Pos, name: &str) -> Option<Named> {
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
    let place = (file, pos);
    let mut decls = program.decls.iter().filter(|x| x.1.node.is_some());
    let is_it = |x: &Decl| {
        let whole = program.text(x.name);
        let first = || whole.split('.').next() == Some(name);
        (x.file, x.pos) == place && (whole == name || first())
    };
    if let Some((id, _)) = decls.find(|x| is_it(x.1)) {
        return Some(Means::Decl(id));
    }
    let name = program.names.find(name)?;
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
    field(program, place)?;
    Some(Means::Field { file, name, pos })
}

/// The field of a struct or of a variant that is written at `place`.
pub(crate) fn field(program: &Program, place: Place) -> Option<&Field> {
    let fields = fields_around(program, place)?;
    fields.iter().find(|x| x.pos == place.1)
}

/// All the fields of the struct or the variant with the one at `place`.
fn fields_around(program: &Program, place: Place) -> Option<&[Field]> {
    let owners = program.decls.iter().filter(|x| x.1.file == place.0);
    let mut fields = owners.map(|(id, _)| match program.meaning(id) {
        Meaning::Variant(x) => &x.fields[..],
        Meaning::Type(x) => match &x.shape {
            Shape::Struct { fields, .. } => &fields[..],
            _ => &[],
        },
        _ => &[],
    });
    fields.find(|x| x.iter().any(|x| x.pos == place.1))
}

/// Whether `of` is a field of a record, which no declaration has. Each place
/// that writes such a field is one of its own.
pub fn is_of_record(program: &Program, of: Means) -> bool {
    matches!(of, Means::Field { file, pos, .. } if field(program, (file, pos)).is_none())
}

/// What `name` names in the same declaration that `of` is a part of: another
/// field, variant, function or parameter.
pub fn beside(program: &Program, of: Means, name: Name) -> Option<Means> {
    let found = match of {
        Means::Field { file, pos, .. } => {
            let mut fields = fields_around(program, (file, pos))?.iter();
            let pos = fields.find(|x| x.name == name)?.pos;
            Means::Field { file, name, pos }
        }
        Means::Decl(decl) => {
            let decl = &program.decls[decl];
            let block = decl.holder.map(|x| &program.impls[x]);
            let owner = decl.parent.or_else(|| block?.receiver)?;
            let item = || {
                let mut items = block?.items.iter().copied();
                items.find(|&x| program.decls[x].name == name)
            };
            let member = program.members.get(&(owner, name)).copied();
            Means::Decl(member.or_else(item)?)
        }
        Means::Param(param) => {
            let file = program.types.params[param].file;
            let mut frames = program.frames.get(&file)?.values();
            let params = &frames.find(|x| x.params.contains(&param))?.params;
            let is_it = |x: &&ParamId| program.types.params[**x].name == name;
            Means::Param(*params.iter().find(is_it)?)
        }
        Means::Local(local) => {
            let is_param = |x: LocalId| program.locals[x].kind == LocalKind::Param;
            let mut frames = program.frames.get(&program.locals[local].file)?.values();
            let names = &frames.find(|x| x.names.contains(&local))?.names;
            let mut names = names.iter().copied().filter(|_| is_param(local));
            Means::Local(names.find(|&x| is_param(x) && program.locals[x].name == name)?)
        }
        _ => return None,
    };
    (found != of).then_some(found)
}

/// Where what `means` names is defined. A module is at the start of its file.
/// A field of a record is at a place that writes it. A directory, `_` and
/// `old` are nowhere.
pub fn definition(program: &Program, means: Means) -> Option<Place> {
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

/// The name that `of` has where it is defined, which for a module is the last
/// of its path. Nothing for `_` and for `old`.
pub fn name_of(program: &Program, of: Means) -> Option<&str> {
    let name = match of {
        Means::Decl(decl) => program.decls[decl].name,
        Means::Module(file) => return program.files[file].module.rsplit('/').next(),
        Means::Directory(name) | Means::Field { name, .. } => name,
        Means::Param(param) => program.types.params[param].name,
        Means::Local(id) => program.locals[id].name,
        Means::Wildcard | Means::Old => return None,
    };
    Some(program.text(name))
}

/// Every place that defines `of`. A name that the alternatives of an `or`
/// bind is defined in each, and what follows uses the first.
pub fn sites(program: &Program, of: Means) -> Vec<Place> {
    let mut out: Vec<Place> = definition(program, of).into_iter().collect();
    if let (Means::Local(_), Some(&(file, _))) = (of, out.first()) {
        let mut others = program.locals.iter().map(|x| (x.1.file, x.1.pos));
        let own = uses_of(program, of).into_iter().filter(|x| x.0 == file);
        out.extend(own.filter(|x| others.any(|y| y == *x)));
    }
    out
}

/// Every name that stands for `of`, in the order of the files and their text:
/// the punned labels among them, and the names in imports. Where it is defined
/// is not one of them. A body that was not checked has none.
pub fn uses_of(program: &Program, of: Means) -> Vec<Place> {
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
    let mut out: Vec<Place> = same.map(|x| x.0).collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// The labels of the arguments for the parameter that `of` is, `size` in
/// `area(size: 2)`. They name it at each call, and [`uses_of`] has the names
/// in its function's body.
pub fn arguments_of(program: &Program, sources: &Sources, of: Means) -> Vec<Place> {
    let Means::Local(id) = of else {
        return Vec::new();
    };
    let local = program.locals[id];
    let place = Some((local.file, local.pos));
    let labels = program.labels.iter().filter_map(|(&at, x)| match *x {
        Label::Parameter {
            of: Some(decl),
            name,
            ..
        } if name == local.name && program.decls[decl].file == local.file => Some((at, decl)),
        _ => None,
    });
    let own = labels.filter(|x| parameter(program, sources, x.1, local.name) == place);
    let mut out: Vec<Place> = own.map(|x| x.0).collect();
    out.sort_unstable();
    out
}

/// Where the function `of` writes its parameter `name`.
pub fn parameter(program: &Program, sources: &Sources, of: DeclId, name: Name) -> Option<Place> {
    let decl = &program.decls[of];
    let name = program.text(name);
    let mut found = None;
    for around in nodes_at(&sources[decl.file], decl.pos) {
        around.shape.fields(&mut |_, view| {
            if let View::List(all) = view {
                all.each(&mut |x| {
                    let View::Record(x) = x else {
                        return;
                    };
                    if let Some(x) = cast::<Param>(x).filter(|x| &*x.name == name) {
                        found = Some((decl.file, x.pos));
                    }
                });
            }
        });
    }
    found
}

/// Where the text writes the impl `of`: the name of the interface in a
/// `derive`, which may have several, and else the impl's own place.
pub fn written_at(program: &Program, sources: &Sources, of: ImplId) -> Place {
    let block = &program.impls[of];
    let place = (block.file, block.pos);
    if block.origin != ImplOrigin::Derive {
        return place;
    }
    let path = nodes_at(&sources[block.file], block.pos);
    let mut derives = path.iter().filter_map(|x| cast::<ImplConformance>(x.shape));
    let Some(derive) = derives.next() else {
        return place;
    };
    let interfaces = derive.interfaces.iter().chain(derive.interface.as_deref());
    let mut names = interfaces.map(|x| match &x.kind {
        TypeKind::QualifiedType(x) => (block.file, x.member.pos()),
        _ => (block.file, x.pos()),
    });
    let is_it = |x: &Place| {
        let named = program.uses.get(x).map(|x| x.means);
        named == block.interface.map(Means::Decl)
    };
    names.find(is_it).unwrap_or(place)
}

/// The impls of `interface`, whatever wrote them. `Program::heads` has the
/// type that each is for.
pub fn impls_of(program: &Program, interface: DeclId) -> Vec<ImplId> {
    let all = program.impls.iter();
    let of = all.filter(|x| x.1.interface == Some(interface));
    of.map(|x| x.0).collect()
}
