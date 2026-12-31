//! Each project that `TestProjectExport` (internal/analysis) loads, loaded
//! here with the same answer: the manifest, the packages, what each import in
//! each file names, or the error.
//!
//! `cases/projects.txt` holds them in the form of nomi-syntax's
//! `tests/sources`: the text of each file (`file`), and what loads from each
//! directory, as a run does and as a check does (`project` and `strict`).
//! `$HERE` is the directory that the test writes the files to. The export has
//! projects of the repository too, and `NOMI_PROJECT_CASES` names its directory.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

use export::{parse, Json};
use nomi_locale::Data;
use nomi_project::files::root_of;
use nomi_project::manifest::{DependencyEffects, Effects, OwnEffects, Requirement};
use nomi_project::{missing_hint, Manifest, Origin, Problem, Project, Settings};

#[allow(dead_code)]
#[path = "../../nomi-build/tests/go/json.rs"]
mod export;
#[allow(dead_code)]
#[path = "../../nomi-text/tests/json/mod.rs"]
mod json;
#[allow(dead_code)]
#[path = "../../nomi-syntax/tests/sources/mod.rs"]
mod sources;
use sources::Answer;

const EXPORT: &str = "NOMI_PROJECT_CASES";

fn locales() -> &'static Data {
    static ALL: LazyLock<Data> = LazyLock::new(|| {
        let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../nomi-locale/data");
        let mut data = Data::default();
        for name in ["root.cldr", "locales.cldr"] {
            let bundle = std::fs::read(from.join(name)).unwrap_or_default();
            assert_eq!(data.read(&bundle), Ok(()), "{name}");
        }
        data
    });
    &ALL
}

fn settings(cache: PathBuf, std: PathBuf, main: Option<PathBuf>, is_strict: bool) -> Settings {
    Settings {
        locales,
        release: None,
        cache: Some(cache),
        std: Some(std),
        main_package: main,
        is_strict,
        edited: Arc::default(),
    }
}

#[test]
fn projects_load_the_same() -> Result<(), String> {
    if let Some(dir) = std::env::var_os(EXPORT) {
        return exported(Path::new(&dir));
    }
    let own = std::env::temp_dir().canonicalize().unwrap();
    let own = own.join(format!("nomi-projects-{}", std::process::id()));
    let done = committed(&own);
    std::fs::remove_dir_all(&own).unwrap();
    done
}

/// The locales of a browser build's module are some of those that the package
/// lists, and the source locale when it does not say.
#[test]
fn the_locales_of_a_page_are_listed() {
    let settings = settings(PathBuf::new(), PathBuf::new(), None, true);
    let web = |list: &str| {
        let package = "[package]\nname = \"x\"\n[i18n]\nsource_locale = \"pl\"\n";
        let text = format!("{package}{list}");
        let read = Manifest::parse(Path::new("nomi.toml"), &text, &settings);
        read.map(|x| x.web_locales()).map_err(|x| x.to_string())
    };
    let some = |tags: &[&str]| Ok(Some(tags.iter().map(|x| x.to_string()).collect()));
    let listed = "locales = [\"pl\", \"en\"]\npartial_locales = [\"pt-PT\"]\n";
    let embeds = |value: &str| web(&format!("{listed}web_embedded = {value}\n"));
    assert_eq!(web(""), Ok(None));
    assert_eq!(web(listed), some(&["pl"]));
    assert_eq!(embeds("[]"), some(&[]));
    assert_eq!(embeds("[\"en\", \"pt-pt\"]"), some(&["en", "pt-PT"]));
    for (value, why) in [
        (
            "[\"en\", \"nl\"]",
            "nomi.toml:7: [i18n] web_embedded lists nl, which neither locales nor partial_locales lists",
        ),
        (
            "\"en\"",
            "nomi.toml: toml: line 7 (last key \"i18n.web_embedded\"): incompatible types: TOML value has type string; destination has type slice",
        ),
        (
            "[1]",
            "nomi.toml: toml: line 7 (last key \"i18n.web_embedded\"): incompatible types: TOML value has type int64; destination has type string",
        ),
    ] {
        assert_eq!(embeds(value), Err(why.to_string()));
    }
}

