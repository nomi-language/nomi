//! Reads a program's files from disk: the file it starts in, and each file
//! that its imports lead to, in its own package and in the ones it depends on
//! (`nomi-project` finds them).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, OnceLock, PoisonError};

use nomi_cache::hex;
use nomi_check::arena::FileId;
use nomi_check::diagnostic::Fix;
use nomi_check::render::{self, Report};
use nomi_check::source::{
    Entry, EntryKind, Folder, Imports, Lacks, Locale, Locales, Need, Package, Sources, Stamp,
    Unread as UnreadCatalog, Why,
};
pub use nomi_project::files::{shown, slashed};
use nomi_project::manifest::Requirement;
use nomi_project::workspace::Workspace;
use nomi_project::{files, Manifest, Origin, Problem, Project, Settings, Target};
use nomi_syntax::ast::{ImportStmt, Node, NodeKind};
use nomi_syntax::diagnostic::ParseError;
use nomi_syntax::lexer::lex;
use nomi_syntax::parser::{parse_all, parse_resilient, parse_sound};
use nomi_syntax::shape::{cast, walk, Field};
use nomi_syntax::token::Pos;
use nomi_text::quote::quote;

use crate::effects::fix_of;
use crate::std::locale_data;

/// Puts what the project at a root needs in the package cache.
type Fetch = Box<dyn Fn(&Path) -> Result<(), Problem> + Send + Sync>;

static FETCH: OnceLock<Fetch> = OnceLock::new();

/// Has `fetch` run for the root of each project before the project is loaded,
/// once in this process. Without one, a package that the cache lacks is a
/// problem of the project, as it is in an editor. The first one stays.
pub fn fetch_with(fetch: Fetch) {
    let _ = FETCH.set(fetch);
}

/// The project at `root`, whose packages are fetched when there is what does
/// that. A problem of its own manifest comes first, since a fetch names no
/// line of one.
pub fn project(root: &Path, settings: &Settings) -> Result<Project, Problem> {
    static FETCHED: Mutex<BTreeMap<PathBuf, Result<(), Problem>>> = Mutex::new(BTreeMap::new());
    if let Some(fetch) = FETCH.get() {
        if Manifest::load(root, settings)?.is_some() {
            let mut fetched = FETCHED.lock().unwrap_or_else(PoisonError::into_inner);
            let done = fetched.entry(root.to_path_buf());
            done.or_insert_with(|| fetch(root)).clone()?;
        }
    }
    Project::load(root, settings)
}

/// The root of the package that the one at `root` calls `name`.
pub fn package_root(
    root: &Path,
    name: &str,
    settings: &Settings,
) -> Result<Option<PathBuf>, String> {
    let own = Manifest::load(root, settings);
    if own.is_ok_and(|x| x.is_some_and(|x| x.name == name)) {
        return Ok(Some(root.to_path_buf()));
    }
    let project = project(root, settings).map_err(|why| why.to_string())?;
    let key = project.own().names.get(name).filter(|x| !x.is_empty());
    let found = key.and_then(|x| project.packages.iter().find(|y| y.key == *x));
    Ok(found.map(|x| x.root.clone()))
}

/// Why a program's files are not read.
pub enum Unread {
    /// What is wrong with the text of a file, the first of them at the path.
    Refused(PathBuf, Vec<Report>),
    /// The project is not one that loads: why, and the error in the manifest
    /// that says it.
    Project(String, Box<Report>),
    /// A file is not read.
    Disk(String),
}

impl Unread {
    /// Why, on lines that say where it is.
    pub fn lines(&self) -> String {
        match self {
            Unread::Refused(_, all) => crate::lines(all),
            Unread::Project(why, _) | Unread::Disk(why) => why.clone(),
        }
    }
}

/// A program's files, with std's.
pub struct Loaded {
    pub sources: Sources,
    /// Where each file that is not std's was read from.
    pub paths: BTreeMap<FileId, PathBuf>,
    /// The directory of its own package.
    pub root: PathBuf,
    /// The manifest of its own package, when that has one.
    pub manifest: Option<Arc<Manifest>>,
    /// The files that the imports of each file lead to.
    pub follows: BTreeMap<FileId, Vec<PathBuf>>,
    pub basis: Arc<Basis>,
}

