//! What is known of a program beside its image, and the calls of a walk with
//! the package that each is charged to.

use std::collections::{BTreeMap, HashMap};
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use nomi_image::{FuncId, Image};
use nomi_project::manifest::{Effects, OwnEffects};
use nomi_project::{Package, Project, Settings};

use crate::calls::{Calls, EffectCall, Place};
use crate::edge::Edge;
use crate::linked::Linked;
use crate::walk::{main_roots, test_roots, Roots, Walk};

/// A program, as its image does not say it.
pub struct Program<'a> {
    pub project: &'a Project,
    /// What the project is called: its package's name, or the module that the
    /// program starts in.
    pub name: String,
    /// Where each of its files is, by what the image calls it. None is std's.
    pub files: BTreeMap<String, PathBuf>,
    pub syntax: &'a dyn Syntax,
    /// What the manifests were read with.
    pub settings: &'a Settings,
}

/// What the text of a program says that a refusal reads.
pub trait Syntax {
    /// Where what is called or read at `at` starts, and the line and the column
    /// that it ends before.
    fn callee(&self, at: &Place) -> Option<(Place, (i32, i32))>;
    /// Whether a file of another package can call the function that is
    /// declared at `at`.
    fn is_public(&self, at: &Place) -> bool;
    /// The function or the `once` that is declared at `at`, the place of its
    /// name or of its `fn`. None for one that the text does not write.
    fn declared(&self, at: &Place) -> Option<Declared>;
    /// Whether what is at `at` is a `dbg`.
    fn is_dbg(&self, at: &Place) -> bool;
    /// The text from `at` to the line and the column `end`, when it is on one
    /// line.
    fn text(&self, at: &Place, end: (i32, i32)) -> Option<String>;
}

/// The name of a declaration in the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Declared {
    pub at: Place,
    pub end: (i32, i32),
    pub is_once: bool,
}

/// Where a walk of a program starts.
#[derive(Clone, Copy)]
pub enum From<'a> {
    /// What a run does: `main`, the boot, and the functions a host calls.
    Main,
    /// What a check holds beside: each function that another package can
    /// call too.
    Public,
    /// The tests that it takes, by their names.
    Tests(&'a dyn Fn(&str) -> bool),
}

/// Whose a file is.
#[derive(Debug, Default)]
pub struct Home {
    /// The key of the dependency that it is in, or empty for the project.
    pub package: String,
    /// The entries of `[dependencies]` through which the project reaches it.
    pub through: Vec<String>,
    /// The file as the code of its own package imports it, `reports::daily`.
    pub import: String,
    /// What a report calls the file: its path from the project's root, or its
    /// name alone outside that.
    pub file: String,
    /// Where it is. Empty for a file of std.
    pub path: PathBuf,
}

/// A call that has an effect, and whose it is.
#[derive(Clone, Debug)]
pub struct Charged {
    pub call: EffectCall,
    /// What a list names the effect by.
    pub name: String,
    pub home: Arc<Home>,
    /// Where a report shows the call: where what it calls starts, and the line
    /// and the column that it ends before.
    pub at: Place,
    pub end: (i32, i32),
}

impl Charged {
    /// What tells one call from another: its place, by the name that a report
    /// has for the file.
    pub(crate) fn key(&self) -> String {
        let at = &self.call.at;
        format!("{}:{}:{}\0{}", self.home.file, at.line, at.col, self.name)
    }

    /// Where a report says that it is.
    pub fn site(&self) -> String {
        format!("{}:{}:{}", self.home.file, self.at.line, self.at.col)
    }
}

/// What a walk of a program found.
pub struct Walked<'i> {
    pub is_tests: bool,
    pub is_public: bool,
    /// It is from what no other walk of an editor reached. What it says is
    /// only for the places where they say nothing.
    pub fills: bool,
    /// By position.
    pub calls: Vec<Charged>,
    pub(crate) from: Calls<'i>,
}

