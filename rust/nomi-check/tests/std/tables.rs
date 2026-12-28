//! Go's impl tables, made from the crate's impls.
//!
//! Go keeps an impl's facts in several maps by a type's and an interface's
//! names. The crate has one record per impl, so the maps are written here
//! only to compare them.

use std::collections::{BTreeMap, BTreeSet};

use nomi_check::arena::{DeclId, FileId, ImplId, TypeId};
use nomi_check::known::Item;
use nomi_check::print::spelled;
use nomi_check::program::{DeclKind, Impl, ImplOrigin, Meaning, Shape};
use nomi_check::types::TypeKind;
use nomi_syntax::ast::{Node, NodeKind};

use crate::json::{list, text, Object};
use crate::rows::{symbol_kind, Writer};

/// An object with its keys in order, as Go writes a map.
type Map<T> = BTreeMap<String, T>;

fn map(values: impl IntoIterator<Item = (String, String)>) -> String {
    let mut out = Object::default();
    for (key, value) in values {
        out.put(&key, value);
    }
    out.done()
}

fn row(table: &str, at: Option<&str>, value: &str) -> String {
    let mut out = Object::default();
    out.put_text("table", table);
    if let Some(at) = at {
        out.put_text("at", at);
    }
    out.put("value", value);
    out.done()
}

impl<'a> Writer<'a> {
    /// The rows of a file's impl tables.
    pub fn tables(&self, file: FileId) -> Vec<String> {
        let program = self.program;
        let module = &*self.sources[file].module;
        let mut rows = vec![
            row("Origin", None, &text(module)),
            row("Package", None, &text("std")),
        ];
        let mut impls: Map<BTreeSet<String>> = Map::new();
        let mut blocks: Map<Map<Vec<String>>> = Map::new();
        let mut sets: Map<Map<Vec<String>>> = Map::new();
        // A function, and whether it is the type's own.
        let mut methods: Map<Map<(DeclId, bool)>> = Map::new();
        let mut onces: Map<Map<DeclId>> = Map::new();
        let mut dispatch = BTreeSet::new();
        let mut answered: BTreeMap<(DeclId, DeclId), BTreeSet<&str>> = BTreeMap::new();

        for (id, of) in program.impls.iter().filter(|(_, x)| x.file == file) {
            let Some(receiver) = of.receiver else {
                continue;
            };
            let name = program.text(program.decls[receiver].name);
            let own = of.interface.is_none();
            let slots = methods.entry(name.to_string()).or_default();
            for &item in &of.items {
                let decl = &program.decls[item];
                let slot = program.text(decl.name).to_string();
                if decl.kind == DeclKind::Once {
                    let slots = onces.entry(name.to_string()).or_default();
                    slots.entry(slot).or_insert(item);
                    continue;
                }
                let taken = slots.get(&slot).copied();
                if taken.is_none_or(|x| own && !x.1) {
                    slots.insert(slot, (item, own));
                }
            }
            rows.extend(self.function_keys(id, of, name));
            let Some(interface) = of.interface else {
                continue;
            };
            let to = program.text(program.decls[interface].name);
            let names = impls.entry(name.to_string()).or_default();
            names.insert(to.to_string());
            let declared = of.items.iter().map(|&x| program.decls[x].name);
            let declared = declared.filter(|&x| program.members.contains_key(&(interface, x)));
            let declared: Vec<&str> = declared.map(|x| program.text(x)).collect();
            if !declared.is_empty() {
                let names = answered.entry((receiver, interface)).or_default();
                names.extend(&declared);
            }
            dispatch.extend(declared);
            if let Some((block, in_sets)) = self.block(id, of, interface) {
                if in_sets {
                    let slots = sets.entry(name.to_string()).or_default();
                    let slots = slots.entry(to.to_string()).or_default();
                    slots.push(block.clone());
                }
                let slots = blocks.entry(name.to_string()).or_default();
                slots.entry(to.to_string()).or_default().push(block);
            }
        }
        for ((_, interface), written) in &answered {
            for (name, member) in self.members(*interface) {
                let Meaning::Member(member) = program.meaning(member) else {
                    continue;
                };
                if member.has_default && !written.contains(name) {
                    dispatch.insert(name);
                }
            }
        }

        for name in dispatch {
            rows.push(row("DispatchNames", Some(name), "true"));
        }
        for (at, names) in impls {
            let names = names.into_iter().map(|x| (x, "true".to_string()));
            rows.push(row("Impls", Some(&at), &map(names)));
        }
        for (at, slots) in methods {
            let slots = slots.into_iter().map(|(x, (y, _))| (x, self.symbol(y)));
            rows.push(row("TypeMethods", Some(&at), &map(slots)));
        }
        for (at, slots) in onces {
            let slots = slots.into_iter().map(|(x, y)| (x, self.symbol(y)));
            rows.push(row("TypeOnces", Some(&at), &map(slots)));
        }
        for (table, of) in [("ImplBlocks", blocks), ("ImplTypeArgSets", sets)] {
            for (at, slots) in of {
                let slots = slots.into_iter().map(|(x, y)| (x, list(y)));
                rows.push(row(table, Some(&at), &map(slots)));
            }
        }
        rows
    }

