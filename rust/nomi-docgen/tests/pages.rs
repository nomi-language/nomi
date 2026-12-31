//! Each page is the one that Go's tool writes.
//!
//! The Examples section and the cheat sheet's page are in the repository. For
//! the others, `cases/pages.txt` has a small set of documents with the pages
//! of each, and modules of std with what the reference and the text for models
//! say of each. A module has the digest of the text it had, and one that was
//! edited since is no case. The pages of the whole repository are compared
//! with those in `NOMI_DOCGEN_PAGES`, a directory that Go's tool wrote them to
//! (docs/contributing/harnesses.md).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use nomi_compile::command::on_its_own_stack;
use nomi_docgen::{examples, guide, llms, of_std, reference, spec, Files};

#[allow(dead_code)]
#[path = "../../nomi-text/tests/json/mod.rs"]
mod json;
#[allow(dead_code)]
#[path = "../../nomi-syntax/tests/sources/mod.rs"]
mod sources;

use sources::{digest, Input};

/// The files that differ from Go's, each with why. One that does not differ
/// has no place here.
const DIFFERENT: [(&str, &str); 0] = [];

fn root() -> PathBuf {
    let own = Path::new(env!("CARGO_MANIFEST_DIR"));
    own.ancestors().nth(2).unwrap().to_path_buf()
}

/// What `make` answers, on the stack that the command has.
fn made<T: Send>(make: impl FnOnce() -> Result<T, String> + Send) -> T {
    let made = on_its_own_stack(make).map_err(|x| x.to_string());
    made.and_then(|x| x).unwrap()
}

/// The files below `dir`, by their paths there.
fn read(dir: &Path) -> Files {
    let mut out = Files::new();
    let mut left = vec![dir.to_path_buf()];
    while let Some(at) = left.pop() {
        for entry in fs::read_dir(&at).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                left.push(path);
                continue;
            }
            let name = path.strip_prefix(dir).unwrap().to_str().unwrap();
            out.insert(name.into(), fs::read_to_string(&path).unwrap());
        }
    }
    out
}

/// Says which files of the section `of` are not as Go wrote them.
fn compare(of: &str, own: &Files, go: &Files, different: &mut BTreeMap<String, String>) {
    let mut same = 0;
    let names = own
        .keys()
        .chain(go.keys().filter(|x| !own.contains_key(*x)));
    for name in names {
        let why = match (own.get(name), go.get(name)) {
            (Some(own), Some(go)) if own == go => {
                same += 1;
                continue;
            }
            (Some(own), Some(go)) => {
                let lines = own.split('\n').zip(go.split('\n')).enumerate();
                let first = lines.into_iter().find(|x| x.1 .0 != x.1 .1);
                format!("line, own and Go's: {first:?}")
            }
            (Some(_), None) => "Go has none".to_string(),
            _ => "only Go has it".to_string(),
        };
        different.insert(format!("{of}/{name}"), why);
    }
    println!("{of}: {same} of {} files are Go's", go.len());
}

fn check(different: &BTreeMap<String, String>) {
    let names: Vec<&str> = different.keys().map(|x| &x[..]).collect();
    let expected: Vec<&str> = DIFFERENT.iter().map(|x| x.0).collect();
    assert_eq!(names, expected, "{different:#?}");
}

#[test]
fn the_cheat_sheet_is_the_one_in_the_repository() {
    let tour = root().join("tour");
    let files = llms::files(&root(), &tour, "").unwrap();
    let name = "src/content/docs/cheat-sheet.md";
    assert_eq!(files[name], fs::read_to_string(tour.join(name)).unwrap());
}

#[test]
fn the_examples_are_those_in_the_repository() {
    let own = made(|| examples::files(&root().join("tests/exercism")));
    let go = read(&root().join("tour/src/content/docs/examples"));
    let mut different = BTreeMap::new();
    compare("examples", &own, &go, &mut different);
    assert!(own.len() > 100, "{} files", own.len());
    assert_eq!(different, BTreeMap::new());
}

/// Whether `input` has `own` for each of its answers but `of`, and no other.
fn holds(input: &Input, own: &Files) -> bool {
    let mut is_same = true;
    for (name, answer) in input.answers.iter().filter(|x| x.0 != "of") {
        let own = own.get(name).map_or("(no such page)", |x| x);
        if !answer.is(own.as_bytes()) {
            answer.show(input, name, own.as_bytes());
            is_same = false;
        }
    }
    for name in own.keys().filter(|x| !input.answers.contains_key(*x)) {
        println!("{}: {name} is no page of the case", input.name);
        is_same = false;
    }
    is_same
}

