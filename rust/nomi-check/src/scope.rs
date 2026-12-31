//! The scope stage: which declaration each name of each file stands for.
//!
//! It runs in steps, each over every file before the next. A file's own
//! declarations depend on its text alone. A `pub import` gives a file names
//! that others may import, so those are bound next, until none finds more. Then
//! come the other imports, one file at a time ([`in_turn`]), the names that blocks declare and import for
//! themselves, and last the impls, whose interface and type may both be
//! imported.
//!
//! A name an import cannot resolve is bound to [`Target::Unresolved`]: the
//! import has the error, and the uses of the name get none.

use nomi_syntax::ast::{
    Block, Head, ImportStmt, Node, NodeId, NodeKind, TypeExpr, TypeKind, VariantKind, Visibility,
};
use nomi_syntax::shape::{cast, walk, Field, View};
use nomi_syntax::token::Pos;

use crate::arena::{DeclId, FileId, ImplId, ScopeId};
use crate::body::syntax::names_among;
use crate::diagnostic::{Diagnostic, Missing, Problem};
use crate::known::{Item, ITEMS};
use crate::names::{is_discard, Name};
use crate::print::spelled;
use crate::program::{
    Binding, Decl, DeclKind, FileScope, Impl, ImplOrigin, ImportedName, Listed, LocalKind, Means,
    ModuleImport, Program, Target, Use,
};
use crate::related::Beside;
use crate::rules::decls;
use crate::source::{Extent, Lacks, Reached, Sources};
use crate::suggest::did_you_mean;
use crate::table::{HashMap, HashSet};

/// The interfaces `derive` can write an impl of, and the function it writes
/// for those that need one a caller can name.
const DERIVED: &[(Item, Option<&str>)] = &[
    (Item::Equatable, None),
    (Item::Hashable, None),
    (Item::Comparable, Some("compare")),
    (Item::Debug, None),
    (Item::Display, None),
    (Item::ToJson, Some("to_json")),
    (Item::FromJson, Some("from_json")),
    (Item::Variants, Some("variants")),
];

/// The interface that a `derive` calls `name`.
pub(crate) fn derivable(name: &str) -> Option<Item> {
    let mut all = DERIVED.iter().map(|x| x.0);
    all.find(|&x| known_name(x) == name)
}

/// The names of the interfaces that a `derive` writes.
pub(crate) fn derivables() -> impl Iterator<Item = &'static str> {
    DERIVED.iter().map(|x| known_name(x.0))
}

const PRELUDE: &str = "std/prelude";

/// Binds every name of every file. It answers what the names inside blocks do
/// wrong, which is said with the bodies.
pub fn run(sources: &Sources, program: &mut Program) -> Vec<Diagnostic> {
    let mut stage = Scoping {
        sources,
        program,
        written: Vec::new(),
        misnamed: Vec::new(),
    };
    let files = stage.program.new_files(sources);
    stage.program.in_session = sources.session.as_ref().map(|session| {
        let names = session.names.iter();
        names.map(|x| stage.program.names.intern(x)).collect()
    });
    let made = stage.program.prelude;
    let prelude = made.unwrap_or_else(|| stage.program.add_scope(None));
    for file in sources.ids().skip(stage.program.files.len()) {
        stage.declare_file(file, prelude);
    }
    if made.is_none() {
        for &(item, module, name) in ITEMS {
            stage.find_known(item, module, name);
        }
    }
    let mut bound = stage.reexports(&files);
    if made.is_none() {
        stage.fill_prelude(prelude);
        stage.program.prelude = Some(prelude);
    }
    let from = stage.program.diagnostics.len();
    for file in in_turn(sources, &files) {
        let scope = stage.program.files[file].scope;
        for import in imports(&sources[file].tree) {
            if !bound.remove(&(file, import.head.id)) {
                stage.import(file, scope, import);
            }
        }
    }
    stage.meant_names();
    stage.program.diagnostics[from..].sort_by_key(|x| x.file);
    let mut inside = Vec::new();
    for &file in &files {
        let scope = stage.program.files[file].scope;
        let mut loose = HashMap::default();
        for node in &sources[file].tree {
            stage.loose(file, scope, node, &mut loose);
            let from = stage.program.diagnostics.len();
            stage.blocks(file, scope, node.view());
            stage.meant_names();
            inside.append(&mut stage.program.diagnostics.split_off(from));
        }
    }
    stage.reserved_names(prelude);
    stage.impls(&files);
    for file in files {
        decls::decls(sources, program, file);
    }
    inside
}

/// An import, alone or in a block of them.
#[derive(Clone, Copy)]
pub struct Import<'s> {
    pub(crate) head: &'s Head,
    pub(crate) stmt: &'s ImportStmt,
}

/// The files in the order their imports are bound: std's, the program's by
/// their keys, and the entry. A name that a file only imports can be imported
/// from it by those that come after it.
fn in_turn(sources: &Sources, files: &[FileId]) -> Vec<FileId> {
    let mut files = files.to_vec();
    files.sort_by_key(|&x| {
        let key = match sources.is_std(x) {
            true => "",
            false => &sources[x].module,
        };
        (sources.entry == Some(x), !sources.is_std(x), key)
    });
    files
}

/// The files of `program`, each after the files it imports. Of files that
/// import each other, the one reached last is first.
pub(crate) fn dependencies_first(sources: &Sources, program: &Program) -> Vec<FileId> {
    fn reach(sources: &Sources, file: FileId, seen: &mut HashSet<FileId>, out: &mut Vec<FileId>) {
        if !seen.insert(file) {
            return;
        }
        for import in imports(&sources[file].tree) {
            let path = path_of(&import.stmt.module_path);
            if let Some((home, _)) = imported_file(sources, file, import.stmt, &path) {
                reach(sources, home, seen, out);
            }
        }
        out.push(file);
    }
    let mut seen = HashSet::default();
    let mut out = Vec::new();
    for file in program.files_of(sources) {
        reach(sources, file, &mut seen, &mut out);
    }
    out
}

/// What every program has of std, with all that these import (`stdBaseModules`
/// in std/shared.go).
const BASE: [&str; 3] = [PRELUDE, "std/assertions", "std/io"];

/// The modules of std that the program reaches: those every one has, those that
/// its files import, in a body too, and what each of these imports. This is
/// what has a module of std parsed, but for what reads the whole of it.
pub(crate) fn std_reached(sources: &Sources) -> HashSet<FileId> {
    let is_root = |&x: &FileId| !sources.is_std(x) || sources.entry == Some(x);
    let mut roots: Vec<FileId> = sources.ids().filter(is_root).collect();
    let exports = |x: &Node| matches!(&x.kind, NodeKind::FuncDef(x) if x.export);
    // The arguments of an exported function cross as JSON.
    let is_called = roots.iter().any(|&x| sources[x].tree.iter().any(exports));
    let base = BASE.iter().chain(is_called.then_some(&"std/json"));
    roots.extend(base.filter_map(|x| sources.find(x)));
    let mut out = sources.follow(roots, |file| match sources.is_std(file) {
        true => sources.leads(file, || imported_files(sources, file)),
        false => imported_files(sources, file),
    });
    out.retain(|&x| sources.is_std(x));
    out
}

/// The files that the imports of `file` name, those in its bodies too.
fn imported_files(sources: &Sources, file: FileId) -> Vec<FileId> {
    let mut out = Vec::new();
    walk(sources[file].tree.view(), &mut |_, shape| {
        let Some(stmt) = cast::<ImportStmt>(shape) else {
            return true;
        };
        let path = path_of(&stmt.module_path);
        out.extend(imported_file(sources, file, stmt, &path).map(|x| x.0));
        out.extend(stmt.path_uses.iter().filter_map(|used| {
            let path: Vec<&str> = path.iter().copied().chain(used.split("::")).collect();
            sources.import(file, &path)
        }));
        true
    });
    out
}

/// The file at the longest start of `path` that is one, and the names after
/// it, which are types inside the file.
fn imported_file<'p>(
    sources: &Sources,
    from: FileId,
    import: &ImportStmt,
    path: &'p [&'p str],
) -> Option<(FileId, &'p [&'p str])> {
    let least = (import.file_segments as usize).max(1);
    (least..=path.len()).rev().find_map(|split| {
        let file = sources.import(from, &path[..split])?;
        Some((file, &path[split..]))
    })
}

