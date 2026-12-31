//! One image read onto another, as a session's next input is onto the inputs
//! before it (`vm.Machine.Extend` in the Go tree).

use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use crate::image::Image;
use crate::model::*;
use crate::wire::{moved, Counts, List, Places, Result, Wire};

/// The functions, by their linkage names, that may stand in the place of the
/// function of a linkage name.
pub type Instead<'a> = &'a dyn Fn(&str) -> Vec<String>;

impl Image {
    /// One that holds nothing.
    pub fn empty() -> Image {
        Image {
            strings: vec![Box::default()],
            symbols: Vec::new(),
            tables: 0,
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
        }
    }

    /// Adds what `more` holds and this image does not. Every id of this image
    /// stays as it is, so the values that a run of it made are values of what
    /// it becomes. A function or a binding is known by its linkage name, and
    /// one that is held is not taken again. The entry becomes that of `more`.
    /// What it has is run under the last boot that a module has.
    ///
    /// `instead` says which held functions `more` replaces, with those of
    /// `more` that may be in the place of each. The first that `more` has gives
    /// it its body. An impl's function that none of `more` is in the place of,
    /// since a derive writes no function, answers by its arguments' shape.
    ///
    /// Each file of `above` has that many lines that are not its writer's before
    /// the first one, and the positions in it do not count them.
    pub fn extend(
        &mut self,
        more: &Image,
        instead: Instead<'_>,
        above: &[(String, u32)],
    ) -> Result<()> {
        let mut places = Places {
            strings: self.take_strings(more),
            ..Places::default()
        };
        let above = above.iter().filter_map(|(name, n)| {
            let at = more.strings.iter().position(|x| **x == *name.as_bytes())?;
            Some((StrId(places.strings[at]), *n as i32))
        });
        places.above = above.collect();
        places.symbols = self.take_symbols(more, &places);
        places.tables = (0..more.tables).collect();
        self.tables = self.tables.max(more.tables);
        let counts = Counts {
            strings: more.strings.len(),
            symbols: more.symbols.len(),
            tables: more.tables as usize,
            val_types: more.val_types.len(),
            types: more.types.len(),
            funcs: more.funcs.len(),
            instrs: 0,
        };
        places.val_types = self.val_type_places(more, &places);
        for (i, x) in more.val_types.iter().enumerate() {
            if places.val_types[i] as usize == self.val_types.len() {
                self.val_types.push(moved(x, counts, &places)?);
            }
        }
        places.types = self.type_places(more, &places);
        for (i, x) in more.types.iter().enumerate() {
            if places.types[i] as usize == self.types.len() {
                self.types.push(moved(x, counts, &places)?);
            }
        }
        let held = self.held();
        let taken = more.not_in(&held, &places);
        let first = self.funcs.len();
        places.funcs = vec![0; more.funcs.len()];
        for (n, func) in taken.iter().enumerate() {
            places.funcs[func.0 as usize] = (first + n) as u32;
        }
        for func in &taken {
            let func = moved(&more[*func], counts, &places)?;
            self.funcs.push(func);
        }
        self.replace(instead);
        let start = self.modules.len();
        for module in &more.modules {
            let is_taken = |func: &FuncId| taken.binary_search(func).is_ok();
            let funcs = module.funcs.iter().copied().filter(is_taken);
            let is_new = |x: &&Cell| !held.contains(&places.symbols[x.sym.0 as usize]);
            let cells = module.cells.iter().filter(is_new).cloned();
            let module = Module {
                funcs: List::from(funcs.collect::<Vec<_>>()),
                cells: List::from(cells.collect::<Vec<_>>()),
                tests: List::NIL,
                ..module.clone()
            };
            self.modules.push(moved(&module, counts, &places)?);
        }
        self.drop_rows_said_again(start);
        self.entry = more.entry.map(|x| ModuleId(x.0 + start as u32));
        self.has_main = more.has_main;
        self.root = moved(&more.root, counts, &places)?;
        self.locales = moved(&more.locales, counts, &places)?;
        Ok(())
    }

