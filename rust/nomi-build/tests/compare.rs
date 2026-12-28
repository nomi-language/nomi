//! Each function the Go builder makes of a program, against the one this
//! crate makes of what the Go checker says of it, and each dispatch row.
//!
//! `NOMI_CHECK_CASES` names a directory `TestCheckExport` (`vmhost`) wrote;
//! without it the test does nothing. `tests/not_yet.txt` lists the programs
//! that do not agree whole, each with how many of its functions do, and those
//! with a row this crate does not make. The test fails when a count is
//! another, so a function that starts or stops agreeing shows. Functions of
//! the image that no other function or row names are counted apart. `NOMI_BUILD_UPDATE=1` writes the list again.
//!
//! `NOMI_BUILD_SHOW` names a directory for what differs: both texts of the
//! functions that were built and are not the same, and why the others were
//! not. `NOMI_BUILD_ONLY` keeps the programs whose id holds it.

mod export;

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use nomi_build::input::{Checker, Gap, Home};
use nomi_build::lower::{Builder, Instance, Item};
use nomi_build::text;

use export::json::parse;
use export::source::{read, Source, Std, Text, Texts};
use export::world::World;

const POPULATIONS: [&str; 6] = ["std", "files", "embedded", "tour", "spec", "go"];

/// How one program came out.
#[derive(Default)]
struct Outcome {
    id: String,
    functions: usize,
    agree: usize,
    /// The functions nothing in the image reaches: neither another function
    /// nor a row of its tables names them.
    idle: usize,
    /// The dispatch rows of the image, and those of them not made.
    rows: usize,
    rowless: Vec<String>,
    /// Why a function was not built, and how many it stands for.
    gaps: Vec<(String, String, usize)>,
    /// Why a function that the image does not hold was not built.
    aside: Vec<(String, String)>,
    /// The functions that differ: name, expected and made.
    differ: Vec<(String, String, String)>,
}

/// A function with those it makes values of, which are lowered with it.
struct Expected {
    name: String,
    text: String,
    nested: Vec<(String, String)>,
}

/// The functions of an image in the export's form.
fn expected(image: &str) -> Vec<Expected> {
    let mut found: Vec<(String, String)> = Vec::new();
    let mut open = false;
    for line in image.lines() {
        let line = &untitled(line);
        if let Some(rest) = line.strip_prefix("func ") {
            found.push((function_name(&placed(rest)).to_string(), String::new()));
            open = true;
        } else if !line.starts_with(' ') {
            open = false;
        }
        if open {
            if let Some((_, text)) = found.last_mut() {
                text.push_str(&placed(line));
                text.push('\n');
            }
        }
    }
    let mut out: Vec<Expected> = Vec::new();
    for (name, text) in found {
        match out.last_mut() {
            Some(outer) if name.starts_with(&format!("{}/", outer.name)) => {
                outer.nested.push((name, text));
            }
            _ => out.push(Expected {
                name,
                text,
                nested: Vec::new(),
            }),
        }
    }
    out
}

/// `line` without the title of the test it starts: the test's place among the
/// program's names it.
fn untitled(line: &str) -> String {
    let title = line.strip_prefix("func test/").and_then(|rest| {
        let (number, title) = rest.split_once(' ')?;
        let end = title.find("\" () in ")?;
        (!number.contains('/')).then_some((number, &title[end + 1..]))
    });
    match title {
        Some((number, rest)) => format!("func test/{number} \"test/{number}\"{rest}"),
        None => line.to_string(),
    }
}

/// `@"main.main"/1` from what follows `func `.
fn function_name(rest: &str) -> &str {
    if rest.starts_with("test/") || rest.starts_with("site/") {
        return &rest[..rest.find(' ').unwrap_or(rest.len())];
    }
    let bytes = rest.as_bytes();
    let mut i = if rest.starts_with('@') { 2 } else { 1 };
    while i < bytes.len() && bytes[i] != b'"' {
        i += if bytes[i] == b'\\' { 2 } else { 1 };
    }
    let end = rest[i..].find(' ').map_or(rest.len(), |n| i + n);
    &rest[..end]
}

