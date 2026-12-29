//! Each recorded run, of the record's program compiled from its source by
//! this crate.
//!
//! The harness is `nomi-build`'s (`records.rs`), which says what names the
//! exports. `tests/runs.txt` lists the records that print the same transcript
//! and exit with the same status, and `tests/not_yet.txt` the others, each
//! with the reason. The test fails when either is another.
//!
//! The errors of the literals are held to Go's in the same programs, and
//! `tests/literals.txt` lists each that one side alone reports.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

use nomi_build::input::Gap;
use nomi_check::arena::FileId;
use nomi_check::source::Sources;
use nomi_compile::{check, compile, load, lower, Refused, Setting};
use nomi_project::{Manifest, Origin, Package, Project, Settings};
use nomi_syntax::token::Pos;

use json::parse;
use records::{each, hold, read, Came, Exports, Made};

#[allow(dead_code)]
#[path = "../../../nomi-build/tests/go/json.rs"]
mod json;
#[path = "../../../nomi-build/tests/go/records.rs"]
mod records;

/// How an image a record holds names the repository.
const ROOT: &str = "<root>";

static STD: LazyLock<Sources> = LazyLock::new(|| nomi_compile::std::sources().unwrap_or_default());

/// Those of the compiler's own loader, for the manifests alone.
static SETTINGS: LazyLock<Settings> =
    LazyLock::new(|| Settings::of_command(nomi_compile::std::locale_data));

#[test]
fn records_run_the_same() -> Result<(), String> {
    let Some(exports) = Exports::named() else {
        return Ok(());
    };
    let came = exports.run(made)?;
    let why: Vec<(&str, String)> = came
        .iter()
        .filter_map(|x| Some((&*x.id, reason(x)?)))
        .collect();
    let mut counts = BTreeMap::<&str, usize>::new();
    for (_, why) in &why {
        *counts.entry(why).or_default() += 1;
    }
    let mut counts: Vec<_> = counts.into_iter().collect();
    counts.sort_by_key(|x| std::cmp::Reverse(x.1));
    for (why, n) in counts {
        println!("{n:5} {why}");
    }
    if exports.some() {
        return Ok(());
    }
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let same = came.iter().filter(|x| x.ran.is_ok()).map(|x| x.id.clone());
    let same = hold(&tests.join("runs.txt"), same.collect());
    let not_yet: BTreeSet<String> = why.iter().map(|(id, why)| format!("{id}: {why}")).collect();
    same.and(hold(&tests.join("not_yet.txt"), not_yet))
}

/// Each program of the checker's export that Go refuses for a literal and
/// for nothing else. `NOMI_LITERALS_ALL=1` has those that Go accepts too.
#[test]
fn literals_are_refused_as_go_refuses_them() -> Result<(), String> {
    let Some(programs) = std::env::var_os("NOMI_CHECK_CASES").map(PathBuf::from) else {
        return Ok(());
    };
    let only = std::env::var("NOMI_BUILD_ONLY").unwrap_or_default();
    let whole = std::env::var_os("NOMI_LITERALS_ALL").is_some();
    let index = read(&programs.join("index.json"))?;
    let index = parse(&index)?;
    let all = index
        .list("programs")
        .iter()
        .map(|x| (x.text("id"), x.text("dir")));
    let all: Vec<(&str, &str)> = all.filter(|x| x.0.contains(&only)).collect();
    let found = each(&all, |(id, dir)| {
        literal_errors(id, &programs.join(dir), whole)
    });
    let (mut same, mut compared, mut differ) = (0, 0, BTreeSet::new());
    for found in found {
        let Some((go, own)) = found? else {
            continue;
        };
        compared += 1;
        if go == own {
            same += go.len();
            continue;
        }
        let of = |side: &str, own: &[String], other: &[String]| {
            let own = own.iter().filter(|x| !other.contains(x));
            own.map(|x| format!("{side}: {x}")).collect::<Vec<_>>()
        };
        let lines = [of("go", &go, &own), of("rust", &own, &go)].concat();
        same += go.iter().filter(|x| own.contains(x)).count();
        if lines.is_empty() {
            differ.insert(format!("both, in another order: {}", own.join(" ")));
        }
        differ.extend(lines);
    }
    println!("programs compared: {compared}");
    println!(
        "errors of literals that agree: {same}; lines that differ: {}",
        differ.len()
    );
    if !only.is_empty() {
        differ.iter().for_each(|x| println!("{x}"));
        return Ok(());
    }
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    hold(&tests.join("literals.txt"), differ)
}