    /// The text of a string, or "" for a file name that is none.
    fn text(&self, id: StrId) -> &str {
        std::str::from_utf8(&self[id]).unwrap_or_default()
    }

    fn take_strings(&mut self, more: &Image) -> Vec<u32> {
        let own = self.strings.iter().enumerate();
        let known: HashMap<Box<[u8]>, u32> = own.map(|(i, x)| (x.clone(), i as u32)).collect();
        let mut place = |x: &[u8]| match known.get(x) {
            Some(&at) => at,
            None => {
                self.strings.push(x.into());
                self.strings.len() as u32 - 1
            }
        };
        more.strings.iter().map(|x| place(x)).collect()
    }

    /// A symbol with a linkage name is one with this image's of that name. One
    /// with none is a type or an interface's function, which a dot is in the name
    /// of and which that name tells from any other, or else what a function
    /// binds, which is its own.
    fn take_symbols(&mut self, more: &Image, places: &Places) -> Vec<u32> {
        let key = |link: u32, name: u32| match link {
            0 => (0, name),
            link => (1, link),
        };
        let own = self.symbols.iter().enumerate();
        let mut known: HashMap<(u8, u32), u32> = HashMap::new();
        for (i, x) in own {
            known.entry(key(x.link.0, x.name.0)).or_insert(i as u32);
        }
        let mut out = Vec::with_capacity(more.symbols.len());
        let at = |x: StrId| StrId(places.strings[x.0 as usize]);
        for x in &more.symbols {
            let key = key(at(x.link).0, at(x.name).0);
            let is_one = key.0 == 1 || more[x.name].contains(&b'.');
            if let Some(&place) = known.get(&key).filter(|_| is_one) {
                out.push(place);
                continue;
            }
            let place = self.symbols.len() as u32;
            known.entry(key).or_insert(place);
            self.symbols.push(Symbol {
                name: at(x.name),
                link: at(x.link),
                imp: x.imp.as_ref().map(|x| ImplFunc {
                    ty: at(x.ty),
                    interface: at(x.interface),
                    func: at(x.func),
                }),
            });
            out.push(place);
        }
        out
    }

    /// Two value types with the same parts are one, as the builder has them.
    /// The parts come before what is made of them.
    fn val_type_places(&self, more: &Image, places: &Places) -> Vec<u32> {
        fn key(
            x: &ValType,
            sym: impl Fn(u32) -> u32,
            ty: impl Fn(u32) -> u32,
            text: impl Fn(u32) -> u32,
        ) -> Vec<u32> {
            let mut out = vec![x.kind as u32, x.sym.map_or(0, |x| sym(x.0) + 1)];
            out.push(x.elems.len() as u32);
            out.extend(x.elems.iter().map(|x| ty(x.0)));
            out.push(x.result.map_or(0, |x| ty(x.0) + 1));
            out.extend(x.names.iter().map(|x| text(x.0)));
            out
        }
        let own = self.val_types.iter();
        let own = own.map(|x| key(x, |x| x, |x| x, |x| x));
        let mut out: Vec<u32> = Vec::with_capacity(more.val_types.len());
        placed(own, more.val_types.iter(), &mut out, |x, out| {
            // One made of what comes after it is like no other.
            let of = |x: u32| out.get(x as usize).copied().unwrap_or(u32::MAX);
            let ends = |x: u32| places.symbols[x as usize];
            Some(key(x, ends, of, |x| places.strings[x as usize]))
                .filter(|key| !key.contains(&u32::MAX))
        });
        out
    }

    fn type_places(&self, more: &Image, places: &Places) -> Vec<u32> {
        let own = self.types.iter();
        let own = own.map(|x| (x.name.0, x.form as u32, x.val.map(|x| x.0)));
        let mut out = Vec::with_capacity(more.types.len());
        placed(own, more.types.iter(), &mut out, |x, _| {
            let val = x.val.map(|x| places.val_types[x.0 as usize]);
            Some((places.strings[x.name.0 as usize], x.form as u32, val))
        });
        out
    }

