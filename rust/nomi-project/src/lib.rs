//! A Nomi project as it is on the disk: the package a file is in, what its
//! `nomi.toml` says, the packages it needs, and the file that an import of
//! any of them names.
//!
//! [`Project::load`] answers plain data. It parses no Nomi, checks nothing of
//! a program, and prints nothing, so the compiler and an editor's server can
//! both use it. A caller that loads a program follows its imports with
//! [`Project::target`].
//!
//! [`packages`] is the commands that change what a project depends on, which
//! alone write files and ask other machines for anything.
//!
//! # What is read
//!
//! [`files::root_of`] finds the root of a file's package. `manifest` holds a
//! `nomi.toml` to the whole schema (`schema`), and `lines` finds the line that
//! a message names. `workspace` finds the `nomi-workspace.toml` that governs a
//! package. `graph` selects a version for each repository, starting from the
//! `nomi.lock` that `lock` reads, and finds each package on the disk or in the
//! package cache (`cache`).
//!
//! Every problem is a [`Problem`], in the words of the `nomi` command, and
//! names the command that helps when one does.
//!
//! # Paths as text
//!
//! What Nomi prints, records or sends has `/` between the names of a path on
//! every system, so a message is the same text on each. [`files::slashed`]
//! writes one so, and [`files::shown`] writes it from the working directory.
//! Every crate that prints a path asks one of the two. [`files::real`] is the
//! file that a path leads to, for a comparison. It has no `\\?\`, which Windows
//! starts such a path with, and no path to the same file is equal to it.
//!
//! # What is not done
//!
//! A load fetches nothing. A package that is not in the cache is in
//! [`Project::missing`], or a problem when [`Settings::is_strict`] is set.
//! [`packages::fetch_locked`] puts it there before a load.
//!
//! # Which version
//!
//! One tag versions a whole repository, so a build takes each repository at one
//! version, and every package of it with it. It is the highest that any package
//! reached asks for, and no lower than the one in `nomi.lock`. Every
//! requirement on a repository is in one line of versions: a major version from
//! v1 on, a minor one from v0.1 on, and below v0.1 one release. `nomi update`
//! stays in the same line, so what is selected and what is updated agree on
//! what may break. A requirement can name a commit instead, and then every
//! other on that repository names the same one.
//!
//! What `nomi update` raises in a repository that only a dependency names is in
//! `nomi.lock` alone. So each command starts from the lock's versions, and
//! `nomi fetch --update` alone from none.
//!
//! The first-party packages under `lib/` are in the compiler's own repository,
//! and are written for the std of the same release. So a released `nomi` takes
//! that repository at its own version, whatever tag a manifest or a lock names.
//! One that is built from its source has no release: it takes what is named,
//! and refuses no package for its `[package].nomi`.
//!
//! # Which name
//!
//! A name is a package's own matter. The key of an entry of `[dependencies]` is
//! what that package's files import the dependency by ([`Package::names`]), and
//! no other package sees it. The program calls each package by one key
//! ([`Package::key`]): the project's name for it, or else that of the first
//! package that leads to it, with `~2` after it when the project has something
//! of that name.
//!
//! # Packages in directories
//!
//! An entry with a `dir` takes the package from the disk, and from the
//! directory of the manifest that writes it. It stands for the package's
//! repository in the whole build when it names that too, and the project's own
//! entry comes before a dependency's. A fetched package names a neighbor in its
//! own repository by a `dir` as well, which is at the same version, and cannot
//! name what is outside the repository.
//!
//! # A workspace
//!
//! The nearest `nomi-workspace.toml` at or above a package says whether the
//! package is in it, and one further up is not asked. A package that the file
//! neither lists nor excludes does not load. The members share one `nomi.lock`,
//! at the workspace's root, so what they ask for has to fit in one build. In
//! all else a member is a project of its own: its names, its entry points and
//! its effects.
//!
//! # A problem in another package
//!
//! The manifest of every package that is reached is held to the whole schema,
//! as the project's own is. A problem there is a [`Problem::Reached`], which
//! leads from the project's entry to the package. Only the commands that edit
//! `[dependencies]` read less of the project's own, so that an error elsewhere
//! in the file is not in the way of an edit.

pub mod cache;
pub mod files;
mod graph;
mod lacks;
pub mod layout;
pub mod lines;
pub mod lock;
pub mod manifest;
pub mod packages;
mod paths;
mod problem;
mod schema;
pub mod version;
pub mod workspace;

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use nomi_locale::Data;

pub use files::Directory;
pub use lacks::{Lacks, Why};
pub use manifest::Manifest;
pub use paths::clean as clean_path;
pub use problem::{listed, Problem, Reached};
pub use version::{Id, Release};
pub use workspace::Workspace;

/// Names the project that a dependency's tool runs in
/// ([`Settings::main_package`]).
pub const MAIN_PACKAGE: &str = "NOMI_MAIN_PACKAGE";