/// `line` in the form this crate prints. The places no text holds are written
/// `@~`: which made-up line one has is a number of the checker's. And Go
/// lowers some of std once and the rest again for each program, whose names
/// end in `<>`; here every function of std is lowered when it is reached.
fn placed(line: &str) -> String {
    let mut parts = line.split("@\"std/");
    let mut line = parts.next().unwrap_or_default().to_string();
    for part in parts {
        let (name, rest) = part.split_once('"').unwrap_or((part, ""));
        line += &format!("@\"std/{}\"{rest}", name.replacen("<>", "", 1));
    }
    // One printed as its module's: `"path.join<>"`.
    if let Some((before, rest)) = line.split_once("<>\"") {
        if let Some((start, name)) = before.rsplit_once('"') {
            let name = name.rsplit('.').next().unwrap_or(name);
            line = format!("{start}\"{name}\"{rest}");
        }
    }
    // A name of a made value holds the made-up place it is read at.
    let of = line.match_indices("%record");
    let of: Vec<_> = of.map(|(at, name)| at + name.len()).collect();
    for from in of.into_iter().rev() {
        let place = |c: char| c.is_ascii_digit() || c == '.';
        let end = line[from..]
            .find(|c| !place(c))
            .map_or(line.len(), |n| from + n);
        if line[from..end].find('.').is_some_and(|n| n > 7) {
            line.replace_range(from..end, "~");
        }
    }
    let mut out = String::new();
    let mut rest = &*line;
    while let Some(at) = rest.find('@') {
        let (before, from) = rest.split_at(at);
        let digits = |c: char| c.is_ascii_digit() || c == ':' || c == '-';
        let end = 1 + from[1..].find(|c| !digits(c)).unwrap_or(from.len() - 1);
        out.push_str(before);
        // One before the start of a line is one too.
        if from[..end].contains(":-") {
            out.push_str("@~");
            rest = &from[end..];
            continue;
        }
        match end > 1 && from[end..].starts_with('~') {
            true => {
                out.push_str("@~");
                rest = &from[end + 1..];
            }
            false => {
                out.push_str(&from[..end]);
                rest = &from[end..];
            }
        }
    }
    out + rest
}

struct Export {
    dir: PathBuf,
    root: PathBuf,
    std: &'static Std,
}

impl Export {
    fn program(&self, dir: &Path) -> Result<Option<Outcome>, String> {
        let manifest = read(&dir.join("manifest.json"))?;
        let manifest = parse(&manifest)?;
        if !manifest.flag("lowered") {
            return Ok(None);
        }
        let id = manifest.text("id").to_string();
        let image = read(&dir.join("image.txt"))?;
        let want = expected(&image);
        let functions = want.iter().map(|e| 1 + e.nested.len()).sum();
        let mut out = Outcome {
            id,
            functions,
            ..Outcome::default()
        };
        let is_std = manifest.text("population") == "std";
        let texts;
        let own;
        let user: &Source = match is_std {
            true => self.std.module(manifest.text("entry"))?,
            false => {
                let mut files = HashMap::new();
                for f in manifest.list("files") {
                    let name = f.text("name");
                    let kept = dir.join("src").join(name);
                    let path = match kept.exists() {
                        true => kept,
                        false => self.root.join(name),
                    };
                    let origin = f.text("origin").to_string();
                    files.insert(name.to_string(), Text::new(&read(&path)?, origin, false));
                }
                texts = Texts::read(dir)?;
                own = Source::parse(&texts, files)?;
                &own
            }
        };
        self.compare(user, manifest.text("entry"), (want, &image), &mut out);
        Ok(Some(out))
    }

