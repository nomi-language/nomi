//! A whole image: every function a program reaches, in the module that
//! declares it, and the tables a run starts from.

use std::collections::{HashMap, HashSet};

use nomi_image::*;

use crate::body::Embedded;
use crate::input::{self, Checker, FnId, Gap, Home, Instance, Point, Result, Str, TestBoot};
use crate::lower::{Builder, Item};
use crate::pool::Pool;
use crate::valtype::spelled;

/// An image and what is not in it.
pub struct Made {
    pub image: Image,
    /// The files whose contents follow the image's code, in this order.
    pub files: Vec<Embedded>,
    /// Each function that is not in it. A run that calls one stops there.
    pub gaps: Vec<Missing>,
    /// What each function that [`image_with`] was asked for is.
    pub open: Vec<Result<FuncId>>,
}

/// A function that is not in an image.
#[derive(Clone, Debug)]
pub struct Missing {
    /// What the image would call it.
    pub name: String,
    /// The declaration that asks for it, as a message says it.
    pub what: String,
    /// The module of that declaration.
    pub module: Str,
    /// Where it is there. A test has no place here: its name is its own.
    pub pos: Point,
    pub why: Gap,
}

/// Lowers the program `checker` answers for.
pub fn image(checker: &dyn Checker) -> Result<Made> {
    image_with(checker, &[])
}

/// [`image`], with the functions of `open` and what they reach. Nothing of a
/// program calls them so: each is a generic function whose type parameters
/// are held as an interface, which says what it does at every type.
pub fn image_with(checker: &dyn Checker, open: &[Instance]) -> Result<Made> {
    let mut b = Builder::new(checker);
    let mut work = b.roots()?;
    let open: Vec<_> = open.iter().cloned().map(Item::Function).collect();
    let mut seen = HashSet::new();
    work.retain(|x| seen.insert(x.clone()));
    let entry = checker.entry().to_string();
    let mut modules = Modules::default();
    let mut made = HashMap::new();
    let mut gaps = Vec::new();
    let mut refused = HashMap::new();
    let mut at = 0;
    loop {
        let Some(item) = work.get(at).cloned() else {
            // What only these reach is lowered as they are.
            if b.open || open.is_empty() {
                break;
            }
            b.open = true;
            work.extend(open.iter().filter(|x| seen.insert((*x).clone())).cloned());
            continue;
        };
        at += 1;
        match b.has_body(&item).then(|| b.function(&item)) {
            Some(Ok(func)) => {
                let module = modules.of(&b.home(&item));
                made.insert(item.clone(), func);
                match item {
                    Item::Once(_) | Item::Literal(..) => module.cells.push(b.cell_of(&item, func)),
                    // A load runs these before the program does.
                    Item::Test(_) | Item::Site(_) | Item::Check(..) => {}
                    _ => module.funcs.push(func),
                }
            }
            Some(Err(why)) => {
                if open.contains(&item) {
                    refused.insert(item.clone(), why.clone());
                }
                gaps.push(b.missing(&item, why));
            }
            None => {}
        }
        if let Err(why) = modules.add_rows(&mut b, &item) {
            gaps.push(b.missing(&item, why));
        }
        let reached = b.take_reached().into_iter();
        work.extend(reached.filter(|next| seen.insert(next.clone())));
    }
    b.finish();
    let own = modules.named(&mut b, &entry);
    let (mut boots, mut hosts) = (Vec::new(), Vec::new());
    let mut tests = false;
    for (n, case) in checker.tests()?.into_iter().enumerate() {
        let Some(&func) = made.get(&Item::Test(n as u32)) else {
            continue;
        };
        let mut group = TestGroup {
            boot: None,
            startup: None,
            virtual_clock: case.virtual_clock,
            boot_line: 0,
            boot_text: StrId(0),
        };
        if let Some(boot) = case.boot {
            let TestBoot { func, line, .. } = boot;
            group.boot = Some(b.symbol(function(func)));
            group.startup = Some(b.symbol(Item::Startup(boot.startup)));
            group.boot_line = line;
            group.boot_text = b.pool.str(&boot.text);
        }
        tests = true;
        let name = b.pool.str(&case.name);
        modules.list[own].tests.push(TestCase { name, func, group });
    }
    for func in checker.declared()?.functions.iter().map(|of| of.func) {
        let decl = b.tables.func(func);
        if decl.home != Home::Module {
            continue;
        }
        let here = *b.tables.file(decl.file).module == *entry;
        if here && &*decl.name == "main" && decl.params.is_empty() {
            b.pool.image.has_main = true;
            let failure = failure(&mut b, func);
            let module = &mut modules.list[own];
            (module.main_failure, module.main_exit) = failure;
        }
        if decl.export {
            let export = export(&mut b, func, &made)?;
            b.pool.image.exports.extend(export);
        }
        if let Some(input::Made::Host { no_json }) = &decl.made {
            hosts.push((func, no_json.clone()));
        }
        if !decl.boot {
            continue;
        }
        let boot = b.symbol(function(func));
        boots.push(boot);
        if here {
            let (render, exit) = failure(&mut b, func);
            let module = &mut modules.list[own];
            module.boot = Some(boot);
            module.boot_decl = Some(BootDecl {
                boot: Some(boot),
                render,
                exit,
            });
        }
    }
    let exports = !b.pool.image.exports.is_empty();
    for (func, no_json) in hosts {
        let key = b.project_key(&b.tables.func(func));
        let key = b.pool.str(&key);
        b.pool.image.host_keys.push(key);
        if exports {
            let of = host_fn(&mut b, func, key, &no_json, &made)?;
            b.pool.image.host_fns.push(of);
        }
    }
    let strings = &b.pool.image.strings;
    let mut keys = std::mem::take(&mut b.pool.image.host_keys);
    keys.sort_by(|&a, &b| strings[a.0 as usize].cmp(&strings[b.0 as usize]));
    b.pool.image.host_keys = keys;
    if b.pool.compiles() {
        b.pool.image.root = b.pool.str(checker.root());
    }
    if tests {
        modules.list[own].test_boots = boots;
    }
    let Pool {
        mut image, files, ..
    } = b.pool;
    image.modules = modules.list.into_iter().map(Unit::module).collect();
    image.entry = Some(ModuleId(own as u32));
    let answer = |x: &Item| match (made.get(x), refused.remove(x)) {
        (Some(&func), _) => Ok(func),
        (None, why) => Err(why.unwrap_or_else(|| Gap("it has no body".into()))),
    };
    let open = open.iter().map(answer).collect();
    Ok(Made {
        image,
        files,
        gaps,
        open,
    })
}

