//! An image as the machine finds its functions: by symbol, by the type a
//! dispatched call is given, and by what the machine calls of its own accord.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};

use nomi_image::*;

/// The functions that serve one interface function, by the name of the type
/// each is for.
pub(crate) type ByType = BTreeMap<String, SymbolId>;

pub(crate) struct Linked<'i> {
    pub image: &'i Image,
    homes: Homes,
    text: Vec<Cow<'i, str>>,
    /// The tests' names, which are those of their functions.
    tests: HashMap<FuncId, StrId>,
    /// The functions of the entry's module, and of the others, where a symbol
    /// that two of them hold names none.
    own: HashMap<SymbolId, FuncId>,
    others: HashMap<SymbolId, Option<FuncId>>,
    /// What computes each `once`.
    once: HashMap<SymbolId, FuncId>,
    pub dispatch: HashMap<SymbolId, ByType>,
    pub displays: ByType,
    pub row_debugs: ByType,
    pub equates: ByType,
    pub hashes: ByType,
    /// What shows the error that each boot can end the program with.
    pub boots: HashMap<SymbolId, Option<SymbolId>>,
}

impl<'i> Linked<'i> {
    pub fn new(image: &'i Image) -> Linked<'i> {
        Linked::of_first(image, image.funcs.len())
    }

    /// [`Linked::new`] of an image that had only its first `count` functions,
    /// which name none of the others.
    pub fn of_first(image: &'i Image, count: usize) -> Linked<'i> {
        let is_there = |x: &FuncId| (x.0 as usize) < count;
        let mut out = Linked {
            image,
            homes: image.homes(),
            text: image.texts().collect(),
            tests: HashMap::new(),
            own: HashMap::new(),
            others: HashMap::new(),
            once: HashMap::new(),
            dispatch: HashMap::new(),
            displays: ByType::new(),
            row_debugs: ByType::new(),
            equates: ByType::new(),
            hashes: ByType::new(),
            boots: HashMap::new(),
        };
        let entry = image.entry.and_then(|x| image.modules.get(x.0 as usize));
        if let Some(module) = entry {
            for &func in module.funcs.iter().filter(|x| is_there(x)) {
                if let Some(sym) = image[func].sym {
                    out.own.insert(sym, func);
                }
            }
            out.index(module);
        }
        let others = image.modules.iter();
        for module in others.filter(|&x| !entry.is_some_and(|y| std::ptr::eq(x, y))) {
            for &func in module.funcs.iter().filter(|x| is_there(x)) {
                let Some(sym) = image[func].sym else { continue };
                let held = out.others.entry(sym);
                held.and_modify(|x| *x = None).or_insert(Some(func));
            }
            out.index(module);
        }
        out
    }

    /// Of two impls for one type the later module's stands.
    fn index(&mut self, module: &Module) {
        for cell in &module.cells {
            if let Some(func) = cell.initializer {
                self.once.insert(cell.sym, func);
            }
        }
        for x in &module.impls {
            let ty = self.symbol(x.ty).to_string();
            self.dispatch
                .entry(x.method)
                .or_default()
                .insert(ty, x.func);
        }
        let named = |rows: &List<DisplayImpl>| -> Vec<(String, SymbolId)> {
            let row = |x: &DisplayImpl| (self.symbol(x.ty).to_string(), x.func);
            rows.iter().map(row).collect()
        };
        let [displays, row_debugs, equates, hashes] = [
            &module.displays,
            &module.row_debugs,
            &module.equates,
            &module.hashes,
        ]
        .map(named);
        self.displays.extend(displays);
        self.row_debugs.extend(row_debugs);
        self.equates.extend(equates);
        self.hashes.extend(hashes);
        let tests = module.tests.iter().map(|x| (x.func, x.name));
        self.tests.extend(tests);
        if let Some(boot) = module.boot_decl.boot {
            self.boots.insert(boot, module.boot_decl.render);
        }
    }

    pub fn str(&self, id: StrId) -> &str {
        &self.text[id.0 as usize]
    }

    pub fn symbol(&self, id: SymbolId) -> &str {
        self.str(self.image[id].name)
    }

    pub fn name(&self, func: FuncId) -> &str {
        let test = self.tests.get(&func).copied();
        self.str(test.unwrap_or(self.image[func].name))
    }

    pub fn file(&self, func: FuncId) -> &str {
        self.str(self.image[func].pos.file)
    }

    pub fn is_std(&self, func: FuncId) -> bool {
        self.image[func].pos.stdlib
    }

    pub fn function(&self, sym: SymbolId) -> Option<FuncId> {
        let own = self.own.get(&sym).copied();
        own.or_else(|| self.others.get(&sym).copied().flatten())
    }

    pub fn initializer(&self, once: SymbolId) -> Option<FuncId> {
        self.once.get(&once).copied()
    }

    /// The function whose temporaries the code of `func` names.
    pub fn home(&self, func: FuncId) -> &'i Func {
        &self.image[self.homes.of(func).0]
    }

    /// The blocks of `func` itself, and not those of the lambdas that are
    /// regions of it.
    pub fn blocks(&self, func: FuncId) -> impl Iterator<Item = &'i Block> {
        let (home, region) = self.homes.of(func);
        self.image[home].blocks_of(region).map(|(_, x)| x)
    }

    pub fn instrs(&self, func: FuncId) -> impl Iterator<Item = &'i Instr> {
        self.blocks(func).flat_map(|x| x.instrs.iter())
    }

    /// The order of two places in the source.
    pub fn compare(&self, a: Pos, b: Pos) -> std::cmp::Ordering {
        let key = |x: Pos| (self.str(x.file), x.line, x.col);
        key(a).cmp(&key(b))
    }
}

/// A type's name without its arguments.
pub(crate) fn base(name: &str) -> &str {
    name.split_once('<').map_or(name, |x| x.0)
}
