//! The program's parsed files.
//!
//! A [`Sources`] is made once and then only read. Every table the checker
//! fills names syntax by a file and a node's id, and a stage that needs the
//! syntax itself walks the tree here.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::ops::Deref;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};

use nomi_locale::Data;
use nomi_phrase::Catalog;
use nomi_syntax::ast::{Head, Node, NodeKind, Span, Spread, TaggedString};
use nomi_syntax::diagnostic::{Failure, ParseError};
use nomi_syntax::lexer::lex;
use nomi_syntax::parser::{parse_file, parse_resilient, Recovered};
use nomi_syntax::token::{Pos, Token, TokenKind};

use crate::arena::{Arena, FileId, Id};
use crate::diagnostic::Missing;
use crate::program::Program;
use crate::table::{HashMap, HashSet};

/// A module's file.
pub struct Source {
    /// The module's key, `std/jobs/testing`: its path from the package's
    /// root with the package's name before it.
    pub module: Box<str>,
    /// The package the module belongs to. The program's own has no name here:
    /// [`Sources::describe`] gives the one its messages say.
    pub package: Box<str>,
    pub text: Cow<'static, str>,
    /// What the parser read, without what it passed over at an error.
    pub tree: Tree,
    /// What the parser refuses.
    pub errors: Vec<ParseError>,
    /// The declarations that the parser passed over a part of.
    pub damaged: Vec<Span>,
    /// Where each line of the text starts, once one is asked for.
    starts: OnceLock<Vec<usize>>,
}

/// The declarations of a file. Those of a module of std are parsed when
/// something first goes over them, once for all the threads and all the clones
/// of its [`Sources`] that do.
pub struct Tree {
    nodes: OnceLock<Vec<Node>>,
    /// The name and the text of a module of std.
    unread: Option<(&'static str, &'static str)>,
}

impl Deref for Tree {
    type Target = Vec<Node>;

    /// # Panics
    ///
    /// On a module of std that does not parse. They are in the binary, and a
    /// test of nomi-compile holds each to parse.
    fn deref(&self) -> &Vec<Node> {
        self.nodes.get_or_init(|| {
            let (module, text) = self.unread.unwrap_or_default();
            match whole(text) {
                Ok(read) => read.nodes,
                Err(why) => panic!("{module} does not parse: {why}"),
            }
        })
    }
}

impl<'a> IntoIterator for &'a Tree {
    type Item = &'a Node;
    type IntoIter = std::slice::Iter<'a, Node>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

/// What the parser reads of a text that has no syntax errors.
fn whole(text: &str) -> Result<Recovered, Failure> {
    whole_importing(text, &[])
}

/// [`whole`], with `imports` before the text, each the path of one. They have
/// the places past the end of the text's first line, so every line and column
/// of the text keeps its number.
fn whole_importing(text: &str, imports: &[String]) -> Result<Recovered, Failure> {
    let mut past = text.lines().next().map_or(0, str::len);
    let lines = imports.iter().map(|path| {
        let line = format!("{:past$} import {path}\n", "");
        past = line.len();
        line
    });
    let lines: Vec<String> = lines.collect();
    let before = lines.iter().flat_map(|x| lex(x.as_bytes()));
    let mut tokens: Vec<Token> = before.filter(|x| !x.is(TokenKind::Eof)).collect();
    tokens.extend(lex(text.as_bytes()));
    Ok(Recovered {
        nodes: parse_file(&tokens)?.nodes,
        errors: Vec::new(),
        damaged: Vec::new(),
    })
}

impl Source {
    fn new(package: &str, module: &str, text: &str, read: Recovered) -> Source {
        Source {
            module: module.into(),
            package: package.into(),
            text: Cow::Owned(text.into()),
            tree: Tree {
                nodes: OnceLock::from(read.nodes),
                unread: None,
            },
            errors: read.errors,
            damaged: read.damaged,
            starts: OnceLock::new(),
        }
    }

    /// A module of std, which is not parsed yet.
    fn unread(module: &'static str, text: &'static str) -> Source {
        Source {
            module: module.into(),
            package: "std".into(),
            text: Cow::Borrowed(text),
            tree: Tree {
                nodes: OnceLock::new(),
                unread: Some((module, text)),
            },
            errors: Vec::new(),
            damaged: Vec::new(),
            starts: OnceLock::new(),
        }
    }

    /// The line `n` of the text, from 1, without its line feed.
    pub fn line(&self, n: u32) -> Option<&str> {
        let starts = self.starts.get_or_init(|| {
            let feeds = self.text.match_indices('\n').map(|x| x.0 + 1);
            std::iter::once(0).chain(feeds).collect()
        });
        let n = n as usize;
        let start = *starts.get(n.checked_sub(1)?)?;
        let end = starts.get(n).map_or(self.text.len(), |x| x - 1);
        self.text.get(start..end)
    }

    /// Whether `pos` is in a declaration that is only partly read. A problem
    /// there says what the parser missed, and nothing of the text.
    pub fn is_damaged(&self, pos: Pos) -> bool {
        let mut damaged = self.damaged.iter();
        damaged.any(|x| x.start <= pos && pos <= x.end)
    }