/// Requires each committed project to load as it is written, with its files in
/// `own`.
fn committed(own: &Path) -> Result<(), String> {
    let std = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../std");
    let std = std.canonicalize().unwrap();
    let shown = [(own, "$HERE"), (&std, "$STD")].map(|x| (x.0.display().to_string(), x.1));
    let plain = |x: &str| {
        x.replace(&shown[0].0, shown[0].1)
            .replace(&shown[1].0, shown[1].1)
    };
    let name = json::committed("projects.txt");
    let mut all = sources::texts(&std::fs::read_to_string(&name).unwrap());
    let (mut count, mut wrong) = (0, Vec::new());
    for case in &mut all {
        let at = own.join(&case.name);
        if case.population == "file" {
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, &case.source).unwrap();
            continue;
        }
        count += 1;
        let text = |name: &str| match case.answers.get(name) {
            Some(Answer::Text(text)) => String::from_utf8(text.clone()).unwrap(),
            _ => String::new(),
        };
        let main = Some(text("main")).filter(|x| !x.is_empty());
        let main = main.map(|x| own.join(x));
        let is_strict = case.population == "strict";
        let settings = settings(own.join("cache"), std.clone(), main, is_strict);
        let imports = text("imports").replace("$HERE", &shown[0].0);
        let ours = match Project::load(&at, &settings) {
            Err(why) => format!("refused: {why}"),
            Ok(project) => {
                let parts = compare(&project, &queries(&imports));
                let parts = parts.iter().map(|x| format!("{}: {}", x.what, x.ours));
                parts.collect::<Vec<_>>().join("\n")
            }
        };
        let (ours, go) = (plain(&ours), text("loads"));
        if ours != go {
            let (population, name) = (&case.population, &case.name);
            wrong.push(format!("{population} {name}: {ours}\n  is to be: {go}"));
            let answer = Answer::Text(ours.into_bytes());
            case.answers.insert("loads".to_string(), answer);
        }
    }
    if json::is_writing(EXPORT) {
        let text = sources::written(&all, &["main", "imports", "loads"]);
        std::fs::write(&name, text).unwrap();
        return Ok(());
    }
    println!("{count} projects");
    assert!(count > 0);
    match wrong.is_empty() {
        true => Ok(()),
        false => Err(format!("{} differ:\n{}", wrong.len(), wrong.join("\n"))),
    }
}

/// The files and the imports to look up, as the export has them: a line for a
/// file, with its package's key after a `|`, and one for each of its imports,
/// after a space.
fn queries(text: &str) -> Json<'_> {
    let mut files: Vec<(&str, &str, Vec<Json>)> = Vec::new();
    let text_of = |x| Json::Str(Cow::Borrowed(x));
    for line in text.lines() {
        match line.strip_prefix(' ') {
            Some(path) => {
                let import = Json::Map(vec![("path", text_of(path))]);
                files.last_mut().expect("a file first").2.push(import);
            }
            None => {
                let (path, key) = line.split_once('|').expect("a package's key");
                files.push((path, key, Vec::new()));
            }
        }
    }
    let files = files.into_iter().map(|(path, key, imports)| {
        Json::Map(vec![
            ("path", text_of(path)),
            ("package", text_of(key)),
            ("imports", Json::List(imports)),
        ])
    });
    Json::Map(vec![("files", Json::List(files.collect()))])
}

fn exported(dir: &Path) -> Result<(), String> {
    let cases = dir.join("projects.json");
    let cases = std::fs::read_to_string(&cases).map_err(|x| format!("{}: {x}", cases.display()))?;
    let cases = parse(&cases)?;
    let mut counts = BTreeMap::<&str, usize>::new();
    let mut wrong = Vec::new();
    for case in cases.list("projects") {
        let main = Some(case.text("main")).filter(|x| !x.is_empty());
        let settings = settings(
            cases.text("cache").into(),
            cases.text("std").into(),
            main.map(PathBuf::from),
            case.flag("strict"),
        );
        let root = Path::new(case.text("root"));
        let mut differs = Vec::new();
        match (Project::load(root, &settings), case.text("error")) {
            (Err(why), "") => differs.push(format!("refused: {why}")),
            (Ok(_), why) if !why.is_empty() => differs.push(format!("loaded, and Go says: {why}")),
            (Err(why), go) => {
                *counts.entry("refused").or_default() += 1;
                if !says_the_same(&why, go) {
                    differs.push(format!("says: {why}\n    Go says: {go}"));
                }
            }
            (Ok(project), _) => {
                *counts.entry("loaded").or_default() += 1;
                let parts = compare(&project, case).into_iter();
                let parts = parts.filter(|x| x.ours != x.go);
                differs.extend(
                    parts.map(|x| format!("{} is {}\n    Go has {}", x.what, x.ours, x.go)),
                );
            }
        }
        let how = if settings.is_strict { ", strict" } else { "" };
        let differs = differs.into_iter();
        wrong.extend(differs.map(|x| format!("{}{how}: {x}", root.display())));
    }
    println!("{counts:?}");
    assert!(counts.get("loaded").is_some_and(|x| *x > 80), "{counts:?}");
    match wrong.is_empty() {
        true => Ok(()),
        false => Err(format!("{} differ:\n{}", wrong.len(), wrong.join("\n"))),
    }
}

