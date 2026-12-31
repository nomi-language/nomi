//! The paths and the names of an import, the paths at a use, and the names
//! that an import would bring.

use nomi_check::arena::FileId;
use nomi_check::program::Means;
use nomi_check::source::Listing;
use nomi_syntax::ast::{
    FilePath, ImplBlock, ImplConformance, ImportStmt, Node, NodeKind, TypeExpr, VariantKind,
    Visibility,
};

use crate::place::SENTINEL;
use crate::request::{Candidate, Request};
use crate::stubs::base;
use crate::{Import, ItemKind};

/// A file that an import can name.
pub(crate) struct Importable {
    pub file: FileId,
    pub path: Vec<String>,
}

/// The interfaces that a `derive` can write, and the module of those that a
/// file does not have without an import.
const DERIVABLE: &[(&str, &str)] = &[
    ("Equatable", ""),
    ("Hashable", ""),
    ("Comparable", ""),
    ("Debug", ""),
    ("Display", ""),
    ("ToJson", "json"),
    ("FromJson", "json"),
    ("Variants", "variants"),
];

impl<'a> Request<'a> {
    /// The modules of std that have something public, and the other files of
    /// the package, by path. A file of std has both paths of another.
    pub fn importable(&self) -> Vec<Importable> {
        let own = &self.sources[self.file];
        let mut out = Vec::new();
        let mut add = |file, path: &str| {
            let path = path.split('/').map(String::from).collect();
            out.push(Importable { file, path });
        };
        for file in self.sources.ids() {
            let of = &self.sources[file];
            if self.sources.is_std(file) && self.is_public(file) {
                add(file, &of.module);
            }
            if file != self.file && of.package == own.package {
                let below = of.module.strip_prefix(&*of.package);
                add(
                    file,
                    below.map_or(&*of.module, |x| x.trim_start_matches('/')),
                );
            }
        }
        out.sort_by(|a, b| a.path.cmp(&b.path));
        out
    }

    /// Whether the module declares something public.
    fn is_public(&self, file: FileId) -> bool {
        let mut names = self.program.module_scope(file).names.values();
        names.any(|x| !x.imported && x.visibility == Visibility::Public)
    }

    /// Whether an example around the cursor imports the file that it is in,
    /// whose name means the file without that.
    fn imports_itself(&self) -> bool {
        let frames = nomi_query::frames_at(self.program, self.file, self.pos);
        let mut blocks = frames.iter().filter_map(|x| x.block);
        blocks.any(|x| {
            let mut names = self.program.scopes[x].names.values();
            names.any(|x| nomi_query::target(x.target) == Some(Means::Module(self.file)))
        })
    }

    /// Whether the module `file` declares the member `of`, and does not pass
    /// it on from another.
    pub fn declares(&self, file: FileId, of: &Candidate) -> bool {
        match of.means {
            Some(Means::Decl(decl)) => self.program.decls[decl].file == file,
            _ => false,
        }
    }

    /// What the file reaches with one more import: a module, a type, and a
    /// function through its module. They are offered from the first letter on,
    /// so the editor asks again as the word grows.
    pub fn import_candidates(&self, values: bool) -> Vec<Candidate> {
        self.grows.set(true);
        let mut out = Vec::new();
        if self.typed().is_empty() {
            return out;
        }
        for Importable { file, path } in self.importable() {
            // A nested module of std goes by its whole path, `http/testing`.
            let name = match path.split_first() {
                Some((first, rest)) if first == "std" => rest.join("/"),
                _ => path.last().cloned().unwrap_or_default(),
            };
            let bound = self.lookup(&name);
            let is_imported =
                bound == Some(Means::Module(file)) && (file != self.file || self.imports_itself());
            let import = |member: Option<String>| Import {
                path: path.clone(),
                member,
            };
            if bound.is_none() && values {
                out.push(Candidate {
                    detail: format!("import {}", path.join("::")),
                    locality: 3,
                    import: Some(import(None)),
                    ..Candidate::new(&*name, ItemKind::Module)
                });
            }
            for item in self.members(file, |_| true) {
                let Some(means) = item.means.filter(|_| self.declares(file, &item)) else {
                    continue;
                };
                if self.is_type(means) {
                    if self.lookup(&item.label).is_none() {
                        out.push(Candidate {
                            locality: 3,
                            import: Some(import(Some(item.label.clone()))),
                            ..item
                        });
                    }
                } else if values
                    && item.kind == ItemKind::Function
                    && self.is_function(means)
                    && (bound.is_none() || is_imported)
                {
                    out.push(Candidate {
                        filter: Some(item.label.clone()),
                        label: format!("{name}.{}", item.label),
                        locality: if is_imported { 2 } else { 3 },
                        import: (!is_imported).then(|| import(None)),
                        ..item
                    });
                }
            }
        }
        out.extend(self.outside_candidates(values));
        out
    }