    /// The text that the expression `node` was read from, on one line.
    pub(crate) fn written(&self, node: &Node) -> String {
        let first = first_of(node);
        let start = match &first.kind {
            NodeKind::TaggedString(x) => tag_at(first, x),
            _ => first.head.pos,
        };
        let text = self.between(start, node.head.span.end);
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// The rule of a type, as it is written. One of more than one line is on
    /// one, without the `end` of a lambda of one expression, when it still
    /// parses there.
    pub(crate) fn rule(&self, rule: &Node) -> String {
        let written = self.between(starts_at(rule), rule.head.span.end);
        if !written.contains('\n') {
            return written;
        }
        let words: Vec<&str> = written.split_whitespace().collect();
        let mut joined = words.join(" ");
        if matches!(&rule.kind, NodeKind::Lambda(x) if x.body.kind.stmts.len() == 1) {
            joined = joined.strip_suffix(" end").unwrap_or(&joined).to_string();
        }
        if parse_file(&lex(format!("rule = {joined}\n").as_bytes())).is_ok() {
            return joined;
        }
        let depth = |line: &str| line.len() - line.trim_start().len();
        let last = written.lines().last().map_or(0, depth);
        let lines = written.lines();
        let lines = lines.map(|x| x.get(last.min(depth(x))..).unwrap_or_default());
        lines.collect::<Vec<_>>().join("\n")
    }

    /// The text from `start` to `end`.
    pub(crate) fn between(&self, start: Pos, end: Pos) -> String {
        let mut out = String::new();
        let lines = self.text.split_inclusive('\n').enumerate();
        for (i, line) in lines.skip(start.line.max(1) as usize - 1) {
            let at = i as u32 + 1;
            if at > end.line {
                break;
            }
            let from = match at == start.line {
                true => (start.col as usize).saturating_sub(1),
                false => 0,
            };
            let to = match at == end.line {
                true => (end.col as usize).saturating_sub(1),
                false => line.len(),
            };
            out.push_str(line.get(from..to).unwrap_or_default());
        }
        out
    }

    /// The module's last segment, which names the module in its own file.
    pub fn short_name(&self) -> &str {
        self.module.rsplit('/').next().unwrap_or_default()
    }

    /// The file's own name, `testing.nomi`.
    pub fn file_name(&self) -> String {
        format!("{}.nomi", self.short_name())
    }
}

/// The files of a package, which an `embed` names. A path is from the
/// package's root, with `/` between its names, and the root is `.`.
pub trait Folder: Send + Sync {
    /// What the directory `path` holds, by name. None when `path` is none, or
    /// cannot be read.
    fn entries(&self, path: &str) -> Option<Vec<Entry>>;
    /// What the contents of the file `path` are, or why they cannot be read.
    fn stamp(&self, path: &str) -> Result<Stamp, String>;
    /// Where a program that runs reads the file `path` from.
    fn source(&self, path: &str) -> String;
}

pub struct Entry {
    pub name: Box<str>,
    pub kind: EntryKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    File,
    Directory,
    /// A symbolic link, whatever it leads to.
    Link,
    Other,
}

pub struct Stamp {
    pub size: u64,
    /// The SHA-256 of the contents, in hex.
    pub sum: Box<str>,
}

/// How the path of an import is read, which the program's loader decides.
pub trait Imports: Send + Sync {
    /// The package that `path`, of an import in a file of `package`, names,
    /// and how many of its first names are not of the path below that
    /// package's root: none when the package's name alone is a file's there.
    /// None for a path that names no package and stays in its own.
    ///
    /// Paths of std, and those in its files, are not asked for.
    fn target(&self, package: &str, path: &[&str]) -> Option<(&str, usize)>;