impl Loaded {
    /// The files of a program that starts in `entry`, one of these.
    pub fn reached(&self, entry: FileId) -> BTreeSet<FileId> {
        let ids: HashMap<&PathBuf, FileId> = self.paths.iter().map(|x| (x.1, *x.0)).collect();
        let (mut out, mut work) = (BTreeSet::from([entry]), vec![entry]);
        while let Some(file) = work.pop() {
            let next = self.follows.get(&file).into_iter().flatten();
            for &next in next.filter_map(|x| ids.get(x)) {
                if out.insert(next) {
                    work.push(next);
                }
            }
        }
        out
    }
}

/// How a program is read.
pub struct Reading<'r> {
    pub settings: Settings,
    /// The directory above which no package's root is looked for.
    pub bound: Option<&'r Path>,
    /// The text of a source file or of a catalog, which an editor can hold and
    /// not the disk.
    pub text: &'r dyn Fn(&Path) -> io::Result<String>,
    /// Whether a file that does not parse is read, for what the parser
    /// recovers of it. `Source::errors` has why.
    pub takes_broken: bool,
    /// The files of an earlier read. One whose text is the same is not parsed
    /// again.
    pub kept: Option<&'r Sources>,
}

impl Reading<'_> {
    /// As a command reads one.
    fn of_disk() -> Reading<'static> {
        Reading {
            settings: Settings::of_command(locale_data),
            bound: None,
            text: &|path| fs::read_to_string(path),
            takes_broken: false,
            kept: None,
        }
    }
}

/// The module of std that the file at `path` is, when it is in the sources
/// that this binary was built from or in the directory `NOMI_STD_PATH` names.
/// Its text is the one in the binary.
pub fn module_at(path: &Path) -> Option<String> {
    let path = files::real(path).ok()?;
    let named = std::env::var_os("NOMI_STD_PATH").map(PathBuf::from);
    let own = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../std");
    let std = named.filter(|x| x.is_dir()).unwrap_or(own);
    let below = path.strip_prefix(files::real(&std).ok()?).ok()?;
    let below = slashed(below);
    Some(format!("std/{}", below.strip_suffix(".nomi")?))
}

/// The directory that a relative path is under in the tests of `file`: its
/// package's root, or its own directory.
pub fn test_directory(file: &Path) -> PathBuf {
    let own = file.parent().unwrap_or(Path::new(""));
    files::package_above(own).unwrap_or(own).to_path_buf()
}

/// The program that is the module `module` of std, whose tests are run.
pub fn std_module(std: &Sources, module: &str) -> Loaded {
    let mut sources = std.clone();
    sources.entry = sources.find(module);
    Loaded {
        sources,
        paths: BTreeMap::new(),
        root: PathBuf::new(),
        manifest: None,
        follows: BTreeMap::new(),
        basis: Arc::default(),
    }
}

/// Reads the program that starts in the file at `entry`, and adds it to `std`.
/// What is wrong with the project is an error in the manifest that says it.
///
/// The programs of a run share their files, so one that this process has read
/// before is not parsed again while its text is the same.
pub fn program(std: &Sources, entry: &Path) -> Result<Loaded, Unread> {
    static READ: LazyLock<Mutex<Sources>> = LazyLock::new(Mutex::default);
    let read = || READ.lock().unwrap_or_else(PoisonError::into_inner);
    let entry = files::whole(entry);
    let before = read().clone();
    let reading = Reading {
        kept: Some(&before),
        ..Reading::of_disk()
    };
    let mut loaded = starting_in(std, std::slice::from_ref(&entry), &reading)?;
    loaded.sources.takes_part_of_std = true;
    let mut all = read();
    for &file in loaded.paths.keys() {
        let new = &loaded.sources[file];
        let old = all.find(&new.module).map(|x| &all[x]);
        if old.is_none_or(|x| x.package != new.package || x.text != new.text) {
            all.add_kept(&loaded.sources, &new.package, &new.module, &new.text);
        }
    }
    drop(all);
    Ok(loaded)
}

