//! A program's effects (`nomi-effects`), from its sources and its image.
//!
//! What a check holds to the lists is more than what runs: each public
//! function that no call reaches, each public generic function at every type,
//! and each implementation that a call of them may reach. So [`Whole`] has a
//! second image for that walk, with each generic function and implementation
//! held at the interfaces that its type parameters are bound by. A program with
//! none of them needs no second one.
//!
//! An editor shows what a check finds and the effects at each place, of the
//! program that starts in any file of a checked one: [`lowered`].

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::rc::Rc;

use nomi_build::input::Instance;
use nomi_build::program::{image_with, Made};
use nomi_check::arena::FileId;
use nomi_check::diagnostic::{Edit, Fix};
use nomi_check::program::Program;
use nomi_check::render::{Place as Shown, Report};
use nomi_check::source::Sources;
use nomi_effects::{
    refused, Declared, Diagnostic, From, Place, Reach, Spot, Syntax, Undetermined, Walked,
};
use nomi_image::Image;
use nomi_project::files::slashed;
use nomi_project::{Project, Settings};
use nomi_syntax::ast::{
    Call, Dbg, FieldAccess, FuncDef, Head, ImplBlock, KeywordDecl, Node, NodeKind, OnceBinding,
    Visibility,
};
use nomi_syntax::shape::{cast, walk, Field};
use nomi_syntax::token::Pos;

use crate::cases;
use crate::load::Loaded;
use crate::std::locale_data;
use crate::syntax::last_name;
use crate::world::World;
use crate::{check, made, name_of, Compiled, Refused, Setting};

mod editor;

pub use editor::{lowered, Lowered};

/// What the walk reads of a program beside its image.
pub struct Held<'a> {
    project: Project,
    settings: Settings,
    names: &'a BTreeMap<FileId, String>,
    loaded: &'a Loaded,
    text: Text<'a>,
}

/// A program's image, and what a check of its lists needs beside it.
pub struct Whole {
    pub made: Compiled,
    /// The image with the generic functions, when it is another.
    open: Option<Image>,
    pub undetermined: Vec<Undetermined>,
}

/// The image of the module of std that `loaded` is, with its generic
/// functions held as [`Whole`] holds a program's.
pub fn of_std(loaded: &Loaded) -> Result<Image, Refused> {
    let (sources, names) = (&loaded.sources, BTreeMap::new());
    let program = check(sources, &names)?;
    let name = |file: FileId| name_of(sources, &names, file);
    let world = World::new(sources, program, &name, "").map_err(Refused::Builder)?;
    let mut functions = world.open(&|_, _| true);
    functions.extend(world.implementations().map_err(Refused::Builder)?);
    let made = image_with(&world, &functions).map_err(Refused::Builder)?;
    Ok(made.image)
}