    /// What the project does not have for an import in a file of `package`
    /// whose first name is `name`, and that names no file.
    fn lacks(&self, package: &str, name: &str) -> Lacks;
}

/// What a project does not have for an import that names no file.
#[derive(Default)]
pub struct Lacks {
    /// Why, and what to do about it. With `is_listed` the project's manifest
    /// names the package, and else the import can mean a file as well.
    pub why: Option<Why>,
    /// What to do about the packages that are to be downloaded, one of which the
    /// import can mean.
    pub to_fetch: Option<String>,
}

pub struct Why {
    pub text: String,
    pub help: String,
    pub is_listed: bool,
}

/// What the caller knows of a package.
#[derive(Clone, Default)]
pub struct Package {
    /// What its manifest calls it. Empty when it has none.
    pub name: Box<str>,
    /// The directory it is, which names one that has no manifest. Empty when
    /// it is on no disk.
    pub root: Box<str>,
    /// What its manifest says.
    pub locales: Locales,
    /// The catalogs in its directory of them that no file's phrases are read
    /// from, by their paths.
    pub unread: Vec<Unread>,
    /// Absent when it has none, as a text that is on no disk.
    pub files: Option<Arc<dyn Folder>>,
    /// Whether it is a copy in the package cache.
    pub fetched: bool,
    /// The packages that its manifest names, by the name that its files import
    /// each by.
    pub needs: BTreeMap<Box<str>, Need>,
}

/// Where a package's manifest takes another from.
#[derive(Clone)]
pub struct Need {
    /// The directory as it is written there, or the repository.
    pub from: Box<str>,
    /// Empty for a directory.
    pub version: Box<str>,
}

/// The locales a package's phrases and nouns are read in.
#[derive(Clone)]
pub struct Locales {
    /// The one its declarations are written in.
    pub source: Box<str>,
    /// The English name of that one's language.
    pub language: Box<str>,
    /// The others, which each have a catalog for each file.
    pub listed: Vec<Locale>,
    /// Where the catalogs are, from the package's root.
    pub dir: Box<str>,
}

#[derive(Clone)]
pub struct Locale {
    pub tag: Box<str>,
    /// Whether a phrase may be left without a translation.
    pub partial: bool,
    /// The locales whose texts it shows where it has none, the nearest first.
    pub above: Vec<Box<str>>,
    /// Whether the language's nouns have a gender.
    pub gendered: bool,
}

impl Locales {
    /// Whether `locale` shows the text of a locale above it where it has none.
    /// `is_translated` is of a locale that has one.
    pub fn falls_back(&self, locale: &Locale, is_translated: impl Fn(&str) -> bool) -> bool {
        let is_held = |tag: &str| {
            let mut listed = self.listed.iter();
            listed.any(|x| *x.tag == *tag && !x.partial) && is_translated(tag)
        };
        let mut above = locale.above.iter();
        above.any(|x| *x == self.source || is_held(x))
    }
}

/// A catalog for a locale that the package does not list, or for a Nomi file
/// that it does not have.
#[derive(Clone)]
pub struct Unread {
    /// The directory it is in, which is named as a locale.
    pub locale: Box<str>,
    /// Where it is, from the package's root.
    pub path: Box<str>,
    /// The Nomi file at its own path, from there too.
    pub source: Box<str>,
    pub text: Box<str>,
}

/// A catalog, and the text it is read from.
struct Translations {
    catalog: Catalog,
    text: Box<str>,
}

impl Default for Locales {
    fn default() -> Self {
        Locales {
            source: "en".into(),
            language: "English".into(),
            listed: Vec::new(),
            dir: "locales".into(),
        }
    }
}

/// What the next input of a session has of the ones before it.
pub(crate) struct Session {
    pub names: Vec<Box<str>>,
    boot: Option<Box<str>>,
}

/// What checks found of the declarations of std's files, for the checks of the
/// clones of the [`Sources`] that has only those.
struct Kept {
    std: Sources,
    /// What the imports of each file lead to.
    leads: Vec<OnceLock<Vec<FileId>>>,
    /// By the files that a program has.
    checks: Mutex<HashMap<Box<[FileId]>, Arc<Program>>>,
}

/// The files that [`Sources::follow`] goes over.
#[derive(Default)]
struct Work {
    waiting: Vec<FileId>,
    seen: HashSet<FileId>,
    /// How many are gone over now, each of which may lead to more.
    open: usize,
}

impl Work {
    fn add(&mut self, files: impl IntoIterator<Item = FileId>) {
        let new = files.into_iter().filter(|&x| self.seen.insert(x));
        self.waiting.extend(new);
    }
}

/// [`Work`] that several threads do.
#[derive(Default)]
struct Shared {
    work: Mutex<Work>,
    changed: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Work> {
        self.work.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The next file, or None when there are no more.
    fn take(&self) -> Option<FileId> {
        let mut work = self.lock();
        while work.waiting.is_empty() && work.open > 0 {
            let changed = self.changed.wait(work);
            work = changed.unwrap_or_else(PoisonError::into_inner);
        }
        let file = work.waiting.pop()?;
        work.open += 1;
        Some(file)
    }
}

/// Ends a file that a thread took, also when the thread panics: the others
/// would wait for it.
struct Ends<'s>(&'s Shared);

impl Drop for Ends<'_> {
    fn drop(&mut self) {
        self.0.lock().open -= 1;
        self.0.changed.notify_all();
    }
}

/// Whether nothing wants a check any more.
pub type Stop = Arc<dyn Fn() -> bool + Send + Sync>;

/// The files, which a clone shares: a program's own are added to a clone of
/// std's.
#[derive(Clone, Default)]
pub struct Sources {
    files: Arena<FileId, Arc<Source>>,
    modules: HashMap<Box<str>, FileId>,
    packages: HashMap<Box<str>, Package>,
    /// Absent for a program of one package that never says its own name.
    imports: Option<Arc<dyn Imports>>,
    /// The translations of a file for a locale.
    catalogs: HashMap<(FileId, Box<str>), Arc<Translations>>,
    /// The packages in the program's own directory, beside its own.
    held: HashSet<Box<str>>,
    /// What reads what is known of every locale.
    pub(crate) locale_data: Option<fn() -> &'static Data>,
    /// What is kept of the checks of the first files, all of them std's.
    kept: Option<Arc<Kept>>,
    pub(crate) session: Option<Arc<Session>>,
    /// The file a run starts at.
    pub entry: Option<FileId>,
    /// Asked between the files of a check. Once it says yes the check ends,
    /// and the `Program` that it gives has only a part.
    pub stop: Option<Stop>,
    /// Whether the program has only the modules of std that it reaches. The
    /// others are not parsed, and the tables of its check have nothing of them.
    /// What reads the whole of std, as an editor does, has every one. What is
    /// said of the program is the same either way.
    pub takes_part_of_std: bool,
    /// Whether the program is a text that is in no directory.
    pub is_loose: bool,
}

impl Sources {
    /// Has the checks of the clones of these keep what they find of the files'
    /// declarations, and go on from there. Only files of std are kept so, since
    /// they name no others. Gives whether they are.
    pub fn keep_checked(&mut self) -> bool {
        let is_std = self.ids().all(|x| self.is_std(x));
        self.kept = is_std.then(|| {
            Arc::new(Kept {
                std: self.clone(),
                leads: self.ids().map(|_| OnceLock::new()).collect(),
                checks: Mutex::default(),
            })
        });
        is_std
    }

    /// What is kept of a check of the declarations of `files`, which are std's,
    /// in order. The first program that has just those has them checked. None
    /// when nothing is kept, or when one of the files is wrong: a check says all
    /// that is wrong.
    pub(crate) fn checked(&self, files: &[FileId]) -> Option<Arc<Program>> {
        let kept = self.kept.as_ref()?;
        let mut checks = kept.checks.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(found) = checks.get(files) {
            return Some(found.clone());
        }
        let program = crate::stages(
            &kept.std,
            (files, HashSet::default()),
            None,
            |_| Vec::new(),
            false,
        );
        let program = Arc::new(program);
        if !program.diagnostics.is_empty() {
            return None;
        }
        checks.insert(files.into(), program.clone());
        Some(program)
    }