    fn compare<'a>(
        &self,
        user: &'a Source<'a>,
        entry: &str,
        (want, image): (Vec<Expected>, &str),
        out: &mut Outcome,
    ) {
        let mut wanted: HashMap<String, Vec<Expected>> = HashMap::new();
        for e in want {
            wanted.entry(e.name.clone()).or_default().push(e);
        }
        let world = match World::new(user, self.std, entry) {
            Ok(world) => world,
            Err(Gap(why)) => return lost(wanted, &why, out),
        };
        let mut builder = Builder::new(&world);
        let mut work: Vec<Item> = roots(&world);
        let _ = world.link();
        let left = world.left_to_std().unwrap_or_default().into_iter();
        work.extend(left.map(|(id, func)| Item::Inherited(id, func)));
        let mut seen: HashSet<Item> = work.iter().cloned().collect();
        // What the export leaves out, std's own, may reach what it holds. It
        // is lowered when the rest has reached no more.
        let mut aside = VecDeque::new();
        let rows = image.lines().filter_map(|l| l.strip_prefix("  dispatch "));
        let mut rows: HashSet<String> = rows.map(placed).collect();
        out.rows = rows.len();
        let (mut at, mut followed) = (0, 0);
        loop {
            let (item, again) = match work.get(at).cloned() {
                Some(item) => (item, false),
                None if wanted.is_empty() || followed == MOST_FOLLOWED => break,
                None => match aside.pop_front() {
                    Some(item) => (item, true),
                    None => break,
                },
            };
            at += usize::from(!again);
            followed += usize::from(again);
            let name = builder.name(&item);
            if let Ok(Some(row)) = builder.dispatch_row(&item) {
                let text = text::row(&builder.pool.image, &row);
                rows.remove(text.strip_prefix("dispatch ").unwrap_or_default());
            }
            let host = match &item {
                Item::Function(of) => world.tables().func(of.func).host,
                _ => false,
            };
            if host {
                continue;
            }
            let kept = wanted.contains_key(&name);
            if !kept && !again {
                aside.push_back(item);
                continue;
            }
            let made = builder.function(&item).map(|f| match kept {
                true => text::functions(&builder.pool.image, f, &name),
                false => Vec::new(),
            });
            for next in builder.take_reached() {
                if seen.insert(next.clone()) {
                    work.push(next);
                }
            }
            // Two made for types of one short name have one name.
            let same = |e: &Expected| made.as_ref().is_ok_and(|m| agrees(e, m));
            let Some(expected) = wanted.get_mut(&name).and_then(|all| {
                let at = all.iter().position(same).or(all.len().checked_sub(1))?;
                Some(all.remove(at))
            }) else {
                // A gap in it hides what it reaches.
                if let Err(Gap(why)) = made {
                    out.aside.push((why, name));
                }
                continue;
            };
            wanted.retain(|_, all| !all.is_empty());
            match made {
                Ok(made) => check(expected, made, out),
                Err(Gap(why)) => {
                    let n = 1 + expected.nested.len();
                    out.gaps.push((why, expected.name, n));
                }
            }
        }
        let idle = idle(image, &wanted);
        let mut count = 0;
        for (name, all) in &mut wanted {
            if idle.contains(name) {
                for e in all.drain(..) {
                    count += 1 + e.nested.len();
                    out.aside.push(("nothing reaches it".into(), e.name));
                }
            }
        }
        out.idle = count;
        out.rowless = rows.into_iter().collect();
        lost(wanted, "not reached", out);
    }
}

/// The most functions the export leaves out that are lowered for one program.
const MOST_FOLLOWED: usize = 1000;

/// What the program holds whether or not anything calls it: each function
/// with no type parameters around it, its defaults, and each `once`.
fn roots(world: &World) -> Vec<Item> {
    let _ = world.link_std();
    let mut out: Vec<Item> = world.onces().into_iter().map(Item::Once).collect();
    out.extend((0..world.tests()).map(Item::Test));
    out.extend((0..world.startups()).map(Item::Startup));
    out.extend((0..world.sites()).map(Item::Site));
    for func in world.functions() {
        if world.read_function(func).is_err() {
            continue;
        }
        let decl = world.tables().func(func);
        let holder = match decl.home {
            Home::Impl(id) => world.read_impl(id).map_or(1, |i| i.type_params.len()),
            Home::Interface(_) => 1,
            _ => 0,
        };
        if holder + decl.type_params.len() > 0 {
            continue;
        }
        let of = Instance {
            func,
            args: Vec::new(),
            via: None,
        };
        let entry = &*world.tables().file(decl.file).module == world.entry();
        let boots = decl.boot && (entry || world.startups() > 0);
        let main = entry && &*decl.name == "main" && decl.params.is_empty();
        if (boots || main) && decl.home == Home::Module {
            out.push(Item::Ended(func));
        }
        let defaults = world.defaults(func).into_iter();
        out.extend(defaults.map(|slot| Item::Default(of.clone(), slot)));
        out.push(Item::Function(of));
    }
    for of in world.passed_down().unwrap_or_default() {
        let defaults = world.defaults(of.func).into_iter();
        out.extend(defaults.map(|slot| Item::Default(of.clone(), slot)));
        out.push(Item::Function(of));
    }
    out
}

