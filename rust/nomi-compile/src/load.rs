//! Reads a program's files from disk: the file it starts in, and each file
//! that its imports lead to, in its own package and in the ones it depends on
//! (`nomi-project` finds them).

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use nomi_check::arena::FileId;
use nomi_check::source::{
    Entry, EntryKind, Folder, Imports, Locale, Locales, Package, Sources, Stamp,
};
use nomi_project::{files, Manifest, Project, Settings, Target};
use nomi_syntax::ast::{ImportStmt, NodeKind};
use nomi_syntax::diagnostic::Failure;
use nomi_syntax::shape::{cast, walk, Field};
use nomi_syntax::token::Pos;

use crate::std::locale_data;

/// Why a program's files are not read.
pub enum Unread {
    /// The file at the path does not parse.
    Refused(PathBuf, Failure),
    /// The project is not one that loads, or a file is not read.
    Disk(String),
}

impl Unread {
    /// Why, on lines that say where it is.
    pub fn lines(&self) -> String {
        match self {
            Unread::Refused(path, why) => {
                let why = why.clone().at(Pos::default());
                crate::in_lines(&shown(path), why.pos, &why.message, &why.hints)
            }
            Unread::Disk(why) => why.clone(),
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
}

/// How a program is read.
pub struct Reading<'r> {
    pub settings: Settings,
    /// The directory above which no package's root is looked for.
    pub bound: Option<&'r Path>,
    /// The text of a source file, which an editor can hold and not the disk.
    pub text: &'r dyn Fn(&Path) -> io::Result<String>,
}

/// `path` as a message spells it: from the working directory when it is below
/// that, and else as it is.
pub fn shown(path: &Path) -> String {
    let here = std::env::current_dir().unwrap_or_default();
    let path = match path.strip_prefix(here) {
        Ok(below) if below.as_os_str().is_empty() => Path::new("."),
        Ok(below) => below,
        Err(_) => path,
    };
    path.display().to_string()
}

/// The module of std that the file at `path` is, when it is in the sources
/// that this binary was built from or in the directory `NOMI_STD_PATH` names.
/// Its text is the one in the binary.
pub fn module_at(path: &Path) -> Option<String> {
    let path = path.canonicalize().ok()?;
    let named = std::env::var_os("NOMI_STD_PATH").map(PathBuf::from);
    let own = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../std");
    let std = named.filter(|x| x.is_dir()).unwrap_or(own);
    let below = path.strip_prefix(std.canonicalize().ok()?).ok()?;
    let below = below.to_str()?.strip_suffix(".nomi")?;
    Some(format!("std/{below}"))
}

/// The directory that a relative path is under in the tests of `file`: its
/// package's root, or its own directory.
pub fn test_directory(file: &Path) -> PathBuf {
    let is_root = |x: &&Path| x.join(nomi_project::manifest::FILE).is_file();
    let own = file.parent().unwrap_or(Path::new(""));
    own.ancestors().find(is_root).unwrap_or(own).to_path_buf()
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
    }
}

/// Reads the program that starts in the file at `entry`, and adds it to `std`.
pub fn program(std: &Sources, entry: &Path) -> Result<Loaded, Unread> {
    let reading = Reading {
        settings: Settings::of_command(locale_data),
        bound: None,
        text: &|path| fs::read_to_string(path),
    };
    starting_in(std, &files::whole(entry), &reading)
}

/// Reads the program that starts in the file `entry`, a path from the root of
/// its file system, and adds it to `std`.
pub fn starting_in(std: &Sources, entry: &Path, reading: &Reading) -> Result<Loaded, Unread> {
    let root = files::root_of(entry, reading.bound);
    let project = Project::load(&root, &reading.settings).map_err(of_project)?;
    let module = entry.with_extension("");
    let module = module.strip_prefix(&root).unwrap_or(&module);
    let module = module.iter().map(|x| x.to_string_lossy().into_owned());
    let find = |project: &Project, target: &Target| project.file(target);
    let start = (module.collect(), entry.to_path_buf());
    reached(std, project, start, reading.text, &find, &Sources::add)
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
}

/// Reads such a program, and adds it to `std`. A file that has syntax errors
/// is read past them.
pub fn held(std: &Sources, of: Held) -> Result<Loaded, Unread> {
    let settings = Settings::of_command(locale_data);
    let mut project = Project::load(of.root, &settings).map_err(of_project)?;
    let own = &mut project.packages[0];
    if let Some(manifest) = of.manifest {
        own.names.insert(manifest.name.clone(), String::new());
        own.manifest = Some(Arc::new(manifest));
    }
    let root = own.root.clone();
    let at = |module: &str| root.join(format!("{module}.nomi"));
    let texts = of.files.iter().map(|(module, text)| (at(module), text));
    let texts: BTreeMap<PathBuf, &String> = texts.collect();
    let text = |path: &Path| match texts.get(path) {
        Some(text) => Ok(text.to_string()),
        None => fs::read_to_string(path),
    };
    let find = |project: &Project, target: &Target| {
        let held = Some(at(&target.path.join("/")));
        let held = held.filter(|x| target.package == 0 && texts.contains_key(x));
        held.or_else(|| project.file(target))
    };
    let module = of.entry.split('/').map(String::from).collect();
    let start = (module, at(of.entry));
    let add = |to: &mut Sources, package: &str, module: &str, text: &str| {
        Ok(to.add_broken(package, module, text))
    };
    reached(std, project, start, &text, &find, &add)
}

