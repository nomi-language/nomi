//! The image being made, and the index that puts each string, symbol and
//! type in it once.

use std::collections::HashMap;

use nomi_image::*;

use crate::body::Embedded;

/// What makes two symbols one: a linkage name, or the declaration of a type.
/// A symbol a function binds is one of its own ([`Pool::local`]).
#[derive(Clone, PartialEq, Eq, Hash)]
enum SymKey {
    Link(StrId),
    /// A type, an interface or an app field, by its name and the module that
    /// declares it.
    Plain(StrId, StrId),
}

pub struct Pool {
    pub image: Image,
    /// The files whose contents the image carries, each once.
    pub files: Vec<Embedded>,
    strings: HashMap<Box<[u8]>, StrId>,
    symbols: HashMap<SymKey, SymbolId>,
    val_types: HashMap<Box<[u32]>, ValTypeId>,
    types: HashMap<(StrId, TypeForm, ValTypeId), TypeId>,
}

impl Default for Pool {
    fn default() -> Self {
        let image = Image {
            strings: vec![Box::default()],
            symbols: Vec::new(),
            tables: 1,
            val_types: ValType::shared(),
            types: Vec::new(),
            funcs: Vec::new(),
            modules: Vec::new(),
            entry: None,
            host_keys: Vec::new(),
            has_main: false,
            root: StrId(0),
            exports: Vec::new(),
            host_fns: Vec::new(),
            locales: StrId(0),
            files: Vec::new(),
        };
        Pool {
            image,
            files: Vec::new(),
            strings: HashMap::from([(Box::default(), StrId(0))]),
            symbols: HashMap::new(),
            val_types: HashMap::new(),
            types: HashMap::new(),
        }
    }
}

impl Pool {
    /// Whether the program calls std/compiler, whose functions read files.
    pub fn compiles(&self) -> bool {
        let text = |id: &StrId| &*self.image.strings[id.0 as usize];
        self.symbols.keys().any(|k| match k {
            SymKey::Plain(of, name) => text(of) == b"host" && text(name).starts_with(b"compiler."),
            SymKey::Link(_) => false,
        })
    }

    pub fn str(&mut self, s: &str) -> StrId {
        if let Some(&id) = self.strings.get(s.as_bytes()) {
            return id;
        }
        let id = StrId(self.image.strings.len() as u32);
        self.image.strings.push(s.as_bytes().into());
        self.strings.insert(s.as_bytes().into(), id);
        id
    }

    fn symbol(&mut self, name: StrId, link: StrId, imp: Option<ImplFunc>) -> SymbolId {
        let id = SymbolId(self.image.symbols.len() as u32);
        self.image.symbols.push(Symbol { name, link, imp });
        id
    }

    /// A symbol of its own, for a name a function binds.
    pub fn local(&mut self, name: &str) -> SymbolId {
        let name = self.str(name);
        self.symbol(name, StrId(0), None)
    }

    /// The function or cell `link` names.
    pub fn linked(&mut self, name: &str, link: &str, imp: Option<[&str; 3]>) -> SymbolId {
        let link = self.str(link);
        if let Some(&id) = self.symbols.get(&SymKey::Link(link)) {
            return id;
        }
        let name = self.str(name);
        let imp = imp.map(|[ty, interface, func]| ImplFunc {
            ty: self.str(ty),
            interface: self.str(interface),
            func: self.str(func),
        });
        let id = self.symbol(name, link, imp);
        self.symbols.insert(SymKey::Link(link), id);
        id
    }

    /// A symbol with no linkage name that `home` declares: a type, a field,
    /// a host function.
    pub fn plain(&mut self, home: &str, name: &str) -> SymbolId {
        let key = (self.str(home), self.str(name));
        if let Some(&id) = self.symbols.get(&SymKey::Plain(key.0, key.1)) {
            return id;
        }
        let id = self.symbol(key.1, StrId(0), None);
        self.symbols.insert(SymKey::Plain(key.0, key.1), id);
        id
    }

    /// The value type of `kind` with these parts. Two with the same parts
    /// are one, whatever their layouts: a layout is the declaration's.
    pub fn val_type(
        &mut self,
        kind: ValKind,
        sym: Option<SymbolId>,
        elems: Vec<ValTypeId>,
        names: Vec<StrId>,
        result: Option<ValTypeId>,
    ) -> (ValTypeId, bool) {
        let mut key = vec![kind as u32, sym.map_or(0, |s| s.0 + 1), elems.len() as u32];
        key.extend(elems.iter().map(|e| e.0));
        key.push(result.map_or(0, |r| r.0 + 1));
        key.extend(names.iter().map(|n| n.0));
        if let Some(&id) = self.val_types.get(key.as_slice()) {
            return (id, false);
        }
        let id = ValTypeId(self.image.val_types.len() as u32);
        let list = |items: Vec<ValTypeId>| match items.is_empty() {
            true => List::NIL,
            false => List::from(items),
        };
        self.image.val_types.push(ValType {
            kind,
            sym,
            elems: list(elems),
            names: match names.is_empty() {
                true => List::NIL,
                false => List::from(names),
            },
            result,
            spread: false,
            layout: None,
        });
        self.val_types.insert(key.into(), id);
        (id, true)
    }

    /// The type a slot or a cell names.
    pub fn slot_type(&mut self, name: &str, form: TypeForm, val: ValTypeId) -> TypeId {
        let name = self.str(name);
        if let Some(&id) = self.types.get(&(name, form, val)) {
            return id;
        }
        let id = TypeId(self.image.types.len() as u32);
        self.image.types.push(Type {
            owner: Some(TableId(0)),
            name,
            form,
            val: Some(val),
            embeds: List::NIL,
            conforms: List::NIL,
        });
        self.types.insert((name, form, val), id);
        id
    }

    /// Puts `file` among the files the image carries.
    pub fn file(&mut self, file: &Embedded) {
        if self.files.iter().any(|f| f.sum == file.sum) {
            return;
        }
        let sum = self.str(&file.sum);
        let size = u64::try_from(file.size).unwrap_or(0);
        let last = self.image.files.last();
        let offset = last.map_or(0, |f| f.offset + f.size);
        self.image.files.push(FileEntry { sum, size, offset });
        self.files.push(file.clone());
    }

    /// A place for a function whose body comes later.
    pub fn func(&mut self, func: Func) -> FuncId {
        let id = FuncId(self.image.funcs.len() as u32);
        self.image.funcs.push(func);
        id
    }
}
