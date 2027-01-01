//! A package's `nomi.toml`, held to its whole schema.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use nomi_locale::Data;
use nomi_text::path::has_drive;
use nomi_text::quote::quote;

use crate::paths::{self, clean};
use crate::problem::Problem;
use crate::schema::{Document, DEPENDENCIES, PACKAGE};
use crate::version::{self, Id};
use crate::Settings;

/// The file that makes a directory a package.
pub const FILE: &str = "nomi.toml";

#[derive(Clone, Debug, PartialEq)]
pub struct Manifest {
    pub path: PathBuf,
    pub name: String,
    /// The first release of nomi that the package's source is for.
    pub nomi: Option<String>,
    /// The files a run may start in, from the package's root and without
    /// `.nomi`. [`Manifest::entries`] has the tools too.
    pub entry_points: Vec<String>,
    /// By name.
    pub dependencies: Vec<Requirement>,
    /// The locales the program carries the data of, each in its canonical
    /// form. None carries every locale's.
    pub locales: Option<Vec<String>>,
    /// Those whose catalogs may leave a phrase out, which are carried too.
    pub partial_locales: Vec<String>,
    /// The locale that the package's own text is in.
    pub source_locale: String,
    /// The directory of the catalogs, from the package's root.
    pub catalogs: String,
    /// The locales that a browser build has in its module
    /// ([`Manifest::web_locales`]).
    pub web_embedded: Option<Vec<String>>,
    /// The currencies of the package's own, `PTS:0`.
    pub custom_currencies: Vec<String>,
    pub effects: Option<Effects>,
}

/// An entry of `[dependencies]`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Requirement {
    /// The name that the package's files import the dependency by.
    pub name: String,
    pub id: Id,
    /// A tag, or a commit. Empty for an entry with only a `dir`.
    pub version: String,
    /// The dependency's directory as it is written, from the manifest's own,
    /// or empty.
    pub dir: String,
    pub effects: Option<Vec<String>>,
    pub effects_in_tests: Option<Vec<String>>,
}

/// The most effects that a package's own files, and its dependencies', may
/// have. A name is `std::` and a module.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Effects {
    pub own: Option<OwnEffects>,
    pub dependencies: Option<DependencyEffects>,
}

/// `[effects.self]`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OwnEffects {
    pub entries_required: bool,
    pub effects: Vec<String>,
    pub effects_in_tests: Vec<String>,
    /// `[effects.self.modules]`, by the module's import path.
    pub modules: Option<BTreeMap<String, Vec<String>>>,
}

/// `[effects.dependencies]`, and what each entry of `[dependencies]` says of
/// its own.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DependencyEffects {
    pub entries_required: bool,
    /// None is no limit over all of them.
    pub effects: Option<Vec<String>>,
    pub effects_in_tests: Vec<String>,
    pub entries: BTreeMap<String, Vec<String>>,
    pub entries_in_tests: BTreeMap<String, Vec<String>>,
}

impl Requirement {
    /// The directory that `dir` names in the manifest of the package at
    /// `root`.
    pub fn directory(&self, root: &Path) -> PathBuf {
        paths::below(root, &self.dir)
    }
}

impl Manifest {
    /// The manifest of the package at `root`, or None when it has none.
    pub fn load(root: &Path, settings: &Settings) -> Result<Option<Manifest>, Problem> {
        let path = root.join(FILE);
        let text = read(&path, settings)?;
        text.map(|x| Manifest::parse(&path, &x, settings))
            .transpose()
    }