    /// What is known of every locale, when something has said how to read it.
    pub fn locale_data(&self) -> Option<&'static Data> {
        self.locale_data.map(|x| x())
    }

    /// The file `id`, which another can hold on to.
    pub fn shared(&self, id: FileId) -> Arc<Source> {
        self.files[id].clone()
    }

    pub(crate) fn is_stopped(&self) -> bool {
        self.stop.as_ref().is_some_and(|x| x())
    }

    /// [`Sources::add`] of a file that `from` has, which shares its tree. None
    /// when the text there is another or does not parse, and for a file of std,
    /// since a new one drops what is kept of std's check.
    pub fn add_kept(
        &mut self,
        from: &Sources,
        package: &str,
        module: &str,
        text: &str,
    ) -> Option<FileId> {
        let kept = &from.files[from.find(module)?];
        let is_same = &*kept.package == package && &*kept.text == text;
        if !is_same || package == "std" || !kept.errors.is_empty() {
            return None;
        }
        let id = self.files.push(kept.clone());
        self.modules.insert(module.into(), id);
        Some(id)
    }

    /// Parses `text` and adds it as `module` of `package`, or answers its
    /// first error.
    pub fn add(&mut self, package: &str, module: &str, text: &str) -> Result<FileId, Failure> {
        let read = whole(text)?;
        Ok(self.put(package, module, text, read))
    }

    /// Has `file` hold `text`, as [`Sources::add`] parses it, in the place of
    /// its own. It keeps its id, its module, its package and its catalogs. On
    /// an error it is as it was.
    pub fn replace(&mut self, file: FileId, text: &str) -> Result<(), Failure> {
        self.replace_importing(file, text, &[])
    }

    /// [`Sources::replace`], where the file also has `imports`, each a path
    /// such as `shapes.Point`, that are not in its text. The text keeps its
    /// places.
    pub fn replace_importing(
        &mut self,
        file: FileId,
        text: &str,
        imports: &[String],
    ) -> Result<(), Failure> {
        let read = whole_importing(text, imports)?;
        let (package, module) = (self[file].package.clone(), self[file].module.clone());
        if &*package == "std" {
            self.kept = None;
        }
        self.files[file] = Arc::new(Source::new(&package, &module, text, read));
        Ok(())
    }

    /// Adds modules of std, each with its text. One is parsed when something
    /// first asks for its tree.
    pub fn add_std(&mut self, modules: &[(&'static str, &'static str)]) {
        for (module, text) in modules {
            self.push(Source::unread(module, text));
        }
    }

    /// `files` and each file that `next` leads to from them. Those that are not
    /// parsed yet are asked of on as many threads as the machine runs at once.
    pub(crate) fn follow(
        &self,
        files: impl IntoIterator<Item = FileId>,
        next: impl Fn(FileId) -> Vec<FileId> + Sync,
    ) -> HashSet<FileId> {
        let mut work = Work::default();
        work.add(files);
        let mut unread = Vec::new();
        while let Some(file) = work.waiting.pop() {
            match self[file].tree.nodes.get() {
                Some(_) => work.add(next(file)),
                None => unread.push(file),
            }
        }
        if unread.is_empty() {
            return work.seen;
        }
        work.waiting = unread;
        let shared = Shared::default();
        *shared.lock() = work;
        let go_on = || {
            while let Some(file) = shared.take() {
                let ends = Ends(&shared);
                let found = next(file);
                shared.lock().add(found);
                drop(ends);
            }
        };
        let threads = std::thread::available_parallelism().map_or(1, usize::from);
        std::thread::scope(|scope| {
            for _ in 1..threads {
                // This thread does what no other one is there for.
                let thread = std::thread::Builder::new();
                if thread.spawn_scoped(scope, go_on).is_err() {
                    break;
                }
            }
            go_on();
        });
        let seen = std::mem::take(&mut shared.lock().seen);
        seen
    }

    /// Parses those of `files` that nothing has asked for yet.
    pub(crate) fn parse(&self, files: &[FileId]) {
        self.follow(files.iter().copied(), |file| {
            let _ = &*self[file].tree;
            Vec::new()
        });
    }

    /// What `find` finds that the imports of `file`, one of std's, lead to. It
    /// is found once for all the clones of the kept files.
    pub(crate) fn leads(&self, file: FileId, find: impl Fn() -> Vec<FileId>) -> Vec<FileId> {
        let kept = self.kept.as_ref().and_then(|x| x.leads.get(file.index()));
        kept.map_or_else(&find, |x| x.get_or_init(&find).clone())
    }

    /// [`Sources::add`] for a text that may have syntax errors, as one that is
    /// being typed. The file has them in `Source::errors`, and what the parser
    /// read beside them is checked.
    pub fn add_broken(&mut self, package: &str, module: &str, text: &str) -> FileId {
        let read = parse_resilient(&lex(text.as_bytes()));
        self.put(package, module, text, read)
    }

    fn put(&mut self, package: &str, module: &str, text: &str, read: Recovered) -> FileId {
        self.push(Source::new(package, module, text, read))
    }

    fn push(&mut self, source: Source) -> FileId {
        if &*source.package == "std" {
            self.kept = None;
        }
        let module = source.module.clone();
        let id = self.files.push(Arc::new(source));
        self.modules.insert(module, id);
        id
    }

    /// Says what the package that [`Sources::add`] was given as `package` is.
    pub fn describe(&mut self, package: &str, of: Package) {
        self.packages.insert(package.into(), of);
    }

    /// Says how the program's imports are read.
    pub fn read_imports(&mut self, imports: Arc<dyn Imports>) {
        self.imports = Some(imports);
    }

