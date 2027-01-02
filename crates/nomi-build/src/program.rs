//! A whole image: every function a program reaches, in the module that
//! declares it, and the tables a run starts from.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use nomi_image::*;

use crate::body::{self, Embedded};
use crate::input::{
    self, Checker, FileId, FnId, Gap, Home, Instance, Point, Result, Str, TestBoot, Ty,
};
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
    /// The declared functions in it, each at the types it is for.
    pub functions: Vec<(Instance, FuncId)>,
    /// The literals in it that are only their text.
    pub literals: Vec<Literal>,
    /// What each function that [`image_with`] was asked for is.
    pub open: Vec<Result<FuncId>>,
    /// What there would be with none of those.
    pub own: Own,
}

/// How much of a [`Made`] is the program's. The rest comes after it in each
/// list, and only an open function reaches that.
#[derive(Clone, Copy, Debug, Default)]
pub struct Own {
    pub funcs: usize,
    pub gaps: usize,
    pub literals: usize,
}

/// A literal that is only its text, whose type's own function reads it.
#[derive(Clone)]
pub struct Literal {
    pub file: FileId,
    pub of: Rc<body::Literal>,
    /// What the function answers.
    pub ty: Ty,
    item: Item,
}

/// An image of what a load of a program tries before it runs, which holds
/// nothing else.
pub struct Checks {
    pub image: Image,
    /// For each literal, what reads it and what shows the error it may
    /// answer.
    pub literals: Vec<(Option<FuncId>, Option<FuncId>)>,
    /// What tries each site.
    pub sites: HashMap<u32, FuncId>,
    /// Each function that is not in it.
    pub gaps: Vec<Missing>,
}

/// A function that a program is entered by.
#[derive(Clone, Debug, PartialEq)]
pub enum Root {
    Main,
    Export,
    /// The body of the test of that name.
    Test(String),
}

/// A function that is not in an image.
#[derive(Clone, Debug)]
pub struct Missing {
    /// What the image would call it.
    pub name: String,
    /// What the image's code calls it by, when some does.
    pub sym: Option<SymbolId>,
    /// The declaration that asks for it, as a message says it.
    pub what: String,
    /// What calls it from outside of the program, when something does.
    pub root: Option<Root>,
    /// What of it cannot be lowered, `this struct literal`, when that is less
    /// than the whole.
    pub part: Option<String>,
    /// The module of that declaration.
    pub module: Str,
    /// Where it is there, or where that part of it is. A test has no place
    /// here: its name is its own.
    pub pos: Point,
    pub why: Gap,
}

/// What some roots reach, lowered.
#[derive(Default)]
struct Lowered {
    modules: Modules,
    made: HashMap<Item, FuncId>,
    gaps: Vec<(Item, Missing)>,
    literals: Vec<Literal>,
    own: Own,
    /// Why what the program does not call so could not be asked for.
    unasked: Option<Gap>,
}

impl Lowered {
    fn so_far(&self, b: &Builder) -> Own {
        Own {
            funcs: b.pool.image.funcs.len(),
            gaps: self.gaps.len(),
            literals: self.literals.len(),
        }
    }
}

/// Why something is lowered.
#[derive(Clone, Copy, PartialEq)]
enum For {
    /// A run may call it.
    Run,
    /// A load asks what the rule of a generic subtype does, at its bounds. No
    /// value is of such a type and nothing calls the function, so what cannot
    /// be lowered there is passed over: `Iter.sort` of a `List<Comparable>`,
    /// whose elements have no one order.
    Rule,
    /// The effect walk reads it ([`Builder::open`]).
    Walk,
}

/// Lowers `work`, then `last`, then the checks `rules` of generic subtypes, and
/// then `open`, which the program does not call so. What each reaches is
/// before the next. It ends early when the checker says so, with what there
/// is.
fn lowered(
    b: &mut Builder,
    mut work: Vec<Item>,
    last: &[Item],
    rules: &[Item],
    open: &[Item],
) -> Lowered {
    b.walked = open.iter().cloned().collect();
    let mut out = Lowered::default();
    let mut later = [(last, For::Run), (rules, For::Rule), (open, For::Walk)].into_iter();
    let mut now = For::Run;
    // What was passed over, which the effect walk may lower.
    let mut passed = Vec::new();
    let mut seen = HashSet::new();
    work.retain(|x| seen.insert(x.clone()));
    let mut at = 0;
    while !b.checker.is_stopped() {
        let Some(item) = work.get(at).cloned() else {
            // What only these reach is lowered as they are.
            let Some((items, next)) = later.next() else {
                break;
            };
            for item in passed.drain(..) {
                seen.remove(&item);
            }
            now = next;
            b.open = now == For::Walk;
            let mut items = items.to_vec();
            if b.open {
                out.own = out.so_far(b);
            }
            if b.open && !items.is_empty() {
                out.unasked = b.ask_again().err();
                items.extend(b.take_reached());
            }
            work.extend(items.into_iter().filter(|x| seen.insert(x.clone())));
            continue;
        };
        at += 1;
        let func = b.has_body(&item).then(|| b.function(&item));
        let is_passed = now == For::Rule && matches!(func, Some(Err(_)));
        match func {
            _ if is_passed => passed.push(item.clone()),
            Some(Ok(func)) => {
                let module = out.modules.of(&b.home(&item));
                out.made.insert(item.clone(), func);
                let literal = b.literal_of(&item);
                out.literals.extend(literal.map(|(file, of, ty)| Literal {
                    file,
                    of,
                    ty,
                    item: item.clone(),
                }));
                match item {
                    Item::Once(_) | Item::Literal(..) => module.cells.push(b.cell_of(&item, func)),
                    // A load runs these before the program does.
                    Item::Test(_) | Item::Site(_) | Item::Check(..) => {}
                    _ => module.funcs.push(func),
                }
            }
            Some(Err(why)) => out.gaps.push((item.clone(), b.missing(&item, why))),
            None => {}
        }
        if !is_passed {
            if let Err(why) = out.modules.add_rows(b, &item) {
                out.gaps.push((item.clone(), b.missing(&item, why)));
            }
        }
        let reached = b.take_reached().into_iter();
        work.extend(reached.filter(|next| seen.insert(next.clone())));
    }
    b.finish();
    out
}