/// What a load depends on beside the project's files.
#[derive(Clone)]
pub struct Settings {
    /// Every locale's data, which a manifest's locales and currencies are held
    /// to. It is asked for only when a manifest lists some.
    pub locales: fn() -> &'static Data,
    /// The release of the running nomi, `v0.2.0`. None for one that is built
    /// from its source, which refuses no package for its age.
    pub release: Option<String>,
    /// The package cache's directory.
    pub cache: Option<PathBuf>,
    /// The directory of the standard library, whose package alone may be named
    /// `std`.
    pub std: Option<PathBuf>,
    /// The project that a dependency's tool runs in, whose packages the tool
    /// is loaded with.
    pub main_package: Option<PathBuf>,
    /// Whether a fetched package is held to `nomi.lock`, and one that the
    /// cache lacks is a problem, as for a command that runs the program. An
    /// editor takes what there is.
    pub is_strict: bool,
    /// The texts that an editor holds, each of which stands before the
    /// disk's.
    pub edited: Arc<BTreeMap<PathBuf, String>>,
}

impl Settings {
    /// The text of a manifest.
    pub fn text(&self, path: &Path) -> io::Result<String> {
        match self.edited.get(path) {
            Some(text) => Ok(text.clone()),
            None => fs::read_to_string(path),
        }
    }

    /// The settings of a command, from the process's environment.
    pub fn of_command(locales: fn() -> &'static Data) -> Settings {
        let main = std::env::var_os(MAIN_PACKAGE);
        Settings {
            locales,
            release: nomi_cache::version::release().map(str::to_string),
            cache: cache::of_user(),
            std: None,
            main_package: main.filter(|x| !x.is_empty()).map(PathBuf::from),
            is_strict: true,
            edited: Arc::default(),
        }
    }
}

/// A package and all it needs.
pub struct Project {
    /// The project's own package, then the ones it needs in the order that
    /// they are found: its own dependencies by name, then theirs.
    pub packages: Vec<Package>,
    /// The packages that the cache does not hold.
    pub missing: Vec<Release>,
    pub workspace: Option<Workspace>,
    settings: Settings,
}

/// A package on the disk.
#[derive(Clone, Debug)]
pub struct Package {
    /// The first name of each of its modules' keys, which no other package of
    /// the program has. The project's own is empty.
    pub key: String,
    pub root: PathBuf,
    /// None for a program with no `nomi.toml`, and for a dependency whose
    /// directory has none, which no import can name.
    pub manifest: Option<Arc<Manifest>>,
    /// Each name that its files import a package by, its own among them, with
    /// the package's key.
    pub names: BTreeMap<String, String>,
    pub origin: Origin,
    /// Whether the project's own manifest names it.
    pub is_direct: bool,
    /// The key of the package whose manifest first led here.
    pub via: String,
}

/// Where a package comes from.
#[derive(Clone, Debug, PartialEq)]
pub enum Origin {
    Own,
    /// A directory that an entry names, with the release that the entry names
    /// too, which can be empty.
    Directory(Release),
    /// A copy in the package cache.
    Fetched(Release),
}

/// What an import's path names.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    /// The package's place in [`Project::packages`].
    pub package: usize,
    /// The path inside the package. It is empty for the package's root
    /// directory.
    pub path: Vec<String>,
    /// Whether the import's first name is a package's.
    pub is_named: bool,
}

impl Project {
    /// Loads the project whose package is at `root`.
    pub fn load(root: &Path, settings: &Settings) -> Result<Project, Problem> {
        let root = paths::absolute(root);
        let manifest = Manifest::load(&root, settings).map_err(of_this_project)?;
        let main = graph::main_package(&root, settings);
        let is_main = main == root;
        let main_manifest = match is_main {
            true => manifest.clone(),
            false => Manifest::load(&main, settings).map_err(of_this_project)?,
        };
        let workspace = Workspace::of(&main, settings)?;
        let graph = match &main_manifest {
            Some(x) => graph::load(&main, x, workspace.as_ref(), settings)?,
            None => graph::Graph::default(),
        };
        if settings.is_strict && !graph.missing.is_empty() {
            return Err(Problem::Other(missing_hint(&graph.missing)));
        }
        Ok(Project {
            packages: packages(own(root, manifest), &graph, is_main),
            missing: graph.missing,
            workspace,
            settings: settings.clone(),
        })
    }

    /// The package at `root` with none of the packages that it needs, for a
    /// project that does not load. It has no manifest when that is what is
    /// wrong.
    pub fn alone(root: &Path, settings: &Settings) -> Project {
        let root = paths::absolute(root);
        let manifest = Manifest::load(&root, settings).ok().flatten();
        let packages = packages(own(root, manifest), &graph::Graph::default(), true);
        Project::of(packages, settings)
    }

    /// The project that has `packages`, its own one first, and lacks none.
    pub fn of(packages: Vec<Package>, settings: &Settings) -> Project {
        Project {
            packages,
            missing: Vec::new(),
            workspace: None,
            settings: settings.clone(),
        }
    }