    /// The name `at` of an import's path: `std`, the packages that the
    /// manifest names and what the package has, or what is below the names
    /// before it.
    pub fn import_path(&self, import: &ImportStmt, at: usize) -> Vec<Candidate> {
        let path: Vec<&str> = import.module_path.iter().take(at).map(name_of).collect();
        let mut out = Vec::new();
        if path.first() == Some(&"std") {
            if path.len() == 1 {
                let modules = self.importable().into_iter();
                for Importable { path, .. } in modules.filter(|x| x.path[0] == "std") {
                    let name = path[1..].join("/");
                    out.push(Candidate {
                        detail: format!("std::{name}"),
                        ..Candidate::new(name, ItemKind::Module)
                    });
                }
            }
            return out;
        }
        if path.is_empty() {
            out.push(Candidate {
                detail: "the standard library".to_string(),
                ..Candidate::new("std", ItemKind::Module)
            });
            out.extend(self.packages.iter().map(|x| Candidate {
                detail: format!("package {x} (nomi.toml)"),
                ..Candidate::new(x, ItemKind::Module)
            }));
        }
        out.extend(self.below(&path, &path, "/", "/"));
        out
    }

    /// The names of an import's module that its list does not have.
    pub fn import_names(&self, import: &ImportStmt) -> Vec<Candidate> {
        let path: Vec<&str> = import.module_path.iter().map(name_of).collect();
        let listed: Vec<&str> = import.names.iter().map(name_of).collect();
        let mut out = Vec::new();
        if !import.include_parent {
            out.push(Candidate {
                detail: "the file itself".to_string(),
                ..Candidate::new("self", ItemKind::Keyword)
            });
        }
        out.extend(self.module_names(&path));
        out.retain(|x| x.label.contains(SENTINEL) || !listed.contains(&&*x.label));
        out
    }

    /// What is below `path`, whose first name is an import's, at a use.
    pub fn path_segments(&self, path: &[String]) -> Vec<Candidate> {
        let Some(led) = self.led(path) else {
            return Vec::new();
        };
        let led: Vec<&str> = led.iter().map(|x| &**x).collect();
        let written: Vec<&str> = path.iter().map(|x| &**x).collect();
        self.below(&led, &written, "::", "::")
    }

    /// What the module at the end of a path has, when the program does not
    /// have the path yet.
    pub fn reached(&self, path: &FilePath) -> Vec<Candidate> {
        let path: Vec<String> = path.segments.iter().map(|x| x.name.to_string()).collect();
        let led = self.led(&path).unwrap_or_default();
        let led: Vec<&str> = led.iter().map(|x| &**x).collect();
        self.module_names(&led)
    }

    /// What the module at an import's `path` has.
    fn module_names(&self, path: &[&str]) -> Vec<Candidate> {
        match self.sources.import(self.file, path) {
            Some(file) => self.members(file, |_| true),
            None => self.named_outside(path),
        }
    }

    /// The path that an import would write for `path`, whose first name is one
    /// that an import of the file has.
    fn led(&self, path: &[String]) -> Option<Vec<String>> {
        let (first, rest) = path.split_first()?;
        let imports = &self.program.files[self.file].modules;
        let import = imports
            .iter()
            .find(|x| self.program.text(x.bound) == first)?;
        let mut out: Vec<String> = import.spelled.split("::").map(String::from).collect();
        out.extend(rest.iter().cloned());
        Some(out)
    }

    /// The files and the directories below `path`, without the document. Their
    /// details are `written` and their own name, with `between` them, and with
    /// `after` a directory's.
    fn below(&self, path: &[&str], written: &[&str], between: &str, after: &str) -> Vec<Candidate> {
        let listing = match path.is_empty() && self.sources.is_std(self.file) {
            true => self.modules_of_std(),
            false => self.sources.listing(self.file, path),
        };
        let mut out = Vec::new();
        for name in &listing.directories {
            out.push(self.entry(name, written, between, after, ItemKind::Folder));
        }
        for name in &listing.files {
            let mut whole = path.to_vec();
            whole.push(name);
            if self.sources.import(self.file, &whole) != Some(self.file) {
                out.push(self.entry(name, written, between, "", ItemKind::File));
            }
        }
        out
    }

    /// What is at the top of std, for one of its own files.
    fn modules_of_std(&self) -> Listing {
        let mut out = Listing::default();
        for Importable { path, .. } in self.importable() {
            match &path[..] {
                [name, ..] if name == "std" => {}
                [name] => out.files.push(name.as_str().into()),
                [name, ..] => out.directories.push(name.as_str().into()),
                [] => {}
            }
        }
        out.directories.dedup();
        out
    }

    fn entry(
        &self,
        name: &str,
        written: &[&str],
        between: &str,
        after: &str,
        kind: ItemKind,
    ) -> Candidate {
        let mut path = written.to_vec();
        path.push(name);
        Candidate {
            detail: path.join(between) + after,
            locality: 1,
            ..Candidate::new(name, kind)
        }
    }