/// Reads the program that starts in the files `entries` of one package, each a
/// path from the root of its file system, and adds it to `std`. The first is
/// the one that a run starts in.
pub fn starting_in(
    std: &Sources,
    entries: &[PathBuf],
    reading: &Reading,
) -> Result<Loaded, Unread> {
    let walk = Walk::new(entries, reading).map_err(|why| {
        let entry = entries.first().map_or(Path::new(""), |x| x);
        let report = of_project(entry, &why, reading);
        Unread::Project(why.to_string(), Box::new(report))
    })?;
    read(std, walk, reading)
}

/// Reads the program that starts in the file at `entry` as far as its own
/// package goes, and adds it to `std`. For a project that does not load, of
/// which an editor still offers what there is.
pub fn alone(std: &Sources, entry: &Path, reading: &Reading) -> Result<Loaded, Unread> {
    let root = files::root_of(entry, reading.bound);
    let project = Project::alone(&root, &reading.settings);
    read(
        std,
        Walk::of(project, root, &[entry.to_path_buf()]),
        reading,
    )
}

/// A program with files that are not on the disk.
pub struct Held<'h> {
    /// The directory that its imports are found from.
    pub root: &'h Path,
    /// The module it starts in, which is one of `files`.
    pub entry: &'h str,
    /// The text of each module, which stands before a file on the disk.
    pub files: &'h BTreeMap<String, String>,
    /// What stands in the place of the manifest at `root`.
    pub manifest: Option<Manifest>,
    /// Whether a file that has syntax errors is read past them.
    pub takes_broken: bool,
}

/// Reads such a program, and adds it to `std`.
pub fn held(std: &Sources, of: Held) -> Result<Loaded, Unread> {
    let settings = Settings::of_command(locale_data);
    let project = project(of.root, &settings);
    let mut project = project.map_err(|why| Unread::Disk(why.to_string()))?;
    let own = &mut project.packages[0];
    if let Some(manifest) = of.manifest {
        own.names.insert(manifest.name.clone(), String::new());
        own.manifest = Some(Arc::new(manifest));
    }
    let root = own.root.clone();
    let at = |module: &str| root.join(format!("{module}.nomi"));
    let texts = of.files.iter().map(|(module, text)| (at(module), text));
    let texts: BTreeMap<PathBuf, &String> = texts.collect();
    let reading = Reading {
        settings,
        bound: None,
        text: &|path| match texts.get(path) {
            Some(text) => Ok(text.to_string()),
            None => fs::read_to_string(path),
        },
        takes_broken: of.takes_broken,
        kept: None,
    };
    let mut walk = Walk::of(project, root.clone(), &[at(of.entry)]);
    walk.held = texts.keys().cloned().collect();
    read(std, walk, &reading)
}

/// The files that the program in `entry` loads beside it, as far as its
/// project and its text can be read. One that none of its text can be read of is
/// among them, and so is each catalog that a file may have, which need not be
/// there.
pub fn beside(entry: &Path) -> Vec<PathBuf> {
    let reading = Reading::of_disk();
    let Ok(mut walk) = Walk::new(&[entry.to_path_buf()], &reading) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    while let Some(next) = walk.next() {
        let Ok(text) = (reading.text)(&next.path) else {
            continue;
        };
        let nodes = parse_sound(&lex(text.as_bytes()));
        walk.follow(&nodes, next.package);
        let package = &walk.project.packages[next.package];
        if let Some(manifest) = package.manifest.as_deref() {
            let locales = locales(manifest);
            let catalog = |x: &Locale| catalog(package, &locales, x, &next.module);
            out.extend(locales.listed.iter().map(catalog));
        }
        if next.path != entry {
            out.push(next.path);
        }
    }
    out
}