/// A document as the pages of a section: what it answers names each by its
/// path below the site's sections.
type Section = fn(&Path) -> Result<(Files, Vec<String>), String>;

#[test]
fn the_pages_of_the_cases_are_theirs() {
    let cases = sources::cases("pages.txt");
    let place = std::env::temp_dir().join(format!("nomi-docgen-{}", std::process::id()));
    let documents = || cases.iter().filter(|x| x.population == "document");
    for x in documents() {
        let path = place.join(&x.name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, &x.source).unwrap();
    }
    let sections: [(&str, &str, Section); 3] = [
        ("docs/spec.md", "spec", spec::pages),
        ("docs/style.md", "writing", guide::writing),
        ("docs/tooling.md", "tooling", guide::tooling),
    ];
    let mut different = 0;
    let mut pages = 0;
    for x in documents() {
        let mut own = Files::new();
        if let Some((_, of, make)) = sections.iter().find(|y| y.0 == x.name) {
            let (files, unresolved) = make(&place.join(&x.name)).unwrap();
            own.extend(files.into_iter().map(|(k, v)| (format!("{of}/{k}"), v)));
            own.insert("unresolved".into(), unresolved.join("\n"));
        } else if x.name == "docs/cheatsheet.md" {
            let files = llms::files(&place, &place.join("tour"), "").unwrap();
            own.extend(files.into_iter().map(|(k, v)| (format!("tour/{k}"), v)));
        }
        pages += own.len();
        different += usize::from(!holds(x, &own));
    }

    let (reference, api) = made(|| Ok((of_std(reference::pages)?, of_std(llms::api)?)));
    let files = llms::files(&place, &place.join("tour"), &api).unwrap();
    fs::remove_dir_all(&place).unwrap();
    let api: BTreeMap<&str, &str> = files["public/llms-full.txt"]
        .split("\n## std::")
        .skip(1)
        .filter_map(|x| x.split_once('\n').map(|y| (y.0, x)))
        .collect();
    let modules = cases.iter().filter(|x| x.population == "std");
    let (mut all, mut edited) = (0, 0);
    for x in modules {
        all += 1;
        let text =
            fs::read(root().join("std").join(format!("{}.nomi", x.name))).unwrap_or_default();
        if !x.answers["of"].is(format!("{:016x}", digest(&text)).as_bytes()) {
            edited += 1;
            continue;
        }
        let said = api[&x.name.replace('/', "::")[..]];
        let own = Files::from([
            ("page".into(), reference[&format!("{}.md", x.name)].clone()),
            (
                "api".into(),
                format!("## std::{}\n", said.trim_end_matches('\n')),
            ),
        ]);
        different += usize::from(!holds(x, &own));
    }
    println!("{pages} pages of documents, {all} modules of std, {edited} edited since");
    assert!(edited < all, "each module was edited since");
    assert_eq!(different, 0, "cases that differ");
}

#[test]
fn the_other_pages_are_those_that_go_writes() {
    let Some(go) = std::env::var_os("NOMI_DOCGEN_PAGES").map(PathBuf::from) else {
        println!("NOMI_DOCGEN_PAGES names no directory of Go's pages");
        return;
    };
    let docs = root().join("docs");
    let mut different = BTreeMap::new();
    let sections = [
        ("spec", spec::pages(&docs.join("spec.md"))),
        ("writing", guide::writing(&docs.join("style.md"))),
        ("tooling", guide::tooling(&docs.join("tooling.md"))),
    ];
    for (of, made) in sections {
        let (own, unresolved) = made.unwrap();
        assert_eq!(unresolved, [""; 0], "{of}");
        compare(of, &own, &read(&go.join(of)), &mut different);
    }
    let (pages, api) = made(|| Ok((of_std(reference::pages)?, of_std(llms::api)?)));
    compare(
        "reference",
        &pages,
        &read(&go.join("reference")),
        &mut different,
    );
    // The mode reads the tour that it writes to.
    let tour = go.join("tour");
    let own = llms::files(&root(), &tour, &api).unwrap();
    let mut had = read(&tour);
    had.retain(|name, _| own.contains_key(name));
    compare("tour", &own, &had, &mut different);
    check(&different);
}