    /// The interfaces that a `derive` can write, for its type when it has one:
    /// without those that the type has already, or that its shape cannot take.
    pub fn derivable(&self, nodes: &[Node], of: Option<&ImplConformance>) -> Vec<Candidate> {
        let receiver = of.and_then(|x| x.receiver.as_deref()).and_then(base);
        let has = self.derived(nodes);
        let decl = receiver.and_then(|x| nodes.iter().find(|y| type_name(y) == Some(x)));
        let mut out = Vec::new();
        for (i, &(name, home)) in DERIVABLE.iter().enumerate() {
            let is_had = receiver.is_some_and(|x| has.contains(&(x, name)));
            if is_had || decl.is_some_and(|x| !takes(name, x)) {
                continue;
            }
            let means = self.lookup(name);
            let import = (means.is_none() && !home.is_empty()).then(|| Import {
                path: vec!["std".to_string(), home.to_string()],
                member: Some(name.to_string()),
            });
            let item = Candidate {
                means,
                order: i,
                locality: if import.is_some() { 3 } else { 2 },
                import,
                ..Candidate::new(name, ItemKind::Interface)
            };
            out.push(match name {
                // Every type has what this would write.
                "Debug" => Candidate {
                    means: None,
                    locality: 4,
                    detail: "redundant: every type has a structural Debug".to_string(),
                    ..item
                },
                _ => item,
            });
        }
        out
    }

    /// The types of the file that a `derive` of its interface can name.
    pub fn derive_types(&self, nodes: &[Node], of: &ImplConformance) -> Vec<Candidate> {
        let interface = of.interface.as_deref().and_then(base).unwrap_or_default();
        let has = self.derived(nodes);
        let mut out: Vec<Candidate> = Vec::new();
        for (i, node) in nodes.iter().enumerate() {
            let Some(name) = type_name(node) else {
                continue;
            };
            let is_offered = !name.contains(SENTINEL) && !out.iter().any(|x| x.label == name);
            if !is_offered || has.contains(&(name, interface)) || !takes(interface, node) {
                continue;
            }
            let own = self.program.names.find(name);
            let own = own.and_then(|x| self.program.module_scope(self.file).names.get(&x));
            let means = own.and_then(|x| nomi_query::target(x.target));
            let kind = match (means, &node.kind) {
                (Some(means), _) => self.kind(means),
                (None, NodeKind::EnumDef(_)) => ItemKind::Enum,
                _ => ItemKind::Struct,
            };
            out.push(Candidate {
                means,
                order: i,
                locality: 1,
                ..Candidate::new(name, kind)
            });
        }
        out
    }

    /// The types with the interfaces that they have, without those of the
    /// `derive` on the cursor's line.
    fn derived<'t>(&self, nodes: &'t [Node]) -> Vec<(&'t str, &'t str)> {
        let line = self.offsets.pos(self.word.at).line;
        let mut out = Vec::new();
        for node in nodes {
            let (receiver, interfaces): (_, Vec<&TypeExpr>) = match &node.kind {
                NodeKind::ImplConformance(x) if x.derive && node.head.span.start.line != line => {
                    let ImplConformance {
                        receiver,
                        interfaces,
                        interface,
                        ..
                    } = &**x;
                    let all = interfaces.iter().chain(interface.as_deref());
                    (receiver, all.collect())
                }
                NodeKind::ImplBlock(x) => {
                    let ImplBlock {
                        receiver,
                        interface,
                        ..
                    } = &**x;
                    (receiver, interface.as_deref().into_iter().collect())
                }
                _ => continue,
            };
            if let Some(receiver) = receiver.as_deref().and_then(base) {
                out.extend(interfaces.iter().filter_map(|x| Some((receiver, base(x)?))));
            }
        }
        out
    }
}

/// The text of a name in an import.
fn name_of(node: &Node) -> &str {
    match &node.kind {
        NodeKind::Ident(x) => &x.name,
        NodeKind::TypeIdent(x) => &x.name,
        _ => "",
    }
}

/// The name that a declaration gives a type of its own.
fn type_name(node: &Node) -> Option<&str> {
    match &node.kind {
        NodeKind::StructDef(x) => Some(&x.name),
        NodeKind::EnumDef(x) => Some(&x.name),
        NodeKind::TypeDef(x) => Some(&x.name),
        NodeKind::ExternType(x) => Some(&x.name),
        _ => None,
    }
}

/// Whether the shape of a type can derive `interface`: `Variants` needs an
/// enum whose variants hold nothing, and a type with a rule has to say itself
/// how it is read.
fn takes(interface: &str, of: &Node) -> bool {
    match (interface, &of.kind) {
        ("Variants", NodeKind::EnumDef(x)) => {
            let mut variants = x.variants.iter();
            x.type_params.is_empty() && variants.all(|x| x.kind.kind == VariantKind::Bare)
        }
        ("Variants", _) => false,
        ("FromJson", NodeKind::TypeDef(x)) => x.rule.is_none() || x.subtype,
        _ => true,
    }
}