impl<'a> Program<'a> {
    pub fn lists(&self) -> Option<&'a Effects> {
        self.project.own().manifest.as_ref()?.effects.as_ref()
    }

    /// Whether something holds the program to a list.
    pub fn is_held(&self) -> bool {
        self.lists().is_some()
    }

    /// The package that the file at `path` is in, when it is not the project.
    fn package(&self, path: &Path) -> Option<&'a Package> {
        let within = |x: &&Package| path.starts_with(&x.root);
        let all = self.project.packages.iter().filter(within);
        let of = all.max_by_key(|x| x.root.components().count())?;
        (!of.key.is_empty()).then_some(of)
    }

    /// Whose the file is that the image calls `file`.
    pub(crate) fn home(&self, file: &str) -> Home {
        let Some(path) = self.files.get(file) else {
            return Home {
                import: import(Path::new(file)),
                file: file.to_string(),
                ..Home::default()
            };
        };
        let below = path.strip_prefix(&self.project.own().root).ok();
        let name = below.unwrap_or_else(|| Path::new(path.file_name().unwrap_or_default()));
        let package = self.package(path);
        let inside = package.and_then(|x| path.strip_prefix(&x.root).ok());
        Home {
            package: package.map_or_else(String::new, |x| x.key.clone()),
            through: package.map_or_else(Vec::new, |x| self.project.through(&x.key)),
            import: import(inside.unwrap_or(name)),
            file: slashed(name),
            path: path.clone(),
        }
    }

    /// Walks `image` from `from`.
    pub fn walk<'i>(&self, image: &'i Image, from: From) -> Walked<'i> {
        self.walk_of(Rc::new(Linked::new(image)), from)
    }

    /// The walks that an editor shows: what a check holds to the lists, and
    /// then the walk from each function of the program that none of those
    /// reached ([`Walked::fills`]). The first `own` functions of `image` are
    /// the program's. The others are only for the walk of what is public, and
    /// for the last.
    pub fn every_walk<'i>(&self, image: &'i Image, own: usize, has_tests: bool) -> Vec<Walked<'i>> {
        let all = Rc::new(Linked::new(image));
        let mut out = vec![self.walk_of(all.clone(), From::Public)];
        if has_tests {
            let own = Rc::new(Linked::of_first(image, own));
            out.push(self.walk_of(own, From::Tests(&|_| true)));
        }
        let ids = image.modules.iter().flat_map(|x| {
            let cells = x.cells.iter().filter_map(|x| x.initializer);
            x.funcs.iter().copied().chain(cells)
        });
        let is_left = |x: &FuncId| {
            let is_reached = |y: &Walked| y.from.walk.reached(*x);
            !image[*x].pos.stdlib && !out.iter().any(is_reached)
        };
        let funcs: Vec<FuncId> = ids.filter(is_left).collect();
        let roots = Roots {
            funcs: &funcs,
            kind: Edge::Root,
            boots: &[],
            late: &[],
        };
        let rest = Walked {
            fills: true,
            ..self.charged(Walk::of(all, roots))
        };
        out.push(rest);
        out
    }

    fn walk_of<'i>(&self, linked: Rc<Linked<'i>>, from: From) -> Walked<'i> {
        let image = linked.image;
        let is_tests = matches!(from, From::Tests(_));
        let is_public = matches!(from, From::Public);
        let (funcs, boots) = match from {
            From::Tests(is_taken) => test_roots(image, is_taken),
            _ => {
                let (mut funcs, boots) = main_roots(image);
                funcs.extend(image.exports.iter().map(|x| x.func));
                (funcs, boots)
            }
        };
        let late = if is_public {
            self.public(image)
        } else {
            Vec::new()
        };
        let roots = Roots {
            funcs: &funcs,
            kind: if is_tests { Edge::Test } else { Edge::Root },
            boots: &boots,
            late: &late,
        };
        Walked {
            is_tests,
            is_public,
            ..self.charged(Walk::of(linked, roots))
        }
    }

    /// The calls of `walk`, each with its package.
    fn charged<'i>(&self, walk: Walk<'i>) -> Walked<'i> {
        let mut from = Calls::new(walk);
        let mut homes: HashMap<String, Arc<Home>> = HashMap::new();
        let calls = std::mem::take(&mut from.calls).into_iter().map(|call| {
            let file = &call.at.file;
            let home = homes.entry(file.clone());
            let home = home.or_insert_with(|| Arc::new(self.home(file))).clone();
            let (at, end) = self.shown(&call.at);
            Charged {
                name: call.name(),
                at,
                end,
                home,
                call,
            }
        });
        Walked {
            calls: calls.collect(),
            is_tests: false,
            is_public: false,
            fills: false,
            from,
        }
    }

    /// Where a report shows what is at `at`.
    pub(crate) fn shown(&self, at: &Place) -> (Place, (i32, i32)) {
        let point = || (at.clone(), (at.line, at.col));
        self.syntax.callee(at).unwrap_or_else(point)
    }

    /// The functions of `image` that another package can call, a file at a time
    /// in the order of their paths.
    fn public(&self, image: &Image) -> Vec<FuncId> {
        let all = image.modules.iter().flat_map(|x| x.funcs.iter().copied());
        let is_public = |x: &FuncId| {
            let at = image[*x].pos;
            let file = String::from_utf8_lossy(&image[at.file]).into_owned();
            let (line, col) = (at.line, at.col);
            self.syntax.is_public(&Place { file, line, col })
        };
        let mut out: Vec<_> = all.filter(is_public).collect();
        out.sort_by_key(|x| &image[image[*x].pos.file]);
        out
    }

    /// What the package with `key` says that its own code may do.
    pub(crate) fn declared(&self, key: &str) -> Option<&'a OwnEffects> {
        let of = self.project.packages.iter().find(|x| x.key == key)?;
        let effects = of.manifest.as_ref()?.effects.as_ref()?;
        effects.own.as_ref().filter(|_| !key.is_empty())
    }

    /// The packages that the program has a file of beside the project, by key.
    pub(crate) fn required(&self) -> Vec<&'a Package> {
        let all = self.files.values().filter_map(|x| self.package(x));
        let all: BTreeMap<&str, _> = all.map(|x| (&*x.key, x)).collect();
        all.into_values().collect()
    }

    /// The entries of `[dependencies]` through which the program has a file.
    pub(crate) fn entries(&self) -> Vec<String> {
        let all = self.required().into_iter();
        let mut out: Vec<_> = all.flat_map(|x| self.project.through(&x.key)).collect();
        out.sort();
        out.dedup();
        out
    }

    /// The project's modules that the program has, as its code imports them.
    pub(crate) fn modules(&self) -> Vec<String> {
        let own = self.files.iter().filter(|x| self.package(x.1).is_none());
        let mut out: Vec<_> = own.map(|x| self.home(x.0).import).collect();
        out.sort();
        out.dedup();
        out
    }
}

fn slashed(path: &Path) -> String {
    let names = path.components().filter_map(|x| match x {
        Component::Normal(x) => Some(x.to_string_lossy()),
        _ => None,
    });
    names.collect::<Vec<_>>().join("/")
}

/// The module that the file at `path` in its package is.
pub(crate) fn import(path: &Path) -> String {
    let path = slashed(path);
    let path = path.strip_suffix(".nomi").unwrap_or(&path);
    path.replace('/', "::")
}