    /// Reads `text`, which is the manifest at `path`.
    pub fn parse(path: &Path, text: &str, settings: &Settings) -> Result<Manifest, Problem> {
        let doc = Document::read(path, text, &PACKAGE)?;
        let name = doc.text(&["package", "name"]).unwrap_or_default();
        let nomi = doc.text(&["package", "nomi"]).unwrap_or_default();
        // A package for a later nomi may have keys that this one does not
        // know, so its release is looked at first.
        refuse_older(&name, &nomi, path, settings)?;
        let mut tools = doc.keys(&["dependencies"]);
        tools.extend(Some(name.clone()).filter(|x| !x.is_empty()));
        doc.refuse_unknown(&tools)?;
        check_name(&doc, &name, path, settings)?;
        let entry_points = entry_points(&doc)?;
        let languages = Languages {
            doc: &doc,
            data: settings.locales,
        };
        let locales = languages.listed("locales")?;
        check_release(&doc, &nomi)?;
        let dependencies = dependencies(&doc, &name)?;
        let mut out = Manifest {
            path: path.to_path_buf(),
            name,
            nomi: Some(nomi).filter(|x| !x.is_empty()),
            entry_points,
            dependencies,
            locales,
            partial_locales: Vec::new(),
            source_locale: "en".to_string(),
            catalogs: "locales".to_string(),
            web_embedded: None,
            custom_currencies: Vec::new(),
            effects: None,
        };
        languages.settings(&mut out)?;
        out.custom_currencies = custom_currencies(&doc, settings.locales)?;
        out.effects = effects(&doc, &out.dependencies)?;
        Ok(out)
    }

    /// The locales the program carries the data of, or None for all of them.
    pub fn carried_locales(&self) -> Option<Vec<String>> {
        let whole = self.locales.as_ref()?;
        Some([&whole[..], &self.partial_locales[..]].concat())
    }

    /// Those of [`Manifest::carried_locales`] that a browser build has in its
    /// module, the source locale when the package does not say. None is all.
    pub fn web_locales(&self) -> Option<Vec<String>> {
        self.locales.as_ref()?;
        let own = || vec![self.source_locale.clone()];
        Some(self.web_embedded.clone().unwrap_or_else(own))
    }

    /// Whether a run may start in `file`, a path from the package's root
    /// without `.nomi`.
    pub fn is_entry(&self, file: &str) -> bool {
        is_tool(file) || self.entry_points.iter().any(|x| x == file)
    }

    /// Each file a run may start in: the entry points, then the tools of the
    /// package, which is at `root`.
    pub fn entries(&self, root: &Path) -> Vec<String> {
        let listed = |x: &String| {
            let named = self.entry_points.iter();
            { named }.any(|y| y.strip_suffix(".nomi").unwrap_or(y) == x)
        };
        let mut tools = Vec::new();
        files_below(&root.join(TOOLS), TOOLS, &mut tools);
        tools.retain(|x| is_tool(x) && !listed(x));
        tools.sort();
        [&self.entry_points[..], &tools[..]].concat()
    }
}

/// What an edit of `[dependencies]` reads of a manifest, and holds to its
/// schema: the package's name, the release that it needs and the table.
#[derive(Clone, Debug, Default)]
pub(crate) struct Needs {
    /// Empty when the manifest has none.
    pub name: String,
    pub dependencies: Vec<Requirement>,
}

impl Needs {
    /// What the manifest of the package at `root` says, or None when it has
    /// none.
    pub fn load(root: &Path, settings: &Settings) -> Result<Option<Needs>, Problem> {
        let path = root.join(FILE);
        let text = read(&path, settings)?;
        text.map(|x| Needs::parse(&path, &x, settings)).transpose()
    }

    /// Reads `text`, which is the manifest at `path`. A problem names no line.
    pub fn parse(path: &Path, text: &str, settings: &Settings) -> Result<Needs, Problem> {
        let read = || {
            let doc = Document::read(path, text, &DEPENDENCIES)?;
            let name = doc.text(&["package", "name"]).unwrap_or_default();
            let nomi = doc.text(&["package", "nomi"]).unwrap_or_default();
            refuse_older(&name, &nomi, path, settings)?;
            check_release(&doc, &nomi)?;
            let dependencies = dependencies(&doc, &name)?;
            Ok(Needs { name, dependencies })
        };
        read().map_err(|problem| match problem {
            Problem::Manifest { path, message, .. } => Problem::Manifest {
                path,
                line: None,
                message,
            },
            other => other,
        })
    }
}

/// The text of the file at `path`, or None when there is none.
fn read(path: &Path, settings: &Settings) -> Result<Option<String>, Problem> {
    match settings.text(path) {
        Ok(text) => Ok(Some(text)),
        Err(why) if why.kind() == ErrorKind::NotFound => Ok(None),
        Err(why) => Err(Problem::Other(format!(
            "read {}: {why}",
            paths::slashed(path)
        ))),
    }
}

