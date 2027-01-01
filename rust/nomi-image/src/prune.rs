//! An image without the functions that nothing runs, as a build writes one.

use std::collections::{HashMap, HashSet};

use crate::code::Numbers;
use crate::extend::{keep, tables};
use crate::image::{FileEntry, Image};
use crate::model::*;
use crate::wire::{moved, Counts, Places, Wire, Writer};

impl Image {
    /// This image with the functions that `keeps` says, and with only the
    /// strings, the symbols, the types and the files that something left names.
    /// The tests and the rows of a type's functions are those of a function
    /// that is left.
    ///
    /// The error is of a function that is not left and that an export, a `host
    /// fn` or the code of one that is left names.
    pub fn pruned(&self, keeps: &dyn Fn(FuncId) -> bool) -> Result<Image, String> {
        let mut named = Writer::of_places();
        let left = (0..self.funcs.len() as u32).map(FuncId);
        let left: Vec<FuncId> = left.filter(|&x| keeps(x)).collect();
        for func in &left {
            func.write(&mut named);
            self[*func].write(&mut named);
        }
        self.exports.write(&mut named);
        self.host_fns.write(&mut named);
        let symbols: HashSet<SymbolId> = left.iter().filter_map(|&x| self[x].sym).collect();
        self.names_what_is_left(&mut named, &left, &symbols)?;
        // What a file is known by is in the constant that reads it.
        let mut files = self.files.clone();
        let strings = &mut named.named.get_or_insert_default().strings;
        files.retain(|x| strings.has(x.sum.0));
        let mut offset = 0;
        for file in &mut files {
            file.offset = offset;
            offset += file.size;
        }

        let (modules, entry) = self.modules_of(keeps, &symbols);
        let whole = Image {
            modules,
            entry,
            files,
            ..self.clone()
        };
        whole.name_all(&mut named);
        whole.taken(named)
    }

    /// Refuses a function that `named` has and that is not `left`, by its
    /// place or by its symbol.
    fn names_what_is_left(
        &self,
        named: &mut Writer,
        left: &[FuncId],
        symbols: &HashSet<SymbolId>,
    ) -> Result<(), String> {
        let funcs = (0..self.funcs.len() as u32).map(FuncId);
        let mut of: HashMap<SymbolId, FuncId> =
            funcs.filter_map(|x| Some((self[x].sym?, x))).collect();
        let cells = self.modules.iter().flat_map(|x| x.cells.iter());
        of.extend(cells.filter_map(|x| Some((x.sym, x.initializer?))));
        let is_left = |x: &FuncId| left.binary_search(x).is_ok();
        let all = named.named.get_or_insert_default();
        let by_symbol = all.symbols.all().iter().map(|&x| SymbolId(x));
        let by_symbol = by_symbol.filter(|x| !symbols.contains(x));
        let by_symbol = by_symbol.filter_map(|x| of.get(&x).copied());
        let mut by_any = all.funcs.all().iter().map(|&x| FuncId(x)).chain(by_symbol);
        match by_any.find(|x| !is_left(x)) {
            None => Ok(()),
            Some(func) => {
                let func = &self[func];
                let name = String::from_utf8_lossy(&self[func.name]);
                let file = String::from_utf8_lossy(&self[func.pos.file]);
                Err(format!("`{name}` of {file}:{}", func.pos.line))
            }
        }
    }

    /// The modules that something is left of, and the entry's place.
    fn modules_of(
        &self,
        keeps: &dyn Fn(FuncId) -> bool,
        symbols: &HashSet<SymbolId>,
    ) -> (Vec<Module>, Option<ModuleId>) {
        let (mut out, mut entry) = (Vec::new(), None);
        for (at, module) in self.modules.iter().enumerate() {
            let mut module = module.clone();
            keep(&mut module.funcs, |&x| keeps(x));
            keep(&mut module.cells, |x| x.initializer.is_some_and(keeps));
            keep(&mut module.impls, |x| symbols.contains(&x.func));
            for rows in tables(&mut module) {
                keep(rows, |x| symbols.contains(&x.func));
            }
            keep(&mut module.tests, |x| keeps(x.func));
            let tests = module.tests.iter();
            let boots: HashSet<SymbolId> = tests.filter_map(|x| x.group.boot).collect();
            keep(&mut module.test_boots, |x| boots.contains(x));
            let is_entry = self.entry == Some(ModuleId(at as u32));
            if is_entry {
                entry = Some(ModuleId(out.len() as u32));
            }
            if is_entry || !is_empty(&mut module) {
                out.push(module);
            }
        }
        (out, entry)
    }

    /// Names all that the image holds beside its functions, and what those
    /// things name.
    fn name_all(&self, named: &mut Writer) {
        // An absent string is the first one, and each image has the scalars.
        StrId(0).write(named);
        for x in 0..ValType::shared().len() as u32 {
            ValTypeId(x).write(named);
        }
        self.modules.write(named);
        self.host_keys.write(named);
        self.root.write(named);
        self.locales.write(named);
        while let Some(all) = &mut named.named {
            if let Some(id) = all.val_types.next() {
                self.val_types[id as usize].write(named);
            } else if let Some(id) = all.types.next() {
                self.types[id as usize].write(named);
            } else if let Some(id) = all.symbols.next() {
                self.symbols[id as usize].write(named);
            } else {
                break;
            }
        }
    }