/// The files of a program, each once, from the one it starts in.
struct Walk {
    project: Project,
    root: PathBuf,
    /// The files that stand before the disk's ([`Held`]).
    held: HashSet<PathBuf>,
    seen: HashSet<String>,
    work: Vec<(Target, PathBuf)>,
}

/// A file that a walk comes to.
struct Next {
    /// Its package's place in the project.
    package: usize,
    module: String,
    path: PathBuf,
}

impl Walk {
    fn new(entries: &[PathBuf], reading: &Reading) -> Result<Walk, Problem> {
        let first = entries.first().map_or(Path::new(""), |x| x);
        let root = files::root_of(first, reading.bound);
        let project = project(&root, &reading.settings)?;
        Ok(Walk::of(project, root, entries))
    }

    fn of(project: Project, root: PathBuf, entries: &[PathBuf]) -> Walk {
        let start = |entry: &PathBuf| {
            let module = entry.with_extension("");
            let module = module.strip_prefix(&root).unwrap_or(&module);
            let module = module.iter().map(|x| x.to_string_lossy().into_owned());
            let start = Target {
                package: 0,
                path: module.collect(),
                is_named: false,
            };
            (start, entry.clone())
        };
        // The last of the work is done first.
        let work = entries.iter().rev().map(start).collect();
        Walk {
            project,
            root,
            held: HashSet::new(),
            seen: HashSet::new(),
            work,
        }
    }

    fn next(&mut self) -> Option<Next> {
        while let Some((target, path)) = self.work.pop() {
            let module = self.project.key(&target);
            if self.seen.insert(module.clone()) {
                return Some(Next {
                    package: target.package,
                    module,
                    path,
                });
            }
        }
        None
    }

    /// Goes on to what the imports of a file in `package` lead to, and says
    /// which files those are.
    fn follow(&mut self, tree: &[Node], package: usize) -> Vec<PathBuf> {
        let found = imported(tree, package, &self.project, &|x| self.file(x));
        let paths = found.iter().map(|x| x.1.clone()).collect();
        self.work.extend(found);
        paths
    }

    fn file(&self, target: &Target) -> Option<PathBuf> {
        let held = self.root.join(target.path.join("/") + ".nomi");
        match target.package == 0 && self.held.contains(&held) {
            true => Some(held),
            false => self.project.file(target),
        }
    }
}

fn read(std: &Sources, mut walk: Walk, reading: &Reading) -> Result<Loaded, Unread> {
    let mut sources = std.clone();
    let mut paths = BTreeMap::new();
    let mut follows = BTreeMap::new();
    let mut read = vec![Vec::new(); walk.project.packages.len()];
    // The errors of the files that do not parse. The entry's are said alone.
    let mut refused = BTreeMap::new();
    while let Some(next) = walk.next() {
        let text = (reading.text)(&next.path).map_err(|e| disk(&next.path, e))?;
        let key = &walk.project.packages[next.package].key;
        let kept = reading.kept;
        let kept = kept.and_then(|x| sources.add_kept(x, key, &next.module, &text));
        let added = kept.map_or_else(|| sources.add(key, &next.module, &text), Ok);
        let file = match added {
            Ok(file) => file,
            Err(_) if reading.takes_broken => sources.add_broken(key, &next.module, &text),
            Err(why) if sources.entry.is_none() => {
                let all = every_error(&text, why.at(Pos::default()));
                let all = of_syntax(&next.path, &text, &all);
                return Err(Unread::Refused(next.path, all));
            }
            Err(why) => {
                let mut found = parse_resilient(&lex(text.as_bytes()));
                if found.errors.is_empty() {
                    found.errors.push(why.at(Pos::default()));
                }
                walk.follow(&found.nodes, next.package);
                let all = of_syntax(&next.path, &text, &found.errors);
                refused.insert(next.path, all);
                continue;
            }
        };
        sources.entry.get_or_insert(file);
        follows.insert(file, walk.follow(&sources[file].tree, next.package));
        paths.insert(file, next.path);
        read[next.package].push(file);
    }
    if let Some(first) = refused.keys().next().cloned() {
        let all = refused.into_values().flatten().collect();
        return Err(Unread::Refused(first, all));
    }
    let Walk { project, root, .. } = walk;
    let manifest = project.own().manifest.clone();
    let basis = describe(&mut sources, project, &read, reading.text);
    Ok(Loaded {
        sources,
        paths,
        manifest,
        root,
        follows,
        basis,
    })
}