/// Refuses a package whose source is for a later release than the running one.
fn refuse_older(name: &str, needs: &str, path: &Path, settings: &Settings) -> Result<(), Problem> {
    let running = settings.release.as_deref();
    if !version::is_too_old(running, needs) {
        return Ok(());
    }
    let name = if name.is_empty() {
        "with no name"
    } else {
        name
    };
    Err(Problem::TooOld {
        package: format!("package {name}"),
        needs: needs.to_string(),
        running: running.unwrap_or_default().to_string(),
        manifest: path.to_path_buf(),
    })
}

fn check_release(doc: &Document, nomi: &str) -> Result<(), Problem> {
    if nomi.is_empty() || version::is_version(nomi) {
        return Ok(());
    }
    let nomi = quote(nomi.as_bytes());
    let why = format!("[package] nomi: {nomi} is not a nomi release, such as v0.2.0");
    Err(doc.at(&["package", "nomi"], why))
}

/// The directory of the programs that `nomi tool` runs.
const TOOLS: &str = "tools";

/// Whether `file` is a tool: one under `tools/` that is no test, and in no
/// `internal/`, where what the tools share goes.
pub fn is_tool(file: &str) -> bool {
    let Some(rest) = file.strip_prefix("tools/") else {
        return false;
    };
    let mut names = rest.rsplit('/');
    let last = names.next().unwrap_or_default();
    !rest.is_empty() && !last.ends_with("_test") && names.all(|x| x != "internal")
}

fn files_below(dir: &Path, path: &str, out: &mut Vec<String>) {
    for (name, is_dir) in nomi_cache::disk::names(dir).unwrap_or_default() {
        if is_dir && !name.starts_with('.') && name != "internal" {
            files_below(&dir.join(&name), &format!("{path}/{name}"), out);
        } else if let Some(name) = name.strip_suffix(".nomi").filter(|_| !is_dir) {
            out.push(format!("{path}/{name}"));
        }
    }
}

fn check_name(doc: &Document, name: &str, path: &Path, settings: &Settings) -> Result<(), Problem> {
    let why = if name.trim().is_empty() {
        "[package] name is required (non-empty, non-whitespace)"
    } else if name == "std" && !is_std(path, settings) {
        "[package] name \"std\" is reserved for the standard library; choose a different name"
    } else {
        return Ok(());
    };
    match doc.at(&["package", "name"], why.to_string()) {
        Problem::Manifest { line: None, .. } => Err(doc.at(&["package"], why.to_string())),
        problem => Err(problem),
    }
}

fn is_std(path: &Path, settings: &Settings) -> bool {
    let (dir, std) = (path.parent(), settings.std.as_deref());
    dir.zip(std).is_some_and(|(x, y)| paths::is_same(x, y))
}

fn entry_points(doc: &Document) -> Result<Vec<String>, Problem> {
    let path = ["package", "entry_points"];
    let all = doc.texts(&path).unwrap_or_default();
    let mut seen = HashSet::new();
    for entry in &all {
        let why = match () {
            () if entry.is_empty() => {
                "entry_points contains an empty string — every entry must name a file".to_string()
            }
            () if !seen.insert(entry) => {
                format!(
                    "entry_points contains duplicate {}",
                    quote(entry.as_bytes())
                )
            }
            () => continue,
        };
        return Err(doc.at_entry(&path, entry, why));
    }
    Ok(all)
}

/// Whether an import can start with `name`.
pub fn is_package_name(name: &str) -> bool {
    let plain = |x: u8| matches!(x, b'a'..=b'z' | b'0'..=b'9' | b'_');
    let digit = name.starts_with(|x: char| x.is_ascii_digit());
    !name.is_empty() && !digit && name.bytes().all(plain)
}

/// The entries of `[dependencies]` of the package `package`, by name.
fn dependencies(doc: &Document, package: &str) -> Result<Vec<Requirement>, Problem> {
    let mut out: Vec<Requirement> = Vec::new();
    for name in doc.keys(&["dependencies"]) {
        let read = Dependency {
            doc,
            name: &name,
            package,
        };
        let made = read.requirement()?;
        let same = |x: &&Requirement| x.id == made.id && !made.id.is_empty();
        if let Some(other) = out.iter().find(same) {
            let why = format!("{} and {name} both name {}; keep one", other.name, made.id);
            return Err(read.at("repo", why));
        }
        out.push(made);
    }
    Ok(out)
}