/// The imports among `nodes`, in order.
pub fn imports(nodes: &[Node]) -> impl Iterator<Item = Import<'_>> {
    nodes.iter().flat_map(|node| {
        let (one, block) = match &node.kind {
            NodeKind::ImportStmt(stmt) => (
                Some(Import {
                    head: &node.head,
                    stmt,
                }),
                &[][..],
            ),
            NodeKind::ImportBlock(block) => (None, &block.entries[..]),
            _ => (None, &[][..]),
        };
        one.into_iter().chain(block.iter().map(|entry| Import {
            head: &entry.head,
            stmt: &entry.kind,
        }))
    })
}

impl Import<'_> {
    fn reexports_names(self) -> bool {
        self.stmt.public && !self.stmt.names.is_empty()
    }

    /// The path as written, up to the file.
    fn spelled(self) -> String {
        let path = path_of(&self.stmt.module_path);
        match self.stmt.file_segments as usize {
            0 => path.join("::"),
            n => path[..n.min(path.len())].join("::"),
        }
    }
}

/// Whether a block's statement declares a name for the block.
fn declares_in_block(stmt: &Node) -> bool {
    matches!(
        stmt.kind,
        NodeKind::FuncDef(_)
            | NodeKind::StructDef(_)
            | NodeKind::EnumDef(_)
            | NodeKind::TypeDef(_)
            | NodeKind::TypeAlias(_)
            | NodeKind::InterfaceDef(_)
    )
}

/// The text of a name in an import.
pub(crate) fn name_of(node: &Node) -> &str {
    match &node.kind {
        NodeKind::Ident(x) => &x.name,
        NodeKind::TypeIdent(x) => &x.name,
        _ => "",
    }
}

fn path_of(nodes: &[Node]) -> Vec<&str> {
    nodes.iter().map(name_of).collect()
}

/// The name a type is declared under, without its arguments, and the module
/// written before it: `Option` of `Option<T>`, `Post` in `db::posts` of
/// `db::posts.Post`, and `Json.Error`.
pub fn head_name(ty: &TypeExpr) -> Option<(Option<&str>, String)> {
    match &ty.kind {
        TypeKind::SimpleType(x) => Some((None, x.name.to_string())),
        TypeKind::GenericType(x) => Some((None, x.name.to_string())),
        TypeKind::QualifiedType(x) => {
            let (_, member) = head_name(&x.member)?;
            if x.module.starts_with(char::is_uppercase) {
                Some((None, format!("{}.{member}", x.module)))
            } else {
                Some((Some(&x.module), member))
            }
        }
        _ => None,
    }
}

fn at(node: &Node) -> (NodeId, Pos) {
    (node.head.id, node.head.pos)
}

struct Scoping<'a> {
    sources: &'a Sources,
    program: &'a mut Program,
    /// The interface and the type each written impl names, until the imports
    /// are bound.
    written: Vec<(ImplId, Option<&'a TypeExpr>, &'a TypeExpr)>,
    misnamed: Vec<Misnamed>,
}

/// An import of a name that its file does not have.
struct Misnamed {
    /// The index of the error that says so.
    at: usize,
    home: FileId,
}

/// A declaration as its syntax gives it.
struct Written<'a> {
    head: &'a Head,
    pos: Pos,
    name: &'a str,
    kind: DeclKind,
    visibility: Visibility,
    opaque: bool,
}

impl<'a> Scoping<'a> {
    fn report(&mut self, file: FileId, pos: Pos, width: usize, problem: Problem) {
        let mut at = Extent::from(pos);
        if width > 0 {
            at.end = pos.right(width);
        }
        let found = Diagnostic::new(file, at, problem);
        self.program.diagnostics.push(found);
    }

    // Declarations.

    fn declare_file(&mut self, file: FileId, prelude: ScopeId) {
        let source = &self.sources[file];
        let parent = (&*source.package != "std").then_some(prelude);
        let scope = self.program.add_scope(parent);
        self.program.files.push(FileScope {
            module: source.module.clone(),
            scope,
            modules: Vec::new(),
            imported: Vec::new(),
        });
        if !self.program.has(file) {
            return;
        }
        for node in &source.tree {
            self.declare(file, scope, node);
        }
        let name = self.program.names.intern(source.short_name());
        self.program.scopes[scope]
            .names
            .entry(name)
            .or_insert(Binding {
                target: Target::Module(file),
                visibility: Visibility::Internal,
                pos: Pos::new(1, 1),
                imported: false,
            });
    }

