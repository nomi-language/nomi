//! A program that is lowered runs, and the engine is not what stops it. For
//! each input that the compiler takes:
//!
//! * nothing panics, and the engine meets nothing that it does not run and no
//!   image that is not whole;
//! * a program that has to end ends within [`STEPS`];
//! * a program that no clock, no chance and no other task has a part in does the
//!   same when each update makes a new value ([`Program::copying`]). One that
//!   does not has changed a value in place that something still read;
//! * it does the same from the image that `nomi build` writes.
//!
//! A program that fails by itself, by a trap, an `assert` or an `Err` from
//! `main`, holds the rule. Its `main` runs, or its tests when it has none, with
//! no input. One that reaches outside the machine does not run.
//!
//! The inputs are the generator's programs, which all end, and the
//! repository's, as they are and with mistakes.
//!
//! ```text
//! NOMI_FUZZ=5000 cargo test --release --manifest-path rust/Cargo.toml \
//!     -p nomi-vm --test fuzz -- --nocapture
//! ```

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use nomi_compile::command::program::{checked, read, Checked, For};
use nomi_compile::Compiled;
use nomi_effects::{main_roots, test_roots, Calls, Edge, Roots, Walk};
use nomi_host::FileSystem;
use nomi_syntax::ast::{FuncDef, Ident, NodeKind};
use nomi_syntax::shape::{cast, walk, Field, View};
use nomi_vm::{run_on, run_tests, Clock, Host, Outcome, Program, Ran, Stopper, TestFile, Unit};

// The targets of several crates share it, and no one uses all of it.
#[allow(dead_code)]
#[path = "../../nomi-syntax/tests/fuzz/mod.rs"]
mod fuzz;

use fuzz::mutate::mutated;
use fuzz::programs::program;
use fuzz::seeds::ALL;
use fuzz::{generate, replay, Files, Held};

const TARGET: &str = "FuzzLoweredProgramsRun";

/// What a run may take. A generated program takes a few thousand.
const STEPS: u64 = 2_000_000;

/// The host functions that answer the same in each run.
const SETTLED: &[&str] = &[
    "dbg",
    "io.inspect",
    "io.print",
    "io.read_line",
    "io.run_captured",
    "io.run_replayed",
    "io.write",
];

/// What the host functions start with that stay in the machine and may answer
/// another thing in another run.
const UNSETTLED: &[&str] = &[
    "ConcurrentScope.",
    "Task.",
    "concurrency.",
    "concurrent",
    "instant.",
    "random.",
    "streams/host.",
    "tasks.",
    "timer.",
];

/// What repeats work without a bound that the text shows.
const LOOPS: &[&str] = &[
    "..",
    "Iter.cycle",
    "Iter.from",
    "Iter.iterate",
    "Iter.loop",
    "Iter.repeat",
    "Iter.unfold",
    "Task.",
    "concurrent",
    "spawn",
];

/// Whether a program can run without end: it has one of [`LOOPS`], or a
/// function that reaches itself by the names in the bodies.
fn may_loop(files: &[(PathBuf, String)], checked: &Checked) -> bool {
    if files.iter().any(|x| LOOPS.iter().any(|y| x.1.contains(y))) {
        return true;
    }
    let mut named: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for &file in checked.loaded.paths.keys() {
        walk(checked.loaded.sources[file].tree.view(), &mut |_, shape| {
            if let Some(x) = cast::<FuncDef>(shape) {
                let names = named.entry(x.name.to_string()).or_default();
                walk(View::Record(shape), &mut |_, shape| {
                    names.extend(cast::<Ident>(shape).map(|x| x.name.to_string()));
                    true
                });
            }
            true
        });
    }
    let reaches_itself = |start: &String| {
        let mut seen = BTreeSet::new();
        let mut next = vec![start];
        while let Some(name) = next.pop() {
            for to in named.get(name).into_iter().flatten() {
                if to == start {
                    return true;
                }
                if seen.insert(to) {
                    next.push(to);
                }
            }
        }
        false
    };
    named.keys().any(reaches_itself)
}

/// What a program reaches of the machine.
enum Reaches {
    /// Nothing that another run could find otherwise.
    Settled,
    Unsettled,
    Outside,
}

fn reaches(made: &Compiled, is_main: bool) -> Reaches {
    let image = &made.image;
    let (funcs, boots) = match is_main {
        true => main_roots(image),
        false => test_roots(image, &|_| true),
    };
    let calls = Calls::new(Walk::new(
        image,
        Roots {
            funcs: &funcs,
            kind: Edge::Root,
            boots: &boots,
            late: &[],
        },
    ));
    let mut out = Reaches::Settled;
    for call in &calls.calls {
        let name = &*call.crossing;
        if SETTLED.contains(&name) {
            continue;
        }
        if !UNSETTLED.iter().any(|x| name.starts_with(x)) {
            return Reaches::Outside;
        }
        out = Reaches::Unsettled;
    }
    out
}

fn ran(program: Program, is_main: bool) -> Ran {
    let program = Arc::new(program);
    if is_main {
        return run_on(&program, STEPS, Clock::Virtual, Host::default());
    }
    let unit = Unit {
        program,
        main: false,
        label: String::new(),
        files: FileSystem::disk(None),
        display: None,
        stopper: Stopper::default(),
    };
    run_tests(&[TestFile::Image(unit)], None, STEPS, Clock::Virtual).ran
}

/// What a run came to, for a reader.
fn shown(ran: &Ran) -> String {
    let output = ran.output.transcript();
    format!("{:?}\n{}", ran.outcome, String::from_utf8_lossy(&output))
}