    /// Adds `text`, the catalog of `file` for `locale`.
    pub fn add_catalog(&mut self, file: FileId, locale: &str, text: &str) {
        let catalog = Arc::new(Translations {
            catalog: Catalog::read(text),
            text: text.into(),
        });
        self.catalogs.insert((file, locale.into()), catalog);
    }

    /// Says that `package` is in the program's own directory, so that what is
    /// said of the program's files beside its errors is said of its files too.
    pub fn hold(&mut self, package: &str) {
        self.held.insert(package.into());
    }

    /// Says that the program's own files are the inputs of a session, which
    /// read to whoever writes them as one file. Each sees what is private to
    /// another and what is inside its opaque types, and may give functions and
    /// derives to a type that another declares. An import of one may go
    /// unused. `names` are those in scope for the next input, which its file
    /// imports only as far as it says them: a hint offers them all. `boot` is
    /// the module of the file whose `boot` it runs under when it has none.
    /// What is found is of the entry alone, since each earlier input was
    /// checked as one.
    pub fn read_as_one(&mut self, names: Vec<Box<str>>, boot: Option<&str>) {
        let boot = boot.map(Box::from);
        self.session = Some(Arc::new(Session { names, boot }));
    }

    /// The file whose `boot` the entry of a session runs under when it has
    /// none.
    pub(crate) fn session_boot(&self) -> Option<FileId> {
        let boot = self.session.as_ref()?.boot.as_ref()?;
        self.ids().find(|&x| self[x].module == *boot)
    }

    /// Whether `a` and `b` are one file to whoever writes them.
    pub(crate) fn are_one(&self, a: FileId, b: FileId) -> bool {
        a == b || self.session.is_some() && !self.is_std(a) && !self.is_std(b)
    }

    /// Whether `file` is in the program's own directory.
    pub(crate) fn is_held(&self, file: FileId) -> bool {
        let package = &self[file].package;
        package.is_empty() || self.held.contains(package)
    }

    /// Gives what is known of every locale: its plural rules, and the genders
    /// and the cases of its nouns. What the texts of phrases, nouns and
    /// catalogs say is checked only with it, and nothing else asks for it.
    pub fn set_locale_data(&mut self, data: fn() -> &'static Data) {
        self.locale_data = Some(data);
    }

    /// Whether `file` is one of the standard library's.
    pub fn is_std(&self, file: FileId) -> bool {
        &*self[file].package == "std"
    }

    /// What is known of the package `file` is in.
    pub fn package(&self, file: FileId) -> Option<&Package> {
        self.packages.get(&self[file].package)
    }

    /// The entries of the catalog of `file` for `locale`.
    pub fn catalog(&self, file: FileId, locale: &str) -> Option<&Catalog> {
        self.catalogs
            .get(&(file, locale.into()))
            .map(|x| &x.catalog)
    }

    /// The text of the catalog of `file` for `locale`.
    pub fn catalog_text(&self, file: FileId, locale: &str) -> Option<&str> {
        self.catalogs.get(&(file, locale.into())).map(|x| &*x.text)
    }

    /// The text of the catalog at `path` from the root of the package that
    /// `file` is in: one of `file`, or one that nothing reads.
    pub fn catalog_at(&self, file: FileId, path: &str) -> Option<&str> {
        let package = self.package(file)?;
        let mut listed = package.locales.listed.iter();
        let own = listed.find(|x| self.catalog_path(file, &x.tag) == path);
        if let Some(locale) = own {
            return self.catalog_text(file, &locale.tag);
        }
        let mut unread = package.unread.iter();
        unread.find(|x| &*x.path == path).map(|x| &*x.text)
    }

    /// Where the catalog of `file` for `locale` is, from the package's root.
    pub fn catalog_path(&self, file: FileId, locale: &str) -> String {
        let english = Locales::default();
        let locales = self.package(file).map_or(&english, |x| &x.locales);
        format!("{}/{locale}/{}.toml", locales.dir, self.in_package(file))
    }

    /// Where `file` is, from its package's root and without its extension.
    pub(crate) fn in_package(&self, file: FileId) -> &str {
        let file = &self[file];
        let inside = file.module.strip_prefix(&*file.package);
        inside.unwrap_or(&file.module).trim_start_matches('/')
    }

    pub fn ids(&self) -> impl Iterator<Item = FileId> {
        self.files.ids()
    }

    pub fn find(&self, module: &str) -> Option<FileId> {
        self.modules.get(module).copied()
    }

    /// The file `path` names in an import in `from`.
    pub fn import(&self, from: FileId, path: &[&str]) -> Option<FileId> {
        match self.reach(from, path) {
            Reached::File(file) => Some(file),
            _ => None,
        }
    }

    /// What `path` names in an import in `from`. A package's name alone is
    /// the file of that name at its root, or else the root.
    pub fn reach(&self, from: FileId, path: &[&str]) -> Reached {
        let own = &*self[from].package;
        let led = self.led(from, path);
        if led.below.is_empty() {
            return Reached::Directory(Missing::Root);
        }
        let lacks = match led.package {
            "std" => Missing::Std,
            package if package != own => Missing::Dependency,
            _ if led.below.len() < path.len() => Missing::Own,
            _ => Missing::Program,
        };
        match self.below(led.package, led.below, lacks) {
            // The own package's name, and no file.
            Reached::Nothing(Missing::Program) if led.is_named => Reached::Directory(lacks),
            found => found,
        }
    }