fn of_syntax(path: &Path, text: &str, all: &[ParseError]) -> Vec<Report> {
    let path = slashed(path);
    let all = all.iter();
    all.map(|x| Report::of_syntax(&path, text, x)).collect()
}

/// The errors of a text that does not parse, in the order they are in. The one
/// it is refused with, `first`, stands for its line unless the parser finds it
/// again when it goes on.
pub(crate) fn every_error(text: &str, first: ParseError) -> Vec<ParseError> {
    let mut all = parse_all(&lex(text.as_bytes())).err().unwrap_or_default();
    if !all.iter().any(|x| x.repeats(&first)) {
        all.retain(|x| x.pos.line != first.pos.line);
        all.push(first);
    }
    all.sort_by_key(|x| x.pos);
    all
}

/// The error of a program in `entry` whose project does not load, over the
/// line that says it. One that is in no file is at the start of the entry.
fn of_project(entry: &Path, why: &Problem, reading: &Reading) -> Report {
    let mut places = why.places(&reading.settings).into_iter();
    let line_of = |path: &Path, line: Option<u32>| {
        let text = reading.settings.text(path).unwrap_or_default();
        let at = line.and_then(|line| {
            let held = text.split('\n').nth((line as usize).checked_sub(1)?)?;
            let held = held.trim_end_matches([' ', '\t', '\r']);
            let start = held.len() - held.trim_start_matches([' ', '\t']).len();
            Some(match start == held.len() {
                true => (Pos::new(line, 1), Pos::default()),
                false => {
                    let col = |at: usize| Pos::new(line, at as u32 + 1);
                    (col(start), col(held.len()))
                }
            })
        });
        let (start, end) = at.unwrap_or((Pos::new(1, 1), Pos::default()));
        (text, start, end)
    };
    let mut report = match places.next() {
        None => {
            let text = (reading.text)(entry).unwrap_or_default();
            let path = slashed(entry);
            Report::new(&path, &text, Pos::new(1, 1), why.to_string())
        }
        Some(x) => {
            let (text, start, end) = line_of(&x.path, x.line);
            let path = slashed(&x.path);
            let mut report = Report::new(&path, &text, start, x.message);
            // One that no line says ends as the token at the start does.
            if end != Pos::default() {
                report.end = end;
            }
            report
        }
    };
    report.related = places
        .map(|x| {
            let (_, pos, end) = line_of(&x.path, x.line);
            render::Place {
                path: slashed(&x.path),
                pos,
                end,
                message: x.message,
            }
        })
        .collect();
    report.code = "manifest";
    let mut problem = why;
    while let Problem::Reached(x) = problem {
        problem = &x.problem;
    }
    if let Problem::TooOld {
        package,
        needs,
        running,
        ..
    } = problem
    {
        report.code = "nomi-version";
        report.args = vec![package.clone(), needs.clone(), running.clone()];
    }
    if let Problem::Unlisted {
        workspace, entry, ..
    } = problem
    {
        report.fix = listing(workspace, entry, &reading.settings);
    }
    report
}

/// The fix that has the file `workspace` list the package at `entry`.
fn listing(workspace: &Path, entry: &str, settings: &Settings) -> Option<Fix> {
    let text = settings.text(workspace).ok()?;
    let with = Workspace::with_member(workspace, &text, entry).ok()?;
    let entry = quote(entry.as_bytes());
    let title = format!("Add {entry} to the workspace's members");
    let fix = nomi_effects::Fix::between(workspace, &title, &text, &with)?;
    Some(fix_of(&fix))
}

fn disk(path: &Path, why: io::Error) -> Unread {
    Unread::Disk(format!("{}: {why}", slashed(path)))
}