/// Go's errors of a program, and this crate's.
type Errors = (Vec<String>, Vec<String>);

/// The errors of the literals of a program, Go's and this crate's. None for
/// one that is wrong in another way, or that is not lowered, and unless
/// `whole` for one that Go accepts.
fn literal_errors(id: &str, dir: &Path, whole: bool) -> Result<Option<Errors>, String> {
    let rows = read(&dir.join("diagnostics.jsonl"))?;
    let mut go = Vec::new();
    for row in rows.lines() {
        let row = parse(row)?;
        if row.text("phase") != "literal" {
            if row.text("severity") == "error" {
                return Ok(None);
            }
            continue;
        }
        let number = |x: &str| row.int(x);
        let hints: Vec<&str> = row.list("hints").iter().map(|x| x.str()).collect();
        go.push(format!(
            "{id} {}:{}:{}-{}:{} [{}] {} | {}",
            row.text("file"),
            number("line"),
            number("col"),
            number("end_line"),
            number("end_col"),
            row.text("code"),
            row.text("message"),
            hints.join(" | "),
        ));
    }
    if go.is_empty() && !whole {
        return Ok(None);
    }
    let (sources, names, manifest) = program(dir)?;
    // TEMP
    let mark = Path::new("/private/tmp/claude-501/-Users-davidbaldwin-Personal-projects-nomi-main/78f86e33-1771-4b49-97e6-806e3cf43fd6/scratchpad/lits/ids").join(id.replace('/', "_"));
    std::fs::write(&mark, "").unwrap();
    let paths = names.iter();
    let paths = paths.map(|(&file, x)| (file, x.trim_start_matches("<root>/").to_string()));
    let paths = paths.collect();
    let Ok(program) = check(&sources, &names) else {
        return Ok(None);
    };
    let setting = Setting {
        names: &names,
        paths: &paths,
        root: ROOT,
        manifest: manifest.as_deref(),
    };
    let own = match lower(&sources, program, setting) {
        Ok(_) => Vec::new(),
        Err(Refused::Builder(_)) => return Ok(None),
        Err(Refused::Checker(all)) => all,
    };
    std::fs::remove_file(&mark).unwrap(); // TEMP
    let own = own.iter().map(|x| {
        format!(
            "{id} {}:{}:{}-{}:{} [{}] {} | {}",
            x.path,
            x.pos.line,
            x.pos.col,
            x.end.line,
            x.end.col,
            x.code,
            x.message,
            x.hints.join(" | "),
        )
    });
    Ok(Some((go, own.collect())))
}

/// Why a record does not run the same: why the function it came to is not in
/// the image, or what it did.
fn reason(came: &Came) -> Option<String> {
    let how = came.ran.as_ref().err()?;
    let left_out = || came.left_out.iter().filter_map(|x| x.split_once(": "));
    let missing = match how.split_once("no module holds ") {
        Some((_, name)) => left_out().find(|x| x.0.trim_matches('"') == name),
        None if how == "no image" => left_out().next_back(),
        None if how.ends_with("the program has no main") => left_out().find(|x| x.0 == "main"),
        None if how.ends_with("the image holds no test") => left_out().next(),
        // A test that is left out has no line in the transcript.
        None if how.starts_with("line ") => left_out().find(|x| x.0.starts_with("test/")),
        None => None,
    };
    let why = missing.map_or(&**how, |x| x.1);
    Some(
        why.lines()
            .next()
            .unwrap_or_default()
            .chars()
            .take(160)
            .collect(),
    )
}