    /// The functions and bindings it has, by their symbols.
    fn held(&self) -> HashSet<u32> {
        let funcs = self.funcs.iter().filter_map(|x| Some(x.sym?.0));
        let cells = self.modules.iter().flat_map(|x| x.cells.iter());
        funcs.chain(cells.map(|x| x.sym.0)).collect()
    }

    /// The functions that are not `held`, with the ones without a name that
    /// they and the bindings make, in order.
    fn not_in(&self, held: &HashSet<u32>, places: &Places) -> Vec<FuncId> {
        let is_new = |x: SymbolId| !held.contains(&places.symbols[x.0 as usize]);
        let ids = (0..self.funcs.len() as u32).map(FuncId);
        let mut work: Vec<FuncId> = ids.filter(|&x| self[x].sym.is_some_and(is_new)).collect();
        let cells = self.modules.iter().flat_map(|x| x.cells.iter());
        let cells = cells.filter(|x| is_new(x.sym));
        work.extend(cells.filter_map(|x| x.initializer));
        let mut seen: HashSet<FuncId> = work.iter().copied().collect();
        while let Some(func) = work.pop() {
            let instrs = self[func].blocks.iter().flat_map(|x| x.instrs.iter());
            for x in instrs {
                if let Instr::FuncValue(x) = x {
                    if self[x.body].sym.is_none() && seen.insert(x.body) {
                        work.push(x.body);
                    }
                }
            }
        }
        let mut out: Vec<FuncId> = seen.into_iter().collect();
        out.sort_unstable();
        out
    }

    /// Gives each function that another is `instead` of that one's body, and
    /// takes it out of the types' tables.
    fn replace(&mut self, instead: Instead<'_>) {
        let mut by_link: HashMap<String, FuncId> = HashMap::new();
        for (i, func) in self.funcs.iter().enumerate() {
            if let Some(sym) = func.sym {
                let link = self.text(self[sym].link).to_owned();
                by_link.insert(link, FuncId(i as u32));
            }
        }
        let mut gone = HashSet::new();
        for (link, &old) in &by_link {
            let others = instead(link);
            if others.is_empty() {
                continue;
            }
            gone.extend(self[old].sym);
            let new = others.iter().find_map(|x| by_link.get(x));
            let new = match new {
                Some(&new) => Some(self[new].clone()),
                None => self.by_shape(old),
            };
            if let Some(new) = new {
                let sym = self[old].sym;
                self.funcs[old.0 as usize] = Func { sym, ..new };
            }
        }
        for module in &mut self.modules {
            keep(&mut module.impls, |x| !gone.contains(&x.func));
            for rows in tables(module) {
                keep(rows, |x| !gone.contains(&x.func));
            }
        }
    }

    /// The function of a derived impl, for the written one `old`: an
    /// instruction that asks the engine. None for one of an interface that no
    /// instruction is of.
    fn by_shape(&mut self, old: FuncId) -> Option<Func> {
        let sym = self[old].sym?;
        let of = self[sym].imp.clone()?;
        let of = (self.text(of.interface), self.text(of.func));
        let pos = self[old].pos;
        let dst = Temp(self[old].params.len() as u32 + 1);
        let (first, second) = (Temp(1), Temp(2));
        let render = |kind| {
            Instr::Render(Render {
                pos,
                dst,
                src: first,
                kind,
                erased: false,
                impls: List::NIL,
            })
        };
        let instr = match of {
            ("Display", "to_string") => render(RenderKind::Display),
            ("Debug", "inspect") => render(RenderKind::Debug),
            ("Equatable", "equal?") => Instr::Compare(Compare {
                pos,
                dst,
                op: CompareOp::Eq,
                shape: ValShape::Iface,
                lhs: first,
                rhs: second,
                rank: false,
            }),
            ("Hashable", "hash") => Instr::Call(Call {
                pos,
                dst,
                form: CalleeForm::Direct,
                callee: Some(self.named("vm.hash_value")),
                func: Temp::NONE,
                key_at: -1,
                args: List::from(vec![first]),
                tail: false,
                crosses: true,
            }),
            _ => return None,
        };
        let params = self[old].params.iter().zip(1..);
        let params = params.map(|(x, n)| Param {
            temp: Temp(n),
            shape: ValShape::Unknown,
            ..x.clone()
        });
        let params = params.collect::<Vec<_>>();
        let block = Block {
            pos,
            label: StrId(0),
            fault: None,
            instrs: List::from(vec![instr]),
            term: Some(Term::Return(Return {
                pos,
                val: dst,
                has_val: true,
                ctl: Ctl::None,
            })),
            stmts: List::NIL,
        };
        Some(Func {
            next: dst,
            params: List::from(params),
            types: List::from(vec![None; dst.0 as usize + 1]),
            blocks: List::from(vec![block]),
            defs: List::NIL,
            vars: List::NIL,
            pipes: List::NIL,
            ..self[old].clone()
        })
    }