/// The files, each found with `file`, that the imports in `tree`, a file of
/// the package at `from`, lead to: what each path names, and what is used below the name it binds. A path's
/// last names can be declarations of the module that the ones before them
/// name.
fn imported(
    tree: &[Node],
    from: usize,
    project: &Project,
    file: &dyn Fn(&Target) -> Option<PathBuf>,
) -> Vec<(Target, PathBuf)> {
    let mut out = Vec::new();
    for node in tree {
        walk(node.view(), &mut |_, shape| {
            let Some(import) = cast::<ImportStmt>(shape) else {
                return true;
            };
            let names = import.module_path.iter().map(|node| match &node.kind {
                NodeKind::Ident(x) => &*x.name,
                NodeKind::TypeIdent(x) => &*x.name,
                _ => "",
            });
            let names: Vec<&str> = names.collect();
            let find = |path: &[&str]| {
                let target = project.target(from, path)?;
                let file = file(&target)?;
                Some((target, file))
            };
            let least = (import.file_segments as usize).max(1);
            out.extend((least..=names.len()).rev().find_map(|n| find(&names[..n])));
            for used in &import.path_uses {
                let below = [&names[..], &used.split("::").collect::<Vec<_>>()].concat();
                out.extend(find(&below));
            }
            true
        });
    }
    out
}

/// Says what each package of `project` is, whose files are the ones at its
/// place in `files`, and how their imports are read, and adds their catalogs,
/// which `text` reads. Answers what a check of them depends on beside these.
pub fn describe(
    sources: &mut Sources,
    project: Project,
    files: &[Vec<FileId>],
    text: &dyn Fn(&Path) -> io::Result<String>,
) -> Arc<Basis> {
    let own = &project.own().root;
    let basis = Arc::new(Basis {
        packages: project.packages.clone(),
        asked: Asked::default(),
    });
    for (package, files) in project.packages.iter().zip(files) {
        describe_package(sources, package, files, &basis, text);
        if package.root.starts_with(own) {
            sources.hold(&package.key);
        }
    }
    sources.read_imports(Arc::new(Targets(project)));
    basis
}

/// The checker reads an import's path as [`Project::target`] does.
struct Targets(Project);

impl Imports for Targets {
    fn target(&self, package: &str, path: &[&str]) -> Option<(&str, usize)> {
        let packages = &self.0.packages;
        let from = packages.iter().position(|x| x.key == package)?;
        let target = self.0.target(from, path)?;
        let names = path.len().checked_sub(target.path.len())?;
        let is_named = target.is_named;
        is_named.then(|| (&*packages[target.package].key, names))
    }

    fn lacks(&self, package: &str, name: &str) -> Lacks {
        let packages = &self.0.packages;
        let Some(from) = packages.iter().position(|x| x.key == package) else {
            return Lacks::default();
        };
        let found = self.0.lacks(from, name);
        Lacks {
            why: found.why.map(|x| Why {
                text: x.text,
                help: x.help,
                is_listed: x.is_listed,
            }),
            to_fetch: found.to_fetch,
        }
    }
}

fn describe_package(
    sources: &mut Sources,
    of: &nomi_project::Package,
    files: &[FileId],
    basis: &Arc<Basis>,
    text: &dyn Fn(&Path) -> io::Result<String>,
) {
    let (package, root, manifest) = (&*of.key, &of.root, of.manifest.as_deref());
    let locales = manifest.map(locales).unwrap_or_default();
    for &file in files {
        for locale in &locales.listed {
            let path = catalog(of, &locales, locale, &sources[file].module);
            if let Ok(text) = text(&path) {
                sources.add_catalog(file, &locale.tag, &text);
            }
        }
    }
    let disk = Disk::new(root.clone(), basis);
    let unread = match manifest.is_some() {
        true => unread(&disk, &locales, text),
        false => Vec::new(),
    };
    let of = Package {
        name: manifest.map_or("", |x| &x.name).into(),
        root: slashed(root).into(),
        locales,
        unread,
        files: Some(Arc::new(disk)),
        fetched: matches!(of.origin, Origin::Fetched(_)),
        needs: { manifest.iter() }
            .flat_map(|x| x.dependencies.iter().map(need))
            .collect(),
    };
    sources.describe(package, of);
}