fn of_project(why: nomi_project::Problem) -> Unread {
    Unread::Disk(why.to_string())
}

/// Puts a package's module in the sources, by its text.
type Add<'a> = dyn Fn(&mut Sources, &str, &str, &str) -> Result<FileId, Failure> + 'a;

/// The files of `project` that the one `start` names leads to, each found with
/// `find`, read with `text` and put beside `std` with `add`.
fn reached(
    std: &Sources,
    project: Project,
    start: (Vec<String>, PathBuf),
    text: &dyn Fn(&Path) -> io::Result<String>,
    find: &dyn Fn(&Project, &Target) -> Option<PathBuf>,
    add: &Add,
) -> Result<Loaded, Unread> {
    let root = project.own().root.clone();
    let mut sources = std.clone();
    let mut paths = BTreeMap::new();
    let mut read = vec![Vec::new(); project.packages.len()];
    let mut seen = HashSet::new();
    let (path, entry) = start;
    let start = Target {
        package: 0,
        path,
        is_named: false,
    };
    let mut work = vec![(start, entry)];
    while let Some((target, path)) = work.pop() {
        let module = project.key(&target);
        if !seen.insert(module.clone()) {
            continue;
        }
        let text = text(&path).map_err(|e| disk(&path, e))?;
        let key = &project.packages[target.package].key;
        let added = add(&mut sources, key, &module, &text);
        let file = added.map_err(|why| Unread::Refused(path.clone(), why))?;
        sources.entry.get_or_insert(file);
        paths.insert(file, path);
        read[target.package].push(file);
        work.extend(imported(&sources, file, &project, target.package, find));
    }
    let manifest = project.own().manifest.clone();
    describe(&mut sources, project, &read);
    Ok(Loaded {
        sources,
        paths,
        manifest,
        root,
    })
}

fn disk(path: &Path, why: io::Error) -> Unread {
    Unread::Disk(format!("{}: {why}", path.display()))
}

/// The files that the imports of `file`, in the package at `from`, lead to:
/// what each path names, and what is used below the name it binds. A path's
/// last names can be declarations of the module that the ones before them
/// name.
fn imported(
    sources: &Sources,
    file: FileId,
    project: &Project,
    from: usize,
    find: &dyn Fn(&Project, &Target) -> Option<PathBuf>,
) -> Vec<(Target, PathBuf)> {
    let mut out = Vec::new();
    for node in &sources[file].tree {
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
            let named = |path: &[&str]| {
                let target = project.target(from, path)?;
                let file = find(project, &target)?;
                Some((target, file))
            };
            let least = (import.file_segments as usize).max(1);
            out.extend((least..=names.len()).rev().find_map(|n| named(&names[..n])));
            for used in &import.path_uses {
                let below = [&names[..], &used.split("::").collect::<Vec<_>>()].concat();
                out.extend(named(&below));
            }
            true
        });
    }
    out
}

/// Says what each package of `project` is, whose files are the ones at its
/// place in `files`, and how their imports are read, and adds their catalogs.
pub fn describe(sources: &mut Sources, project: Project, files: &[Vec<FileId>]) {
    let own = &project.own().root;
    for (package, files) in project.packages.iter().zip(files) {
        describe_package(sources, package, files);
        if package.root.starts_with(own) {
            sources.hold(&package.key);
        }
    }
    sources.read_imports(Arc::new(Targets(project)));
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
}

fn describe_package(sources: &mut Sources, of: &nomi_project::Package, files: &[FileId]) {
    let (package, root, manifest) = (&*of.key, &of.root, of.manifest.as_deref());
    let locales = manifest.map(locales).unwrap_or_default();
    for &file in files {
        for locale in &locales.listed {
            let module = &sources[file].module;
            let module = module.strip_prefix(package).unwrap_or(module);
            let module = module.trim_start_matches('/');
            let path = root.join(&*locales.dir).join(&*locale.tag);
            if let Ok(text) = fs::read_to_string(path.join(format!("{module}.toml"))) {
                sources.add_catalog(file, &locale.tag, &text);
            }
        }
    }
    let of = Package {
        name: manifest.map_or("", |x| &x.name).into(),
        locales,
        files: Some(Arc::new(Disk(root.clone()))),
    };
    sources.describe(package, of);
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

/// A package's directory.
struct Disk(PathBuf);

impl Folder for Disk {
    fn entries(&self, path: &str) -> Option<Vec<Entry>> {
        let mut out = Vec::new();
        for entry in fs::read_dir(self.0.join(path)).ok()? {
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

    fn stamp(&self, path: &str) -> Result<Stamp, String> {
        let held = fs::read(self.0.join(path)).map_err(|x| x.to_string())?;
        let sum = nomi_crypto::sha256(&held)
            .into_iter()
            .map(|x| format!("{x:02x}"));
        Ok(Stamp {
            size: held.len() as u64,
            sum: sum.collect::<String>().into(),
        })
    }

    fn source(&self, path: &str) -> String {
        self.0.join(path).display().to_string()
    }
}
