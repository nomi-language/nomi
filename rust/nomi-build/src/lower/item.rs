//! What a program is made of: its functions, and those the builder adds for
//! a default, a `once`, a literal and a failure's text.

use std::collections::HashSet;
use std::rc::Rc;

use nomi_image::*;

use super::call::{By, Out};
use super::exits::{self, Node};
use super::{Builder, Instance, Place, Scope, Val};
use crate::body::{self, Arg, Callee, Check, Expr, ExprKind, Part};
use crate::input::{
    gap, Code, FileId, FnDecl, FnId, Gap, Home, Impl, Made, OnceId, Point, Reached, Result, Str,
    Ty, Type, TypeId,
};
use crate::made;
use crate::names::{self, keys};
use crate::program::{Missing, Root};
use crate::text::val_type;
use crate::valtype::{short, spelled};

/// The interfaces the machine calls a function of by itself, for a value
/// inside the one it shows, compares or hashes.
pub(super) const ANSWERED: [(&str, &str); 4] = [
    ("Display", "to_string"),
    ("Debug", "inspect"),
    ("Equatable", "equal?"),
    ("Hashable", "hash"),
];

/// One function to lower.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Item {
    Function(Instance),
    /// It answers the default of a parameter, given those before it.
    Default(Instance, usize),
    /// The default of a field of a type, whose parameters stand for these.
    FieldDefault(TypeId, Vec<(Str, Ty)>, Option<Str>, Str),
    Once(OnceId),
    /// A literal with nothing in its holes, by its name in its file.
    /// One in a test of a file that is no part of the program is
    /// marked: it has no linkage name.
    Literal(FileId, Str, bool),
    /// What checks a literal's text, by its name in its file.
    Check(FileId, Str),
    /// The text of an error, by the name of what fails with it.
    Failure(Str, Ty),
    /// What the interface's function is for the type its `self` stands for,
    /// where the program holds a value of that type as the interface and
    /// has no function of its own a row could name: the language, std or the
    /// interface itself answers.
    Held(Instance),
    /// The text of the error the program's `main` or `boot` answers.
    Ended(FnId),
    Test(u32),
    /// What a group of tests gives its `boot`.
    Startup(u32),
    /// What a load checks a subtype with.
    Site(u32),
}

/// A literal whose text is all there is of it.
pub(crate) struct Fixed {
    pub item: Item,
    /// What shows the error it is refused with, when that is no text.
    pub failure: Option<Item>,
}

/// What an item is lowered from that its name does not say.
#[derive(Clone)]
pub(super) enum Site {
    Literal(Rc<body::Literal>, Point, Ty),
    Failure(FileId, Point),
    Held(FileId),
}

impl Instance {
    /// The type the interface's function is for: what `self` stands for.
    pub(super) fn holder(&self) -> Ty {
        self.args[0].1
    }
}

/// `target`, an interface's function, for a `ty` that is held as the interface.
fn held_by(target: &Instance, ty: Ty) -> Instance {
    let mut of = target.clone();
    let holder = of.args.iter_mut().filter(|(n, _)| &**n == "self");
    holder.for_each(|x| x.1 = ty);
    of
}