/// Whether the messages are one. Those of the TOML parsers have other words
/// for a text that is no TOML, and Go's decoder writes out the Go type of a
/// table with no name.
fn says_the_same(ours: &Problem, go: &str) -> bool {
    let ours = ours.to_string();
    if ours == go {
        return true;
    }
    let place = |x: &str| {
        let (place, rest) = x.split_once(": toml: line ")?;
        let line = rest.split([':', ' ']).next()?;
        Some(format!("{place} {line}"))
    };
    let is_syntax = !go.contains("destination has type") && !go.contains("type mismatch");
    let is_unnamed = go.contains("type mismatch for struct {");
    let found = |x: &str| x.rsplit(": ").next().map(String::from);
    (is_syntax && place(go).is_some() && place(&ours) == place(go))
        || (is_unnamed && found(&ours) == found(go))
}

/// A part of what loaded, here and in Go.
struct Part {
    what: String,
    ours: String,
    go: String,
}

/// What loaded, beside what `case` has of it.
fn compare(project: &Project, case: &Json) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut same = |what: String, ours: String, go: String| parts.push(Part { what, ours, go });
    let manifest = project.own().manifest.as_deref();
    let own = &project.own().root;
    let written = manifest.map(|x| fields(x, own));
    same(
        "the manifest".into(),
        written.unwrap_or_default(),
        go_fields(case.get("manifest")),
    );
    let missing: Vec<_> = project.missing.iter().map(|x| x.to_string()).collect();
    let texts = |x: &Json| x.items().iter().map(|x| x.str().to_string()).collect();
    let go: Vec<String> = texts(case.get("missing"));
    same(
        "what is missing".into(),
        format!("{missing:?}"),
        format!("{go:?}"),
    );
    if !missing.is_empty() {
        assert!(missing_hint(&project.missing).contains(&missing[0]));
    }
    let workspace = project.workspace.as_ref();
    let workspace = workspace.map(|x| (x.root.clone(), x.members.clone()));
    let go = Some(case.get("workspace"))
        .filter(|x| !x.is_null())
        .map(|x| {
            let members = texts(x.get("members")).into_iter().map(PathBuf::from);
            (PathBuf::from(x.text("root")), members.collect::<Vec<_>>())
        });
    same(
        "the workspace".into(),
        format!("{workspace:?}"),
        format!("{go:?}"),
    );
    let ours: Vec<_> = project
        .packages
        .iter()
        .map(|x| package(x, manifest))
        .collect();
    let go: Vec<_> = case
        .list("packages")
        .iter()
        .map(|x| go_package(x, manifest))
        .collect();
    same("packages".into(), ours.join("\n"), go.join("\n"));
    for file in case.list("files") {
        let key = file.text("package");
        let root = root_of(Path::new(file.text("path")), None);
        same(
            format!("the root of {}", file.text("path")),
            root.display().to_string(),
            file.text("root").to_string(),
        );
        let Some(from) = project.packages.iter().position(|x| x.key == key) else {
            continue;
        };
        for import in file.list("imports") {
            let path: Vec<&str> = import.text("path").split('/').collect();
            let Some(target) = project.target(from, &path) else {
                same(format!("{path:?}"), "none".into(), "a target".into());
                continue;
            };
            let found = project.file(&target).unwrap_or_default();
            let holds = project.directory(&target);
            let holds = holds.map(|x| (x.files, x.directories, x.is_package));
            let into = &project.packages[target.package].key;
            let named = target.is_named;
            let ours = format!(
                "{into} {} {named} {} {holds:?}",
                project.key(&target),
                found.display()
            );
            let holds = Some(import.get("directory")).filter(|x| !x.is_null());
            let holds = holds.map(|x| {
                let [files, directories]: [Vec<String>; 2] =
                    ["files", "directories"].map(|name| texts(x.get(name)));
                (files, directories, x.flag("package"))
            });
            let [into, key, found] = ["package", "key", "file"].map(|x| import.text(x));
            let named = import.flag("named");
            let go = format!("{into} {key} {named} {found} {holds:?}");
            same(format!("{path:?} in {}", file.text("path")), ours, go);
        }
    }
    parts
}