    fn members(&self, interface: DeclId) -> Vec<(&'a str, DeclId)> {
        let shape = self.program.type_decl(interface).map(|x| &x.shape);
        let Some(Shape::Interface { members, .. }) = shape else {
            return Vec::new();
        };
        let name = |x: DeclId| self.program.text(self.program.decls[x].name);
        members.iter().map(|&x| (name(x), x)).collect()
    }

    fn symbol(&self, decl: DeclId) -> String {
        let of = &self.program.decls[decl];
        let mut out = Object::default();
        out.put_text("kind", symbol_kind(of.kind));
        out.put_text("name", self.program.text(of.name));
        out.put_text("at", &self.decl_at(decl));
        out.done()
    }

    /// The node an impl was written as.
    fn block_node(&self, of: &Impl) -> Option<&'a Node> {
        let tree = &self.sources[of.file].tree;
        tree.iter().find(|x| x.head.id == of.node)
    }

    pub fn block_key(&self, id: ImplId, of: &Impl) -> String {
        match (of.origin, self.block_node(of)) {
            (ImplOrigin::Block, Some(node)) => self.node_key(of.file, node),
            _ => format!("{}:ImplBlock", self.made_key(id)),
        }
    }

    /// The key of a function that the checker made for an impl.
    pub fn function_key(&self, id: ImplId, function: DeclId) -> String {
        let of = &self.program.impls[id];
        let params = match of.origin {
            ImplOrigin::Derive | ImplOrigin::NameOnlyDebug => {
                self.program.head(id).map_or(0, |x| x.params.len())
            }
            _ => 0,
        };
        let wheres = match self.block_node(of).map(|x| &x.kind) {
            Some(NodeKind::ImplConformance(x)) => x.where_clauses.len(),
            _ => 0,
        };
        let before = 1 + usize::from(of.interface.is_some()) + params + wheres;
        let at = of.items.iter().position(|x| *x == function);
        let at = before + at.unwrap_or_default();
        format!("{}/{at}:FuncDef", self.made_key(id))
    }

    /// Which type each function is for, and which interface.
    fn function_keys(&self, id: ImplId, of: &Impl, receiver: &str) -> Vec<String> {
        let program = self.program;
        let mut rows = Vec::new();
        let interface = of.interface.map(|x| match self.block_node(of) {
            Some(Node {
                kind: NodeKind::ImplBlock(x),
                ..
            }) => x.interface.as_deref().map_or(String::new(), spelled),
            _ if of.origin == ImplOrigin::OptionFrom => format!("OptionFrom<base({receiver})>"),
            _ => program.text(program.decls[x].name).to_string(),
        });
        for &item in &of.items {
            let (key, host) = match program.decls[item].node {
                None => (self.function_key(id, item), ""),
                Some(node) => match self.item_node(of, node) {
                    Some(x) if matches!(x.kind, NodeKind::FuncDef(_)) => {
                        (self.node_key(of.file, x), "")
                    }
                    Some(x) if matches!(x.kind, NodeKind::ExternFunc(_)) => {
                        (self.node_key(of.file, x), "Extern")
                    }
                    _ => continue,
                },
            };
            let table = format!("ImplBlockReceiver{host}");
            rows.push(row(&table, Some(&key), &text(receiver)));
            if let Some(interface) = &interface {
                let table = format!("ImplBlockInterfaceKey{host}");
                rows.push(row(&table, Some(&key), &text(interface)));
            }
        }
        rows
    }

    /// What Go keeps of an impl for an interface, and whether it is also in
    /// the table of those with type arguments.
    fn block(&self, id: ImplId, of: &Impl, interface: DeclId) -> Option<(String, bool)> {
        let program = self.program;
        let head = program.head(id)?;
        let types = &program.types;
        let asked = &program.type_decl(interface)?.params;
        let mut generic = false;
        types.walk(head.receiver, &mut |x| {
            generic |= matches!(x, TypeKind::Param(_))
        });
        let applied = types
            .as_named(head.receiver)
            .is_some_and(|x| !x.1.is_empty());
        let in_sets = !asked.is_empty() || generic || applied;
        let mut out = Object::default();
        if in_sets {
            let args = asked.iter().zip(&head.args);
            let args = args.map(|(&param, arg)| {
                let name = program.text(types.params[param].name);
                text(&arg.map_or(format!("'{name}"), |x| self.ty(x)))
            });
            let params = if head.written {
                self.receiver_params(head.receiver)
            } else {
                self.first_receiver(of, interface)
                    .and_then(|x| self.receiver_params(x))
            };
            if let Some(params) = params {
                out.put("TypeParamDefs", list(params));
            }
            out.put("Args", list(args));
        }
        out.put_text("Receiver", &self.ty(head.receiver));
        out.put_text("Block", &self.block_key(id, of));
        if head.args.iter().any(|x| x.is_none()) {
            let open = head.args.iter().map(|x| x.is_none().to_string());
            out.put("Open", list(open));
        }
        out.put_true("Written", in_sets && head.written);
        let decl = &program.decls[interface];
        out.put_text("Interface", program.text(decl.name));
        out.put_text("Origin", &self.sources[decl.file].module);
        out.put_text("File", &self.sources[of.file].module);
        Some((out.done(), in_sets))
    }

    /// The first parameter's type of the first function the interface asks
    /// for that has one, where Go reads an impl's type parameters from.
    fn first_receiver(&self, of: &Impl, interface: DeclId) -> Option<TypeId> {
        let program = self.program;
        of.items.iter().find_map(|&item| {
            let name = program.decls[item].name;
            program.members.get(&(interface, name))?;
            let Meaning::Function(function) = program.meaning(item) else {
                return None;
            };
            let first = program.types.as_func(function.ty)?.params.first();
            first
                .copied()
                .filter(|&x| self.receiver_params(x).is_some())
        })
    }

    /// The type parameters a type is applied to, when it is applied to
    /// nothing else. A host type without any is a primitive to Go, which
    /// has no list of them.
    fn receiver_params(&self, ty: TypeId) -> Option<Vec<String>> {
        let program = self.program;
        let (decl, args) = program.types.as_named(ty)?;
        let of = program.type_decl(decl)?;
        let primitive = matches!(of.shape, Shape::Host) && of.params.is_empty();
        if primitive || matches!(of.shape, Shape::Interface { .. }) {
            return None;
        }
        if program.known.is(decl, Item::Infallible) {
            return None;
        }
        let params = args.iter().map(|&x| match program.types.kind(x) {
            TypeKind::Param(x) => Some(self.param(*x)),
            _ => None,
        });
        params.collect()
    }
}