    /// What `named` names, in the order that it is here.
    fn taken(&self, named: Writer) -> Result<Image, String> {
        let mut all = named.named.unwrap_or_default();
        let counts = Counts {
            strings: self.strings.len(),
            symbols: self.symbols.len(),
            tables: self.tables as usize,
            val_types: self.val_types.len(),
            types: self.types.len(),
            funcs: self.funcs.len(),
            instrs: 0,
        };
        let places = Places {
            strings: places(&mut all.strings, counts.strings),
            symbols: places(&mut all.symbols, counts.symbols),
            tables: places(&mut all.tables, counts.tables),
            val_types: places(&mut all.val_types, counts.val_types),
            types: places(&mut all.types, counts.types),
            funcs: places(&mut all.funcs, counts.funcs),
            ..Places::default()
        };
        fn list<T: Wire>(
            of: &[T],
            all: &Numbers,
            counts: Counts,
            places: &Places,
        ) -> Result<Vec<T>, String> {
            let of = all.all().iter().map(|&x| &of[x as usize]);
            let of = of.map(|x| moved(x, counts, places));
            of.collect::<Result<_, _>>().map_err(|why| why.to_string())
        }
        let one = |x: StrId| StrId(places.strings[x.0 as usize]);
        let file = |x: &FileEntry| FileEntry {
            sum: one(x.sum),
            ..x.clone()
        };
        let whole = |why: crate::DecodeError| why.to_string();
        let strings = all.strings.all().iter();
        Ok(Image {
            strings: strings.map(|&x| self.strings[x as usize].clone()).collect(),
            symbols: list(&self.symbols, &all.symbols, counts, &places)?,
            tables: all.tables.all().len() as u32,
            val_types: list(&self.val_types, &all.val_types, counts, &places)?,
            types: list(&self.types, &all.types, counts, &places)?,
            funcs: list(&self.funcs, &all.funcs, counts, &places)?,
            modules: moved(&self.modules, counts, &places).map_err(whole)?,
            entry: self.entry,
            host_keys: self.host_keys.iter().map(|&x| one(x)).collect(),
            has_main: self.has_main,
            root: one(self.root),
            exports: moved(&self.exports, counts, &places).map_err(whole)?,
            host_fns: moved(&self.host_fns, counts, &places).map_err(whole)?,
            locales: one(self.locales),
            files: self.files.iter().map(file).collect(),
        })
    }
}

/// Puts what is named in the order of the list, and gives the place of each.
fn places(named: &mut Numbers, count: usize) -> Vec<u32> {
    named.sort();
    let mut out = vec![u32::MAX; count];
    for (place, &id) in named.all().iter().enumerate() {
        out[id as usize] = place as u32;
    }
    out
}

/// Whether a run finds nothing in it.
fn is_empty(module: &mut Module) -> bool {
    let boots = module.boot.is_some() || module.boot_decl.boot.is_some();
    let holds = boots
        || module.main_failure.is_some()
        || !module.funcs.is_empty()
        || !module.cells.is_empty()
        || !module.impls.is_empty()
        || !module.unretained_impls.is_empty();
    !holds && tables(module).iter().all(|x| x.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extend::tests::{calls, image};
    use crate::wire::List;
    use crate::{decode, encode};

    #[test]
    fn what_is_left_is_an_image_of_its_own() {
        let mut whole = image(2, &["a.f", "a.g", "b.Debug for R.inspect"]);
        assert_eq!(calls(&whole.pruned(&|_| true).unwrap()), calls(&whole));
        // The second function calls itself, and is all that is left.
        let mut func = whole.funcs[1].clone();
        let mut block = func.blocks[0].clone();
        if let Instr::Call(call) = &block.instrs[0] {
            let call = Call {
                callee: func.sym,
                ..call.clone()
            };
            block.instrs = List::from(vec![Instr::Call(call)]);
        }
        func.blocks = List::from(vec![block]);
        whole.funcs[1] = func;
        let left = whole.pruned(&|x| x == FuncId(1)).unwrap();
        assert_eq!(calls(&left), [("a.g", 11, "a.g")]);
        let strings: Vec<_> = left.strings.iter().map(|x| &**x).collect();
        assert_eq!(strings, [&b""[..], b"a.nomi", b"a.g", b"g"]);
        assert_eq!(decode(&encode(&left)), Ok(left));
    }

    #[test]
    fn a_function_that_is_still_named_is_refused() {
        let whole = image(0, &["a.f", "a.g"]);
        let why = whole.pruned(&|x| x == FuncId(0)).unwrap_err();
        assert_eq!(why, "`g` of a.nomi:11");
    }
}