    /// Where `path`, of an import in `from`, leads. The files of std name no
    /// package but std.
    fn led<'p>(&'p self, from: FileId, path: &'p [&'p str]) -> Led<'p> {
        let own = &*self[from].package;
        let of_std = path.first() == Some(&"std");
        let target = match &self.imports {
            _ if of_std => Some(("std", 1)),
            Some(imports) if own != "std" => imports.target(own, path),
            _ => None,
        };
        let (package, names) = target.unwrap_or((own, 0));
        Led {
            package,
            below: path.get(names..).unwrap_or_default(),
            inside: path
                .get(usize::from(target.is_some())..)
                .unwrap_or_default(),
            is_named: target.is_some(),
        }
    }

    /// The file or the directory at `path` below the root of `package`, or
    /// `lacks`.
    fn below(&self, package: &str, path: &[&str], lacks: Missing) -> Reached {
        if let Some(file) = self.module(package, path) {
            return Reached::File(file);
        }
        match self.directory(package, path) {
            Some(Directory::Own) => Reached::Directory(lacks),
            Some(Directory::Package) => Reached::Nothing(Missing::Package),
            None => Reached::Nothing(lacks),
        }
    }

    /// The file at `path` below the root of `package`.
    fn module(&self, package: &str, path: &[&str]) -> Option<FileId> {
        let found = self.find(&key(package, path));
        found.filter(|x| &*self[*x].package == package)
    }

    /// The directory at `path` below the root of `package`: one on disk, or
    /// one that a file of the program is in.
    fn directory(&self, package: &str, path: &[&str]) -> Option<Directory> {
        if path.is_empty() {
            return Some(Directory::Own);
        }
        let folder = self.packages.get(package).and_then(|x| x.files.as_ref());
        if let Some(entries) = folder.and_then(|x| x.entries(&path.join("/"))) {
            let is_package = entries.iter().any(|x| &*x.name == "nomi.toml");
            return Some(match is_package {
                true => Directory::Package,
                false => Directory::Own,
            });
        }
        let key = key(package, path);
        let known = self.modules.iter().any(|(module, file)| {
            let below = module.strip_prefix(&key);
            below.is_some_and(|x| x.starts_with('/')) && &*self[*file].package == package
        });
        known.then_some(Directory::Own)
    }

    /// What the directory that `path` names in an import in `from` holds that
    /// an import can name. Nothing when it is none.
    pub fn listing(&self, from: FileId, path: &[&str]) -> Listing {
        let led = self.led(from, path);
        let (package, below) = (led.package, led.inside);
        let folder = self.packages.get(package).and_then(|x| x.files.as_ref());
        let mut out = Listing::default();
        if let Some(folder) = folder {
            for x in folder.entries(&below.join("/")).unwrap_or_default() {
                let mut all = below.to_vec();
                all.push(&x.name);
                match (x.kind, x.name.strip_suffix(".nomi")) {
                    (EntryKind::Directory, _) => {
                        let is_own = self.directory(package, &all) == Some(Directory::Own);
                        if is_own && !x.name.starts_with('.') {
                            out.directories.push(x.name);
                        }
                    }
                    (_, Some(name)) => out.files.push(name.into()),
                    _ => {}
                }
            }
        } else {
            let inside = key(package, below) + "/";
            for (module, file) in &self.modules {
                let name = module.strip_prefix(&*inside);
                let Some(name) = name.filter(|_| &*self[*file].package == package) else {
                    continue;
                };
                match name.split_once('/') {
                    Some((name, _)) => out.directories.push(name.into()),
                    None => out.files.push(name.into()),
                }
            }
        }
        for names in [&mut out.files, &mut out.directories] {
            names.sort_unstable();
            names.dedup();
        }
        out
    }

    /// The package that the first name of `path`, of an import in `from`,
    /// names. None for a file or a directory of the own package.
    pub fn package_named<'p>(&'p self, from: FileId, path: &'p [&'p str]) -> Option<&'p str> {
        let led = self.led(from, path);
        led.is_named.then_some(led.package)
    }

    /// [`Imports::lacks`], for an import in `from`.
    pub(crate) fn lacks(&self, from: FileId, name: &str) -> Lacks {
        let imports = self.imports.as_ref();
        let found = imports.map(|x| x.lacks(&self[from].package, name));
        found.unwrap_or_default()
    }

    /// What leads from the directory of `from` to the one that `path`, of an
    /// import there, names a file of: `../views/`, or nothing for the same one.
    /// None when `from` is in no directory, as what is typed in a session is.
    pub(crate) fn way_to(&self, from: FileId, path: &[&str]) -> Option<String> {
        if self.is_loose || self.session.is_some() {
            return None;
        }
        let of = &self[from];
        let below = of.module.strip_prefix(&*of.package).unwrap_or(&of.module);
        let mut here: Vec<&str> = below.split('/').filter(|x| !x.is_empty()).collect();
        here.pop();
        let there = self.below_root(from, path);
        let there = &there[..there.len().saturating_sub(1)];
        let both = here.iter().zip(there).take_while(|(x, y)| x == y).count();
        let up = here[both..].iter().map(|_| "..");
        let names = up.chain(there[both..].iter().copied());
        Some(names.map(|x| format!("{x}/")).collect())
    }

    /// What follows the name of a package in `path`, of an import in `from`.
    pub(crate) fn below_root<'p>(&'p self, from: FileId, path: &'p [&'p str]) -> &'p [&'p str] {
        self.led(from, path).inside
    }

    /// Whether `path`, of an import in `from`, is a directory's, beside a
    /// file of its name or not.
    pub(crate) fn is_directory(&self, from: FileId, path: &[&str]) -> bool {
        let led = self.led(from, path);
        self.directory(led.package, led.inside) == Some(Directory::Own)
    }

    /// The directory above what `path` names in an import in `from` that is
    /// another package's root, from the root of the package the path leads
    /// into.
    pub(crate) fn passes(&self, from: FileId, path: &[&str]) -> Option<String> {
        let led = self.led(from, path);
        let mut above = (1..led.inside.len()).map(|n| &led.inside[..n]);
        let found = above.find(|x| self.directory(led.package, x) == Some(Directory::Package));
        found.map(|x| x.join("/"))
    }
}