/// Those of `lost` that nothing in the image reaches. An instance the Go
/// builder made for a function it left out after is one.
fn idle(image: &str, lost: &HashMap<String, Vec<Expected>>) -> HashSet<String> {
    // A row names the check of a subtype's literal by its number alone.
    let mut idle: HashSet<String> = lost.keys().cloned().collect();
    let mut names: HashMap<&str, Vec<String>> = HashMap::new();
    let mut within = None;
    let mut work: Vec<String> = lost
        .keys()
        .filter(|n| n.starts_with("site/"))
        .cloned()
        .collect();
    // Go makes a generic function of an interface's for each impl at every
    // type std's own code calls it at, whether or not the program has that
    // code. Such a row reaches nothing when no call names its method.
    let called: HashSet<String> = image
        .lines()
        .filter(|l| l.contains("form=CalleeDispatched") && !lost.is_empty())
        .flat_map(|l| named(l).into_iter().map(String::from).collect::<Vec<_>>())
        .collect();
    let spare = |line: &str| {
        let row = line.strip_prefix("  dispatch method=");
        let method = row.map(function_name);
        method.is_some_and(|m| m.ends_with(">\"") && !called.contains(m))
    };
    for line in image.lines().filter(|l| !lost.is_empty() && !spare(l)) {
        let line = &placed(line);
        if let Some(rest) = line.strip_prefix("func ") {
            let name = outer(function_name(rest));
            within = lost.get_key_value(name).map(|(name, _)| &**name);
            continue;
        }
        if !line.starts_with(' ') {
            within = None;
        }
        let found = named(line).into_iter().map(outer);
        let found = found
            .filter(|name| lost.contains_key(*name))
            .map(String::from);
        match within {
            Some(name) => names.entry(name).or_default().extend(found),
            None => work.extend(found),
        }
    }
    while let Some(name) = work.pop() {
        if idle.remove(&name) {
            work.extend(names.remove(&*name).unwrap_or_default());
        }
    }
    idle
}

/// The quoted names in a line, `@"main.main"/1` and `"main failure"`.
fn named(line: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(quote) = line[at..].find('"').map(|n| at + n) {
        let linked = line[..quote].ends_with('@');
        let from = quote - usize::from(linked);
        let name = function_name(&line[from..]);
        out.push(name);
        at = from + name.len();
    }
    out
}

/// The function `name` is in: `@"main.main"` of `@"main.main"/1`.
fn outer(name: &str) -> &str {
    let end = name.rfind('"').map_or(0, |n| n + 1);
    match end {
        0 => name,
        _ => &name[..end],
    }
}

fn lost(wanted: HashMap<String, Vec<Expected>>, why: &str, out: &mut Outcome) {
    for e in wanted.into_values().flatten() {
        out.gaps.push((why.to_string(), e.name, 1 + e.nested.len()));
    }
}

/// Whether `made` is `want`, but for the functions inside it.
fn agrees(want: &Expected, made: &[(String, String)]) -> bool {
    made.iter().any(|(n, t)| *n == want.name && *t == want.text)
}

fn check(want: Expected, made: Vec<(String, String)>, out: &mut Outcome) {
    let mut made: HashMap<String, String> = made.into_iter().collect();
    let all = std::iter::once((want.name, want.text)).chain(want.nested);
    for (name, want) in all {
        match made.remove(&name) {
            Some(text) if text == want => out.agree += 1,
            text => out.differ.push((name, want, text.unwrap_or_default())),
        }
    }
}

fn programs(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let only = std::env::var("NOMI_BUILD_ONLY").unwrap_or_default();
    let mut out = Vec::new();
    for population in POPULATIONS {
        let at = dir.join(population);
        let entries = std::fs::read_dir(&at).map_err(|e| format!("{}: {e}", at.display()))?;
        for entry in entries {
            let path = entry.map_err(|e| e.to_string())?.path();
            if format!(
                "{population}/{}",
                path.file_name().unwrap_or_default().to_string_lossy()
            )
            .contains(&only)
            {
                out.push(path);
            }
        }
    }
    out.sort();
    Ok(out)
}