/// Where the translations to `locale` of the module `module` of the package `of`
/// are.
fn catalog(
    of: &nomi_project::Package,
    locales: &Locales,
    locale: &Locale,
    module: &str,
) -> PathBuf {
    let module = module.strip_prefix(&*of.key).unwrap_or(module);
    let module = module.trim_start_matches('/');
    let dir = of.root.join(&*locales.dir).join(&*locale.tag);
    dir.join(format!("{module}.toml"))
}

/// The catalogs of a package that no Nomi file reads, in the order of their
/// paths: those of a locale that it does not list, and those at the path of a
/// file that it does not have.
fn unread(
    disk: &Disk,
    locales: &Locales,
    text: &dyn Fn(&Path) -> io::Result<String>,
) -> Vec<UnreadCatalog> {
    let is_listed = |tag: &str| locales.listed.iter().any(|x| *x.tag == *tag);
    let below = |dir: &str| {
        let all = disk.entries(dir).unwrap_or_default().into_iter();
        all.filter(|x| !x.name.starts_with('.'))
    };
    let is_directory = |x: &Entry| x.kind == EntryKind::Directory;
    // What each directory of Nomi files that a catalog could be for holds.
    let mut beside: HashMap<String, HashSet<Box<str>>> = HashMap::new();
    let mut out = Vec::new();
    for locale in below(&locales.dir).filter(is_directory) {
        // Each directory's path below the locale's, with a `/` after it.
        let mut work = vec![String::new()];
        while let Some(inside) = work.pop() {
            let dir = format!("{}/{}/{inside}", locales.dir, locale.name);
            for x in below(dir.trim_end_matches('/')) {
                if is_directory(&x) {
                    work.push(format!("{inside}{}/", x.name));
                    continue;
                }
                let Some(name) = x.name.strip_suffix(".toml") else {
                    continue;
                };
                let source = format!("{name}.nomi");
                if is_listed(&locale.name) {
                    let held = beside.entry(inside.clone()).or_insert_with(|| {
                        let dir = inside.trim_end_matches('/');
                        let all = below(if dir.is_empty() { "." } else { dir });
                        all.map(|x| x.name).collect()
                    });
                    if held.contains(&*source) {
                        continue;
                    }
                }
                let path = format!("{dir}{}", x.name);
                out.push(UnreadCatalog {
                    text: text(&disk.root.join(&path)).unwrap_or_default().into(),
                    locale: locale.name.clone(),
                    source: format!("{inside}{source}").into(),
                    path: path.into(),
                });
            }
        }
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

/// What an entry of `[dependencies]` names, and where it is from.
fn need(of: &Requirement) -> (Box<str>, Need) {
    let (from, version) = match &*of.dir {
        "" => (of.id.to_string(), &*of.version),
        dir => (dir.to_string(), ""),
    };
    let need = Need {
        from: from.into(),
        version: version.into(),
    };
    ((&*of.name).into(), need)
}

/// The locales that the checker reads a package's phrases in.
fn locales(manifest: &Manifest) -> Locales {
    let mut out = Locales {
        source: (&*manifest.source_locale).into(),
        language: nomi_phrase::language_name(&manifest.source_locale).into(),
        listed: Vec::new(),
        dir: (&*manifest.catalogs).into(),
    };
    let whole = manifest.locales.iter().flatten().map(|tag| (tag, false));
    let partial = manifest.partial_locales.iter().map(|tag| (tag, true));
    for (tag, partial) in whole.chain(partial) {
        if *tag == manifest.source_locale {
            continue;
        }
        let data = locale_data();
        let above = nomi_locale::locale_fallbacks(data, tag).into_iter();
        out.listed.push(Locale {
            partial,
            above: above.filter(|x| x != tag).map(String::into).collect(),
            gendered: !nomi_locale::grammar(data, tag).genders.is_empty(),
            tag: (&**tag).into(),
        });
    }
    out
}

/// Says that the program's own package, which has no manifest, is in `root`.
pub(crate) fn describe_own(sources: &mut Sources, root: PathBuf) {
    let of = Package {
        root: slashed(&root).into(),
        files: Some(Arc::new(Disk::new(root, &Arc::default()))),
        ..Package::default()
    };
    sources.describe("", of);
}

/// What a check of a program depends on beside the text of its files.
#[derive(Default)]
pub struct Basis {
    /// Its own package, and each that it needs.
    pub packages: Vec<nomi_project::Package>,
    pub asked: Asked,
}

/// What the checker has asked of the directories of a program's packages, each
/// with a sum of the answer.
#[derive(Default)]
pub struct Asked(Mutex<BTreeMap<(Question, PathBuf), String>>);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Question {
    /// What the directory at a path holds.
    Entries,
    /// What the file at a path holds.
    Stamp,
}

impl Question {
    /// A sum of the answer that the disk has now.
    pub fn answer(self, path: &Path) -> String {
        match self {
            Question::Entries => sum_of_entries(&entries(path)),
            Question::Stamp => sum_of_stamp(&stamp(path)),
        }
    }
}

impl Asked {
    /// Each question so far, in order, with the sum of what was answered.
    pub fn all(&self) -> Vec<(Question, PathBuf, String)> {
        let all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let all = all.iter();
        all.map(|((of, path), sum)| (*of, path.clone(), sum.clone()))
            .collect()
    }

    fn note(&self, of: Question, path: PathBuf, sum: impl FnOnce() -> String) {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.entry((of, path)).or_insert_with(sum);
    }
}

fn sum_of_entries(all: &Option<Vec<Entry>>) -> String {
    let all = all.as_ref().map(|all| {
        let all = all.iter().map(|x| (&x.name, x.kind));
        all.collect::<Vec<_>>()
    });
    hex(&nomi_crypto::sha256(format!("{all:?}").as_bytes()))
}

fn sum_of_stamp(of: &Result<Stamp, String>) -> String {
    match of {
        Ok(of) => of.sum.to_string(),
        Err(why) => hex(&nomi_crypto::sha256(why.as_bytes())),
    }
}

/// A package's directory.
struct Disk {
    root: PathBuf,
    basis: Arc<Basis>,
}

impl Disk {
    fn new(root: PathBuf, basis: &Arc<Basis>) -> Disk {
        let basis = basis.clone();
        Disk { root, basis }
    }
}

impl Folder for Disk {
    fn entries(&self, path: &str) -> Option<Vec<Entry>> {
        let path = self.root.join(path);
        let out = entries(&path);
        let asked = &self.basis.asked;
        asked.note(Question::Entries, path, || sum_of_entries(&out));
        out
    }

    fn stamp(&self, path: &str) -> Result<Stamp, String> {
        let path = self.root.join(path);
        let out = stamp(&path);
        let asked = &self.basis.asked;
        asked.note(Question::Stamp, path, || sum_of_stamp(&out));
        out
    }

    fn source(&self, path: &str) -> String {
        slashed(&self.root.join(path))
    }
}

fn entries(dir: &Path) -> Option<Vec<Entry>> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).ok()? {
        let entry = entry.ok()?;
        let kind = entry.file_type().ok()?;
        let kind = match () {
            () if kind.is_symlink() => EntryKind::Link,
            () if kind.is_dir() => EntryKind::Directory,
            () if kind.is_file() => EntryKind::File,
            () => EntryKind::Other,
        };
        let name = entry.file_name().to_str()?.into();
        out.push(Entry { name, kind });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Some(out)
}

fn stamp(file: &Path) -> Result<Stamp, String> {
    let held = fs::read(file).map_err(|x| x.to_string())?;
    Ok(Stamp {
        size: held.len() as u64,
        sum: hex(&nomi_crypto::sha256(&held)).into(),
    })
}