/// Where the path of an import leads.
struct Led<'p> {
    package: &'p str,
    /// The path of the file below the package's root.
    below: &'p [&'p str],
    /// The path of the directory below it, which is the root itself for a
    /// package's name alone.
    inside: &'p [&'p str],
    /// Whether its first name is a package's.
    is_named: bool,
}

/// The names in a directory that an import can name, in order.
#[derive(Default)]
pub struct Listing {
    /// Its Nomi files, without their extension.
    pub files: Vec<Box<str>>,
    /// The directories that are no package's root.
    pub directories: Vec<Box<str>>,
}

/// Whose a directory is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Directory {
    Own,
    /// Another package's root.
    Package,
}

/// The key of the module at `path` below the root of `package`.
fn key(package: &str, path: &[&str]) -> String {
    let rest = path.join("/");
    match package {
        "" => rest,
        _ => format!("{package}/{rest}"),
    }
}

/// What the path of an import names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reached {
    File(FileId),
    /// A directory with no file of its name beside it, and what an import
    /// that needs a file lacks.
    Directory(Missing),
    Nothing(Missing),
}

impl std::ops::Index<FileId> for Sources {
    type Output = Source;
    fn index(&self, id: FileId) -> &Source {
        &self.files[id]
    }
}

/// What a problem is said of: all of a node, or the token that starts at a
/// place, whose end is found when the problems are put in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Extent {
    pub start: Pos,
    pub end: Pos,
}

impl From<Pos> for Extent {
    fn from(start: Pos) -> Extent {
        let end = Pos::default();
        Extent { start, end }
    }
}

impl Extent {
    /// The name `name`, which starts at `pos`.
    pub(crate) fn of_name(pos: Pos, name: &str) -> Extent {
        Extent {
            start: pos,
            end: pos.right(name.len()),
        }
    }
}

impl From<&Head> for Extent {
    fn from(head: &Head) -> Extent {
        Extent {
            start: head.pos,
            end: head.span.end,
        }
    }
}

impl From<&Spread> for Extent {
    fn from(spread: &Spread) -> Extent {
        Extent {
            start: spread.pos,
            end: spread.head.head.span.end,
        }
    }
}

impl From<&Node> for Extent {
    fn from(node: &Node) -> Extent {
        Extent {
            start: place_of(first_of(node)),
            end: node.head.span.end,
        }
    }
}

/// The place `count` columns before `pos` on its line.
pub(crate) fn before(pos: Pos, count: u32) -> Pos {
    Pos::new(pos.line, pos.col.saturating_sub(count))
}

/// Where an expression starts, for a problem that has no end of its own. A
/// node's own place may be further in, as a binary expression's is at its
/// operator, and a type declaration's is at the name. A tagged literal's is at
/// its quote, and a range's at its dots.
pub(crate) fn starts_at(node: &Node) -> Pos {
    let mut first = node;
    while let Some(next) = leftmost(first) {
        first = next;
    }
    place_of(first)
}

fn place_of(node: &Node) -> Pos {
    match node.kind {
        NodeKind::StructDef(_)
        | NodeKind::EnumDef(_)
        | NodeKind::TypeDef(_)
        | NodeKind::TypeAlias(_) => node.head.span.start,
        _ => node.head.pos,
    }
}

/// The part of an expression that its text starts with.
fn first_of(node: &Node) -> &Node {
    let next = match &node.kind {
        NodeKind::RangeLit(x) => x.start.as_deref(),
        _ => leftmost(node),
    };
    next.map_or(node, first_of)
}

/// The part that is written first of an expression whose place is after it.
fn leftmost(node: &Node) -> Option<&Node> {
    Some(match &node.kind {
        NodeKind::Call(x) => &x.func,
        NodeKind::Unwrap(x) => &x.expr,
        NodeKind::Binary(x) => &x.left,
        NodeKind::Is(x) => &x.value,
        NodeKind::Ascription(x) => &x.value,
        NodeKind::FieldAccess(x) => &x.object,
        _ => return None,
    })
}

