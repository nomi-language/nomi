//! Each committed project, loaded with the answer that is written of it: the
//! manifest, the packages, what each import in each file names, or the error.
//!
//! `cases/projects.txt` holds them in the form of nomi-syntax's
//! `tests/sources`: the text of each file (`file`), and what loads from each
//! directory, as a run does and as a check does (`project` and `strict`).
//! `$HERE` is the directory that the test writes the files to.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

use nomi_locale::Data;
use nomi_project::files::{real, root_of, slashed};
use nomi_project::{missing_hint, Manifest, Origin, Project, Settings};

#[allow(dead_code)]
#[path = "../../nomi-text/tests/json/mod.rs"]
mod json;
#[allow(dead_code)]
mod reader;
#[allow(dead_code)]
#[path = "../../nomi-syntax/tests/sources/mod.rs"]
mod sources;
use reader::Json;
use sources::Answer;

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
    let own = real(&std::env::temp_dir()).unwrap();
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
    let std = real(&std).unwrap();
    let shown = [(own, "$HERE"), (&std, "$STD")].map(|x| (slashed(x.0), x.1));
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
                let parts = loaded(&project, &queries(&imports));
                let parts = parts.iter().map(|(what, is)| format!("{what}: {is}"));
                parts.collect::<Vec<_>>().join("\n")
            }
        };
        let (ours, wanted) = (plain(&ours), text("loads"));
        if ours != wanted {
            let (population, name) = (&case.population, &case.name);
            wrong.push(format!("{population} {name}: {ours}\n  is to be: {wanted}"));
            let answer = Answer::Text(ours.into_bytes());
            case.answers.insert("loads".to_string(), answer);
        }
    }
    if json::is_writing() {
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

/// The files and the imports to look up: a line for a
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

/// The parts of what loaded, each by its name, with each import of `queries`.
fn loaded(project: &Project, queries: &Json) -> Vec<(String, String)> {
    let mut parts = Vec::new();
    let mut add = |what: String, is: String| parts.push((what, is));
    let manifest = project.own().manifest.as_deref();
    let own = &project.own().root;
    let written = manifest.map(|x| fields(x, own));
    add("the manifest".into(), written.unwrap_or_default());
    let missing: Vec<_> = project.missing.iter().map(|x| x.to_string()).collect();
    add("what is missing".into(), format!("{missing:?}"));
    if !missing.is_empty() {
        assert!(missing_hint(&project.missing).contains(&missing[0]));
    }
    let workspace = project.workspace.as_ref();
    let workspace = workspace.map(|x| {
        let members: Vec<String> = x.members.iter().map(|x| slashed(x)).collect();
        (slashed(&x.root), members)
    });
    add("the workspace".into(), format!("{workspace:?}"));
    let packages = project.packages.iter().map(|x| package(x, manifest));
    add("packages".into(), packages.collect::<Vec<_>>().join("\n"));
    for file in queries.list("files") {
        let key = file.text("package");
        let root = root_of(Path::new(file.text("path")), None);
        add(
            format!("the root of {}", file.text("path")),
            slashed(&root),
        );
        let Some(from) = project.packages.iter().position(|x| x.key == key) else {
            continue;
        };
        for import in file.list("imports") {
            let path: Vec<&str> = import.text("path").split('/').collect();
            let Some(target) = project.target(from, &path) else {
                add(format!("{path:?}"), "none".into());
                continue;
            };
            let found = project.file(&target).unwrap_or_default();
            let holds = project.directory(&target);
            let holds = holds.map(|x| (x.files, x.directories, x.is_package));
            let into = &project.packages[target.package].key;
            let named = target.is_named;
            let is = format!(
                "{into} {} {named} {} {holds:?}",
                project.key(&target),
                slashed(&found)
            );
            add(format!("{path:?} in {}", file.text("path")), is);
        }
    }
    parts
}

fn package(x: &nomi_project::Package, own: Option<&Manifest>) -> String {
    let mut names = x.names.clone();
    if x.key.is_empty() {
        // The project's own name is in its manifest.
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
    let root = slashed(&x.root);
    format!(
        "{} {root} {names:?} {release} {} {}",
        x.key, x.is_direct, x.via
    )
}

fn fields(x: &Manifest, root: &Path) -> String {
    let entries = x.entries(root);
    let carried = x.carried_locales();
    let mut x = x.clone();
    (x.path, x.nomi) = (PathBuf::new(), None);
    format!("{x:#?} {entries:?} {carried:?}")
}