fn package(x: &nomi_project::Package, own: Option<&Manifest>) -> String {
    let mut names = x.names.clone();
    if x.key.is_empty() {
        // Go has the project's own name apart, but for a tool's.
        own.map(|own| names.remove(&own.name));
    }
    let release = match &x.origin {
        Origin::Own => String::new(),
        Origin::Directory(of) => format!("directory {of}"),
        Origin::Fetched(of) => format!("fetched {of}"),
    };
    let names = match x.manifest.is_some() || x.key.is_empty() {
        true => names,
        false => BTreeMap::new(),
    };
    let root = x.root.display();
    format!(
        "{} {root} {names:?} {release} {} {}",
        x.key, x.is_direct, x.via
    )
}

fn go_package(x: &Json, own: Option<&Manifest>) -> String {
    let names = x.get("names").fields().iter();
    let mut names: BTreeMap<_, _> = names.map(|(name, key)| (*name, key.str())).collect();
    if x.text("key").is_empty() {
        own.map(|own| names.remove(&*own.name));
    }
    let how = match (x.text("key"), x.flag("local")) {
        ("", _) => "",
        (_, true) => "directory ",
        (_, false) => "fetched ",
    };
    let release = match how {
        "" => String::new(),
        _ => format!("{how}{} {}", x.text("id"), x.text("version")),
    };
    let (key, root) = (x.text("key"), x.text("root"));
    let (direct, via) = (x.flag("direct"), x.text("via"));
    format!("{key} {root} {names:?} {release} {direct} {via}")
}

fn fields(x: &Manifest, root: &Path) -> String {
    let entries = x.entries(root);
    let carried = x.carried_locales();
    let mut x = x.clone();
    (x.path, x.nomi) = (PathBuf::new(), None);
    format!("{x:#?} {entries:?} {carried:?}")
}

/// The manifest that Go read, as the crate's own.
fn go_fields(x: &Json) -> String {
    if x.is_null() {
        return String::new();
    }
    let texts = |x: &Json, name: &str| -> Vec<String> {
        let list = x.list(name).iter();
        list.map(|x| x.str().to_string()).collect()
    };
    let some = |x: &Json, name: &str| x.has(name).then(|| texts(x, name));
    let text = |x: &Json, name: &str| x.text(name).to_string();
    let keyed = |x: &Json, name: &str| -> BTreeMap<String, Vec<String>> {
        let list = x.list(name).iter();
        list.map(|x| (text(x, "key"), texts(x, "effects")))
            .collect()
    };
    let entry = |x: &Json| Requirement {
        name: text(x, "name"),
        id: nomi_project::Id {
            repo: text(x, "repo"),
            subdir: text(x, "subdir"),
        },
        version: text(x, "version"),
        dir: text(x, "dir"),
        effects: some(x, "effects"),
        effects_in_tests: some(x, "effects_in_tests"),
    };
    let lists = x.get("effects");
    let own = Some(lists.get("self")).filter(|x| !x.is_null());
    let dependencies = Some(lists.get("dependencies")).filter(|x| !x.is_null());
    let effects = Effects {
        own: own.map(|x| OwnEffects {
            entries_required: x.flag("required"),
            effects: texts(x, "effects"),
            effects_in_tests: texts(x, "in_tests"),
            modules: Some(keyed(x, "modules")).filter(|x| !x.is_empty()),
        }),
        dependencies: dependencies.map(|x| DependencyEffects {
            entries_required: x.flag("required"),
            effects: some(x, "effects"),
            effects_in_tests: texts(x, "in_tests"),
            entries: keyed(x, "entries"),
            entries_in_tests: keyed(x, "entries_in_tests"),
        }),
    };
    let made = Manifest {
        path: PathBuf::new(),
        name: text(x, "name"),
        nomi: None,
        entry_points: texts(x, "entry_points"),
        dependencies: x.list("dependencies").iter().map(entry).collect(),
        locales: some(x, "locales"),
        partial_locales: texts(x, "partial_locales"),
        source_locale: text(x, "source_locale"),
        catalogs: text(x, "catalogs"),
        web_embedded: some(x, "web_embedded"),
        custom_currencies: texts(x, "custom_currencies"),
        effects: Some(effects).filter(|_| !lists.is_null()),
    };
    let (entries, carried) = (texts(x, "entries"), some(x, "carried"));
    format!("{made:#?} {entries:?} {carried:?}")
}