/// Where a tagged literal's tag is.
pub(crate) fn tag_at(node: &Node, x: &TaggedString) -> Pos {
    let pos = node.head.pos;
    let start = pos.col.saturating_sub(x.tag.len() as u32);
    Pos::new(pos.line, start.max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    const STD: &str = "pub struct One\nend\n";

    /// `STD` as a file of std, whose checks are kept.
    fn kept() -> Sources {
        let mut sources = Sources::default();
        sources.add("std", "std/ones", STD).expect("it parses");
        assert!(sources.keep_checked());
        sources
    }

    #[test]
    fn a_check_goes_on_from_what_is_kept() {
        let mut sources = kept();
        let std: Vec<FileId> = sources.ids().collect();
        let file = sources.add_broken("", "main", "struct Two\nend\n");
        let kept = sources.checked(&std).expect("nothing is wrong");
        let program = crate::check_bodies_of(&sources, |x| x == file);
        let new = program.new_decls();
        assert_eq!(new.len(), program.decls.len() - kept.decls.len());
        assert!(!new.is_empty());
        assert!(new.iter().all(|&x| program.decls[x].file == file));
        assert_eq!(program.new_files(&sources), [file]);
    }

    #[test]
    fn an_import_that_is_not_in_the_text_moves_none_of_it() {
        let mut sources = Sources::default();
        sources.add_std(&MODULES);
        let file = sources.add("", "main", "").expect("it parses");
        let text = "fn f(x: Two) -> Three\n    _ = x\n    Three{}\nend\n";
        sources.replace(file, text).expect("it parses");
        let places = |x: &Sources| x[file].tree.iter().map(Node::pos).collect::<Vec<Pos>>();
        let alone = places(&sources);
        let imports = ["std::twos.Two", "std::threes.Three"].map(String::from);
        let replaced = sources.replace_importing(file, text, &imports);
        replaced.expect("it parses");
        assert_eq!(&*sources[file].text, text);
        let all = places(&sources);
        assert_eq!(all[2..], alone);
        let (one, two) = (all[0], all[1]);
        assert_eq!((one.line, two.line), (1, 1));
        let width = text.lines().next().map_or(0, str::len);
        assert!(one.col as usize > width && two.col > one.col);
        let program = crate::check(&sources);
        let said = program
            .diagnostics
            .iter()
            .map(|x| x.problem.message(&program));
        assert_eq!(said.collect::<Vec<_>>(), [""; 0]);
    }

    #[test]
    fn a_file_with_another_text_has_the_same_id() {
        let mut sources = kept();
        let file = sources
            .add("", "main", "struct Two\nend\n")
            .expect("it parses");
        let before = sources.clone();
        assert!(sources.replace(file, "struct\n").is_err());
        assert_eq!(&*sources[file].text, "struct Two\nend\n");
        sources
            .replace(file, "struct Three\nend\n")
            .expect("it parses");
        assert_eq!(sources.find("main"), Some(file));
        assert_eq!(sources.ids().count(), before.ids().count());
        assert!(sources.kept.is_some());
        assert_eq!(&*sources[file].text, "struct Three\nend\n");
        assert_eq!(&*before[file].text, "struct Two\nend\n");
    }

    #[test]
    fn a_new_file_of_std_drops_what_is_kept() {
        let mut sources = kept();
        sources.add_broken("std", "std/ones", STD);
        assert!(sources.kept.is_none());
    }

    #[test]
    fn only_std_without_an_error_is_kept() {
        let mut sources = kept();
        sources.add_broken("", "main", "struct Two\nend\n");
        assert!(!sources.keep_checked());
        let mut sources = Sources::default();
        let file = sources.add_broken("std", "std/ones", "pub struct One\n  x: Missing\nend\n");
        assert!(sources.keep_checked());
        assert!(sources.checked(&[file]).is_none());
    }

    /// Modules of std, the first of which leads to the second.
    const MODULES: [(&str, &str); 3] = [
        (
            "std/ones",
            "import std::twos.Two\n\npub struct One\n  two: Two\nend\n",
        ),
        ("std/twos", "pub struct Two\nend\n"),
        ("std/threes", "pub struct Three\nend\n"),
    ];

    /// A program that has the part of `MODULES` that it reaches, and the
    /// modules that a check of it has parsed.
    fn check_part(text: &str) -> (Program, Vec<Box<str>>) {
        let mut sources = Sources::default();
        sources.add_std(&MODULES);
        assert!(sources.keep_checked());
        sources.add_broken("", "main", text);
        sources.takes_part_of_std = true;
        let program = crate::check(&sources);
        let std = sources.ids().filter(|&x| sources.is_std(x));
        let parsed = std.filter(|&x| sources[x].tree.nodes.get().is_some());
        let parsed = parsed.map(|x| sources[x].module.clone()).collect();
        (program, parsed)
    }

    #[test]
    fn only_what_a_program_reaches_of_std_is_parsed() {
        let text = "import std::ones.One\n\npub struct Mine\n  one: One\nend\n";
        let (program, parsed) = check_part(text);
        assert!(program.diagnostics.is_empty() && program.warnings.is_empty());
        assert_eq!(parsed, ["std/ones".into(), "std/twos".into()]);
        assert_eq!(
            program.decls.iter().filter(|x| x.1.kind.is_type()).count(),
            3
        );
        // What is said of a program can name any module.
        let (program, parsed) = check_part("pub struct Mine\n  three: Three\nend\n");
        assert_eq!(program.diagnostics.len(), 1);
        assert_eq!(parsed.len(), MODULES.len());
    }

    /// The files of std that `n` names have no tree yet.
    fn unread(n: usize) -> Sources {
        let names: Vec<&'static str> = (0..n)
            .map(|x| &*Box::leak(format!("std/m{x}").into_boxed_str()))
            .collect();
        let mut sources = Sources::default();
        sources.add_std(&names.iter().map(|&x| (x, STD)).collect::<Vec<_>>());
        sources
    }

    #[test]
    fn a_file_that_several_lead_to_is_followed_once() {
        let sources = unread(64);
        let ids: Vec<FileId> = sources.ids().collect();
        let asked = Mutex::new(Vec::new());
        let seen = sources.follow([ids[0]], |file| {
            let _ = &*sources[file].tree;
            asked.lock().expect("no thread panics").push(file);
            // Each leads to the next two, and round to the first.
            let at = file.index();
            [1, 2].map(|x| ids[(at + x) % ids.len()]).into()
        });
        assert_eq!(seen.len(), ids.len());
        let mut asked = asked.into_inner().expect("no thread panics");
        asked.sort_by_key(|x| x.index());
        assert_eq!(asked, ids);
    }

    #[test]
    #[should_panic(expected = "a scoped thread panicked")]
    fn a_thread_that_panics_ends_the_others() {
        let sources = unread(64);
        let own = std::thread::current().id();
        sources.follow(sources.ids(), |_| {
            assert_eq!(std::thread::current().id(), own, "another thread");
            std::thread::sleep(std::time::Duration::from_millis(1));
            Vec::new()
        });
    }
}