impl<'a> Held<'a> {
    /// `names` is what the image calls each file of `loaded`.
    pub fn new(
        loaded: &'a Loaded,
        names: &'a BTreeMap<FileId, String>,
    ) -> Result<Held<'a>, String> {
        Held::with(loaded, names, Settings::of_command(locale_data))
    }

    /// [`Held::new`] of a project that is read as `settings` say.
    pub fn with(
        loaded: &'a Loaded,
        names: &'a BTreeMap<FileId, String>,
        settings: Settings,
    ) -> Result<Held<'a>, String> {
        let project = Project::load(&loaded.root, &settings).map_err(|x| x.to_string())?;
        let text = Text::new(&loaded.sources, names);
        Ok(Held {
            project,
            settings,
            names,
            loaded,
            text,
        })
    }

    pub fn program(&self) -> nomi_effects::Program<'_> {
        let paths = self.loaded.paths.iter();
        let named = |(file, path): (&FileId, &std::path::PathBuf)| {
            (
                name_of(&self.loaded.sources, self.names, *file),
                path.clone(),
            )
        };
        let manifest = self.project.own().manifest.as_ref();
        let name = manifest.map(|x| x.name.clone()).filter(|x| !x.is_empty());
        let entry = || {
            let module = &self.loaded.sources[self.loaded.sources.entry?].module;
            Some(module.rsplit('/').next()?.to_string())
        };
        nomi_effects::Program {
            project: &self.project,
            name: name.or_else(entry).unwrap_or_default(),
            files: paths.map(named).collect(),
            syntax: &self.text,
            settings: &self.settings,
        }
    }

    /// The image of the program, each of whose literals is right, and what a
    /// check needs beside it.
    pub fn lower(&self, program: Program, setting: Setting) -> Result<Whole, Refused> {
        let sources = &self.loaded.sources;
        let (world, made) = made(sources, program, setting)?;
        let name = |file: FileId| name_of(&self.loaded.sources, self.names, file);
        let is_public = |file: FileId, pos| self.text.has(&name(file), pos);
        let public = world.open(&is_public);
        let mut functions = public.clone();
        functions.extend(world.implementations().map_err(Refused::Builder)?);
        let mut whole = Whole::from(Compiled::from(made));
        if functions.is_empty() {
            return Ok(whole);
        }
        let made = image_with(&world, &functions).map_err(Refused::Builder)?;
        whole.undetermined = self.undetermined(&world, &public, &made);
        whole.open = Some(made.image);
        Ok(whole)
    }
}

impl Held<'_> {
    /// The public functions that no walk of `made` can go through whole, of
    /// `open`, the first of the functions that it was asked for, and of those
    /// with no type parameters, which may reach what only it has.
    fn undetermined(&self, world: &World, open: &[Instance], made: &Made) -> Vec<Undetermined> {
        let tables = nomi_build::input::Checker::tables(world);
        let of = |instance: &Instance| {
            let decl = tables.func(instance.func);
            let at = Place {
                file: tables.file(decl.file).name.to_string(),
                line: decl.pos.line,
                col: decl.pos.col,
            };
            (at, decl.path.to_string())
        };
        let mut all = Vec::new();
        let mut out = Vec::new();
        for (instance, func) in open.iter().zip(&made.open) {
            let (at, name) = of(instance);
            match func {
                Ok(func) => all.push((at, name, *func, true)),
                Err(why) => out.push(Undetermined {
                    at,
                    name,
                    is_generic: true,
                    through: None,
                    why: why.0.clone(),
                }),
            }
        }
        if made.gaps.len() > made.own.gaps {
            let own = made.functions.iter().filter(|x| x.0.args.is_empty());
            for (instance, func) in own.filter(|x| (x.1 .0 as usize) < made.own.funcs) {
                let (at, name) = of(instance);
                if self.text.public.contains(&at) {
                    all.push((at, name, *func, false));
                }
            }
        }
        let funcs: Vec<_> = all.iter().map(|x| x.2).collect();
        let lacks = nomi_effects::lacks_outside(&made.image, &funcs);
        for ((at, name, _, is_generic), lacks) in all.into_iter().zip(lacks) {
            let Some((through, sym)) = lacks else {
                continue;
            };
            let why = made.gaps.iter().find(|x| x.sym == Some(sym));
            out.push(Undetermined {
                at,
                name,
                is_generic,
                through: Some(through),
                why: why.map_or("it has no body".into(), |x| x.why.0.clone()),
            });
        }
        out
    }
}

/// An image that no check of the lists is made of.
impl std::convert::From<Compiled> for Whole {
    fn from(made: Compiled) -> Whole {
        Whole {
            made,
            open: None,
            undetermined: Vec::new(),
        }
    }
}