    /// The symbol of that name and no linkage name.
    fn named(&mut self, name: &str) -> SymbolId {
        let own = self.symbols.iter();
        let mut own = own.enumerate().filter(|(_, x)| x.link.0 == 0);
        let found = own.find(|(_, x)| self.text(x.name) == name);
        if let Some((at, _)) = found {
            return SymbolId(at as u32);
        }
        self.strings.push(name.as_bytes().into());
        self.symbols.push(Symbol {
            name: StrId(self.strings.len() as u32 - 1),
            link: StrId(0),
            imp: None,
        });
        SymbolId(self.symbols.len() as u32 - 1)
    }

    /// Of two rows for one type it is the later module's that counts, wherever
    /// the entry is.
    fn drop_rows_said_again(&mut self, start: usize) {
        let name = |x: SymbolId| self.symbols[x.0 as usize].name;
        let (old, new) = self.modules.split_at_mut(start);
        let boots = new.iter().any(|x| x.boot.is_some());
        let impls = new.iter().flat_map(|x| x.impls.iter());
        let impls: HashSet<_> = impls.map(|x| (x.method, name(x.ty))).collect();
        let mut said: [HashSet<StrId>; 4] = Default::default();
        for module in new.iter_mut() {
            for (rows, said) in tables(module).into_iter().zip(&mut said) {
                said.extend(rows.iter().map(|x| name(x.ty)));
            }
        }
        for module in old {
            keep(&mut module.impls, |x| {
                !impls.contains(&(x.method, name(x.ty)))
            });
            for (rows, said) in tables(module).into_iter().zip(&said) {
                keep(rows, |x| !said.contains(&name(x.ty)));
            }
            module.boot = module.boot.filter(|_| !boots);
            module.test_boots = List::NIL;
        }
    }
}

pub(crate) fn tables(module: &mut Module) -> [&mut List<DisplayImpl>; 4] {
    [
        &mut module.displays,
        &mut module.row_debugs,
        &mut module.equates,
        &mut module.hashes,
    ]
}

pub(crate) fn keep<T: Clone>(rows: &mut List<T>, stays: impl Fn(&T) -> bool) {
    if !rows.iter().all(&stays) {
        let kept = rows.iter().filter(|x| stays(x)).cloned();
        *rows = List::from(kept.collect::<Vec<_>>());
    }
}