/// Compiles the exported program in `dir`, whose image from Go is `own`. One
/// that lists locales carries the same data as Go's, and the others' is left
/// out of both.
fn made(dir: &Path, own: &[u8]) -> Result<Made, String> {
    let (sources, names, manifest) = program(dir)?;
    let setting = Setting {
        names: &names,
        paths: &names,
        root: ROOT,
        manifest: manifest.as_deref(),
    };
    let mut made = compile(&sources, setting).map_err(|why| match why {
        Refused::Checker(all) => {
            let all = all.iter().map(|x| x.short(&|x| x.to_string()));
            let all: Vec<String> = all.collect();
            format!("the checker refuses it: {}", all.join("\n"))
        }
        Refused::Builder(Gap(why)) => why,
    })?;
    if manifest.as_ref().is_some_and(|x| x.locales.is_some()) {
        let carried = nomi_compile::std::locales_of(manifest.as_deref());
        let own = nomi_image::decode(own).map_err(|e| e.to_string())?;
        if own.strings.get(own.locales.0 as usize).map(|x| &x[..]) != Some(&carried[..]) {
            return Err("the image carries other locale data than Go's".into());
        }
        made.carry(carried);
    }
    Ok((made.bytes()?, made.gaps))
}

/// The files of an exported program, what an image calls each of its own, and
/// the manifest of its own package.
type Exported = (Sources, BTreeMap<FileId, String>, Option<Arc<Manifest>>);

fn program(dir: &Path) -> Result<Exported, String> {
    let manifest = read(&dir.join("manifest.json"))?;
    let manifest = parse(&manifest)?;
    let mut sources = STD.clone();
    let mut names = BTreeMap::new();
    if manifest.text("population") == "std" {
        let module = manifest.text("entry").trim_end_matches(".nomi");
        sources.entry = sources.find(module);
        return Ok((sources, names, None));
    }
    let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    // Each package's directory, and the files of it.
    let mut packages = BTreeMap::<&str, (PathBuf, Vec<FileId>)>::new();
    let mut prefix = "";
    for file in manifest.list("files") {
        let [name, package, module] = ["name", "package", "origin"].map(|x| file.text(x));
        let kept = dir.join("src").join(name);
        let path = match kept.exists() {
            true => kept,
            false => {
                prefix = "<root>/";
                repository.join(name)
            }
        };
        let id = sources.add(package, module, &read(&path)?);
        let id = id.map_err(|why| why.at(Pos::default()).message)?;
        // A dependency's modules start with its name, which is no directory
        // of its own.
        let up = module.split('/').count() - usize::from(!package.is_empty());
        let root = path.ancestors().nth(up.max(1)).unwrap_or(&path);
        let of = packages.entry(package);
        of.or_insert_with(|| (root.into(), Vec::new())).1.push(id);
        names.insert(id, name.to_string());
        if name == manifest.text("entry") {
            sources.entry = Some(id);
        }
    }
    for name in names.values_mut() {
        name.insert_str(0, prefix);
    }
    // The export says nothing of how one package's files name another, which
    // is by its key in every record.
    let keys = packages.keys().filter(|x| !x.is_empty());
    let keys: BTreeMap<_, _> = keys.map(|x| (x.to_string(), x.to_string())).collect();
    let (mut project, mut read) = (Vec::new(), Vec::new());
    for (package, (root, files)) in packages {
        let manifest = Manifest::load(&root, &SETTINGS).map_err(|x| x.to_string())?;
        let mut names = keys.clone();
        names.extend(manifest.iter().map(|x| (x.name.clone(), package.into())));
        project.push(Package {
            key: package.into(),
            root,
            manifest: manifest.map(Arc::new),
            names,
            origin: Origin::Own,
            is_direct: false,
            via: String::new(),
        });
        read.push(files);
    }
    let own = project.iter().find(|x| x.key.is_empty());
    let own = own.ok_or("no file of it parses")?.manifest.clone();
    let project = Project {
        packages: project,
        missing: Vec::new(),
        workspace: None,
    };
    load::describe(&mut sources, project, &read);
    Ok((sources, names, own))
}