/// Lowers what tries these literals, of the image of the program `checker`
/// answers for, and these sites.
pub fn checks(checker: &dyn Checker, literals: &[Literal], sites: &[u32]) -> Checks {
    let mut b = Builder::new(checker);
    let mut fixed = Vec::new();
    for x in literals {
        b.file = x.file;
        fixed.push(b.fixed(&x.item, &x.of, x.ty));
    }
    let mut work = b.take_reached();
    work.extend(sites.iter().map(|&n| Item::Site(n)));
    let mut of = lowered(&mut b, work, &[], &[], &[]);
    let own = of.modules.named(&mut b, checker.entry());
    let made = |item: &Item| of.made.get(item).copied();
    let literals = fixed.iter();
    let literals = literals.map(|x| (made(&x.item), x.failure.as_ref().and_then(made)));
    let sites = sites.iter();
    let sites = sites.filter_map(|&n| Some((n, made(&Item::Site(n))?)));
    let (literals, sites) = (literals.collect(), sites.collect());
    Checks {
        image: of.modules.into_image(b.pool.image, own),
        literals,
        sites,
        gaps: of.gaps.into_iter().map(|x| x.1).collect(),
    }
}

/// Lowers the program `checker` answers for.
pub fn image(checker: &dyn Checker) -> Result<Made> {
    whole(checker, &Last::default(), &[])
}

/// What a program has that it was given last.
#[derive(Default)]
pub struct Last {
    pub functions: Vec<Instance>,
    /// The checks of its literals.
    pub sites: Vec<u32>,
}

/// [`image`], with what is of `last`, and what only that reaches, after what a
/// run calls. The functions before are those of the image of the program
/// without it, by the same ids, so a value that a run of that one made is one
/// of this image too. The rules of generic subtypes, which no run calls, come
/// after it.
pub fn image_ending_in(checker: &dyn Checker, last: &Last) -> Result<Made> {
    whole(checker, last, &[])
}

/// [`image`], with the functions of `open` and what they reach. Nothing of a
/// program calls them so: each is a generic function whose type parameters
/// are held as an interface, which says what it does at every type.
pub fn image_with(checker: &dyn Checker, open: &[Instance]) -> Result<Made> {
    whole(checker, &Last::default(), open)
}

fn whole(checker: &dyn Checker, last: &Last, open: &[Instance]) -> Result<Made> {
    let mut b = Builder::new(checker);
    let entry = checker.entry().to_string();
    let mut work = b.roots()?;
    let sites = last.sites.iter().map(|&n| Item::Site(n));
    let functions = last.functions.iter().cloned().map(Item::Function);
    let mut last: Vec<_> = sites.chain(functions).collect();
    let mut rules = Vec::new();
    for n in 0..checker.sites() {
        if checker.site(n).is_ok_and(|x| x.value.is_none()) {
            rules.push(Item::Site(n));
        }
    }
    last.retain(|x| !rules.contains(x));
    work.retain(|x| !last.contains(x) && !rules.contains(x));
    let open: Vec<_> = open.iter().cloned().map(Item::Function).collect();
    let Lowered {
        mut modules,
        made,
        gaps,
        literals,
        own: program,
        unasked,
    } = lowered(&mut b, work, &last, &rules, &open);
    if let Some(why) = unasked {
        return Err(why);
    }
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
        if b.is_main(&decl) {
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
    let Pool { image, files, .. } = b.pool;
    let answer = |x: &Item| match made.get(x) {
        Some(&func) => Ok(func),
        None => {
            let why = gaps.iter().find(|y| y.0 == *x);
            Err(why.map_or_else(|| Gap("it has no body".into()), |x| x.1.why.clone()))
        }
    };
    let open = open.iter().map(answer).collect();
    let functions = made.into_iter().filter_map(|(item, func)| match item {
        Item::Function(of) => Some((of, func)),
        _ => None,
    });
    let mut functions: Vec<_> = functions.collect();
    functions.sort_by_key(|x| x.1);
    Ok(Made {
        image: modules.into_image(image, own),
        files,
        gaps: gaps.into_iter().map(|x| x.1).collect(),
        functions,
        literals,
        open,
        own: program,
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

    /// `image` with these, of which `own` is the one a run starts in.
    fn into_image(self, mut image: Image, own: usize) -> Image {
        image.modules = self.list.into_iter().map(Unit::module).collect();
        image.entry = Some(ModuleId(own as u32));
        image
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