struct Dependency<'a> {
    doc: &'a Document<'a>,
    name: &'a str,
    package: &'a str,
}

impl Dependency<'_> {
    /// A problem at the line of the entry's `key`, or of the entry.
    fn at(&self, key: &str, why: String) -> Problem {
        let path = ["dependencies", self.name, key];
        let path = if key.is_empty() { &path[..2] } else { &path };
        self.doc.at(path, format!("[dependencies] {why}"))
    }

    fn text(&self, key: &str) -> String {
        let path = ["dependencies", self.name, key];
        self.doc.text(&path).unwrap_or_default()
    }

    fn requirement(&self) -> Result<Requirement, Problem> {
        let name = self.name;
        let [repo, subdir, version, commit, dir] =
            ["repo", "subdir", "version", "commit", "dir"].map(|x| self.text(x));
        let no_repo = repo.is_empty();
        let (key, why) = match () {
            () if !is_package_name(name) => ("", format!("{} is not a dependency name: a name is lowercase letters, digits and `_`, as an import writes it", quote(name.as_bytes()))),
            () if name == "std" => ("", "std is the standard library's name; name the dependency another way".to_string()),
            () if name == self.package => ("", format!("{name} is this package's own name; name the dependency another way")),
            () if no_repo && !subdir.is_empty() => ("subdir", format!("{name} has a `subdir` but no `repo`")),
            () if no_repo && !version.is_empty() => ("version", format!("{name} has a version but no `repo`")),
            () if no_repo && !commit.is_empty() => ("commit", format!("{name} has a commit but no `repo`")),
            () if no_repo && dir.is_empty() => ("", format!("{name} needs `repo` and `version`, or `dir`")),
            () if !version.is_empty() && !commit.is_empty() => ("commit", format!("{name} has a `version` and a `commit`; keep one")),
            () if !no_repo && version.is_empty() && commit.is_empty() => ("", format!("{name} needs a `version` or a `commit`")),
            () => ("", String::new()),
        };
        if !why.is_empty() {
            return Err(self.at(key, why));
        }
        let said = |key, why: Option<String>| match why {
            Some(why) => Err(self.at(key, format!("{name}: {why}"))),
            None => Ok(()),
        };
        if !no_repo {
            said("repo", version::repo_problem(&repo))?;
            if !subdir.is_empty() {
                said("subdir", version::subdir_problem(&subdir))?;
            }
            if !commit.is_empty() {
                said("commit", version::commit_problem(&commit))?;
            } else if !version::is_version(&version) {
                let version = quote(version.as_bytes());
                let why = format!("{version} is not a version a tag names, such as v1.2.3");
                said("version", Some(why))?;
            }
        }
        let texts = |key| self.doc.texts(&["dependencies", name, key]);
        Ok(Requirement {
            name: name.to_string(),
            id: Id { repo, subdir },
            version: if commit.is_empty() { version } else { commit },
            dir,
            effects: texts("effects"),
            effects_in_tests: texts("effects_in_tests"),
        })
    }
}

/// Reads `[i18n]`.
struct Languages<'a> {
    doc: &'a Document<'a>,
    data: fn() -> &'static Data,
}