impl Whole {
    /// What `nomi check` holds to the lists: the program with its public
    /// functions, and then its tests.
    pub fn checked(&self, held: &Held) -> Vec<Walked<'_>> {
        let program = held.program();
        let open = self.open.as_ref().unwrap_or(&self.made.image);
        let mut out = vec![program.walk(open, From::Public)];
        let sources = &held.loaded.sources;
        let has_tests = sources
            .entry
            .is_some_and(|x| cases::declares(&sources[x].tree));
        if has_tests {
            out.push(program.walk(&self.made.image, From::Tests(&|_| true)));
        }
        out
    }
}

impl Held<'_> {
    /// Adds what the program has to `reach`, which is of its project.
    pub fn add_to(&self, reach: &mut Reach, of: &Whole) {
        reach.add(&self.program(), of.checked(self), &of.undetermined);
    }
}

/// The errors of a program that its lists do not let a command go on with.
impl Held<'_> {
    pub fn refused_by_check(&self, of: &Whole) -> Vec<Report> {
        let program = self.program();
        if !program.is_held() {
            return Vec::new();
        }
        let refused = refused(&program, &of.checked(self), &of.undetermined);
        reports(refused.map(|x| x.asked()))
    }

    pub fn refused_by_run(&self, image: &Image) -> Vec<Report> {
        reports(self.refused(image, From::Main).map(|x| x.asked()))
    }

    /// Of a run of the tests whose names `is_taken` takes.
    pub fn refused_by_tests(&self, image: &Image, is_taken: &dyn Fn(&str) -> bool) -> Vec<Report> {
        let refused = self.refused(image, From::Tests(is_taken));
        reports(refused.map(|x| x.asked()))
    }

    /// A build gives every error.
    pub fn refused_by_build(&self, image: &Image) -> Vec<Report> {
        reports(self.refused(image, From::Main).map(|x| x.all))
    }

    fn refused(&self, image: &Image, from: From) -> Option<nomi_effects::Refused> {
        let program = self.program();
        if !program.is_held() {
            return None;
        }
        refused(&program, &[program.walk(image, from)], &[])
    }
}

fn reports(all: Option<Vec<Diagnostic>>) -> Vec<Report> {
    all.iter().flatten().map(report).collect()
}

/// A line and a column, both from 1.
type At = (i32, i32);

/// What is read of a file's text, by place.
#[derive(Default)]
struct Read {
    /// Where what each call calls starts and ends, by the call's place, and
    /// where what else a report can point at does.
    callees: HashMap<At, Option<(At, At)>>,
    dbgs: HashSet<At>,
    /// The name of each function and `once`, by its place and by that of the
    /// `fn`: where it is, how long, and whether it is a `once`.
    declared: HashMap<At, (At, usize, bool)>,
}

/// What a refusal reads of the program's text, by what the image calls each
/// file.
struct Text<'a> {
    files: BTreeMap<String, FileId>,
    sources: &'a Sources,
    /// Where each public function's name is, and its `fn`.
    public: HashSet<Place>,
    /// Each file that was asked of.
    read: RefCell<HashMap<FileId, Rc<Read>>>,
}

fn at(pos: Pos) -> At {
    (pos.line as i32, pos.col as i32)
}