impl Builder<'_> {
    /// The name and the linkage name of `item`, and its impl's row.
    fn named(&mut self, item: &Item) -> (String, String, Option<[String; 3]>) {
        match item {
            Item::Function(of) => {
                let decl = self.tables.func(of.func);
                let n = names::names(self.tables, &decl, &of.args, of.via);
                let declared = self.walked.contains(item);
                let declared = declared.then(|| names::declared(self.tables, &decl));
                (declared.flatten().unwrap_or(n.name), n.link, n.imp)
            }
            Item::Default(of, slot) => {
                let decl = self.tables.func(of.func);
                let n = names::names(self.tables, &decl, &of.args, of.via);
                let slot = slot + 1;
                (
                    match names::shared(&self.tables.file(decl.file).module) {
                        true => names::default(self.tables, &decl, &of.args, slot),
                        false => format!("{} default {slot}", n.name),
                    },
                    format!("{} default {slot}", n.link),
                    None,
                )
            }
            Item::FieldDefault(id, args, variant, field) => {
                let args = args.iter().map(|&(_, ty)| ty).collect();
                let ty = self.tables.ty(Type::Named(*id, args));
                let variant = variant.as_deref().unwrap_or("");
                let dot = if variant.is_empty() { "" } else { "." };
                let path = &self.tables.decl(*id).path;
                (
                    format!("{path}.{variant}{dot}{field} default"),
                    format!(
                        "type {}.{variant}.{field} default",
                        keys(self.tables, &[ty])
                    ),
                    None,
                )
            }
            Item::Once(id) => {
                let once = self.tables.once(*id);
                let module = &self.tables.file(once.file).module;
                (
                    once.name.to_string(),
                    format!("{module}.{}", once.path),
                    None,
                )
            }
            Item::Literal(_, name, true) => (format!("literal {name}"), String::new(), None),
            Item::Literal(file, name, false) => {
                let module = &self.tables.file(*file).module;
                let name = format!("literal {name}");
                let link = format!("{module}.{name}");
                (name, link, None)
            }
            Item::Test(n) => (format!("test/{}", n + 1), String::new(), None),
            Item::Site(n) => (format!("site/{}", n + 1), String::new(), None),
            Item::Held(of) => {
                let ty = self.val(of.holder());
                let holder = val_type(&self.pool.image, Some(ty));
                let name = &self.tables.func(of.func).name;
                (format!("{holder}.{name}"), String::new(), None)
            }
            Item::Startup(_) => ("boot startup".into(), String::new(), None),
            Item::Check(_, name) => (format!("check {name}"), String::new(), None),
            Item::Failure(of, _) => (of.to_string(), String::new(), None),
            Item::Ended(func) => {
                let name = match self.tables.func(*func).boot {
                    true => "boot failure",
                    false => "main failure",
                };
                (name.to_string(), String::new(), None)
            }
        }
    }

    /// The symbol of `item`, which is noted as reached.
    pub(crate) fn symbol(&mut self, item: Item) -> SymbolId {
        if let Some(&sym) = self.known.get(&item) {
            return sym;
        }
        let (name, link, imp) = self.named(&item);
        let imp = imp.as_ref().map(|i| i.each_ref().map(|s| &**s));
        let sym = match link.is_empty() {
            true => self.pool.local(&name),
            false => self.pool.linked(&name, &link, imp),
        };
        self.known.insert(item.clone(), sym);
        // Two instances whose names are one have one function.
        if !link.is_empty() && !self.linked.insert(sym) {
            return sym;
        }
        let here = self.tables.file(self.file).module.clone();
        let asker = match names::shared(&here) || here.is_empty() {
            true => self.asker.clone(),
            false => here,
        };
        self.askers.insert(item.clone(), asker);
        self.reached.push(item);
        sym
    }

    /// What was reached since this was last asked: what the functions lowered
    /// since name, and what the machine calls by itself for the values they
    /// have.
    pub fn take_reached(&mut self) -> Vec<Item> {
        loop {
            if let Some(ty) = self.instances.pop() {
                self.answered(ty);
            } else if let Some((ty, interface)) = self.holds.pop() {
                self.hold(ty, interface);
            } else if self.reached.is_empty() && self.met != (self.shown.len(), self.held.len()) {
                self.met = (self.shown.len(), self.held.len());
                for (_, _, ty) in self.shown.clone() {
                    self.impls_inside(ty);
                }
            } else {
                return std::mem::take(&mut self.reached);
            }
        }
    }

    /// Fills in the impls of what shows a value that holds others as
    /// interfaces, once every type held so is known.
    pub fn finish(&mut self) {
        for (func, dst, ty) in std::mem::take(&mut self.shown) {
            let impls = self.impls_inside(ty);
            let func = &mut self.pool.image.funcs[func.0 as usize];
            let mut blocks = func.blocks.to_vec();
            for block in &mut blocks {
                let mut instrs = block.instrs.to_vec();
                for instr in &mut instrs {
                    if let Instr::Render(r) = instr {
                        if r.dst == dst && !impls.is_empty() {
                            r.impls = List::from(impls.clone());
                        }
                    }
                }
                block.instrs = List::from(instrs);
            }
            func.blocks = List::from(blocks);
        }
    }

    /// Reaches what a declared type has of the interfaces the machine calls
    /// by itself, for a value inside another.
    fn answered(&mut self, ty: Ty) {
        if self.hidden(ty) {
            return;
        }
        for (interface, method) in ANSWERED {
            let found = self.checker.shown(interface, &[], method, ty);
            if let Ok(Some(of)) = found {
                let host = self.tables.func(of.func).host;
                if !host && !names::unsolved(self.tables, &of.args) {
                    self.callee(of);
                }
            }
        }
    }

    /// Whether `ty` is one of std's that a type of the program has the name
    /// of. The machine finds what answers for a type by that short name, so
    /// it is left to the program's.
    fn hidden(&self, ty: Ty) -> bool {
        let Type::Named(id, _) = *self.tables.kind(ty) else {
            return false;
        };
        let own = self.tables.decl(id);
        let of_std = |module: &str| module.starts_with("std/");
        of_std(&own.module)
            && self.tables.decls().iter().any(|d| {
                d.path == own.path && !of_std(&d.module) && short(&d.module) == short(&own.module)
            })
    }

    /// Notes that the function being lowered has a value of `ty` where one
    /// of `interface` is.
    pub(super) fn held_as(&mut self, ty: Ty, interface: Ty) {
        if ty != interface && !self.held_in.contains_key(&(ty, interface)) {
            self.held.push((ty, interface));
            self.holds.push((ty, interface));
            let file = self.file;
            self.held_in.insert((ty, interface), file);
        }
    }

    /// Reaches what the calls so far ask for once more, for an effect walk
    /// ([`Builder::open`]).
    pub(crate) fn ask_again(&mut self) -> Result<()> {
        let asked = self.asked.clone();
        asked.iter().try_for_each(|x| self.answer_for_each(x))
    }

    /// Notes that a call asks for the interface's function at these types, or
    /// for the default of a parameter, by the type of a value it is given.
    pub(super) fn ask(
        &mut self,
        interface: TypeId,
        target: &Instance,
        slot: Option<usize>,
    ) -> Result<()> {
        let asked = (interface, target.clone(), slot);
        if self.asked.contains(&asked) {
            return Ok(());
        }
        for (ty, held) in self.held.clone() {
            self.answer_for(&asked, ty, held);
        }
        if self.open {
            self.answer_for_each(&asked)?;
        }
        self.asked.push(asked);
        Ok(())
    }

    /// Reaches what `asked` is for each type that the program has an impl for:
    /// what calls it from outside may have a value of any.
    fn answer_for_each(&mut self, asked: &(TypeId, Instance, Option<usize>)) -> Result<()> {
        let (_, target, slot) = asked;
        for (ty, found) in self.checker.implementors(target.func, &target.args)? {
            match *slot {
                Some(slot) => self.default_for(target, slot, ty, Some(found)),
                None => {
                    self.callee(found);
                }
            }
        }
        Ok(())
    }

    /// Reaches the default of the parameter `slot` of `target`, an
    /// interface's function, for a `ty`, which has `found` for it: that one's
    /// own, or the interface's when it has none.
    fn default_for(&mut self, target: &Instance, slot: usize, ty: Ty, found: Option<Instance>) {
        let own = found.filter(|x| {
            let params = &self.tables.func(x.func).params;
            params.get(slot).is_some_and(|p| p.default)
        });
        let of = own.unwrap_or_else(|| held_by(target, ty));
        self.symbol(Item::Default(of, slot));
    }

    /// Reaches what `asked` is for a `ty` held as `interface`.
    fn answer_for(&mut self, asked: &(TypeId, Instance, Option<usize>), ty: Ty, interface: Ty) {
        let (id, target, slot) = asked;
        let of = matches!(&*self.tables.kind(interface), Type::Dyn(held, _) if held == id);
        if !of || self.dynamic(ty) {
            return;
        }
        let reached = self.checker.reached(target.func, &target.args, ty);
        if let Some(slot) = *slot {
            let found = match reached {
                Ok(Reached::Fn(found)) => Some(found),
                _ => None,
            };
            return self.default_for(target, slot, ty, found);
        }
        let generic = !self.tables.func(target.func).type_params.is_empty();
        match reached {
            Ok(Reached::Fn(found))
                if generic || !self.std_file(self.tables.func(found.func).file) =>
            {
                self.callee(found);
            }
            Ok(_) if !generic => {
                self.held_function_of(held_by(target, ty), ty, interface);
            }
            _ => {}
        }
    }

    /// Reaches the function that stands in for what a type with none of its
    /// own is held for, in the file that first held it.
    fn held_function_of(&mut self, of: Instance, ty: Ty, interface: Ty) {
        let file = self.held_in.get(&(ty, interface)).copied();
        self.held_symbol(of, file.unwrap_or(self.file));
    }

    /// Reaches the functions of `interface` that calls ask for, for a `ty`: a
    /// call on the value finds one by its type.
    fn hold(&mut self, ty: Ty, interface: Ty) {
        if self.dynamic(ty) {
            // Whatever is held as the first is held as the second.
            let through = self.held.iter().filter(|(_, to)| *to == ty);
            let through: Vec<Ty> = through.map(|x| x.0).collect();
            through.into_iter().for_each(|t| self.held_as(t, interface));
            return;
        }
        let further: Vec<Ty> = self
            .held
            .iter()
            .filter(|x| x.0 == interface)
            .map(|x| x.1)
            .collect();
        further.into_iter().for_each(|to| self.held_as(ty, to));
        let (id, args) = match &*self.tables.kind(interface) {
            Type::Dyn(id, args) => (*id, args.clone()),
            Type::Both(all) => {
                all.iter().for_each(|&one| self.held_as(ty, one));
                return;
            }
            _ => return,
        };
        for asked in self.asked.clone() {
            self.answer_for(&asked, ty, interface);
        }
        // The machine shows a value by itself, but for one held by the name
        // of its type and one that is not shown by its shape alone.
        if &*self.tables.decl(id).module == "std/display"
            && (matches!(self.boxed(ty, interface), Ok(Some(_))) || self.is_shown_by_a_function(ty))
        {
            let mut of = vec![("self".into(), ty)];
            of.extend(self.tables.args_of(id, &args));
            for func in self.checker.methods(id).unwrap_or_default() {
                let (args, via) = (of.clone(), None);
                self.held_function_of(Instance { func, args, via }, ty, interface);
            }
        }
    }

    /// Whether `Display` of a `ty` is a function that std writes, or is by its
    /// parts and one of them does not name the impl that shows it.
    fn is_shown_by_a_function(&self, ty: Ty) -> bool {
        let shown = self.checker.shown("Display", &[], "to_string", ty);
        let written = shown.ok().flatten().map(|of| self.tables.func(of.func));
        match written.filter(|func| !func.pos.made) {
            Some(func) => self.std_file(func.file),
            None => self.holds_embedding(ty, &mut Vec::new()),
        }
    }

    /// The symbol of the function a row has for a type held as an
    /// interface in `file`.
    pub(super) fn held_symbol(&mut self, of: Instance, file: FileId) -> SymbolId {
        let item = Item::Held(of);
        self.sites.entry(item.clone()).or_insert(Site::Held(file));
        self.symbol(item)
    }

    /// Whether a value of `ty` says itself which type it has.
    pub(super) fn dynamic(&self, ty: Ty) -> bool {
        matches!(&*self.tables.kind(ty), Type::Dyn(..) | Type::Both(_))
    }

    /// Whether `ty` is an interface or is written with one.
    pub(super) fn mentions_dynamic(&self, ty: Ty) -> bool {
        let parts = self.tables.kind(ty).parts();
        self.dynamic(ty) || parts.into_iter().any(|x| self.mentions_dynamic(x))
    }

    /// The types whose values one of `interface` may hold: those the program
    /// makes one of. Where that stands for a type parameter, a caller chooses
    /// the type, so it is each that implements the interface and has a
    /// `Debug` of its own, or each with a `Debug` where no impl says which.
    pub(super) fn holders(&self, interface: Ty) -> Vec<Ty> {
        if !self.open {
            let of = self.held.iter().filter(|x| x.1 == interface);
            return of.map(|x| x.0).collect();
        }
        let mut found = Vec::new();
        for item in self.known.keys() {
            let Item::Function(of) = item else { continue };
            let Home::Impl(id) = self.tables.func(of.func).home else {
                continue;
            };
            let imp = self.tables.implementation(id);
            if imp.interface.as_deref() == Some("Debug") {
                let ty = self.tables.substitute(imp.receiver, &of.args);
                found.push((of.func, ty));
            }
        }
        found.sort_unstable();
        let all: Vec<Ty> = found.into_iter().map(|x| x.1).collect();
        let of = all
            .iter()
            .copied()
            .filter(|&ty| self.has_impl(ty, interface));
        let of: Vec<Ty> = of.collect();
        if of.is_empty() {
            all
        } else {
            of
        }
    }

    /// Whether some impl of `interface`, or of each it is made of, is for the
    /// declaration of `ty`.
    fn has_impl(&self, ty: Ty, interface: Ty) -> bool {
        let named = |ty: Ty| match *self.tables.kind(ty) {
            Type::Named(id, _) => Some(id),
            _ => None,
        };
        match &*self.tables.kind(interface) {
            Type::Both(all) => all.iter().all(|&x| self.has_impl(ty, x)),
            Type::Dyn(id, _) => {
                let name = &self.tables.decl(*id).name;
                let is = |x: &Rc<Impl>| x.interface.as_ref() == Some(name);
                let mut all = self.tables.impls().into_iter().filter(is);
                all.any(|x| {
                    x.receiver == ty || named(ty).is_some() && named(x.receiver) == named(ty)
                })
            }
            _ => false,
        }
    }

    /// Whether a value of `ty` is one of `Display`, whatever it holds.
    fn holds_display(&self, ty: Ty) -> bool {
        match &*self.tables.kind(ty) {
            Type::Both(all) => all.iter().any(|&x| self.holds_display(x)),
            Type::Dyn(id, _) => &*self.tables.decl(*id).module == "std/display",
            _ => false,
        }
    }

    /// What the program holds whether or not anything calls it: each function
    /// with no type parameters around it, its defaults, each `once` and each
    /// test.
    pub fn roots(&mut self) -> Result<Vec<Item>> {
        let own = self.checker.declared()?;
        let tests = self.checker.tests()?.len() as u32;
        let startups = self.checker.startups();
        let decls = own.functions.iter().map(|of| self.tables.func(of.func));
        let exports = decls.into_iter().any(|decl| decl.export);
        let mut out: Vec<Item> = own.onces.into_iter().map(Item::Once).collect();
        out.extend((0..tests).map(Item::Test));
        out.extend((0..startups).map(Item::Startup));
        out.extend((0..self.checker.sites()).map(Item::Site));
        for of in own.functions {
            let decl = self.tables.func(of.func);
            let entry = &*self.tables.file(decl.file).module == self.checker.entry();
            let boots = decl.boot && (entry || startups > 0);
            let ends = self.ends_with(of.func).is_some();
            if (boots || self.is_main(&decl)) && ends && decl.home == Home::Module {
                out.push(Item::Ended(of.func));
            }
            // A host that calls the program answers its `host fn`s in JSON.
            let answers = matches!(&decl.made, Some(Made::Host { no_json }) if no_json.is_empty());
            if decl.export || exports && answers {
                let all = self.crossings(of.func)?;
                out.extend(all.into_iter().flatten());
            }
            let defaults = decl.params.iter().enumerate().filter(|(_, p)| p.default);
            out.extend(defaults.map(|(slot, _)| Item::Default(of.clone(), slot)));
            out.push(Item::Function(of));
        }
        Ok(out)
    }

    /// Whether `decl` is the function that a run calls.
    pub fn is_main(&self, decl: &FnDecl) -> bool {
        let is_entry = &*self.tables.file(decl.file).module == self.checker.entry();
        let is_named = &*decl.name == "main" && decl.params.is_empty();
        is_entry && is_named && decl.home == Home::Module
    }

    /// What turns each argument of the exported `func` from JSON, and then what
    /// turns its answer to JSON, when it has one. For a `host fn` it is the
    /// other way about.
    pub(crate) fn crossings(&self, func: FnId) -> Result<Vec<Option<Item>>> {
        let of = |name: &str, ty: Ty| {
            let func = self.checker.std_function("std/json", name)?;
            Ok(Some(Item::Function(Instance {
                func,
                args: self.standing(func, &[("T".into(), ty)]),
                via: None,
            })))
        };
        let decl = self.tables.func(func);
        let (argument, result) = match decl.made {
            Some(Made::Host { .. }) => ("export_result", "export_argument"),
            _ => ("export_argument", "export_result"),
        };
        let given = decl.params.iter().map(|p| of(argument, p.ty));
        let mut out = given.collect::<Result<Vec<_>>>()?;
        out.push(match self.plain(decl.result) == self.unit() {
            true => None,
            false => of(result, decl.result)?,
        });
        Ok(out)
    }

    /// The key a host answers the program's `host fn` `decl` under.
    pub(crate) fn project_key(&self, decl: &FnDecl) -> String {
        let module = &self.tables.file(decl.file).module;
        match **module == *self.checker.entry() {
            true => decl.name.to_string(),
            false => format!("{module}.{}", decl.name),
        }
    }

    /// Whether there is code to lower for `item`: the host has a `host fn`'s.
    pub fn has_body(&self, item: &Item) -> bool {
        match item {
            Item::Function(of) => !self.tables.func(of.func).host,
            _ => true,
        }
    }

    /// The module `item` belongs to.
    pub(crate) fn home(&self, item: &Item) -> Str {
        let file = match item {
            Item::Function(of) | Item::Default(of, _) => match of.via {
                Some(id) => self.tables.implementation(id).file,
                None => self.tables.func(of.func).file,
            },
            Item::FieldDefault(id, ..) => return self.tables.decl(*id).module.clone(),
            Item::Once(id) => self.tables.once(*id).file,
            Item::Literal(file, ..) | Item::Check(file, _) => *file,
            Item::Ended(func) => self.tables.func(*func).file,
            Item::Failure(..) | Item::Held(_) => match self.sites.get(item) {
                Some(&(Site::Failure(file, _) | Site::Held(file))) => file,
                _ => return self.checker.entry().into(),
            },
            Item::Test(_) | Item::Startup(_) | Item::Site(_) => {
                return self.checker.entry().into();
            }
        };
        self.tables.file(file).module.clone()
    }

    /// The cell that holds what `func`, `item`'s, answers.
    pub(crate) fn cell_of(&mut self, item: &Item, func: FuncId) -> Cell {
        let ty = match (item, self.sites.get(item)) {
            (Item::Once(id), _) => self.tables.once(*id).ty,
            (_, Some(&Site::Literal(_, _, ty))) => ty,
            _ => self.unit(),
        };
        let ty = self.tables.plain(ty);
        Cell {
            sym: self.symbol(item.clone()),
            ty: self.slot_type(ty),
            initializer: Some(func),
        }
    }

    /// Whether `func` can end the program with an error, and then whether
    /// that is a status to exit with.
    pub(crate) fn ends_with(&self, func: FnId) -> Option<bool> {
        let result = self.tables.plain(self.tables.func(func).result);
        let error = self.error_type(result)?;
        Some(match &*self.tables.kind(error) {
            Type::Named(id, _) => {
                let decl = self.tables.decl(*id);
                &*decl.module == "std/process" && &*decl.name == "Exit"
            }
            _ => false,
        })
    }

    /// The symbol of a function's instance.
    pub(crate) fn callee(&mut self, instance: Instance) -> SymbolId {
        self.symbol(Item::Function(instance))
    }

    /// The name the text form of an image gives `item`'s function.
    pub fn name(&mut self, item: &Item) -> String {
        let (name, link, _) = self.named(item);
        match (item, link.is_empty()) {
            // A cell has the symbol, and its function has none.
            (Item::Test(_) | Item::Site(_), _) => name,
            (Item::Once(id), _) => crate::text::quote(&self.tables.once(*id).path),
            (Item::Literal(..), _) | (_, true) => crate::text::quote(&name),
            _ => format!("@{}", crate::text::quote(&link)),
        }
    }

    /// What a message calls the function `of`: `Up.up for Box<Int>`, when it is
    /// an impl's.
    fn said(&self, of: &Instance) -> String {
        let decl = self.tables.func(of.func);
        if let Home::Impl(id) = decl.home {
            let imp = self.tables.implementation(id);
            if let Some(interface) = &imp.interface {
                let ty = self.plain(self.tables.substitute(imp.receiver, &of.args));
                let ty = spelled(self.tables, ty, true);
                return format!("{interface}.{} for {ty}", decl.name);
            }
        }
        decl.path.to_string()
    }

    /// What says that `item` is not in the image.
    pub(crate) fn missing(&mut self, item: &Item, why: Gap) -> Missing {
        let mut root = None;
        let (what, mut pos) = match item {
            Item::Function(of) | Item::Default(of, _) | Item::Held(of) => {
                let decl = self.tables.func(of.func);
                root = match item {
                    Item::Function(_) if self.is_main(&decl) => Some(Root::Main),
                    Item::Function(_) if decl.export => Some(Root::Export),
                    _ => None,
                };
                (format!("`fn {}`", self.said(of)), decl.pos)
            }
            Item::Ended(func) => {
                let decl = self.tables.func(*func);
                (format!("`fn {}`", decl.path), decl.pos)
            }
            Item::Once(id) => {
                let once = self.tables.once(*id);
                (format!("`once {}`", once.name), once.pos)
            }
            Item::Test(n) => {
                let tests = self.checker.tests().unwrap_or_default();
                let test = tests.get(*n as usize).map(|x| x.name.to_string());
                let name = crate::text::quote(test.as_deref().unwrap_or_default());
                root = test.map(Root::Test);
                (format!("test {name}"), Point::default())
            }
            _ => (format!("`{}`", self.named(item).0), Point::default()),
        };
        let part = self.refused.take().map(|(at, part)| {
            pos = at;
            part
        });
        Missing {
            name: self.name(item),
            sym: self.known.get(item).copied(),
            what,
            root,
            part,
            module: self.home(item),
            pos,
            why,
        }
    }

    /// Lowers one function.
    pub fn function(&mut self, item: &Item) -> Result<FuncId> {
        self.frames.clear();
        self.rebuilding.clear();
        self.vals.clear();
        self.args.clear();
        self.body = None;
        self.refused = None;
        self.generics.clear();
        self.instancing.clear();
        self.testing = matches!(item, Item::Test(_));
        let sym = self.symbol(item.clone());
        let asker = self.askers.get(item).cloned();
        self.asker = asker.unwrap_or_else(|| self.checker.entry().into());
        let mut func = match item {
            Item::Function(of) => {
                for &(_, ty) in &of.args {
                    self.bounded(ty)?;
                }
                let body = self.enter_code(&Code::Function(of.func), &of.args)?;
                let decl = self.tables.func(of.func);
                let returns = self.plain(decl.result);
                let imp = of.via.map(|id| self.tables.implementation(id));
                let imp = imp.filter(|_| !self.std_file(decl.file));
                match imp {
                    None if matches!(decl.made, Some(Made::Host { .. })) => {
                        let key = format!("project:{}", self.project_key(&decl));
                        self.only_calls(decl.pos, &decl, &body, returns, |b| {
                            b.host_out(&key, false)
                        })?
                    }
                    None => self.declared(&decl, &body, returns)?,
                    Some(imp) if imp.file == decl.file => {
                        let mut own = (*decl).clone();
                        own.pos.col = 0;
                        self.declared(&own, &body, returns)?
                    }
                    Some(imp) => self.passed_on(&decl, &body, &imp, of, returns)?,
                }
            }
            Item::Default(of, slot) => {
                let body = self.enter_code(&Code::Default(of.func, *slot), &of.args)?;
                let mut decl = (*self.tables.func(of.func)).clone();
                let ty = decl.params.get(*slot).map(|p| self.plain(p.ty));
                let Some(ty) = ty else {
                    return gap("a default of no parameter");
                };
                let chooses = self.chosen_after(of.func, *slot)?;
                let given = |at: &usize| at < slot || Some(*at) == chooses;
                let mut at = 0..decl.params.len();
                decl.params.retain(|_| at.next().is_some_and(|x| given(&x)));
                let mut body = (*body).clone();
                let mut at = 0..body.params.len();
                body.params.retain(|_| at.next().is_some_and(|x| given(&x)));
                self.answer(&decl, &body, ty)?
            }
            Item::FieldDefault(id, args, variant, field) => {
                let code = Code::FieldDefault(*id, variant.clone(), field.clone());
                let body = self.enter_code(&code, args)?;
                let args = args.iter().map(|&(_, ty)| ty).collect();
                let ty = self.tables.ty(Type::Named(*id, args));
                let ty = match variant {
                    None => self.field_type(ty, field),
                    Some(name) => self.variant_field_type(ty, name, field),
                };
                let Some(ty) = ty else {
                    return gap("a default of no field");
                };
                let decl = self.made_decl(body.file, body.block.pos, ty);
                self.answer(&decl, &body, ty)?
            }
            Item::Once(id) => {
                let body = self.enter_code(&Code::Once(*id), &[])?;
                let once = self.tables.once(*id);
                let ty = self.plain(once.ty);
                let decl = self.made_decl(once.file, once.pos, ty);
                self.declared(&decl, &body, ty)?
            }
            Item::Literal(file, ..) => {
                let Some(Site::Literal(literal, at, ty)) = self.sites.get(item).cloned() else {
                    return gap("a literal of no text");
                };
                self.file = *file;
                self.open(at, "fn", ty);
                let result = self.slot(at, ty);
                let v = self.make_literal(at, &literal)?;
                self.copy_to(at, result, v.t);
                self.give_back(at, Some(result), Ctl::None);
                self.close()
            }
            Item::Test(n) => {
                let body = self.enter_code(&Code::Test(*n), &[])?;
                self.test(&body)?
            }
            Item::Startup(n) => {
                let body = self.enter_code(&Code::Startup(*n), &[])?;
                let Node::Expr(value) = exits::split(&body.block).1 else {
                    return gap("a startup of no value");
                };
                let ty = self.plain(value.ty);
                let decl = self.made_decl(body.file, body.block.pos, ty);
                self.answer(&decl, &body, ty)?
            }
            Item::Site(n) => {
                let site = self.checker.site(*n)?;
                let mut func = self.site(&site)?;
                func.name = self.pool.str(&site.name);
                return Ok(self.built(func));
            }
            Item::Check(file, _) => {
                let Some(Site::Literal(literal, at, ty)) = self.sites.get(item).cloned() else {
                    return gap("a check of no literal");
                };
                self.file = *file;
                self.check_literal(at, &literal, ty)?
            }
            Item::Ended(func) => {
                self.enter_code(&Code::Function(*func), &[])?;
                let decl = self.tables.func(*func);
                let result = self.plain(decl.result);
                let Some(error) = self.error_type(result) else {
                    return gap("a program that ends with no error");
                };
                self.failure(error, decl.pos, decl.answers)?
            }
            Item::Held(of) => {
                if let Some(&Site::Held(file)) = self.sites.get(item) {
                    self.file = file;
                }
                self.held_function(of)?
            }
            Item::Failure(_, ty) => {
                let Some(&Site::Failure(file, at)) = self.sites.get(item) else {
                    return gap("a failure of no `must`");
                };
                self.file = file;
                self.failure(*ty, at, at)?
            }
        };
        func.name = match item {
            Item::Once(id) => self.pool.str(&self.tables.once(*id).path),
            _ => self.pool.image[sym].name,
        };
        func.sym = match item {
            Item::Once(_) | Item::Literal(..) | Item::Check(..) | Item::Test(_) => None,
            Item::Site(_) => None,
            _ => Some(sym),
        };
        Ok(self.built(func))
    }

    /// The body of `code`: the checker's, or the one that is made here.
    pub(super) fn code(&self, code: &Code) -> Result<Rc<body::Body>> {
        match code {
            Code::Function(id) => {
                let decl = self.tables.func(*id);
                if let Some(of) = &decl.made {
                    return made::function(self.checker, &decl, of).map(Rc::new);
                }
            }
            Code::Once(id) => {
                let once = self.tables.once(*id);
                if let Some(of) = &once.made {
                    return made::once(self.checker, &once, of).map(Rc::new);
                }
            }
            _ => {}
        }
        self.checker.body(code)
    }

    /// Reads `code` and goes on in it.
    fn enter_code(&mut self, code: &Code, args: &[(Str, Ty)]) -> Result<Rc<body::Body>> {
        let body = self.code(code)?;
        self.args = args.to_vec();
        self.file = body.file;
        self.last = match code {
            // No last call is looked for in an interface's default, in a test
            // of a comment, or in the value of a parameter or a field.
            Code::Function(id) => match self.tables.func(*id).home {
                Home::Interface(_) => HashSet::new(),
                _ => exits::last_calls(&body, true),
            },
            Code::Test(_) if body.in_comment => HashSet::new(),
            Code::Once(_) | Code::Test(_) | Code::Startup(_) => exits::last_calls(&body, false),
            _ => HashSet::new(),
        };
        self.body = Some(Rc::clone(&body));
        Ok(body)
    }

    fn made_decl(&self, file: FileId, pos: Point, result: Ty) -> FnDecl {
        FnDecl {
            name: "".into(),
            path: "".into(),
            file,
            pos,
            params: Vec::new(),
            result,
            type_params: Vec::new(),
            reads: Vec::new(),
            home: Home::Module,
            host: false,
            boot: false,
            export: false,
            answers: pos,
            made: None,
        }
    }

    /// A function that answers one value and has no statement.
    fn answer(&mut self, decl: &FnDecl, body: &body::Body, ty: Ty) -> Result<Func> {
        let at = decl.pos;
        self.open(decl.pos, "fn", ty);
        let patterns = self.params(decl, body)?;
        // Its value reads what it is given, as one in a call's place does.
        let given: Vec<_> = self.frame_ref().params.iter().map(|p| p.temp).collect();
        for ((own, param), t) in body.params.iter().zip(&decl.params).zip(given) {
            let ty = self.plain(param.ty);
            self.frame().places.insert(own.local, Place::Temp(t, ty));
        }
        let result = self.slot(at, ty);
        self.frame().scopes.push(Scope {
            root: true,
            ..Scope::default()
        });
        for (pattern, v) in patterns {
            self.pattern(pattern, v, None)?;
        }
        self.row(body)?;
        let v = self.node(exits::split(&body.block).1, ty)?;
        self.copy_to(at, result, v.t);
        self.give_back(at, Some(result), Ctl::None);
        Ok(self.close())
    }

    /// What the interface's function `of` is for the type its `self` stands
    /// for: a call of what answers it.
    fn held_function(&mut self, of: &Instance) -> Result<Func> {
        let (decl, ty) = (self.tables.func(of.func), of.holder());
        self.args = of.args.clone();
        self.body = None;
        let at = Point {
            line: 1,
            col: 1,
            made: false,
        };
        let returns = self.plain(decl.result);
        self.open(at, "fn", returns);
        let mut given = Vec::new();
        for (i, p) in decl.params.iter().enumerate() {
            let ty = self.plain(p.ty);
            let name = format!("%{i}");
            let end = Point {
                col: at.col + name.len() as i32,
                ..at
            };
            let t = self.param(&name, ty).1;
            let span = self.span(at, end);
            self.show(&name, t, ty, at, span);
            given.push(Val { t, ty });
        }
        let result = self.slot(at, returns);
        let v = match self.checker.reached(of.func, &of.args, ty)? {
            Reached::Fn(found) => self.call_instance(at, found, &given),
            Reached::Dispatched => return gap("an interface's function of an interface's value"),
            Reached::Structural => self.by_language(at, &decl.name, ty, &given, returns, false)?,
        };
        self.copy_to(at, result, v.t);
        self.give_back(at, Some(result), Ctl::None);
        Ok(self.close())
    }

    fn site(&mut self, site: &body::Site) -> Result<Func> {
        self.args.clear();
        self.file = site.body.file;
        self.body = Some(Rc::clone(&site.body));
        let (reads, rules) = match site.check {
            Check::Reads(ty) => (self.plain(ty), None),
            Check::Rules(ty) => {
                let rules = self.option_from(ty)?;
                let Some(value) = self.tables.func(rules.func).params.first().cloned() else {
                    return gap("a type's rules, tried on no value");
                };
                (self.instance_type(value.ty, &rules), Some(rules))
            }
        };
        self.open(site.pos, "fn", reads);
        let mut v = match &site.value {
            Some(value) => self.lower(value)?,
            None => Val {
                t: self.param("value", reads).1,
                ty: reads,
            },
        };
        while let Some((_, inner)) = self.inner_type(v.ty).filter(|_| v.ty != reads) {
            v = self.inner(site.pos, v, inner);
        }
        if let Some(rules) = rules {
            v = self.call_instance(Point::MADE, rules, &[v]);
        }
        self.give_back(site.pos, Some(v.t), Ctl::None);
        Ok(self.close())
    }

    /// The value of `code` here, in the function being built: `given` are the
    /// parameters it can read.
    pub(super) fn value_of(
        &mut self,
        code: &Code,
        args: &[(Str, Ty)],
        given: &[Option<Val>],
        ty: Ty,
    ) -> Result<Val> {
        let outer = (self.args.clone(), self.file, self.body.clone());
        let last = std::mem::take(&mut self.last);
        let body = self.enter_code(code, args)?;
        let mut places = std::mem::take(&mut self.frame().places);
        // What it declares is its own body's.
        let generics = std::mem::take(&mut self.generics);
        let instancing = std::mem::take(&mut self.instancing);
        for (param, v) in body.params.iter().zip(given) {
            if let Some(v) = v {
                self.frame()
                    .places
                    .insert(param.local, Place::Temp(v.t, v.ty));
            }
        }
        // The default reads what an earlier parameter is taken apart into.
        let apart = body.params.iter().zip(given);
        let mut apart = apart.filter_map(|(param, v)| param.pattern.as_ref().zip(*v));
        let bound = apart.try_for_each(|(pattern, v)| self.pattern(pattern, v, None));
        let made = bound.and_then(|()| match exits::split(&body.block).1 {
            Node::Expr(e) => self.want(e, ty),
            _ => gap("a default that is no value"),
        });
        std::mem::swap(&mut self.frame().places, &mut places);
        (self.args, self.file, self.body) = outer;
        self.last = last;
        (self.generics, self.instancing) = (generics, instancing);
        made
    }

    /// What the parameters of `from` stand for, which `target` is or which
    /// is the function of an interface `target` answers for.
    fn args_for(&self, from: FnId, target: &Instance) -> Vec<(Str, Ty)> {
        let (t, own) = (self.tables, self.tables.func(target.func));
        let (Home::Interface(id), Home::Impl(imp)) = (t.func(from).home.clone(), own.home.clone())
        else {
            return target.args.clone();
        };
        let imp = t.implementation(imp);
        let fits = |ty| t.plain(t.substitute(ty, &target.args));
        let mut out = vec![("self".into(), fits(imp.receiver))];
        let of = &t.decl(id).params;
        out.extend(of.iter().cloned().zip(imp.args.iter().map(|&a| fits(a))));
        let given = own
            .type_params
            .iter()
            .map(|p| fits(t.ty(Type::Param(p.clone()))));
        out.extend(t.func(from).type_params.iter().cloned().zip(given));
        out
    }

    /// Whether `file` is one of std's that is lowered once for every program,
    /// and what is being lowered is a test it holds: that is the program's.
    fn outside(&self, file: FileId) -> bool {
        self.testing && names::shared(&self.tables.file(file).module)
    }

    pub(super) fn std_file(&self, file: FileId) -> bool {
        self.tables.file(file).module.starts_with("std/")
    }

    /// The function an impl has of an interface of another file: it calls the
    /// interface's own.
    fn passed_on(
        &mut self,
        decl: &FnDecl,
        body: &body::Body,
        imp: &crate::input::Impl,
        of: &Instance,
        returns: Ty,
    ) -> Result<Func> {
        self.file = imp.file;
        self.only_calls(imp.pos, decl, body, returns, |b| {
            let via = None;
            Out::direct(b.callee(Instance { via, ..of.clone() }), true)
        })
    }

    /// A function that gives what it takes to what `out` calls, and answers
    /// what that does.
    fn only_calls(
        &mut self,
        at: Point,
        decl: &FnDecl,
        body: &body::Body,
        returns: Ty,
        out: impl FnOnce(&mut Self) -> Out,
    ) -> Result<Func> {
        self.open(at, "fn", returns);
        self.params(decl, body)?;
        let result = self.slot(at, returns);
        let args = self.frame().params.iter().map(|p| p.temp).collect();
        let out = out(self);
        let v = self.emit_call(at, out, args, returns);
        self.copy_to(at, result, v.t);
        self.give_back(at, Some(result), Ctl::None);
        Ok(self.close())
    }

    /// Fills the parameters of a call that are left out. The ones that are
    /// written are worked out already. `by` is what chooses the function, and
    /// its defaults.
    pub(super) fn fill(
        &mut self,
        at: Point,
        c: &body::Call,
        target: &Instance,
        by: Option<By>,
        types: &[Ty],
        vals: &mut [Option<Val>],
    ) -> Result<()> {
        let left = |a: &Arg| matches!(a, Arg::Default(_));
        let filled = c
            .args
            .iter()
            .zip(&*vals)
            .all(|(a, v)| !left(a) || v.is_some());
        if filled {
            return Ok(());
        }
        let program = |b: &Self, file| !b.tables.file(file).module.starts_with("std/");
        let here = |b: &Self, f| {
            let file = b.tables.func(f).file;
            // Another file of the program has a function for each default,
            // but for a generic type's own functions, which are made here.
            let generic = !target.args.is_empty() && matches!(b.tables.func(f).home, Home::Impl(_));
            file == b.file && !b.outside(file) || generic && program(b, file) && program(b, b.file)
        };
        let inline = |b: &Self, from| by.is_none() && (from != target.func || here(b, from));
        for (slot, arg) in c.args.iter().enumerate() {
            let Arg::Default(from) = arg else {
                continue;
            };
            let Some(&ty) = types.get(slot) else {
                return gap("a default of no parameter");
            };
            // The function that a type parameter's type has may give a default
            // of its own.
            let own = self.tables.func(target.func);
            let own = own.params.get(slot).is_some_and(|p| p.default);
            let from = match by.is_none() && own {
                true => target.func,
                false => *from,
            };
            let v = match inline(self, from) {
                true => {
                    let args = self.args_for(from, target);
                    self.value_of(&Code::Default(from, slot), &args, &vals[..slot], ty)?
                }
                false => {
                    let out = match by {
                        // Each impl may have one of its own.
                        Some(By::Bound) => {
                            return gap("a default of a call dispatched on no value")
                        }
                        Some(by) => self.dispatched(target, Some(slot), by, false)?,
                        None => {
                            let sym = self.symbol(Item::Default(target.clone(), slot));
                            Out::direct(sym, false)
                        }
                    };
                    let after = self.chosen_after(target.func, slot)?;
                    let after = after.and_then(|at| vals.get(at).copied());
                    let before = vals[..slot].iter().copied();
                    let given = before.chain(after).flatten().map(|v| v.t).collect();
                    self.emit_call(at, out, given, ty)
                }
            };
            vals[slot] = Some(v);
        }
        Ok(())
    }

    /// The parameter whose value chooses the impl of the interface's function
    /// that `func` is or answers, where it is after the parameter `slot`. The
    /// function of that one's default takes it last, unread: a call of it is
    /// dispatched as one of `func` is.
    pub(super) fn chosen_after(&self, func: FnId, slot: usize) -> Result<Option<usize>> {
        let decl = self.tables.func(func);
        let method = match decl.home {
            Home::Interface(_) => Some(func),
            Home::Impl(id) => self.checker.implements(id, &decl.name)?,
            _ => None,
        };
        let of_self = |ty| matches!(&*self.tables.kind(ty), Type::Param(name) if &**name == "self");
        let method = method.map(|x| self.tables.func(x));
        let at = method.and_then(|x| x.params.iter().position(|p| of_self(p.ty)));
        Ok(at.filter(|&at| at > slot))
    }

    /// The default of a field a literal leaves out.
    pub(super) fn field_default(
        &mut self,
        at: Point,
        id: TypeId,
        variant: Option<&str>,
        field: &Str,
        ty: Ty,
        args: &[(Str, Ty)],
    ) -> Result<Val> {
        let variant: Option<Str> = variant.map(Into::into);
        let code = Code::FieldDefault(id, variant.clone(), field.clone());
        let body = self.code(&code)?;
        let shared = names::shared(&self.tables.decl(id).module);
        if body.file != self.file && !shared {
            let sym = self.symbol(Item::FieldDefault(
                id,
                args.to_vec(),
                variant,
                field.clone(),
            ));
            let out = super::call::Out::direct(sym, false);
            return Ok(self.emit_call(at, out, Vec::new(), ty));
        }
        let empty = match exits::split(&body.block).1 {
            Node::Expr(e) if shared => matches!(
                e.kind,
                body::ExprKind::Make(_)
                    | body::ExprKind::Text(_)
                    | body::ExprKind::List(_)
                    | body::ExprKind::Map(..)
            ),
            _ => false,
        };
        let v = self.value_of(&code, args, &[], ty)?;
        if empty {
            let pos = self.pos(at);
            // The literal's own place stands for std's.
            match self.here().instrs.last_mut() {
                Some(Instr::Make(m)) => m.pos = pos,
                Some(Instr::Const(c)) => c.pos = pos,
                _ => {}
            }
        }
        Ok(v)
    }

    /// The value a cell holds, which is worked out once.
    fn cell(&mut self, at: Point, item: Item, ty: Ty) -> Val {
        let sym = self.symbol(item);
        let dst = self.temp(ty);
        let pos = self.pos(at);
        self.emit(Instr::Ref(Ref {
            pos,
            dst,
            kind: RefKind::Once,
            sym,
            keeps: false,
        }));
        Val { t: dst, ty }
    }

    pub(super) fn once(&mut self, at: Point, id: OnceId) -> Val {
        let ty = self.tables.plain(self.tables.once(id).ty);
        self.cell(at, Item::Once(id), ty)
    }

    // --- literals ----------------------------------------------------------

    fn literal_target(&mut self, l: &body::Literal) -> Result<(Instance, Ty, Ty)> {
        let tag = self.plain(l.tag);
        let slot = self.plain(l.slot);
        let made = match l.checked {
            None => self.wanted("Literal", &[slot], "from_fragments", tag)?,
            Some(_) => self.literal_function(l, "build")?,
        };
        let decl = self.tables.func(made.func);
        let of = |ty: Ty| self.tables.plain(self.tables.substitute(ty, &made.args));
        let (Some(param), result) = (decl.params.first().map(|p| of(p.ty)), of(decl.result)) else {
            return gap("a `from_fragments` of no parameters");
        };
        Ok((made, param, result))
    }

    /// The function of a type that checks its literals.
    fn literal_function(&mut self, l: &body::Literal, name: &str) -> Result<Instance> {
        let (tag, slot) = (self.plain(l.tag), self.plain(l.slot));
        self.wanted("CheckedLiteral", &[slot], name, tag)
    }

    /// The function that checks a literal's text. A type may check the types
    /// of what is in its holes as well.
    fn check_literal(&mut self, at: Point, l: &body::Literal, returns: Ty) -> Result<Func> {
        self.open(at, "fn", returns);
        let result = self.slot(at, returns);
        let string = self.string();
        let list = self.tables.ty(Type::List(string));
        let texts = |b: &mut Self, of: Vec<Str>| {
            let pos = b.pos(at);
            let items = of.iter().map(|t| b.text_const(pos, t).t).collect();
            b.make(at, list, MakeKind::List, items, |_, _| {}).t
        };
        let text = |p: &Part| match p {
            Part::Text(text) => Some(text.clone()),
            Part::Hole(_) => None,
        };
        let mut args = vec![texts(self, l.parts.iter().filter_map(text).collect())];
        let mut check = self.literal_function(l, "check_type")?;
        match check.via {
            Some(_) => check = self.literal_function(l, "check")?,
            None => {
                let tag = self.plain(l.tag);
                let of = match &*self.tables.kind(tag) {
                    Type::Named(_, args) => args.to_vec(),
                    _ => Vec::new(),
                };
                let of = of.iter().map(|&a| spelled(self.tables, a, true).into());
                args.push(texts(self, of.collect()));
            }
        }
        let sym = self.callee(check);
        let v = self.emit_call(at, super::call::Out::direct(sym, false), args, returns);
        self.copy_to(at, result, v.t);
        self.give_back(at, Some(result), Ctl::None);
        Ok(self.close())
    }

    pub(super) fn typed_literal(&mut self, l: &Rc<body::Literal>) -> Result<Val> {
        let at = l.at;
        let fixed = !l.parts.iter().any(|p| matches!(p, Part::Hole(_)));
        if let Some(name) = &l.checked {
            let of = self.literal_function(l, "check")?;
            let ty = self.plain(self.tables.func(of.func).result);
            let item = Item::Check(self.file, name.clone());
            self.fixed(&item, l, ty);
        }
        if !fixed || l.checked.is_some() {
            return self.make_literal(at, l);
        }
        let (_, _, ty) = self.literal_target(l)?;
        let item = Item::Literal(self.file, l.name.clone(), self.outside(self.file));
        self.fixed(&item, l, ty);
        let v = self.cell(at, item, ty);
        let Type::Named(decl, _) = &*self.tables.kind(ty) else {
            return Ok(v);
        };
        let ok = match &*self.tables.decl(*decl).module == "std/results" {
            true => self.variant_of(*decl, "Ok")?,
            false => return Ok(v),
        };
        let inner = self.success_type(ty, &ok)?;
        let slot = self.slot(at, inner);
        let test = self.variant_test(at, v, &ok)?;
        let checked = self.block(at, "literal checked");
        let failed = self.block(at, "literal failed");
        let go_on = self.block(at, "literal value");
        self.branch(at, test, checked, failed);
        self.enter(checked);
        let held = self.success(at, v, &ok)?;
        self.copy_to(at, slot, held.t);
        self.jump(at, go_on);
        self.enter(failed);
        let pos = self.pos(at);
        self.emit(Instr::NoMatch(NoMatch { pos }));
        self.jump(at, go_on);
        self.enter(go_on);
        Ok(Val { t: slot, ty: inner })
    }

    /// Reaches `item`, which answers a `ty` for the text of a literal and
    /// nothing else, and what shows the error it may answer.
    pub(crate) fn fixed(&mut self, item: &Item, l: &Rc<body::Literal>, ty: Ty) -> Fixed {
        let site = Site::Literal(Rc::clone(l), l.at, ty);
        self.sites.insert(item.clone(), site);
        self.symbol(item.clone());
        let error = self.error_type(ty);
        let failure = error.filter(|&e| !self.is(e, &Type::String)).map(|error| {
            let (func, _, _) = self.named(item);
            let failure = Item::Failure(format!("{func} failure").into(), error);
            let site = Site::Failure(self.file, l.at);
            self.sites.entry(failure.clone()).or_insert(site);
            self.symbol(failure.clone());
            failure
        });
        Fixed {
            item: item.clone(),
            failure,
        }
    }

    /// The literal that `item` is of, in the file it is in, with the type it
    /// answers.
    pub(crate) fn literal_of(&self, item: &Item) -> Option<(FileId, Rc<body::Literal>, Ty)> {
        match (item, self.sites.get(item)?) {
            (Item::Literal(file, ..) | Item::Check(file, _), Site::Literal(l, _, ty)) => {
                Some((*file, Rc::clone(l), *ty))
            }
            _ => None,
        }
    }

    /// The call of `from_fragments` with the literal's parts.
    fn make_literal(&mut self, at: Point, l: &body::Literal) -> Result<Val> {
        let (target, list, result) = self.literal_target(l)?;
        let Some(fragment) = self.elem(list) else {
            return gap("a `from_fragments` that takes no List");
        };
        let Type::Named(decl, _) = &*self.tables.kind(fragment) else {
            return gap("a `from_fragments` that takes no fragments");
        };
        let fixed = self.variant_of(*decl, "Static")?;
        let filled = self.variant_of(*decl, "Dynamic")?;
        let want = self.success_type(fragment, &filled)?;
        let mut items = Vec::new();
        for part in &l.parts {
            let (of, v) = match part {
                Part::Text(text) => {
                    let pos = self.span(at, l.last);
                    (&fixed, self.text_const(pos, text))
                }
                Part::Hole(value) => {
                    let v = self.lower(value)?;
                    (&filled, self.convert(value, v, want)?)
                }
            };
            items.push(self.embed_make(at, fragment, of, v).t);
        }
        let all = self.make(at, list, MakeKind::List, items, |_, _| {});
        let sym = self.callee(target);
        Ok(self.emit_call(
            at,
            super::call::Out::direct(sym, false),
            vec![all.t],
            result,
        ))
    }

    // --- failures ----------------------------------------------------------

    /// The function that shows an error of type `ty`: named at `at`, shown at
    /// `shown`.
    fn failure(&mut self, ty: Ty, at: Point, shown: Point) -> Result<Func> {
        let text = self.string();
        self.open(at, "fn", text);
        let (_, t) = self.param("error", ty);
        let site = self.name_pos("error", at);
        self.show("error", t, ty, at, site);
        let result = self.slot(at, text);
        let v = Val { t, ty };
        let v = match &*self.tables.kind(ty) {
            Type::String => v,
            _ if self.holds_display(ty) => self.display(shown, v)?,
            _ => match self.checker.shown("Display", &[], "to_string", ty) {
                Ok(_) => self.display(shown, v)?,
                Err(_) => self.debug(shown, v)?,
            },
        };
        self.copy_to(shown, result, v.t);
        self.give_back(shown, Some(result), Ctl::None);
        Ok(self.close())
    }

    /// The function that shows what `of` fails with.
    fn fails(&mut self, at: Point, of: String, ty: Ty) -> SymbolId {
        let item = Item::Failure(of.into(), ty);
        let site = Site::Failure(self.file, at);
        self.sites.entry(item.clone()).or_insert(site);
        self.symbol(item)
    }

    /// The type of the error a Result of the type `ty` can hold.
    fn error_type(&self, ty: Ty) -> Option<Ty> {
        let Type::Named(decl, args) = &*self.tables.kind(ty) else {
            return None;
        };
        let decl = self.tables.decl(*decl);
        let result = &*decl.module == "std/results" && &*decl.name == "Result";
        result.then(|| args.get(1).copied()).flatten()
    }

    /// The text of an error `must` met.
    pub(super) fn failed_text(&mut self, at: Point, v: Val) -> Val {
        let of = format!("`must` failure {}", spelled(self.tables, v.ty, true));
        let sym = self.fails(at, of, v.ty);
        let text = self.string();
        self.emit_call(at, super::call::Out::direct(sym, false), vec![v.t], text)
    }

    /// The function of std's a name is of, as it is: one with no type
    /// parameters that is called with every one of its parameters.
    fn std_function(&mut self, e: &Expr, f: &body::Forward) -> Result<Option<Val>> {
        let body::ExprKind::Call(c) = &f.value.kind else {
            return Ok(None);
        };
        let of = match (&c.callee, c.order.len() == c.args.len()) {
            (body::Callee::Fn(..), true) if f.bare => match self.target(&c.callee)? {
                super::call::Target::Fn(of) => of,
                _ => return Ok(None),
            },
            _ => return Ok(None),
        };
        let decl = self.tables.func(of.func);
        let shared = names::shared(&self.tables.file(decl.file).module);
        if !shared || !of.args.is_empty() || decl.host || decl.file == self.file {
            return Ok(None);
        }
        let params = decl.params.iter().map(|p| self.plain(p.ty)).collect();
        let ty = self.tables.ty(Type::Func(params, self.plain(decl.result)));
        let sym = self.callee(of);
        Ok(Some(self.func_value(e.pos, sym, ty)))
    }

    /// A function made of a name.
    pub(super) fn forwarder(&mut self, e: &Expr, f: &body::Forward) -> Result<Val> {
        if let Some(v) = self.host_forwarder(e, f)? {
            return Ok(v);
        }
        if let Some(v) = self.std_function(e, f)? {
            return Ok(v);
        }
        let returns = self.plain(f.result);
        self.open(e.pos, "fn", returns);
        let locals = self.body.clone();
        // One of the language's or the host's is shown by its own name,
        // whatever the file calls it.
        let (host, name) = match &f.value.kind {
            ExprKind::Assert(_) => (false, "testing.check".into()),
            ExprKind::Call(c) => match &c.callee {
                Callee::Fn(func, _) => {
                    let decl = self.tables.func(*func);
                    match decl.host && decl.home == Home::Module {
                        true => (true, self.host_name(&decl).into()),
                        false => (false, f.name.clone()),
                    }
                }
                _ => (false, f.name.clone()),
            },
            // `self`, for a type an interface's default does not name.
            _ => match &*self.tables.kind(returns) {
                Type::Named(id, _) if f.name.is_empty() => {
                    (false, self.tables.decl(*id).name.clone())
                }
                _ => (false, f.name.clone()),
            },
        };
        let mut types = Vec::new();
        for &id in &f.params {
            let local = locals.as_ref().and_then(|b| b.locals.get(id.0 as usize));
            let Some(local) = local else {
                return gap("a parameter the body does not list");
            };
            let ty = self.plain(local.ty);
            let param = match host && f.params.len() == 1 {
                true => "value".into(),
                false => local.name.clone(),
            };
            let (_, t) = self.param(&param, ty);
            self.frame().places.insert(id, Place::Temp(t, ty));
            types.push(ty);
        }
        let v = self.want(&f.value, returns)?;
        self.give_back(e.pos, Some(v.t), Ctl::None);
        let func = self.close();
        let name = self.pool.str(&name);
        let body = self.built(Func { name, ..func });
        let ty = self.tables.ty(Type::Func(types.into(), returns));
        Ok(self.closure(e.pos, body, ty, Vec::new(), false))
    }
}