/// How a host calls the exported `func`. It cannot when a part is missing.
fn export(b: &mut Builder, func: FnId, made: &HashMap<Item, FuncId>) -> Result<Option<Export>> {
    let decl = b.tables.func(func);
    let mut all = b.crossings(func)?;
    let encode = all.pop().flatten();
    let found = |item: Option<Item>| item.and_then(|i| made.get(&i).copied());
    let decodes: Vec<FuncId> = all.into_iter().filter_map(found).collect();
    let whole = made.get(&function(func));
    let Some(&own) = whole.filter(|_| decodes.len() == decl.params.len()) else {
        return Ok(None);
    };
    let mut params = Vec::new();
    for (p, decode) in decl.params.iter().zip(decodes) {
        let ty = spelled(b.tables, p.ty, true);
        params.push(ExportParam {
            name: b.pool.str(&p.name),
            ty: b.pool.str(&ty),
            decode,
        });
    }
    let result = match encode {
        Some(_) => spelled(b.tables, decl.result, true),
        None => String::new(),
    };
    let export = Export {
        name: b.pool.str(&decl.name),
        func: own,
        params,
        result: b.pool.str(&result),
        encode: found(encode.clone()),
    };
    Ok(Some(export).filter(|e| encode.is_none() || e.encode.is_some()))
}