impl<'a> Text<'a> {
    fn new(sources: &'a Sources, names: &BTreeMap<FileId, String>) -> Text<'a> {
        let own = sources.ids().filter(|&x| &*sources[x].package != "std");
        let files = own.map(|x| (name_of(sources, names, x), x)).collect();
        let mut out = Text {
            files,
            sources,
            public: HashSet::new(),
            read: RefCell::default(),
        };
        out.find_public();
        out
    }

    /// Finds what a file of another package can call: a `pub fn`, and each
    /// function of an impl of an interface for a type that such a file can
    /// have a value of.
    fn find_public(&mut self) {
        // A test file's cases reach its code.
        let is_test = |x: &FileId| self.sources[*x].module.ends_with("_test");
        let own = self.files.iter();
        let own = own.filter(|x| self.sources[*x.1].package.is_empty() && !is_test(x.1));
        let own: Vec<_> = own.map(|x| (x.0, &self.sources[*x.1].tree)).collect();
        let nodes = || own.iter().flat_map(|x| x.1.iter());
        let built: HashSet<&str> = nodes().filter_map(built).collect();
        let mut public = HashSet::new();
        for (file, tree) in &own {
            let mut add = |node: &Node, is_all: bool| {
                let NodeKind::FuncDef(func) = &node.kind else {
                    return;
                };
                let func: &FuncDef = func;
                if is_all || func.visibility == Visibility::Public {
                    let (line, col) = at(node.head.pos);
                    for col in [col, func.fn_col as i32] {
                        let file = file.to_string();
                        public.insert(Place { file, line, col });
                    }
                }
            };
            for node in tree.iter() {
                match &node.kind {
                    NodeKind::FuncDef(_) => add(node, false),
                    NodeKind::StructDef(x) => x.items.iter().for_each(|x| add(x, false)),
                    NodeKind::EnumDef(x) => x.items.iter().for_each(|x| add(x, false)),
                    NodeKind::TypeDef(x) => x.items.iter().for_each(|x| add(x, false)),
                    NodeKind::ImplBlock(x) => {
                        let x: &ImplBlock = x;
                        let of = x.receiver.as_ref().map_or("", |x| last_name(x));
                        let is_built = x.interface.is_some() && built.contains(of);
                        if is_built || x.interface.is_none() {
                            x.items.iter().for_each(|x| add(x, is_built));
                        }
                    }
                    _ => {}
                }
            }
        }
        self.public = public;
    }

    fn has(&self, file: &str, pos: Pos) -> bool {
        let (line, col) = at(pos);
        let file = file.to_string();
        self.public.contains(&Place { file, line, col })
    }

    fn read(&self, file: FileId) -> Rc<Read> {
        let mut all = self.read.borrow_mut();
        let make = || {
            let mut out = Read::default();
            for node in &self.sources[file].tree {
                walk(node.view(), &mut |head, shape| {
                    if let Some(head) = head.filter(|x| x.pos.is_known()) {
                        let ends = |x: &Head, start: At| match x.span.is_known() {
                            true => at(x.span.end),
                            false => start,
                        };
                        let start = at(head.pos);
                        let shown = if let Some(call) = cast::<Call>(shape) {
                            let of = leftmost(&call.func).map(at);
                            of.map(|x| (x, ends(&call.func.head, x)))
                        } else if cast::<FieldAccess>(shape).is_some() {
                            Some((start, ends(head, start)))
                        } else if cast::<Dbg>(shape).is_some() {
                            // The keyword is what is called.
                            out.dbgs.insert(start);
                            Some((start, (start.0, start.1 + "dbg".len() as i32)))
                        } else {
                            None
                        };
                        out.callees.entry(start).or_insert(shown);
                        if let Some(func) = cast::<FuncDef>(shape) {
                            let name = (start, func.name.len(), false);
                            out.declared.insert(start, name);
                            out.declared.insert((start.0, func.fn_col as i32), name);
                        } else if let Some(once) = cast::<OnceBinding>(shape) {
                            out.declared.insert(start, (start, once.name.len(), true));
                        } else if let Some(decl) = cast::<KeywordDecl>(shape) {
                            let of = at(decl.name_pos);
                            let name = (of, decl.name.len(), &*decl.keyword == "noun");
                            out.declared.extend([(start, name), (of, name)]);
                        }
                    }
                    true
                });
            }
            Rc::new(out)
        };
        all.entry(file).or_insert_with(make).clone()
    }
}

/// The name of the type that `node` declares, when a file of another package
/// can have a value of it.
fn built(node: &Node) -> Option<&str> {
    let (name, visibility, is_opaque) = match &node.kind {
        NodeKind::StructDef(x) => (&x.name, x.visibility, x.opaque),
        NodeKind::EnumDef(x) => (&x.name, x.visibility, x.opaque),
        NodeKind::TypeDef(x) => (&x.name, x.visibility, x.opaque),
        // Another package implements it, and has values of that.
        NodeKind::InterfaceDef(x) => (&x.name, x.visibility, false),
        _ => return None,
    };
    (visibility == Visibility::Public && !is_opaque).then_some(&**name)
}

/// Where what `node` calls or names starts.
fn leftmost(node: &Node) -> Option<Pos> {
    let inner = match &node.kind {
        NodeKind::FieldAccess(x) => {
            let x: &FieldAccess = x;
            leftmost(&x.object)
        }
        // After a file named by its path, the place is the function's name.
        NodeKind::FilePath(_) => return None,
        _ => None,
    };
    inner.or(Some(node.head.pos).filter(|x| x.is_known()))
}

impl Syntax for Text<'_> {
    fn callee(&self, of: &Place) -> Option<(Place, At)> {
        let file = *self.files.get(&of.file)?;
        let read = self.read(file);
        let ((line, col), end) = read.callees.get(&(of.line, of.col)).copied()??;
        let file = of.file.clone();
        Some((Place { file, line, col }, end))
    }