    /// Declares what `node` declares, in a file's scope or a block's.
    pub(crate) fn declare(&mut self, file: FileId, scope: ScopeId, node: &'a Node) {
        let written = |name: &'a str, kind, visibility, opaque| Written {
            head: &node.head,
            pos: node.head.pos,
            name,
            kind,
            visibility,
            opaque,
        };
        match &node.kind {
            NodeKind::FuncDef(x) => {
                self.bind(
                    file,
                    scope,
                    written(&x.name, DeclKind::Function, x.visibility, false),
                );
            }
            NodeKind::ExternFunc(x) => {
                let kind = DeclKind::HostFunction;
                self.bind(file, scope, written(&x.name, kind, x.visibility, false));
            }
            NodeKind::OnceBinding(x) => {
                self.bind(
                    file,
                    scope,
                    written(&x.name, DeclKind::Once, x.visibility, false),
                );
            }
            NodeKind::EmbedDecl(x) => {
                let head = written(&x.name, DeclKind::Once, x.visibility, false);
                let pos = x.name_pos;
                self.bind(file, scope, Written { pos, ..head });
            }
            NodeKind::KeywordDecl(x) => {
                let kind = match &*x.keyword {
                    "phrase" => DeclKind::Function,
                    "noun" => DeclKind::Once,
                    // One of no such keyword declares nothing.
                    _ => return,
                };
                let head = written(&x.name, kind, x.visibility, false);
                let pos = x.name_pos;
                self.bind(file, scope, Written { pos, ..head });
            }
            NodeKind::StructDef(x) => {
                let kind = DeclKind::Struct;
                let ty = self.bind(file, scope, written(&x.name, kind, x.visibility, x.opaque));
                self.body(file, scope, node, ty, &x.items);
            }
            NodeKind::TypeDef(x) => {
                let kind = DeclKind::Distinct;
                let ty = self.bind(file, scope, written(&x.name, kind, x.visibility, x.opaque));
                self.dotted(file, scope, ty);
                self.body(file, scope, node, ty, &x.items);
            }
            NodeKind::ExternType(x) => {
                let kind = DeclKind::HostType;
                let ty = self.bind(file, scope, written(&x.name, kind, x.visibility, false));
                self.dotted(file, scope, ty);
                self.body(file, scope, node, ty, &x.items);
            }
            NodeKind::TypeAlias(x) => {
                let kind = DeclKind::Alias;
                let ty = self.bind(file, scope, written(&x.name, kind, x.visibility, false));
                self.dotted(file, scope, ty);
            }
            NodeKind::EnumDef(x) => {
                let kind = DeclKind::Enum;
                let ty = self.bind(file, scope, written(&x.name, kind, x.visibility, x.opaque));
                self.dotted(file, scope, ty);
                for variant in &x.variants {
                    let decl = self.add(
                        file,
                        scope,
                        Written {
                            head: &variant.head,
                            pos: variant.head.pos,
                            name: &variant.kind.name,
                            kind: DeclKind::Variant,
                            visibility: x.visibility,
                            opaque: false,
                        },
                    );
                    self.program.decls[decl].parent = Some(ty);
                    let name = self.program.decls[decl].name;
                    self.program.members.insert((ty, name), decl);
                    let free = match self.program.scopes[scope].names.get(&name) {
                        None => true,
                        Some(prior) => !prior.imported && self.yields_to_variant(prior.target),
                    };
                    if variant.kind.kind != VariantKind::Embedded && free {
                        self.put(scope, name, decl);
                    }
                }
                self.body(file, scope, node, ty, &x.items);
            }
            NodeKind::InterfaceDef(x) => {
                let kind = DeclKind::Interface;
                let ty = self.bind(file, scope, written(&x.name, kind, x.visibility, false));
                for method in &x.methods {
                    let decl = self.add(
                        file,
                        scope,
                        Written {
                            head: &method.head,
                            pos: method.head.pos,
                            name: &method.kind.name,
                            kind: DeclKind::Member,
                            visibility: x.visibility,
                            opaque: false,
                        },
                    );
                    self.program.decls[decl].parent = Some(ty);
                    let name = self.program.decls[decl].name;
                    self.program.members.insert((ty, name), decl);
                    let taken = self.program.scopes[scope].names.contains_key(&name);
                    if x.visibility == Visibility::Public && !taken {
                        self.put(scope, name, decl);
                    }
                }
            }
            NodeKind::ImplBlock(x) => {
                let Some(receiver) = x.receiver.as_deref() else {
                    return;
                };
                let id = self.add_impl(file, ImplOrigin::Block, at(node), None, None);
                self.items(file, scope, id, None, &x.items);
                self.written.push((id, x.interface.as_deref(), receiver));
            }
            _ => {}
        }
    }

    /// Gives each block in `view` that declares or imports something a scope
    /// of its own, inside the one around it.
    fn blocks(&mut self, file: FileId, scope: ScopeId, view: View<'a>) {
        walk(view, &mut |head, shape| {
            let (Some(head), Some(block)) = (head, cast::<Block>(shape)) else {
                return true;
            };
            if !block.stmts.iter().any(declares_in_block) && imports(&block.stmts).next().is_none()
            {
                return true;
            }
            let inner = self.program.add_scope(Some(scope));
            self.program.blocks.insert((file, head.id), inner);
            for stmt in block.stmts.iter().filter(|x| declares_in_block(x)) {
                self.declare(file, inner, stmt);
            }
            for import in imports(&block.stmts) {
                self.import(file, inner, import);
            }
            for stmt in &block.stmts {
                self.blocks(file, inner, stmt.view());
            }
            false
        });
    }

    /// Reports a binding among the declarations of `file` whose name the file
    /// has already, from a declaration or from a statement before it, whose
    /// names are `bound`.
    fn loose(
        &mut self,
        file: FileId,
        scope: ScopeId,
        node: &'a Node,
        bound: &mut HashMap<&'a str, Pos>,
    ) {
        let pattern = match &node.kind {
            NodeKind::Binding(x) if !is_discard(&x.name) => {
                let (name, pos) = (self.program.names.intern(&x.name), node.head.pos);
                let before = bound.entry(&x.name).or_insert(pos);
                if *before != pos {
                    let first = Some((file, *before));
                    self.already_defined((file, pos), name, LocalKind::Binding.label(), first);
                } else {
                    self.redeclares(file, scope, name, pos);
                }
                return;
            }
            NodeKind::PatternDestructure(x) => &x.pattern,
            NodeKind::PatternBinding(x) => &x.pattern,
            _ => return,
        };
        let names = names_among(pattern, false).into_iter();
        bound.extend(names.map(|x| (x.name, x.pos)));
    }

    fn add(&mut self, file: FileId, scope: ScopeId, written: Written<'_>) -> DeclId {
        let name = self.program.names.intern(written.name);
        self.program.add_decl(Decl {
            file,
            scope,
            name,
            pos: written.pos,
            kind: written.kind,
            visibility: written.visibility,
            opaque: written.opaque,
            parent: None,
            holder: None,
            node: Some(written.head.id),
        })
    }

    /// Adds a declaration and gives it its name in `scope`, unless another
    /// declaration has it.
    fn bind(&mut self, file: FileId, scope: ScopeId, written: Written<'_>) -> DeclId {
        let decl = self.add(file, scope, written);
        let Decl { name, pos, .. } = self.program.decls[decl];
        if !self.redeclares(file, scope, name, pos) {
            self.put(scope, name, decl);
        }
        decl
    }

    fn put(&mut self, scope: ScopeId, name: Name, decl: DeclId) {
        let Decl {
            visibility, pos, ..
        } = self.program.decls[decl];
        self.program.scopes[scope].names.insert(
            name,
            Binding {
                target: Target::Decl(decl),
                visibility,
                pos,
                imported: false,
            },
        );
    }

    fn yields_to_variant(&self, target: Target) -> bool {
        target.decl().is_some_and(|decl| {
            let kind = self.program.decls[decl].kind;
            matches!(kind, DeclKind::Variant | DeclKind::Member)
        })
    }

    /// Reports `name` when `scope` holds it for a declaration that keeps it.
    /// A module's name, an interface's function and a variant of this file
    /// give theirs up.
    fn redeclares(&mut self, file: FileId, scope: ScopeId, name: Name, pos: Pos) -> bool {
        let Some(&prior) = self.program.scopes[scope].names.get(&name) else {
            return false;
        };
        let label = match prior.target {
            Target::Module(_) | Target::Directory(_) => return false,
            Target::Unresolved => "binding",
            Target::Decl(decl) => match self.program.decls[decl].kind {
                DeclKind::Member => return false,
                DeclKind::Variant if !prior.imported => return false,
                kind => kind.label(),
            },
        };
        let first = prior.target.decl().map(|x| &self.program.decls[x]);
        let first = first.map(|x| (x.file, x.pos));
        self.already_defined((file, pos), name, label, first);
        true
    }

    fn already_defined(
        &mut self,
        (file, pos): (FileId, Pos),
        name: Name,
        prior: &'static str,
        first: Option<(FileId, Pos)>,
    ) {
        let mut found = Diagnostic::new(file, pos, Problem::AlreadyDefined { name, prior });
        if let Some(first) = first.filter(|x| x.0 == file || !self.sources.is_std(x.0)) {
            let at = Extent::of_name(first.1, self.program.text(name));
            found = found.beside(first.0, at, Beside::FirstDefined(name));
        }
        self.program.diagnostics.push(found);
    }

    /// Makes `Json.Error` a member of `Json`, when this file declares both.
    fn dotted(&mut self, file: FileId, scope: ScopeId, decl: DeclId) {
        let Decl { name, pos, .. } = self.program.decls[decl];
        let Some((owner, member)) = self.program.names.split(name) else {
            return;
        };
        let (owner, member) = (owner.to_string(), member.to_string());
        let owner = self.program.names.intern(&owner);
        let member = self.program.names.intern(&member);
        let Some(parent) = self.program.lookup_decl(scope, owner) else {
            return;
        };
        let parent_decl = &self.program.decls[parent];
        if parent_decl.file != file || !parent_decl.kind.is_type() {
            return;
        }
        if let Some(&prior) = self.program.members.get(&(parent, member)) {
            let line = self.program.decls[prior].pos.line;
            let problem = Problem::DuplicateMember {
                owner,
                member,
                line,
            };
            self.report(file, pos, 0, problem);
            return;
        }
        self.program.members.insert((parent, member), decl);
    }

    // Impls.

    fn add_impl(
        &mut self,
        file: FileId,
        origin: ImplOrigin,
        (node, pos): (NodeId, Pos),
        receiver: Option<DeclId>,
        interface: Option<DeclId>,
    ) -> ImplId {
        self.program.add_impl(Impl {
            file,
            origin,
            node,
            pos,
            receiver,
            interface,
            items: Vec::new(),
        })
    }

    /// The functions in a type's own declaration.
    fn body(
        &mut self,
        file: FileId,
        scope: ScopeId,
        node: &'a Node,
        ty: DeclId,
        items: &'a [Node],
    ) {
        // A type that a body declares has no functions, which is reported there.
        if items.is_empty() || scope != self.program.files[file].scope {
            return;
        }
        let id = self.add_impl(file, ImplOrigin::TypeBody, at(node), Some(ty), None);
        self.items(file, scope, id, Some(ty), items);
    }

    fn items(
        &mut self,
        file: FileId,
        scope: ScopeId,
        id: ImplId,
        owner: Option<DeclId>,
        items: &'a [Node],
    ) {
        for item in items {
            let (name, kind, visibility): (&str, _, _) = match &item.kind {
                NodeKind::FuncDef(x) => (&x.name, DeclKind::Function, x.visibility),
                NodeKind::ExternFunc(x) => (&x.name, DeclKind::HostFunction, x.visibility),
                NodeKind::OnceBinding(x) => (&x.name, DeclKind::Once, x.visibility),
                _ => continue,
            };
            let decl = self.add(
                file,
                scope,
                Written {
                    head: &item.head,
                    pos: item.head.pos,
                    name,
                    kind,
                    visibility,
                    opaque: false,
                },
            );
            self.hold(id, owner, decl);
        }
    }

    /// Puts `decl` in an impl, and among its type's members when the impl is
    /// the type's own.
    fn hold(&mut self, id: ImplId, owner: Option<DeclId>, decl: DeclId) {
        self.program.decls[decl].holder = Some(id);
        self.program.impls[id].items.push(decl);
        let Decl {
            name, visibility, ..
        } = self.program.decls[decl];
        if let Some(owner) = owner.filter(|_| visibility == Visibility::Public) {
            self.program.members.entry((owner, name)).or_insert(decl);
        }
    }

    /// A function the checker writes, whose body a later stage gives it.
    fn made(&mut self, id: ImplId, owner: Option<DeclId>, name: &str, visibility: Visibility) {
        let name = self.program.names.intern(name);
        let Impl { file, pos, .. } = self.program.impls[id];
        let decl = self.program.add_decl(Decl {
            file,
            scope: self.program.files[file].scope,
            name,
            pos,
            kind: DeclKind::Function,
            visibility,
            opaque: false,
            parent: None,
            holder: None,
            node: None,
        });
        self.hold(id, owner, decl);
    }

    fn impls(&mut self, files: &[FileId]) {
        for &file in files {
            self.conversions_over_subtypes(file);
        }
        for (id, interface, receiver) in std::mem::take(&mut self.written) {
            let file = self.program.impls[id].file;
            let scope = self.program.files[file].scope;
            let resolved = self.type_named(scope, receiver);
            let alias = resolved
                .and_then(|x| decls::for_alias(self.sources, self.program, receiver, interface, x));
            if let Some(what) = alias {
                let problem = Problem::Misdeclared(Box::new(what));
                self.report(file, receiver.head.pos, 0, problem);
                continue;
            }
            self.program.impls[id].receiver = resolved;
            let Some(interface) = interface else {
                let owner = self.program.impls[id].receiver;
                for item in self.program.impls[id].items.clone() {
                    let Decl {
                        name, visibility, ..
                    } = self.program.decls[item];
                    if let Some(owner) = owner.filter(|_| visibility == Visibility::Public) {
                        self.program.members.entry((owner, name)).or_insert(item);
                    }
                }
                continue;
            };
            let named = self.interface_named(id, scope, interface);
            self.program.impls[id].interface = named;
            let built_in = named.and_then(|x| decls::built_in(self.program, receiver, x));
            if let Some(what) = built_in {
                let problem = Problem::Misdeclared(Box::new(what));
                self.report(file, self.program.impls[id].pos, 0, problem);
            }
        }
        for &file in files {
            self.make_impls(file);
        }
        for id in self.program.new_impls() {
            self.take_visibility(id);
            let of = &self.program.impls[id];
            if let (Some(receiver), Some(interface)) = (of.receiver, of.interface) {
                let answers = self.program.answers.entry((receiver, interface));
                answers.or_default().push(id);
            }
        }
        for &file in files {
            self.bind_defaults(file);
        }
    }

    /// The declaration a type annotation's head names in `scope`.
    fn type_named(&self, scope: ScopeId, ty: &TypeExpr) -> Option<DeclId> {
        let (module, name) = head_name(ty)?;
        self.program.find_type(scope, module, &name)
    }

    fn interface_named(&mut self, id: ImplId, scope: ScopeId, ty: &TypeExpr) -> Option<DeclId> {
        let Impl { file, pos, .. } = self.program.impls[id];
        let found = self.type_named(scope, ty);
        let problem = match found {
            Some(decl) if self.program.decls[decl].kind == DeclKind::Interface => return found,
            Some(decl) => Problem::NotAnInterface {
                name: self.program.decls[decl].name,
            },
            None => {
                let (module, text) = head_name(ty)?;
                let name = self.program.names.intern(&text);
                // A function's name, or one from an import that failed.
                if module.is_none() && self.program.lookup(scope, name).is_some() {
                    Problem::NotAnInterface { name }
                } else {
                    let name = module.map_or(text.clone(), |m| format!("{m}.{text}"));
                    Problem::UndefinedInterface { name: name.into() }
                }
            }
        };
        self.report(file, pos, 0, problem);
        None
    }

    /// The impls `file` does not write as blocks: what it derives, the name
    /// alone as the `Debug` of an opaque or a host type, and the conversion
    /// into a type with a rule.
    fn make_impls(&mut self, file: FileId) {
        let scope = self.program.files[file].scope;
        let sources = self.sources;
        for node in &sources[file].tree {
            let NodeKind::ImplConformance(x) = &node.kind else {
                continue;
            };
            let Some(receiver) = x.receiver.as_deref() else {
                continue;
            };
            let receiver = self.type_named(scope, receiver);
            for interface in &x.interfaces {
                let derived = head_name(interface).and_then(|(_, name)| {
                    DERIVED.iter().find(|(item, _)| known_name(*item) == name)
                });
                let Some(&(item, function)) = derived else {
                    continue;
                };
                self.derived_in_scope(file, scope, (item, interface), receiver);
                let interface = self.program.known.get(item);
                let id = self.add_impl(file, ImplOrigin::Derive, at(node), receiver, interface);
                if let Some(function) = function {
                    self.made(id, None, function, Visibility::Internal);
                }
            }
        }
        let debug = self.program.known.get(Item::Debug);
        let mut shown: Vec<DeclId> = self
            .program
            .impls_of(file)
            .filter(|(_, x)| x.interface.is_some() && x.interface == debug)
            .filter_map(|(_, x)| x.receiver)
            .collect();
        for (node, ty) in self.types_of(file) {
            let named_only = match &node.kind {
                NodeKind::ExternType(_) => true,
                NodeKind::TypeDef(x) => x.opaque && !(x.subtype && x.inner_type_expr.is_some()),
                _ => self.program.decls[ty].opaque,
            };
            if named_only && !shown.contains(&ty) {
                shown.push(ty);
                let origin = ImplOrigin::NameOnlyDebug;
                let id = self.add_impl(file, origin, at(node), Some(ty), debug);
                self.made(id, None, "inspect", Visibility::Internal);
            }
        }
        // A type in a body is one that no impl can name.
        let own = self.program.decls_of(file);
        let within = own.filter(|(_, x)| x.scope != scope && x.opaque && x.kind.is_type());
        let within: Vec<(DeclId, NodeId, Pos)> = within
            .filter_map(|(id, x)| Some((id, x.node?, x.pos)))
            .collect();
        for (ty, node, pos) in within {
            let origin = ImplOrigin::NameOnlyDebug;
            let id = self.add_impl(file, origin, (node, pos), Some(ty), debug);
            self.made(id, None, "inspect", Visibility::Internal);
        }
        for (node, ty) in self.types_of(file) {
            let own = match &node.kind {
                NodeKind::TypeDef(x) if x.inner_type_expr.is_none() => continue,
                NodeKind::TypeDef(x) if x.subtype => true,
                NodeKind::TypeDef(x) if x.rule.is_some() => false,
                NodeKind::StructDef(x) if x.rule.is_some() && x.type_params.is_empty() => true,
                _ => continue,
            };
            if own {
                let origin = ImplOrigin::OwnOptionFrom;
                let id = self.add_impl(file, origin, at(node), Some(ty), None);
                let visibility = self.program.decls[ty].visibility;
                self.made(id, Some(ty), "option_from", visibility);
            } else {
                self.conversion(file, node, ty);
            }
        }
    }

    /// Reports an interface that a `derive` names and the file does not see.
    /// Every type has a `Debug`, so its name needs no import.
    fn derived_in_scope(
        &mut self,
        file: FileId,
        scope: ScopeId,
        (item, written): (Item, &TypeExpr),
        receiver: Option<DeclId>,
    ) {
        let qualified = head_name(written).is_some_and(|x| x.0.is_some());
        let name = self.program.names.find(known_name(item));
        let found = name.filter(|_| !qualified);
        let found = found.and_then(|x| Some((x, self.program.lookup(scope, x)?.target)));
        if let (Some((name, Target::Unresolved)), Some(receiver)) = (found, receiver) {
            let pos = self.program.decls[receiver].pos;
            return self.report(file, pos, 0, Problem::NotAnInterface { name });
        }
        let seen = match qualified {
            true => self.type_named(scope, written).is_some(),
            false => name.is_some_and(|x| self.program.lookup(scope, x).is_some()),
        };
        let module = ITEMS.iter().find(|x| x.0 == item).map_or("", |x| x.1);
        let named = self.type_named(scope, written);
        let named = named.filter(|&x| self.program.decls[x].kind == DeclKind::Interface);
        let other = named.filter(|&x| self.program.known.get(item) != Some(x));
        if let (Some(other), Some(receiver)) = (other, receiver) {
            let home = self.program.decls[other].file;
            let home = &self.program.files[home].module;
            let problem = Problem::DerivedOther {
                written: spelled(written).into(),
                ty: self.program.decls[receiver].name,
                home: (self.program.decls[other].file != file)
                    .then(|| home.replace('/', "::").into()),
                name: known_name(item).into(),
                std: module.replace('/', "::").into(),
            };
            return self.report(file, written.head.pos, 0, problem);
        }
        if seen || item == Item::Debug && !qualified {
            return;
        }
        let mut import = module.replace('/', "::");
        if !qualified {
            import = format!("{import}.{}", known_name(item));
        }
        let problem = Problem::DerivedOutOfScope {
            written: spelled(written).into(),
            import: import.into(),
        };
        self.report(file, written.head.pos, 0, problem);
    }

    /// `impl OptionFrom` of a `type` whose values a rule can refuse.
    fn conversion(&mut self, file: FileId, node: &Node, ty: DeclId) {
        let interface = self.program.known.get(Item::OptionFrom);
        let origin = ImplOrigin::OptionFrom;
        let id = self.add_impl(file, origin, at(node), Some(ty), interface);
        self.made(id, None, "option_from", Visibility::Internal);
    }

    /// The conversions into each `type` of `file` that has no rule of its own
    /// and is over a subtype. Only the names it resolves to say which are.
    fn conversions_over_subtypes(&mut self, file: FileId) {
        let scope = self.program.files[file].scope;
        for (node, ty) in self.types_of(file) {
            let NodeKind::TypeDef(x) = &node.kind else {
                continue;
            };
            let over = x.inner_type_expr.as_deref();
            let over = over.filter(|_| !x.subtype && x.rule.is_none());
            if over.is_some_and(|over| self.names_subtype(scope, over, 0)) {
                self.conversion(file, node, ty);
            }
        }
    }

    /// Whether `ty` names a subtype, itself or through aliases, or joins
    /// one to others.
    fn names_subtype(&self, scope: ScopeId, ty: &TypeExpr, depth: usize) -> bool {
        if let TypeKind::ConjunctionType(x) = &ty.kind {
            let mut members = x.members.iter();
            return members.any(|x| self.names_subtype(scope, x, depth));
        }
        let Some(decl) = self.type_named(scope, ty) else {
            return false;
        };
        let of = &self.program.decls[decl];
        let tree = &self.sources[of.file].tree;
        let node = tree.iter().find(|x| Some(x.head.id) == of.node);
        match node.map(|x| &x.kind) {
            Some(NodeKind::TypeDef(x)) => x.subtype,
            // An alias on a cycle is reported where it is resolved.
            Some(NodeKind::TypeAlias(x)) if depth < 32 => {
                let target = x.target_type_expr.as_deref();
                target.is_some_and(|x| self.names_subtype(of.scope, x, depth + 1))
            }
            _ => false,
        }
    }

    /// The types `file` declares at its top level, with their syntax.
    fn types_of(&self, file: FileId) -> Vec<(&'a Node, DeclId)> {
        let by_node: HashMap<NodeId, DeclId> = self
            .program
            .decls_of(file)
            .filter(|(_, x)| x.kind.is_type())
            .filter_map(|(id, x)| Some((x.node?, id)))
            .collect();
        let tree = &self.sources[file].tree;
        tree.iter()
            .filter_map(|node| Some((node, *by_node.get(&node.head.id)?)))
            .collect()
    }

    /// Gives an impl's functions the visibility of the interface that
    /// declares them.
    fn take_visibility(&mut self, id: ImplId) {
        let Some(interface) = self.program.impls[id].interface else {
            return;
        };
        let visibility = self.program.decls[interface].visibility;
        for item in self.program.impls[id].items.clone() {
            let name = self.program.decls[item].name;
            if self.program.members.contains_key(&(interface, name)) {
                self.program.decls[item].visibility = visibility;
            }
        }
    }

    /// A file that implements an interface may call the functions the
    /// interface has a body for by their names, as it may call those it
    /// writes, when nothing in the file has the name.
    fn bind_defaults(&mut self, file: FileId) {
        let mut pairs: Vec<(DeclId, DeclId, Vec<Name>)> = Vec::new();
        for (_, x) in self.program.impls_of(file) {
            let (Some(receiver), Some(interface)) = (x.receiver, x.interface) else {
                continue;
            };
            let names = x.items.iter().map(|&item| self.program.decls[item].name);
            let names = names.filter(|&n| self.program.members.contains_key(&(interface, n)));
            let names: Vec<Name> = names.collect();
            if names.is_empty() {
                continue;
            }
            match pairs
                .iter_mut()
                .find(|p| (p.0, p.1) == (receiver, interface))
            {
                Some(pair) => pair.2.extend(names),
                None => pairs.push((receiver, interface, names)),
            }
        }
        let scope = self.program.files[file].scope;
        for (_, interface, written) in pairs {
            for member in defaults_of(self.sources, self.program, interface) {
                let name = self.program.decls[member].name;
                let taken = self.program.scopes[scope].names.contains_key(&name);
                if !written.contains(&name) && !taken {
                    self.put(scope, name, member);
                }
            }
        }
    }

    fn find_known(&mut self, item: Item, module: &str, name: &str) {
        let found = self.sources.find(module).and_then(|file| {
            let name = self.program.names.find(name)?;
            let scope = self.program.files[file].scope;
            self.program.lookup_decl(scope, name)
        });
        if let Some(decl) = found {
            self.program.known.insert(item, decl);
        }
    }

    // Imports.

    /// Binds what each `pub import` gives its file, in whatever order lets
    /// each find the names another gives. It answers those it bound: one that
    /// names what no file gives yet waits for its file's turn.
    fn reexports(&mut self, files: &[FileId]) -> HashSet<(FileId, NodeId)> {
        let mut bound = HashSet::default();
        let mut waiting: Vec<(FileId, Import<'a>)> = Vec::new();
        for &file in files {
            let all = imports(&self.sources[file].tree);
            waiting.extend(all.filter(|x| x.reexports_names()).map(|x| (file, x)));
        }
        loop {
            let before = waiting.len();
            waiting.retain(|&(file, import)| {
                if !self.resolves(file, import) {
                    return true;
                }
                let scope = self.program.files[file].scope;
                self.import(file, scope, import);
                bound.insert((file, import.head.id));
                false
            });
            if waiting.len() == before {
                return bound;
            }
        }
    }

    /// Whether the file `import` names holds each name already.
    fn resolves(&self, file: FileId, import: Import<'_>) -> bool {
        let path = path_of(&import.stmt.module_path);
        let Some((home, owners)) = imported_file(self.sources, file, import.stmt, &path) else {
            return true;
        };
        !owners.is_empty()
            || import.stmt.names.iter().all(|node| {
                let name = self.program.names.find(name_of(node));
                let scope = self.program.module_scope(home);
                name.is_some_and(|name| scope.names.contains_key(&name))
            })
    }

    pub(crate) fn import(&mut self, file: FileId, scope: ScopeId, import: Import<'_>) {
        if import.stmt.names.is_empty() {
            self.import_module(file, scope, import);
        } else {
            self.import_names(file, scope, import);
        }
    }

    fn no_module(&mut self, file: FileId, import: Import<'_>, path: &[&str]) {
        let (Reached::Directory(missing) | Reached::Nothing(missing)) =
            self.sources.reach(file, path)
        else {
            return;
        };
        let nodes = &import.stmt.module_path[..path.len()];
        let (Some(first), Some(last)) = (nodes.first(), nodes.last()) else {
            return;
        };
        let at = Extent {
            start: first.head.pos,
            end: last.head.pos.right(name_of(last).len()),
        };
        let stmt = import.stmt;
        let mut help = self
            .program
            .module_help(self.sources, file, stmt, path, missing);
        let mut problem = Problem::NoSuchModule {
            path: path.join("::").into(),
            missing,
            way: self.sources.way_to(file, path).map(Into::into),
            lacks: None,
        };
        if matches!(missing, Missing::Program | Missing::Own) {
            let Lacks { why, to_fetch } = self.sources.lacks(file, path[0]);
            // The first name below the package's root, when it is there, is
            // what the import means.
            let named = path.len() - self.sources.below_root(file, path).len();
            let is_there = || {
                let above = path.get(..named).unwrap_or_default();
                let below = self.sources.listing(file, above).files;
                let first = path.get(..=named).unwrap_or(path);
                below.iter().any(|x| first.last() == Some(&&**x))
                    || self.sources.reach(file, first) != Reached::Nothing(missing)
            };
            match why {
                Some(why) if why.is_listed => {
                    problem = Problem::NoPackage {
                        name: path[0].into(),
                        why: why.text.into(),
                    };
                    help = Some(why.help);
                }
                Some(why) if help.is_none() && !is_there() => {
                    if let Problem::NoSuchModule { lacks, .. } = &mut problem {
                        *lacks = Some(why.text.into());
                    }
                    help = Some(why.help);
                }
                _ => {}
            }
            help = to_fetch.or(help);
        }
        let found = Diagnostic::new(file, at, problem).helped(help, None);
        self.program.diagnostics.push(found);
    }

    /// `import std::jobs`, which binds the module's own name or its alias.
    fn import_module(&mut self, file: FileId, scope: ScopeId, import: Import<'_>) {
        let path = path_of(&import.stmt.module_path);
        let Some(last) = import.stmt.module_path.last() else {
            return;
        };
        self.path_uses(file, import, path.len());
        let node = import.stmt.module_alias.as_deref().unwrap_or(last);
        let target = match self.sources.reach(file, &path) {
            Reached::File(home) => Target::Module(home),
            Reached::Directory(_) => Target::Directory(self.program.names.intern(&path.join("::"))),
            Reached::Nothing(_) => {
                self.no_module(file, import, &path);
                Target::Unresolved
            }
        };
        self.bind_module(file, scope, import, node, target);
    }

    /// Records what the names of an import's path stand for: the file is the
    /// first `count` of them, and the rest are types in it.
    fn path_uses(&mut self, file: FileId, import: Import<'_>, count: usize) {
        let nodes = &import.stmt.module_path;
        let path = path_of(nodes);
        let reached = self.sources.reach(file, &path[..count]);
        let home = match reached {
            Reached::File(home) => Some(home),
            _ => None,
        };
        for (i, node) in nodes.iter().enumerate() {
            let last = i + 1 == count && matches!(reached, Reached::Directory(_));
            let means = if i + 1 < count || last {
                Some(Means::Directory(self.program.names.intern(path[i])))
            } else if i + 1 == count {
                home.map(Means::Module)
            } else {
                let owner = home.and_then(|home| self.owner(home, &path[count..=i]));
                owner.and_then(|x| match x {
                    Target::Decl(decl) => Some(Means::Decl(decl)),
                    Target::Module(file) => Some(Means::Module(file)),
                    Target::Directory(_) | Target::Unresolved => None,
                })
            };
            if let Some(means) = means {
                let used = Use { means, ty: None };
                self.program.uses.insert((file, node.head.pos), used);
            }
        }
    }

    /// Binds a module's short name, which a declaration keeps and which any
    /// other import gives up.
    fn bind_module(
        &mut self,
        file: FileId,
        scope: ScopeId,
        import: Import<'_>,
        node: &Node,
        target: Target,
    ) {
        let name = self.program.names.intern(name_of(node));
        let pos = node.head.pos;
        let spelled: Box<str> = import.spelled().into();
        if scope == self.program.files[file].scope {
            self.program.files[file].modules.push(ModuleImport {
                spelled: spelled.clone(),
                bound: name,
                node: import.head.id,
                pos: import.head.pos,
            });
        }
        let binds = self.takes_module(file, scope, name, pos, target, spelled);
        if binds {
            self.set(scope, name, pos, target, Visibility::Internal);
        }
        self.program.files[file].imported.push(ImportedName {
            name,
            pos,
            listed: None,
            target: if binds { target } else { Target::Unresolved },
            visibility: Visibility::Internal,
        });
        // `fs::testing` below an import of `fs` names the file under that
        // path. One that names no file stays unbound, and each use reports it.
        for used in &import.stmt.path_uses {
            let mut path = path_of(&import.stmt.module_path);
            path.extend(used.split("::"));
            if self.sources.passes(file, &path).is_some() {
                continue;
            }
            if let Some(reached) = self.sources.import(file, &path) {
                let spelled = format!("{}::{used}", self.program.text(name));
                let spelled = self.program.names.intern(&spelled);
                let target = Target::Module(reached);
                self.set(scope, spelled, pos, target, Visibility::Internal);
            }
        }
    }

    /// Whether an import of a module may have `name` in `scope`, reporting
    /// what keeps it when not.
    fn takes_module(
        &mut self,
        file: FileId,
        scope: ScopeId,
        name: Name,
        pos: Pos,
        target: Target,
        spelled: Box<str>,
    ) -> bool {
        let width = self.program.text(name).len();
        match self.program.scopes[scope].names.get(&name).copied() {
            Some(prior) if prior.imported && is_place(prior.target) => {
                if prior.target != target && target != Target::Unresolved {
                    let first = self.program.files[file].modules.iter();
                    let first = first.filter(|m| m.bound == name).map(|m| m.spelled.clone());
                    let first: Box<str> = first.into_iter().next().unwrap_or_default();
                    let help = self.both_modules(file, &first, &spelled, name);
                    let problem = Problem::ModuleImportedTwice {
                        name,
                        line: prior.pos.line,
                        first,
                    };
                    let at = Extent {
                        start: pos,
                        end: pos.right(width),
                    };
                    let found = Diagnostic::new(file, at, problem).helped([help], None);
                    self.program.diagnostics.push(found);
                    return false;
                }
            }
            Some(prior) if !prior.imported => {
                if let Target::Decl(decl) = prior.target {
                    let kind = self.program.decls[decl].kind;
                    if !matches!(kind, DeclKind::Member | DeclKind::Variant) {
                        let problem = Problem::ImportNameTaken {
                            name,
                            prior: kind.label(),
                            line: prior.pos.line,
                            path: spelled.clone(),
                        };
                        let help = self.in_place(file, &spelled, name);
                        let at = Extent {
                            start: pos,
                            end: pos.right(width),
                        };
                        let found = Diagnostic::new(file, at, problem).helped([help], None);
                        self.program.diagnostics.push(found);
                        return false;
                    }
                }
            }
            _ => {}
        }
        true
    }

    /// What to import for a path at a use to reach what `import path`
    /// reaches. None when nothing above it has a name.
    fn above(&self, file: FileId, path: &str) -> Option<String> {
        let above = match path.rsplit_once("::") {
            Some((above, _)) => above.to_string(),
            None => self.sources.package(file)?.name.to_string(),
        };
        Some(above).filter(|x| !x.is_empty())
    }

    /// How to import `path`, whose `name` the file has given to something
    /// else.
    fn in_place(&self, file: FileId, path: &str, name: Name) -> String {
        let last = |x: &str| x.rsplit("::").next().unwrap_or(x).to_string();
        let name = self.program.text(name);
        match self.above(file, path).filter(|_| last(path) == name) {
            Some(above) => format!(
                "import `{above}` in place of `{path}` and write `{}::{name}`",
                last(&above)
            ),
            None => "import it under another name with `as`".into(),
        }
    }

    /// How a file has two modules that are called `name`.
    fn both_modules(&self, file: FileId, first: &str, second: &str, name: Name) -> String {
        let below = |above: &str, path: &str| {
            let last = |x: &str| x.rsplit("::").next().unwrap_or(x).to_string();
            format!("{}::{}", last(above), last(path))
        };
        let instead = |above: &str, path: &str| {
            let below = below(above, path);
            format!("import `{above}` in place of `{path}` and write `{below}`")
        };
        // A module of std keeps its short name.
        let above = |path: &str| self.above(file, path).filter(|x| x != "std");
        match (above(first), above(second)) {
            (Some(a), Some(b)) => {
                let (one, two) = (below(&a, first), below(&b, second));
                let both = if a == b {
                    format!("`{a}`")
                } else {
                    format!("`{a}` and `{b}`")
                };
                format!("import {both} and write `{one}` and `{two}`")
            }
            (None, Some(b)) => instead(&b, second),
            (Some(a), None) => instead(&a, first),
            (None, None) => format!(
                "import one under another name, as in `import {second} as other_{}`",
                self.program.text(name)
            ),
        }
    }

    fn set(&mut self, scope: ScopeId, name: Name, pos: Pos, target: Target, seen: Visibility) {
        self.program.scopes[scope].names.insert(
            name,
            Binding {
                target,
                visibility: seen,
                pos,
                imported: true,
            },
        );
    }

    /// `import std::json.{Json}`, and `import std::json.Json.{Error, self}`,
    /// whose names are inside a type.
    fn import_names(&mut self, file: FileId, scope: ScopeId, import: Import<'_>) {
        let stmt = import.stmt;
        let path = path_of(&stmt.module_path);
        let Some((home, owners)) = imported_file(self.sources, file, import.stmt, &path) else {
            let segments = match stmt.file_segments as usize {
                0 => {
                    let types = path.iter().rev();
                    let types = types.take_while(|x| x.starts_with(char::is_uppercase));
                    (path.len() - types.count()).max(1)
                }
                n => n.min(path.len()),
            };
            self.no_module(file, import, &path[..segments]);
            for (i, node) in stmt.names.iter().enumerate() {
                let listed = Listed {
                    pos: node.head.pos,
                    name: self.program.names.intern(name_of(node)),
                    level: Visibility::Public,
                };
                let node = stmt.aliases.get(i).and_then(Option::as_ref).unwrap_or(node);
                let name = self.program.names.intern(name_of(node));
                let at = (node, listed);
                self.bind_import(file, scope, name, at, Target::Unresolved, stmt.public);
            }
            if let (true, Some(last)) = (stmt.include_parent, stmt.module_path.last()) {
                let name = self.program.names.intern(name_of(last));
                self.set(
                    scope,
                    name,
                    last.head.pos,
                    Target::Unresolved,
                    Visibility::Internal,
                );
            }
            return;
        };
        self.path_uses(file, import, path.len() - owners.len());
        let owner = self.owner(home, owners);
        for (i, node) in stmt.names.iter().enumerate() {
            let written = name_of(node);
            let found = self.imported_decl(file, home, owners, owner, written);
            let bound = if owners.is_empty() {
                written.to_string()
            } else if stmt.braced {
                written.rsplit('.').next().unwrap_or_default().to_string()
            } else {
                // `import std::json.Json.Error` binds the type's whole name.
                let whole = format!("{}.{written}", owners.join("."));
                let decl = found.and_then(Target::decl);
                let name = decl.map(|x| self.program.decls[x].name);
                match name.filter(|&x| self.program.text(x) == whole) {
                    Some(_) => whole,
                    None => written.to_string(),
                }
            };
            let alias = stmt.aliases.get(i).and_then(Option::as_ref);
            let bound = self
                .program
                .names
                .intern(alias.map_or(&bound, |x| name_of(x)));
            let at = alias.unwrap_or(node);
            match found {
                Some(Target::Decl(decl)) if owners.is_empty() => {
                    let of = &self.program.decls[decl];
                    if of.kind == DeclKind::Variant {
                        let owner = of.parent.map(|p| self.program.decls[p].name);
                        let problem = Problem::VariantImportedDirectly {
                            module: import.spelled().into(),
                            variant: of.name,
                            owner,
                        };
                        self.report(file, node.head.pos, 0, problem);
                    }
                }
                Some(Target::Module(of)) if owners.is_empty() && of != home => {
                    let problem = Problem::ImportedFile {
                        name: written.into(),
                        module: path.join("::").into(),
                    };
                    self.report(file, node.head.pos, 0, problem);
                }
                Some(_) => {}
                None => {
                    let mut module = path[..path.len() - owners.len()].join("::");
                    for owner in owners {
                        module = format!("{module}.{owner}");
                    }
                    let problem = Problem::NoExportedName {
                        module: module.into(),
                        name: written.into(),
                    };
                    let at = Extent {
                        start: node.head.pos,
                        end: node.head.pos.right(written.len()),
                    };
                    if owners.is_empty() {
                        let at = self.program.diagnostics.len();
                        self.misnamed.push(Misnamed { at, home });
                    }
                    let found = Diagnostic::new(file, at, problem);
                    self.program.diagnostics.push(found);
                }
            }
            let target = found.unwrap_or(Target::Unresolved);
            if let (Some(_), Target::Decl(decl)) = (alias, target) {
                let (means, ty) = (Means::Decl(decl), None);
                let uses = &mut self.program.uses;
                uses.insert((file, node.head.pos), Use { means, ty });
            }
            let name = self.program.names.intern(written);
            let names = &self.program.module_scope(home).names;
            let level = match target {
                Target::Decl(decl) => match names.get(&name).filter(|_| owners.is_empty()) {
                    Some(binding) => binding.visibility,
                    None => self.program.decls[decl].visibility,
                },
                _ => Visibility::Public,
            };
            let pos = node.head.pos;
            let listed = Listed { pos, name, level };
            let took = self.bind_import(file, scope, bound, (at, listed), target, stmt.public);
            if took && owners.is_empty() {
                self.import_dotted(file, scope, home, written, bound, at.head.pos);
            }
        }
        if stmt.include_parent {
            self.import_parent(file, scope, import, home, owners, owner);
        }
    }

    /// Says what each name that an import's file lacks was meant to be, once
    /// the imports of every file are bound.
    fn meant_names(&mut self) {
        for Misnamed { at, home } in std::mem::take(&mut self.misnamed) {
            let found = &self.program.diagnostics[at];
            if let Problem::NoExportedName { name, .. } = &found.problem {
                let names = self.program.exported(self.sources, found.file, home);
                let help = did_you_mean(name, names);
                self.program.diagnostics[at].help.extend(help);
            }
        }
    }

    /// Records one imported name, and binds it unless a declaration or
    /// another import keeps the name. False when another import does.
    fn bind_import(
        &mut self,
        file: FileId,
        scope: ScopeId,
        name: Name,
        (node, listed): (&Node, Listed),
        target: Target,
        public: bool,
    ) -> bool {
        let pos = node.head.pos;
        let visibility = if public {
            Visibility::Public
        } else {
            Visibility::Internal
        };
        self.program.files[file].imported.push(ImportedName {
            name,
            pos,
            listed: Some(listed),
            target,
            visibility,
        });
        let prior = self.program.scopes[scope].names.get(&name).copied();
        if let Some(prior) = prior.filter(|x| x.imported) {
            let both = target.decl().is_some() && prior.target.decl().is_some();
            if both && prior.target != target {
                let line = prior.pos.line;
                let width = name_of(node).len();
                let own = name_of(node);
                let other = match own.starts_with(char::is_uppercase) {
                    true => format!("Other{own}"),
                    false => format!("other_{own}"),
                };
                let help =
                    format!("import one of them under another name, as in `{own} as {other}`");
                let problem = Problem::NameImportedTwice { name, line };
                let at = Extent {
                    start: pos,
                    end: pos.right(width),
                };
                let found = Diagnostic::new(file, at, problem).helped([help], None);
                self.program.diagnostics.push(found);
                return false;
            }
        } else if prior.is_some() && self.redeclares(file, scope, name, pos) {
            return true;
        }
        self.set(scope, name, pos, target, visibility);
        true
    }

    /// The type the names after a file's path lead to.
    fn owner(&self, home: FileId, owners: &[&str]) -> Option<Target> {
        let module = self.program.module_scope(home);
        let mut at: Option<Target> = None;
        for (i, owner) in owners.iter().enumerate() {
            let whole = self.program.names.find(&owners[..=i].join("."));
            let found = whole.and_then(|name| module.names.get(&name));
            let found = found.map(|x| x.target).or_else(|| {
                let scope = match at {
                    None if i == 0 => module,
                    Some(Target::Module(file)) => self.program.module_scope(file),
                    _ => return None,
                };
                let name = self.program.names.find(owner)?;
                Some(scope.names.get(&name)?.target)
            });
            at = Some(found?);
        }
        at
    }

    /// What `written` names in the file `home`, or in the type `owners` lead
    /// to there.
    fn imported_decl(
        &self,
        file: FileId,
        home: FileId,
        owners: &[&str],
        owner: Option<Target>,
        written: &str,
    ) -> Option<Target> {
        let module = self.program.module_scope(home);
        let in_module = |text: &str| {
            let name = self.program.names.find(text)?;
            Some(module.names.get(&name)?.target)
        };
        if owners.is_empty() {
            return in_module(written);
        }
        let whole = format!("{}.{written}", owners.join("."));
        if let Some(found) = in_module(&whole) {
            return Some(found);
        }
        let (owner, leaf) = match written.rsplit_once('.') {
            None => (owner, written),
            Some((inner, leaf)) => {
                let mut all = owners.to_vec();
                all.extend(inner.split('.'));
                (self.owner(home, &all), leaf)
            }
        };
        let leaf = self.program.names.find(leaf)?;
        match owner? {
            Target::Module(inner) => {
                let scope = self.program.module_scope(inner);
                Some(scope.names.get(&leaf)?.target)
            }
            Target::Decl(ty) => {
                let member = self.program.members.get(&(ty, leaf)).copied();
                let member = member.or_else(|| self.impl_function(home, ty, leaf))?;
                let of = &self.program.decls[member];
                let seen = of.holder.is_none()
                    || self
                        .program
                        .sees(self.sources, file, of.visibility, of.file);
                seen.then_some(Target::Decl(member))
            }
            Target::Directory(_) | Target::Unresolved => None,
        }
    }

    /// The function an impl in `home` writes for `ty` under `name`.
    fn impl_function(&self, home: FileId, ty: DeclId, name: Name) -> Option<DeclId> {
        let of = &self.program.decls[ty];
        let wanted = self.program.text(of.name);
        let mut written = self.written.iter().filter(|(id, _, receiver)| {
            self.program.impls[*id].file == home
                && head_name(receiver).is_some_and(|(_, name)| name == wanted)
        });
        written.find_map(|(id, _, _)| {
            let items = &self.program.impls[*id].items;
            let mut items = items.iter().copied();
            items.find(|&item| self.program.decls[item].name == name)
        })
    }

    /// `Json.Error` comes with an import of `Json`, under the name the import
    /// gives `Json`.
    fn import_dotted(
        &mut self,
        file: FileId,
        scope: ScopeId,
        home: FileId,
        written: &str,
        bound: Name,
        pos: Pos,
    ) {
        let prefix = format!("{written}.");
        let bound = self.program.text(bound).to_string();
        let mut found: Vec<(String, Target)> = Vec::new();
        for (&name, binding) in &self.program.module_scope(home).names {
            let Some(rest) = self.program.text(name).strip_prefix(&prefix) else {
                continue;
            };
            let Target::Decl(decl) = binding.target else {
                continue;
            };
            let of = &self.program.decls[decl];
            if self
                .program
                .sees(self.sources, file, of.visibility, of.file)
            {
                found.push((format!("{bound}.{rest}"), binding.target));
            }
        }
        for (name, target) in found {
            let name = self.program.names.intern(&name);
            if !self.program.scopes[scope].names.contains_key(&name) {
                self.set(scope, name, pos, target, Visibility::Internal);
            }
        }
    }

    /// The `self` among an import's braces: the type or the file itself.
    fn import_parent(
        &mut self,
        file: FileId,
        scope: ScopeId,
        import: Import<'_>,
        home: FileId,
        owners: &[&str],
        owner: Option<Target>,
    ) {
        let Some(node) = import.stmt.module_path.last() else {
            return;
        };
        let target = match (owners.last(), owner) {
            (None, _) => {
                self.bind_module(file, scope, import, node, Target::Module(home));
                Target::Module(home)
            }
            (Some(_), None) => return,
            (Some(last), Some(target)) => {
                let name = self.program.names.intern(last);
                let pos = node.head.pos;
                self.program.files[file].imported.push(ImportedName {
                    name,
                    pos,
                    listed: None,
                    target,
                    visibility: Visibility::Internal,
                });
                self.set(scope, name, pos, target, Visibility::Internal);
                if let Target::Decl(decl) = target {
                    let of = self.program.decls[decl].name;
                    let of = self.program.text(of).to_string();
                    self.import_dotted(file, scope, home, &of, name, pos);
                }
                target
            }
        };
        if import.stmt.self_pos.is_known() {
            let name = self.program.names.intern("self");
            self.program.files[file].imported.push(ImportedName {
                name,
                pos: import.stmt.self_pos,
                listed: None,
                target,
                visibility: Visibility::Internal,
            });
        }
    }

    /// Gives the prelude's scope each name its file re-exports.
    /// Takes back the names of the prelude, which mean the same in every
    /// file. A type with one is refused, and a variant with one is written
    /// with its enum's name.
    fn reserved_names(&mut self, prelude: ScopeId) {
        let reserved = &self.program.scopes[prelude].names;
        let taken = self.program.decls.iter().filter(|(_, x)| {
            let kind = x.kind == DeclKind::Variant || x.kind.is_type();
            kind && x.kind != DeclKind::HostType
                && &*self.sources[x.file].package != "std"
                && reserved.contains_key(&x.name)
        });
        let taken: Vec<(DeclId, Decl)> = taken.map(|(id, x)| (id, x.clone())).collect();
        for (id, decl) in taken {
            let names = &mut self.program.scopes[decl.scope].names;
            if names
                .get(&decl.name)
                .is_some_and(|x| x.target == Target::Decl(id))
            {
                names.remove(&decl.name);
            }
            let (name, kind) = (decl.name, decl.kind);
            if kind.is_type() {
                self.report(decl.file, decl.pos, 0, Problem::ReservedName { name, kind });
            }
        }
    }

    fn fill_prelude(&mut self, prelude: ScopeId) {
        let Some(file) = self.sources.find(PRELUDE) else {
            return;
        };
        let names = &self.program.module_scope(file).names;
        let imported = names.iter().filter(|(_, x)| x.imported);
        let imported: Vec<(Name, Binding)> = imported.map(|(&name, &x)| (name, x)).collect();
        for (name, binding) in imported {
            let inside = Binding {
                visibility: Visibility::Internal,
                ..binding
            };
            self.program.scopes[prelude].names.insert(name, inside);
        }
    }
}

/// Whether an import binds `target` by the last name of a path.
fn is_place(target: Target) -> bool {
    matches!(target, Target::Module(_) | Target::Directory(_))
}

/// The name std gives `item`.
pub(crate) fn known_name(item: Item) -> &'static str {
    let found = ITEMS.iter().find(|x| x.0 == item);
    found.map_or("", |x| x.2)
}

/// The functions `interface` has a body for, in order.
fn defaults_of(sources: &Sources, program: &Program, interface: DeclId) -> Vec<DeclId> {
    let of = &program.decls[interface];
    let tree = &sources[of.file].tree;
    let node = tree.iter().find(|node| Some(node.head.id) == of.node);
    let Some(NodeKind::InterfaceDef(x)) = node.map(|node| &node.kind) else {
        return Vec::new();
    };
    let methods = x.methods.iter().filter(|m| m.kind.body.is_some());
    let names = methods.filter_map(|m| program.names.find(&m.kind.name));
    let members = names.filter_map(|name| program.members.get(&(interface, name)));
    members.copied().collect()
}