impl Languages<'_> {
    fn at(&self, key: &str, value: &str, why: String) -> Problem {
        let path = ["i18n", key];
        self.doc.at_entry(&path, value, format!("[i18n] {why}"))
    }

    fn listed(&self, key: &str) -> Result<Option<Vec<String>>, Problem> {
        match self.doc.texts(&["i18n", key]) {
            Some(tags) => self.tags(key, &tags).map(Some),
            None => Ok(None),
        }
    }

    /// Each of `tags` in its canonical form, which are what `key` lists.
    fn tags(&self, key: &str, tags: &[String]) -> Result<Vec<String>, Problem> {
        if tags.is_empty() {
            let why = format!("{key} is empty; list the locales the program carries, or remove it to carry every locale");
            return Err(self.at(key, "", why));
        }
        let data = (self.data)();
        let mut seen = HashMap::new();
        let mut out = Vec::new();
        for tag in tags {
            let quoted = quote(tag.as_bytes());
            let read = nomi_locale::locale_parse_raw(tag);
            let value = read.value;
            let known = || {
                let above = nomi_locale::locale_fallbacks(data, &value);
                above.iter().any(|x| data.has(x))
            };
            let why = if read.kind != 0 {
                // A tag with `_` has the one it was meant to be.
                let hint = match read.kind {
                    2 => format!("; write {}", quote(read.detail.as_bytes())),
                    _ => String::new(),
                };
                format!("{key}: {quoted} is not a locale tag{hint}")
            } else if let Some(other) = seen.get(&value) {
                format!("{key} lists {value} twice ({other} and {quoted})")
            } else if value == "und" {
                format!(
                    "{key}: und is CLDR's root, which every program carries, not a locale to list"
                )
            } else if !known() {
                let release = data.release();
                format!("{key}: CLDR {release} has no data for {value} or a parent of it")
            } else {
                seen.insert(value.clone(), quoted);
                out.push(value);
                continue;
            };
            return Err(self.at(key, tag, why));
        }
        Ok(out)
    }

    /// Reads into `out` what a phrase needs beside the locales.
    fn settings(&self, out: &mut Manifest) -> Result<(), Problem> {
        if let Some(tag) = self.doc.text(&["i18n", "source_locale"]) {
            out.source_locale = self.tags("source_locale", &[tag])?.remove(0);
        }
        let needs = |key: &str, what: &str| {
            let why = format!("{key} needs locales: list the locales {what}");
            Err(self.at(key, "", why))
        };
        if let Some(tags) = self.doc.texts(&["i18n", "partial_locales"]) {
            let key = "partial_locales";
            let Some(whole) = &out.locales else {
                return needs(key, "every phrase is translated into");
            };
            if !tags.is_empty() {
                let tags = self.tags(key, &tags)?;
                if let Some(both) = tags.iter().find(|x| whole.contains(x)) {
                    let why = format!("lists {both} in both locales and partial_locales; a locale is complete or partial");
                    return Err(self.at(key, both, why));
                }
                out.partial_locales = tags;
            }
        }
        if let Some(mut tags) = self.doc.texts(&["i18n", "web_embedded"]) {
            let key = "web_embedded";
            let Some(carried) = out.carried_locales() else {
                return needs(key, "the program carries");
            };
            if !tags.is_empty() {
                tags = self.tags(key, &tags)?;
            }
            if let Some(other) = tags.iter().find(|x| !carried.contains(x)) {
                let why =
                    format!("{key} lists {other}, which neither locales nor partial_locales lists");
                return Err(self.at(key, other, why));
            }
            out.web_embedded = Some(tags);
        }
        if let Some(written) = self.doc.text(&["i18n", "catalogs"]) {
            let dir = clean(&written);
            if has_drive(&dir)
                || dir.starts_with('/')
                || dir == "."
                || dir == ".."
                || dir.starts_with("../")
            {
                let written = quote(written.as_bytes());
                let why = format!("catalogs {written} is not a directory under the package root");
                return Err(self.at("catalogs", "", why));
            }
            out.catalogs = dir;
        }
        Ok(())
    }
}

fn custom_currencies(doc: &Document, data: fn() -> &'static Data) -> Result<Vec<String>, Problem> {
    let path = ["money", "custom_currencies"];
    let all = doc.texts(&path).unwrap_or_default();
    for (i, text) in all.iter().enumerate() {
        let why = if let Some(why) = nomi_locale::custom_currency_problem(data(), text) {
            let text = quote(text.as_bytes());
            format!("custom_currencies: {text} is not a custom currency: {why}")
        } else if all[..i].contains(text) {
            format!("custom_currencies lists {text} twice")
        } else {
            continue;
        };
        return Err(doc.at_entry(&path, text, format!("[money] {why}")));
    }
    Ok(all)
}

/// The names in `names`, which `list` of `[table]` has at `path`.
fn allowed(
    doc: &Document,
    (table, list): (&str, &str),
    names: Vec<String>,
    path: &[&str],
) -> Result<Vec<String>, Problem> {
    for (i, name) in names.iter().enumerate() {
        let why = if let Some(why) = effect_problem(name) {
            format!("{list}: {} {why}", quote(name.as_bytes()))
        } else if names[..i].contains(name) {
            format!("{list} lists {name} twice")
        } else {
            continue;
        };
        return Err(doc.at_entry(path, name, format!("[{table}] {why}")));
    }
    Ok(names)
}