    /// The project's own package.
    pub fn own(&self) -> &Package {
        &self.packages[0]
    }

    /// The keys of the packages that the project's own manifest names and that
    /// lead to the one with `key`, in order. It leads to itself.
    pub fn through(&self, key: &str) -> Vec<String> {
        let all = self.packages.iter().skip(1);
        graph::through(all.map(|x| (&*x.key, x.is_direct, &x.names)), key)
    }

    /// What `path`, an import in a file of the package at `from`, names. A
    /// first name that is a package's leads into that package, and any other
    /// is a path inside the importing one. None for a path of std, which is
    /// no package on the disk, and for no path at all.
    ///
    /// A package's name alone is the file of that name at its root when there
    /// is one, and else its root directory.
    pub fn target(&self, from: usize, path: &[&str]) -> Option<Target> {
        let (first, rest) = path.split_first()?;
        if *first == "std" {
            return None;
        }
        let owned = |x: &[&str]| x.iter().map(|x| x.to_string()).collect();
        let key = self.packages.get(from)?.names.get(*first);
        let named = key.and_then(|x| self.packages.iter().position(|y| y.key == *x));
        let Some(package) = named else {
            return Some(Target {
                package: from,
                path: owned(path),
                is_named: false,
            });
        };
        let at_root = || self.packages[package].root.join(format!("{first}.nomi"));
        let is_whole = rest.is_empty() && (package == from || at_root().is_file());
        Some(Target {
            package,
            path: owned(if is_whole { path } else { rest }),
            is_named: true,
        })
    }

    /// The key of the module that the target names, `sqlite/pool`.
    pub fn key(&self, target: &Target) -> String {
        let package = Some(&self.packages[target.package].key);
        let names = package.filter(|x| !x.is_empty()).into_iter();
        names
            .chain(&target.path)
            .cloned()
            .collect::<Vec<_>>()
            .join("/")
    }

    /// The file that the target names, when it exists.
    pub fn file(&self, target: &Target) -> Option<PathBuf> {
        let path = target.path.join("/");
        let root = &self.packages[target.package].root;
        let file = root.join(format!("{path}.nomi"));
        (!path.is_empty() && file.is_file()).then_some(file)
    }

    /// What the directory that the target names holds, when it is one.
    pub fn directory(&self, target: &Target) -> Option<Directory> {
        files::directory(&self.packages[target.package].root, &target.path)
    }
}

/// The project's own package, before what it imports by name is known.
fn own(root: PathBuf, manifest: Option<Manifest>) -> Package {
    Package {
        key: String::new(),
        root,
        manifest: manifest.map(Arc::new),
        names: BTreeMap::new(),
        origin: Origin::Own,
        is_direct: false,
        via: String::new(),
    }
}

/// The program's packages. `own` is the graph's main package, or else one of
/// its dependencies, whose tool runs. An entry can name the main package too.
fn packages(mut own: Package, graph: &graph::Graph, is_main: bool) -> Vec<Package> {
    let place = graph::position(graph, &own.root);
    let own_key = place.map_or("", |x| &graph.dependencies[x].key);
    let is_usable = |key: &str| {
        let mut all = graph.dependencies.iter();
        all.any(|x| x.key == *key && x.manifest.is_some())
    };
    let names = |of: &BTreeMap<String, String>| {
        let mut out = of.clone();
        out.retain(|_, key| key.is_empty() || is_usable(key));
        for key in out.values_mut().filter(|x| **x == own_key) {
            key.clear();
        }
        out
    };
    let written = place.filter(|_| !is_main);
    own.names = names(written.map_or(&graph.names, |x| &graph.dependencies[x].names));
    if let Some(manifest) = &own.manifest {
        own.names.insert(manifest.name.clone(), String::new());
    }
    let mut out = vec![own];
    for (i, x) in graph.dependencies.iter().enumerate() {
        let Some(root) = x.root.clone().filter(|_| place != Some(i)) else {
            continue;
        };
        let release = x.release.clone();
        out.push(Package {
            key: x.key.clone(),
            root,
            manifest: x.manifest.clone(),
            names: names(&x.names),
            origin: match x.is_local {
                true => Origin::Directory(release),
                false => Origin::Fetched(release),
            },
            is_direct: x.is_direct,
            via: x.via.clone(),
        });
    }
    out
}

fn of_this_project(mut problem: Problem) -> Problem {
    if let Problem::TooOld { package, .. } = &mut problem {
        package.push_str(" (this project)");
    }
    problem
}

/// What to do about the packages that the cache does not hold.
pub fn missing_hint(missing: &[Release]) -> String {
    let names: Vec<_> = missing.iter().map(Release::to_string).collect();
    match &names[..] {
        [one] => format!("the project needs package {one}, which is not in the package cache; run `nomi fetch` to download it"),
        all => format!("the project needs packages {}, which are not in the package cache; run `nomi fetch` to download them", all.join(", ")),
    }
}
