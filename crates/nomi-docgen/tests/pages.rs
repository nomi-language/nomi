//! Holds the pages that the generator writes.
//!
//! The Examples section and the cheat sheet's page are in the repository. For
//! the others, `cases/pages.txt` has short documents written for this test,
//! each with the pages made of it, which hold every construct that the
//! generator rewrites, and modules of std with what the reference and the text for models
//! say of each. A module has the digest of the text that they are of, and one
//! that was edited since fails the test until the cases are written again.

use std::collections::{BTreeMap, BTreeSet};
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

use sources::{digest, Corrections, Input};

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

/// Says which files of `own` are not as `had` has them.
fn compare(own: &Files, had: &Files) -> BTreeMap<String, String> {
    let mut different = BTreeMap::new();
    let names = own
        .keys()
        .chain(had.keys().filter(|x| !own.contains_key(*x)));
    for name in names {
        let why = match (own.get(name), had.get(name)) {
            (Some(own), Some(had)) if own == had => continue,
            (Some(own), Some(had)) => {
                let lines = own.split('\n').zip(had.split('\n')).enumerate();
                let first = lines.into_iter().find(|x| x.1 .0 != x.1 .1);
                format!("line, made and committed: {first:?}")
            }
            (Some(_), None) => "is not committed".to_string(),
            _ => "is not made".to_string(),
        };
        different.insert(name.to_string(), why);
    }
    different
}

#[test]
fn the_cheat_sheet_is_the_one_in_the_repository() {
    let tour = root().join("tour");
    let files = llms::files(&root(), &tour, "").unwrap();
    let name = "src/content/docs/cheat-sheet.md";
    assert_eq!(files[name], fs::read_to_string(tour.join(name)).unwrap());
}

#[test]
fn the_map_of_the_site_says_what_each_page_is_about() {
    let files = llms::files(&root(), &root().join("tour"), "").unwrap();
    let map = &files["public/llms.txt"];
    let items: Vec<&str> = map.lines().filter(|x| x.starts_with("- [")).collect();
    assert!(items.len() > 40, "{} pages", items.len());
    let bare: Vec<&&str> = items.iter().filter(|x| !x.contains("): ")).collect();
    assert_eq!(bare, [&""; 0]);
}

#[test]
fn the_examples_are_those_in_the_repository() {
    let own = made(|| examples::files(&root().join("tests/exercism")));
    let had = read(&root().join("tour/src/content/docs/examples"));
    assert!(own.len() > 100, "{} files", own.len());
    assert_eq!(compare(&own, &had), BTreeMap::new());
}

/// Holds `input` to having `own` for its answers, and no other. The `wrong`
/// ones get what it is to have.
fn hold(input: &Input, own: &Files, wrong: &mut Corrections) {
    let mut other = BTreeMap::new();
    for (name, answer) in &input.answers {
        let text = own.get(name).map(|x| x.as_bytes());
        let shown = text.unwrap_or(b"(no such page)");
        if !answer.is(shown) {
            answer.show(input, name, shown);
            other.insert(name.clone(), text.map(<[u8]>::to_vec));
        }
    }
    for (name, text) in own.iter().filter(|x| !input.answers.contains_key(x.0)) {
        println!("{}: {name} is no page of the case", input.name);
        other.insert(name.clone(), Some(text.clone().into_bytes()));
    }
    if !other.is_empty() {
        wrong.insert(input.number, other);
    }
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
    let mut wrong = Corrections::new();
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
        hold(x, &own, &mut wrong);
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
    let is_writing = json::is_writing();
    let (mut all, mut edited) = (0, BTreeSet::new());
    for x in modules {
        all += 1;
        let file = format!("std/{}.nomi", x.name);
        let text = fs::read(root().join(&file)).unwrap_or_else(|e| panic!("{file}: {e}"));
        let of = format!("{:016x}", digest(&text));
        if !x.answers["of"].is(of.as_bytes()) && !is_writing {
            edited.insert(file);
            continue;
        }
        let said = api[&x.name.replace('/', "::")[..]];
        let own = Files::from([
            ("of".into(), of),
            ("page".into(), reference[&format!("{}.md", x.name)].clone()),
            (
                "api".into(),
                format!("## std::{}\n", said.trim_end_matches('\n')),
            ),
        ]);
        hold(x, &own, &mut wrong);
    }
    println!("{pages} pages of documents, {all} modules of std");
    if !edited.is_empty() {
        sources::refuse("pages.txt", &edited);
    }
    let count = wrong.len();
    if sources::correct("pages.txt", wrong) {
        return;
    }
    assert_eq!(count, 0, "cases that differ");
}