/// The `host fn` `func`, as a host that answers it in JSON calls it. One that
/// cannot cross has no functions that turn its values.
fn host_fn(
    b: &mut Builder,
    func: FnId,
    key: StrId,
    no_json: &str,
    made: &HashMap<Item, FuncId>,
) -> Result<HostFn> {
    let decl = b.tables.func(func);
    let mut all = match no_json.is_empty() {
        true => b.crossings(func)?,
        false => vec![None; decl.params.len() + 1],
    };
    let found = |item: Option<Item>| item.and_then(|i| made.get(&i).copied());
    let decode = found(all.pop().flatten());
    let result = match b.tables.plain(decl.result) == b.tables.ty(input::Type::Unit) {
        true => String::new(),
        false => spelled(b.tables, decl.result, true),
    };
    let mut params = Vec::new();
    for (p, encode) in decl.params.iter().zip(all) {
        let ty = spelled(b.tables, p.ty, true);
        params.push(HostFnParam {
            name: b.pool.str(&p.name),
            ty: b.pool.str(&ty),
            encode: found(encode),
        });
    }
    Ok(HostFn {
        key,
        name: b.pool.str(&decl.name),
        params,
        result: b.pool.str(&result),
        decode,
        no_json: b.pool.str(no_json),
    })
}

/// What shows the error `func` ends the program with, when it can end it with
/// one, and whether that error is a status to exit with.
fn failure(b: &mut Builder, func: FnId) -> (Option<SymbolId>, bool) {
    match b.ends_with(func) {
        Some(exits) => (Some(b.symbol(Item::Ended(func))), exits),
        None => (None, false),
    }
}

/// A module being filled.
#[derive(Default)]
struct Unit {
    name: Option<StrId>,
    funcs: Vec<FuncId>,
    cells: Vec<Cell>,
    tests: Vec<TestCase>,
    boot: Option<SymbolId>,
    main_failure: Option<SymbolId>,
    main_exit: bool,
    boot_decl: Option<BootDecl>,
    test_boots: Vec<SymbolId>,
    impls: Vec<Impl>,
    /// What the machine calls by itself ([`Builder::answers`]): the text of
    /// a value, its text in a report, whether two are equal, and the hash.
    answers: [Vec<DisplayImpl>; 4],
}

impl Unit {
    fn module(self) -> Module {
        let [displays, row_debugs, equates, hashes] = self.answers;
        Module {
            name: self.name.unwrap_or(StrId(0)),
            funcs: list(self.funcs),
            cells: list(self.cells),
            tests: list(self.tests),
            boot: self.boot,
            main_failure: self.main_failure,
            main_exit: self.main_exit,
            boot_decl: self.boot_decl.unwrap_or(BootDecl {
                boot: None,
                render: None,
                exit: false,
            }),
            test_boots: list(self.test_boots),
            impls: list(self.impls),
            unretained_impls: List::NIL,
            displays: list(displays),
            row_debugs: list(row_debugs),
            equates: list(equates),
            hashes: list(hashes),
        }
    }
}

fn list<T>(items: Vec<T>) -> List<T> {
    match items.is_empty() {
        true => List::NIL,
        false => List::from(items),
    }
}

/// The modules, one for each file that declares something the image holds.
#[derive(Default)]
struct Modules {
    list: Vec<Unit>,
    index: HashMap<String, usize>,
}

impl Modules {
    fn of(&mut self, module: &str) -> &mut Unit {
        let at = self.at(module);
        &mut self.list[at]
    }

    fn at(&mut self, module: &str) -> usize {
        if let Some(&at) = self.index.get(module) {
            return at;
        }
        self.list.push(Unit::default());
        self.index.insert(module.into(), self.list.len() - 1);
        self.list.len() - 1
    }

    /// The place of `module`, after each is given the name of its file.
    fn named(&mut self, b: &mut Builder, module: &str) -> usize {
        let own = self.at(module);
        for file in b.tables.files() {
            let at = self.index.get(&*file.module).copied();
            if let Some(unit) = at.and_then(|at| self.list.get_mut(at)) {
                unit.name = Some(b.pool.str(&file.name));
            }
        }
        own
    }

    /// Adds the rows the machine finds `item` by.
    fn add_rows(&mut self, b: &mut Builder, item: &Item) -> Result<()> {
        let Some(row) = b.dispatch_row(item)? else {
            return Ok(());
        };
        let answers = b.answers(item, &row);
        let unit = self.of(&b.home(item));
        unit.impls.push(row);
        if let Some((n, row)) = answers {
            unit.answers[n].push(row);
        }
        Ok(())
    }
}

fn function(func: FnId) -> Item {
    Item::Function(Instance {
        func,
        args: Vec::new(),
        via: None,
    })
}