    fn is_public(&self, at: &Place) -> bool {
        self.public.contains(at)
    }

    fn declared(&self, of: &Place) -> Option<Declared> {
        let read = self.read(*self.files.get(&of.file)?);
        let &((line, col), len, is_once) = read.declared.get(&(of.line, of.col))?;
        let file = of.file.clone();
        Some(Declared {
            at: Place { file, line, col },
            end: (line, col + len as i32),
            is_once,
        })
    }

    fn is_dbg(&self, at: &Place) -> bool {
        let file = self.files.get(&at.file);
        file.is_some_and(|&x| self.read(x).dbgs.contains(&(at.line, at.col)))
    }

    fn text(&self, at: &Place, end: At) -> Option<String> {
        let file = *self.files.get(&at.file)?;
        let number = |x: i32| usize::try_from(x - 1).ok();
        let line = self.sources[file].text.lines().nth(number(at.line)?)?;
        let is_one = at.line == end.0;
        let text = line.get(number(at.col)?..number(end.1)?);
        text.filter(|_| is_one).map(String::from)
    }
}

/// `x`, as a command prints it.
pub fn report(x: &Diagnostic) -> Report {
    report_in(x, &|path| fs::read_to_string(path).unwrap_or_default())
}

/// [`report`], where `text` reads a file.
fn report_in(x: &Diagnostic, text: &dyn Fn(&Path) -> String) -> Report {
    let pos = |at: &Spot| Pos::new(at.line as u32, at.col as u32);
    let path = |at: &Spot| slashed(&at.path);
    let mut out = Report::new(
        &path(&x.at),
        &text(&x.at.path),
        pos(&x.at),
        x.message.clone(),
    );
    out.code = x.code;
    out.args = x.args.clone();
    out.hints = x.hints.clone();
    out.fix = x.fix.as_ref().map(fix_of);
    out.related = Vec::from_iter(x.related.iter().map(|x| Shown {
        path: path(&x.at),
        pos: pos(&x.at),
        end: Pos::new(x.end.0 as u32, x.end.1 as u32),
        message: x.message.clone(),
    }));
    out
}

/// An edit of a manifest's lists, as every other fix is written.
pub fn fix_of(x: &nomi_effects::Fix) -> Fix {
    Fix {
        title: x.title.clone(),
        edits: vec![Edit {
            start: Pos::new(x.start.0, x.start.1),
            end: Pos::new(x.end.0, x.end.1),
            text: x.text.clone(),
        }],
        rename: false,
        path: Some(slashed(&x.path)),
    }
}

/// The name that the image gives a file, from the path it was read from.
pub fn names(loaded: &Loaded, name: &dyn Fn(&Path) -> String) -> BTreeMap<FileId, String> {
    let paths = loaded.paths.iter();
    paths.map(|(&file, at)| (file, name(at))).collect()
}