/// What is wrong with the form of `name` as an effect.
pub fn effect_problem(name: &str) -> Option<&'static str> {
    if name.starts_with("host:") {
        return Some(
            "names a function the host that loads the program supplies, which only that host can allow",
        );
    }
    let module = name.strip_prefix("std::").unwrap_or_default();
    (module.is_empty() || module.contains([' ', '/', '.']))
        .then_some("is not a std module; write one as an import does, such as \"std::fs\"")
}

fn effects(doc: &Document, entries: &[Requirement]) -> Result<Option<Effects>, Problem> {
    let mut out = Effects::default();
    if doc.has(&["effects", "self"]) {
        out.own = Some(own_effects(doc)?);
    }
    let is_said = |x: &Requirement| x.effects.is_some() || x.effects_in_tests.is_some();
    if doc.has(&["effects", "dependencies"]) || entries.iter().any(is_said) {
        out.dependencies = Some(dependency_effects(doc, entries)?);
    }
    Ok(Some(out).filter(|x| *x != Effects::default()))
}

fn own_effects(doc: &Document) -> Result<OwnEffects, Problem> {
    const MODULES: [&str; 3] = ["effects", "self", "modules"];
    let mut out = OwnEffects {
        entries_required: doc.flag(&["effects", "self", "entries_required"]),
        ..OwnEffects::default()
    };
    if doc.has_table(&MODULES) {
        let mut modules = BTreeMap::new();
        for key in doc.keys(&MODULES) {
            let path = [&MODULES[..], &[&key]].concat();
            if key.trim().is_empty() {
                let why = "[effects.self.modules] has an empty key; write a module as the project's own code imports it, such as \"pricing\"";
                return Err(doc.at(&path, why.to_string()));
            }
            let names = doc.texts(&path).unwrap_or_default();
            let list = ("effects.self.modules", &*quote(key.as_bytes()));
            let names = allowed(doc, list, names, &path)?;
            modules.insert(key, names);
        }
        out.modules = Some(modules);
    }
    let read = |key: &str| {
        let path = ["effects", "self", key];
        let names = doc.texts(&path).unwrap_or_default();
        allowed(doc, ("effects.self", key), names, &path)
    };
    out.effects = read("effects")?;
    out.effects_in_tests = read("effects_in_tests")?;
    Ok(out)
}

fn dependency_effects(
    doc: &Document,
    entries: &[Requirement],
) -> Result<DependencyEffects, Problem> {
    let table = "effects.dependencies";
    let mut out = DependencyEffects {
        entries_required: doc.flag(&["effects", "dependencies", "entries_required"]),
        ..DependencyEffects::default()
    };
    let read = |key: &str| {
        let path = ["effects", "dependencies", key];
        let names = doc.texts(&path);
        let names = names.map(|names| allowed(doc, (table, key), names, &path));
        names.transpose()
    };
    out.effects = read("effects")?;
    let path = ["effects", "dependencies", "effects_in_tests"];
    if out.effects.is_none() && doc.has(&path) {
        let why = "[effects.dependencies] effects_in_tests adds to effects, which the table leaves out; with no effects, no ceiling holds the dependencies";
        return Err(doc.at(&path, why.to_string()));
    }
    out.effects_in_tests = read("effects_in_tests")?.unwrap_or_default();
    for entry in entries {
        let name = &entry.name;
        if entry.effects.is_none() && entry.effects_in_tests.is_some() {
            let why = format!("[dependencies] {name}.effects_in_tests adds to its effects, which the entry leaves out; with no effects, only [effects.dependencies] holds {name}");
            return Err(doc.at(&["dependencies", name, "effects_in_tests"], why));
        }
        let lists = [
            ("effects", &entry.effects, &mut out.entries),
            (
                "effects_in_tests",
                &entry.effects_in_tests,
                &mut out.entries_in_tests,
            ),
        ];
        for (key, names, into) in lists {
            let Some(names) = names.clone() else {
                continue;
            };
            let list = ("dependencies", &*format!("{name}.{key}"));
            let names = allowed(doc, list, names, &["dependencies", name, key])?;
            into.insert(name.clone(), names);
        }
    }
    Ok(out)
}