/// The program that `made` is.
fn linked(made: &Compiled) -> Result<Program, String> {
    let region = made.region()?;
    let linked = Program::of(made.image.clone(), &region);
    linked.map_err(|why| format!("the image does not link: {why:?}"))
}

/// Holds `text` to the rule. `ends` says that the program is known to end.
fn rule(dir: &Path, text: &[u8], ends: bool) -> Held {
    let Some(files) = Files::of(text) else {
        return Ok("no input");
    };
    let entry = files.write(dir);
    let taken = || read(&entry).and_then(checked);
    let Ok(checked) = taken() else {
        return Ok("refused");
    };
    let is_main = checked.loaded.sources.entry.is_some_and(|x| {
        let nodes = &checked.loaded.sources[x].tree;
        let mut functions = nodes.iter();
        functions.any(|x| matches!(&x.kind, NodeKind::FuncDef(x) if *x.name == *"main"))
    });
    let sources: Vec<(PathBuf, String)> = files
        .0
        .iter()
        .map(|(name, text)| (dir.join(name), String::from_utf8_lossy(text).into_owned()))
        .collect();
    let ends = ends || !may_loop(&sources, &checked);
    let name = |path: &Path| path.strip_prefix(dir).unwrap_or(path).display().to_string();
    let what = match is_main {
        true => For::Run,
        false => For::Tests(&|_| true),
    };
    let Ok((made, _)) = checked.image(&name, what) else {
        return Ok("refused");
    };
    if !made.gaps.is_empty() {
        return Ok("not lowered");
    }
    let tests = made.image.entry.map_or(0, |x| made.image[x].tests.len());
    if !is_main && tests == 0 {
        return Ok("nothing to run");
    }
    let is_settled = match reaches(&made, is_main) {
        Reaches::Outside => return Ok("reaches outside"),
        x => matches!(x, Reaches::Settled),
    };
    let first = ran(linked(&made)?, is_main);
    let class = match &first.outcome {
        Outcome::Exited(0) => "ok",
        Outcome::Exited(_) => "failed by itself",
        Outcome::OverBudget if !ends => return Ok("too long"),
        Outcome::OverBudget => {
            return Err(format!("it ends, and took more than {STEPS} steps"));
        }
        _ => return Err(format!("the engine stops it: {}", shown(&first))),
    };
    if !is_settled {
        return Ok("ran once");
    }
    let copied = ran(linked(&made)?.copying(), is_main);
    // It takes some more steps.
    if copied.outcome == Outcome::OverBudget && !ends {
        return Ok("too long");
    }
    if copied != first {
        let (first, copied) = (shown(&first), shown(&copied));
        return Err(format!(
            "it runs so:\n{first}\nand with each update a copy so:\n{copied}"
        ));
    }
    let Some(checked) = taken().ok().filter(|_| is_main) else {
        return Ok(class);
    };
    // A build takes no `todo` and no `dbg`.
    if !checked.refused_by_a_build().is_empty() {
        return Ok(class);
    }
    let Ok((built, _)) = checked.image(&name, For::Build) else {
        return Ok(class);
    };
    let built = Program::load(&built.bytes()?);
    let built = built.map_err(|why| format!("the built image does not link: {why:?}"))?;
    let built = ran(built, true);
    if built != first {
        let (first, built) = (shown(&first), shown(&built));
        return Err(format!(
            "it runs so:\n{first}\nand from a built image so:\n{built}"
        ));
    }
    Ok(class)
}

#[test]
fn the_saved_inputs_run() {
    let tally = replay(TARGET, |dir, text: &Vec<u8>| rule(dir, text, false));
    assert!(tally.contains_key("ok"), "no input is a program");
}

#[test]
fn generated_programs_run() {
    generate(TARGET, program, |dir, text| rule(dir, text, true));
}

#[test]
fn programs_of_the_repository_run() {
    let made = |n: u64| match n % 2 {
        0 => ALL[(n as usize / 2 * 97) % ALL.len()].clone(),
        _ => mutated(n),
    };
    generate(TARGET, made, |dir, text| rule(dir, text, false));
}

/// Each class, and each way to break the rule that a program can show, so that
/// a target which runs nothing does not pass.
#[test]
fn what_a_run_comes_to_is_told_apart() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("fuzz/classes");
    let is = |name: &str, text: &str, ends| rule(&dir.join(name), text.as_bytes(), ends);
    let main = |body: &str| format!("import std::io\n\nfn main()\n    {body}\nend\n");
    assert_eq!(is("ok", &main("io.print(1 + 2)"), true), Ok("ok"));
    let trap = main("io.inspect(must Vector.get(Vector[1], 1))");
    assert_eq!(is("trap", &trap, true), Ok("failed by itself"));
    let test = "test \"t\"\n    assert 1 == 2\nend\n";
    assert_eq!(is("test", test, true), Ok("failed by itself"));
    let reads = "import\n    std::fs\n    std::io\nend\n\nfn main()\n    io.inspect(fs.read_text(\"x\"))\nend\n";
    assert_eq!(is("reads", reads, true), Ok("reaches outside"));
    assert_eq!(
        is("refused", "fn main()\n    x = \nend\n", true),
        Ok("refused")
    );
    let spins = "import std::io\n\nfn spin(n: Int) -> Int\n    spin(n + 1)\nend\n\nfn main()\n    io.print(spin(0))\nend\n";
    assert_eq!(is("spins", spins, false), Ok("too long"));
    let why = is("ends", spins, true).unwrap_err();
    assert!(why.starts_with("it ends, and took more than"), "{why}");
}