fn show(dir: &Path, outcomes: &[Outcome]) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let mut gaps: BTreeMap<&str, (usize, usize, &str, &str)> = BTreeMap::new();
    let (mut differ, mut summary, mut all) = (String::new(), String::new(), String::new());
    for o in outcomes {
        for (why, name, n) in &o.gaps {
            let entry = gaps.entry(why).or_insert((0, 0, &o.id, name));
            entry.0 += n;
            entry.1 += 1;
            let _ = writeln!(all, "{}\t{n}\t{name}\t{why}", o.id);
        }
        for (name, want, made) in &o.differ {
            let _ = writeln!(differ, "=== {} {name}\n{want}--- made\n{made}", o.id);
        }
    }
    let mut gaps: Vec<_> = gaps.into_iter().collect();
    gaps.sort_by_key(|(_, (n, ..))| std::cmp::Reverse(*n));
    for (why, (n, calls, id, name)) in gaps {
        let _ = writeln!(summary, "{n} {calls} {why}  [{id} {name}]");
    }
    std::fs::write(dir.join("gaps.txt"), summary)?;
    let mut aside = String::new();
    for o in outcomes {
        for (why, name) in &o.aside {
            let _ = writeln!(aside, "{}\t{why}\t{name}", o.id);
        }
    }
    std::fs::write(dir.join("aside.txt"), aside)?;
    let mut rows = String::new();
    for o in outcomes {
        for row in &o.rowless {
            let _ = writeln!(rows, "{}\t{row}", o.id);
        }
    }
    std::fs::write(dir.join("rows.txt"), rows)?;
    std::fs::write(dir.join("lost.txt"), all)?;
    std::fs::write(dir.join("differ.txt"), differ)
}

#[test]
fn functions_match_go() -> Result<(), String> {
    let Some(dir) = std::env::var_os("NOMI_CHECK_CASES").map(PathBuf::from) else {
        return Ok(());
    };
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = here.join("../..");
    let std: &'static Std = Box::leak(Box::new(Std::new(dir.clone(), root.clone())));
    let export = Export { dir, root, std };
    let programs = programs(&export.dir)?;
    let next = AtomicUsize::new(0);
    let done = Mutex::new((Vec::new(), Vec::new()));
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    std::thread::scope(|s| {
        for _ in 0..threads {
            let work = || {
                while let Some(dir) = programs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let outcome = export.program(dir);
                    let Ok(mut done) = done.lock() else { return };
                    match outcome {
                        Ok(outcome) => done.0.extend(outcome),
                        Err(why) => done.1.push(format!("{}: {why}", dir.display())),
                    }
                }
            };
            let _ = std::thread::Builder::new()
                .stack_size(256 << 20)
                .spawn_scoped(s, work);
        }
    });
    let (mut outcomes, broken) = done.into_inner().map_err(|e| e.to_string())?;
    if !broken.is_empty() {
        return Err(broken.join("\n"));
    }
    outcomes.sort_by(|a, b| a.id.cmp(&b.id));
    if let Some(dir) = std::env::var_os("NOMI_BUILD_SHOW") {
        show(Path::new(&dir), &outcomes).map_err(|e| e.to_string())?;
    }
    let sum = |f: fn(&Outcome) -> usize| outcomes.iter().map(f).sum::<usize>();
    let functions = sum(|o| o.functions);
    let whole = outcomes
        .iter()
        .filter(|o| o.agree + o.idle == o.functions)
        .count();
    println!(
        "functions agreeing: {} of {functions}; programs: {whole} of {}; differing: {}; nothing reaches: {}",
        sum(|o| o.agree),
        outcomes.len(),
        sum(|o| o.differ.len()),
        sum(|o| o.idle),
    );
    let rows = sum(|o| o.rows);
    println!(
        "dispatch rows made: {} of {rows}",
        rows - sum(|o| o.rowless.len())
    );
    if std::env::var_os("NOMI_BUILD_ONLY").is_some() {
        return Ok(());
    }
    let mut now = String::new();
    for o in &outcomes {
        let functions = o.functions - o.idle;
        if o.agree != functions {
            let _ = writeln!(now, "{} {}/{functions}", o.id, o.agree);
        }
        if !o.rowless.is_empty() {
            let made = o.rows - o.rowless.len();
            let _ = writeln!(now, "{} rows {made}/{}", o.id, o.rows);
        }
    }
    let list = here.join("tests/not_yet.txt");
    if std::env::var_os("NOMI_BUILD_UPDATE").is_some() {
        return std::fs::write(&list, now).map_err(|e| e.to_string());
    }
    let had = read(&list)?;
    let had: HashSet<&str> = had.lines().collect();
    let now: HashSet<&str> = now.lines().collect();
    let mut changed: Vec<String> = had.difference(&now).map(|l| format!("- {l}")).collect();
    changed.extend(now.difference(&had).map(|l| format!("+ {l}")));
    changed.sort_by(|a, b| a[2..].cmp(&b[2..]));
    match changed.is_empty() {
        true => Ok(()),
        false => Err(format!(
            "tests/not_yet.txt is not what agrees now:\n{}",
            changed.join("\n")
        )),
    }
}