/// The place of each of `more`: that of the one of `own` with its key, or else
/// the next.
fn placed<'x, K: Eq + Hash, T: Wire + 'x>(
    own: impl Iterator<Item = K>,
    more: impl Iterator<Item = &'x T>,
    out: &mut Vec<u32>,
    key: impl Fn(&T, &[u32]) -> Option<K>,
) {
    let mut known: HashMap<K, u32> = HashMap::new();
    let mut next = 0;
    for x in own {
        known.entry(x).or_insert(next);
        next += 1;
    }
    for x in more {
        let key = key(x, out);
        let place = key.as_ref().and_then(|x| known.get(x)).copied();
        out.push(place.unwrap_or(next));
        if place.is_none() {
            known.extend(key.map(|x| (x, next)));
            next += 1;
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// An image of the functions `links`, each of which calls the one after it,
    /// at a line that is its place. `pad` strings come before the names.
    pub(crate) fn image(pad: usize, links: &[&str]) -> Image {
        let mut out = Image::empty();
        out.strings
            .extend((0..pad).map(|x| x.to_string().into_bytes().into()));
        let mut text = |x: &str| {
            out.strings.push(x.as_bytes().into());
            StrId(out.strings.len() as u32 - 1)
        };
        let file = text("a.nomi");
        let symbols = links.iter().map(|link| {
            let name = link.rsplit('.').next().unwrap_or(link);
            let mut part = link.split(['.', ' ']).skip(1);
            let interface = part.next().filter(|_| link.contains(' '));
            let interface = interface.map(&mut text);
            Symbol {
                link: text(link),
                name: text(name),
                imp: interface.map(|interface| ImplFunc {
                    ty: text("R"),
                    interface,
                    func: text(name),
                }),
            }
        });
        out.symbols = symbols.collect();
        for (i, symbol) in out.symbols.iter().enumerate() {
            let pos = Pos {
                file,
                line: i as i32 + 10,
                end_line: i as i32 + 10,
                ..Pos::default()
            };
            let next = (i + 1) % links.len();
            let call = Instr::Call(Call {
                pos,
                dst: Temp(1),
                form: CalleeForm::Direct,
                callee: Some(SymbolId(next as u32)),
                func: Temp::NONE,
                key_at: -1,
                args: List::NIL,
                tail: false,
                crosses: false,
            });
            out.funcs.push(Func {
                pos,
                label: StrId(0),
                name: symbol.name,
                sym: Some(SymbolId(i as u32)),
                next: Temp(1),
                params: List::NIL,
                types: List::from(vec![None, None]),
                blocks: List::from(vec![Block {
                    pos,
                    label: StrId(0),
                    fault: None,
                    instrs: List::from(vec![call]),
                    term: None,
                    stmts: List::NIL,
                }]),
                defs: List::NIL,
                vars: List::NIL,
                pipes: List::NIL,
            });
        }
        out
    }

    /// Each function's linkage name and line, and what it calls.
    pub(crate) fn calls(image: &Image) -> Vec<(&str, i32, &str)> {
        let link = |x: SymbolId| image.text(image[x].link);
        let of = image.funcs.iter().map(|func| {
            let callee = match &func.blocks[0].instrs[0] {
                Instr::Call(x) => x.callee.map(link),
                Instr::Render(x) if x.kind == RenderKind::Debug => Some("a rendering"),
                _ => None,
            };
            let own = func.sym.map(link);
            (own.unwrap_or(""), func.pos.line, callee.unwrap_or(""))
        });
        of.collect()
    }

    #[test]
    fn what_is_held_stays_and_the_rest_is_added() {
        let mut held = image(0, &["a.f", "a.g"]);
        let nothing = |_: &str| Vec::new();
        let more = image(3, &["b.h", "a.g", "a.f"]);
        let above = [("a.nomi".to_string(), 4)];
        assert_eq!(held.extend(&more, &nothing, &above), Ok(()));
        let want = [("a.f", 10, "a.g"), ("a.g", 11, "a.f"), ("b.h", 6, "a.g")];
        assert_eq!(calls(&held), want);
        let before = held.clone();
        assert_eq!(held.extend(&more, &nothing, &above), Ok(()));
        assert_eq!(held.funcs, before.funcs);
        assert_eq!(held.strings, before.strings);
        assert_eq!(held.symbols, before.symbols);
    }

    #[test]
    fn a_replaced_function_has_the_body_of_the_new_one_or_answers_by_shape() {
        let old = "a.Debug for R.inspect";
        let instead = |link: &str| match link == old {
            true => vec!["b.Debug for R.inspect".to_string()],
            false => Vec::new(),
        };
        let mut written = image(0, &[old, "a.g"]);
        let more = image(1, &["b.Debug for R.inspect", "b.x"]);
        assert_eq!(written.extend(&more, &instead, &[]), Ok(()));
        assert_eq!(calls(&written)[0], (old, 10, "b.x"));

        let mut derived = image(0, &[old, "a.g"]);
        assert_eq!(derived.extend(&image(1, &["b.x"]), &instead, &[]), Ok(()));
        assert_eq!(calls(&derived)[0], (old, 10, "a rendering"));
    }
}
