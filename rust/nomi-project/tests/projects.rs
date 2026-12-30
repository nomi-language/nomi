//! Each project that `TestProjectExport` (internal/analysis) loads, loaded
//! here with the same answer: the manifest, the packages, what each import in
//! each file names, or the error.
//!
//! `NOMI_PROJECT_CASES` names the export's directory. Without it the test
//! checks nothing.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

use json::{parse, Json};
use nomi_locale::Data;
use nomi_project::files::root_of;
use nomi_project::manifest::{DependencyEffects, Effects, OwnEffects, Requirement};
use nomi_project::{missing_hint, Manifest, Origin, Problem, Project, Settings};

#[allow(dead_code)]
#[path = "../../nomi-build/tests/go/json.rs"]
mod json;

fn locales() -> &'static Data {
    static ALL: LazyLock<Data> = LazyLock::new(|| {
        let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../internal/cldrfull");
        let mut data = Data::default();
        for name in ["root.cldr", "locales.cldr"] {
            let bundle = std::fs::read(from.join(name)).unwrap_or_default();
            assert_eq!(data.read(&bundle), Ok(()), "{name}");
        }
        data
    });
    &ALL
}

#[test]
fn projects_load_the_same() -> Result<(), String> {
    let Some(dir) = std::env::var_os("NOMI_PROJECT_CASES") else {
        return Ok(());
    };
    let cases = Path::new(&dir).join("projects.json");
    let cases = std::fs::read_to_string(&cases).map_err(|x| format!("{}: {x}", cases.display()))?;
    let cases = parse(&cases)?;
    let mut counts = BTreeMap::<&str, usize>::new();
    let mut wrong = Vec::new();
    for case in cases.list("projects") {
        let settings = Settings {
            locales,
            release: None,
            cache: Some(cases.text("cache").into()),
            std: Some(cases.text("std").into()),
            main_package: Some(case.text("main"))
                .filter(|x| !x.is_empty())
                .map(PathBuf::from),
            is_strict: case.flag("strict"),
            edited: Arc::default(),
        };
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
                *counts.entry("imports").or_default() += compare(&project, case, &mut differs);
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

/// Compares what loaded, and answers how many imports it has.
fn compare(project: &Project, case: &Json, differs: &mut Vec<String>) -> usize {
    let mut same = |what: String, ours: String, go: String| {
        if ours != go {
            differs.push(format!("{what} is {ours}\n    Go has {go}"));
        }
    };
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
    let mut count = 0;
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
            count += 1;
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
    count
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
