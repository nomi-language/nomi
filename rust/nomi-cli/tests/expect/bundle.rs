//! The bundle that the site serves (`tour/public/nomi`), run as a browser runs
//! it: under Node, by `bundle/driver.cjs`, which loads the module with the
//! scripts beside it.
//!
//! `scripts/build-tour-wasm.sh` makes the bundle, which git does not track. A
//! checkout where the site was never built has none, and nothing is run then. A
//! test that passes says nothing in a run that is not `--nocapture`, so nothing
//! may be left out for a reason that it is there to find: a bundle that is there
//! and not whole fails, and a stale one is there. `NOMI_REQUIRE_TOUR_WASM=1`
//! makes one that is not there, and a `node` that is not, a failure too, for
//! what publishes the site.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use nomi_regex::Regex;
use nomi_web::packages;
use nomi_web::screen::TICKS;
use serde_json::{json, Value};

use crate::pages::shown::{has, joined, recorded, COMPILE_ERROR};
use crate::pages::{lessons, Block, Page, DIR, ERROR, MANUAL};
use crate::tour::{in_a_directory, RUNS};
use crate::{reference, repository, Source};

const MODULE: &str = "nomi-web.wasm.gz";
const REBUILD: &str = "scripts/build-tour-wasm.sh makes it again";

/// How long the driver may take.
const LIMIT: Duration = Duration::from_secs(600);

fn is_set(name: &str) -> bool {
    std::env::var(name).is_ok_and(|x| x == "1")
}

/// Says why nothing is run, or fails when the bundle is asked for.
fn left_out<T>(why: &str) -> Result<Option<T>, String> {
    if is_set("NOMI_REQUIRE_TOUR_WASM") {
        return Err(format!("{why}, and NOMI_REQUIRE_TOUR_WASM=1 asks for it"));
    }
    println!("nothing is run: {why}");
    Ok(None)
}

/// The directory of the bundle, or none when there is none.
fn staged() -> Result<Option<PathBuf>, String> {
    let dir = repository()?.join("tour/public/nomi");
    if !dir.is_dir() {
        return left_out("the site was never built here, so there is no tour/public/nomi");
    }
    match dir.join(MODULE).is_file() {
        true => Ok(Some(dir)),
        false => Err(format!("tour/public/nomi has no {MODULE}; {REBUILD}")),
    }
}

/// What the bundle answers to each probe, or none when it is not run.
fn answers(probes: &[Value]) -> Result<Option<Vec<Value>>, String> {
    let Some(dir) = staged()? else {
        return Ok(None);
    };
    let node = Command::new("node").arg("--version").output();
    if node.is_err() {
        return left_out("there is no node on PATH");
    }
    let driver = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/expect/bundle/driver.cjs");
    in_a_directory(|own| {
        let said = |why: std::io::Error| format!("node: {why}");
        let [asked, out, err] = ["probes.json", "answers.json", "stderr"].map(|x| own.join(x));
        let text = serde_json::to_string(probes).map_err(|why| why.to_string())?;
        fs::write(&asked, text).map_err(said)?;
        let mut child = Command::new("node")
            .arg(&driver)
            .args([&dir, &asked])
            .stdin(Stdio::null())
            .stdout(fs::File::create(&out).map_err(said)?)
            .stderr(fs::File::create(&err).map_err(said)?)
            .spawn()
            .map_err(said)?;
        let began = Instant::now();
        let ended = loop {
            if let Some(ended) = child.try_wait().map_err(said)? {
                break ended.to_string();
            }
            if began.elapsed() > LIMIT {
                let _ = child.kill().and_then(|()| child.wait());
                break format!("no end in {} seconds", LIMIT.as_secs());
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        let read = |path| fs::read_to_string(path).map_err(said);
        let answers = serde_json::from_str::<Vec<Value>>(&read(&out)?);
        match answers {
            Ok(answers) if answers.len() == probes.len() => Ok(Some(answers)),
            // The last line of it is the probe that it was on.
            _ => Err(format!("the driver ended with {ended}:\n{}", read(&err)?)),
        }
    })
}

fn text<'a>(answer: &'a Value, name: &str) -> &'a str {
    answer[name].as_str().unwrap_or_default()
}

/// A block's files with the `nomi.toml` of a package that names `package`, one
/// of the site's.
fn naming(files: &str, name: &str, package: &str) -> String {
    let entry = format!("{package} = {{ dir = \"{}/{package}\" }}", packages::DIR);
    format!("{files}\n// FILE: nomi.toml\n[package]\nname = \"{name}\"\nentry_points = [\"main\"]\n\n[dependencies]\n{entry}\n")
}

#[test]
fn the_staged_files_are_this_trees() -> Result<(), String> {
    let Some(dir) = staged()? else {
        return Ok(());
    };
    // What is served is the module that is compressed, and the site's host
    // refuses a file as large as the other.
    if dir.join("nomi-web.wasm").exists() {
        return Err(format!("nomi-web.wasm is beside {MODULE}; {REBUILD}"));
    }
    let repository = repository()?;
    // The module takes minutes to build: what it answers is held below. The
    // four files that npm has are of the versions that the script names.
    let mut files = vec![
        ("tree-sitter-nomi.wasm".to_string(), "tree-sitter-nomi"),
        ("highlights.scm".to_string(), "tree-sitter-nomi/queries"),
    ];
    let of_client = ["highlight.mjs", "run-worker.js", "tour-client.mjs"];
    let of_sound = ["sound.mjs", "sound-player.mjs"];
    let scripts = of_client.into_iter().chain(of_sound);
    files.extend(scripts.map(|x| (x.to_string(), "tour/src/lib")));
    let engine = repository.join("tour/src/lib/engine");
    let engine = fs::read_dir(engine).map_err(|why| why.to_string())?;
    let engine = engine.filter_map(|x| x.ok()?.file_name().into_string().ok());
    files.extend(engine.map(|x| (format!("engine/{x}"), "tour/src/lib")));
    let is_other = |(name, from): &&(String, &str)| {
        let read = |path: PathBuf| fs::read(path).ok();
        let source = read(repository.join(from).join(name));
        source.is_none() || read(dir.join(name)) != source
    };
    println!("{} files", files.len());
    let wrong: Vec<&str> = files.iter().filter(is_other).map(|x| &x.0[..]).collect();
    match wrong.is_empty() {
        true => Ok(()),
        false => Err(format!(
            "tour/public/nomi has other files than this tree's: {}; {REBUILD}",
            wrong.join(", ")
        )),
    }
}

/// Half of what the page gives a run (`name` in tour-client.mjs): a browser runs
/// the module slower than Node does, and so does a slower machine.
fn limit(client: &str, name: &str) -> Result<f64, String> {
    let line = client.lines().find_map(|x| {
        let value = x.strip_prefix(&format!("const {name} = "))?;
        value.split(';').next()?.parse::<f64>().ok()
    });
    let budget = line.ok_or_else(|| format!("tour-client.mjs has no `const {name} = <ms>;`"))?;
    Ok(budget / 2.0)
}

/// Whether the bundle answers a block with what its page shows, or how not.
fn holds(page: &Page, block: &Block, goal: Option<&str>, answer: &Value) -> Result<(), String> {
    let lines = page.recorded(block);
    let recorded = recorded(lines);
    let [output, error, stage] = ["output", "error", "stage"].map(|x| text(answer, x));
    let shown = joined(output, error);
    let shown = match error {
        "" => output,
        _ => &shown,
    };
    let is_lesson = block.is_lesson();
    if goal.is_some() {
        let frame = text(answer, "frame").trim_end_matches('\n');
        let is_it = frame == recorded.first.join("\n");
        return match error.is_empty() && is_it && answer["matches"] == false {
            true => Ok(()),
            false => Err(format!("it draws, before its reader starts:\n{answer:#}")),
        };
    }
    if is_lesson {
        // The page's Check reads the report. Whether its tests pass is held with
        // the page.
        return match shown.contains("test result:") {
            true => Ok(()),
            false => Err(format!("it reports no tests:\n{shown}")),
        };
    }
    if recorded.is_presented {
        // Node has no screen, so its tests run alone.
        let shown: Vec<&str> = shown.trim_end_matches('\n').lines().collect();
        return match recorded.printed.ends_with(&shown) {
            true => Ok(()),
            false => Err(format!("its tests report:\n{}", shown.join("\n"))),
        };
    }
    if shown.trim_end_matches('\n') != lines.join("\n") {
        return Err(format!(
            "it shows:\n{shown}\nand not:\n{}",
            lines.join("\n")
        ));
    }
    // The page tells the two apart by its record until a reader runs it, and by
    // what the module says after that.
    let expect = match (block.has(ERROR), has(COMPILE_ERROR, shown)) {
        (false, _) => "",
        (true, true) => "compile",
        (true, false) => "run",
    };
    match stage == expect {
        true => Ok(()),
        false => Err(format!("it fails at {stage:?}, and not at {expect:?}")),
    }
}

#[test]
fn the_bundle_answers_the_blocks_of_the_pages() -> Result<(), String> {
    let repository = repository()?;
    let golden = crate::pages::read(&repository, &repository.join(DIR))?;
    let client = repository.join("tour/src/lib/tour-client.mjs");
    let client = fs::read_to_string(client).map_err(|why| why.to_string())?;
    let limits = [
        limit(&client, "RUN_BUDGET_MS")?,
        limit(&client, "MANUAL_RUN_BUDGET_MS")?,
    ];
    let all = golden.records.iter();
    let pages: Vec<_> = all.map(|x| (x.0, Page::read(&x.1.transcript))).collect();
    let mut probes = Vec::new();
    let mut asked = Vec::new();
    for (name, page) in &pages {
        let blocks = page.blocks.iter();
        for block in blocks.filter(|x| x.is(RUNS) && !x.only_compiles()) {
            let source = &block.fence.text;
            let solution = lessons::solution(page, block);
            let is_goal = block.is_lesson() && lessons::tests(source).is_none();
            let goal = solution.filter(|_| is_goal).map(|x| page.recorded(x));
            let goal = goal.map(recorded);
            let mode = match &goal {
                Some(_) => "frame",
                None if recorded(page.recorded(block)).is_presented => "tests",
                None => "",
            };
            let [first, later] = match &goal {
                Some(goal) => [goal.first, goal.later].map(|x| x.join("\n")),
                None => Default::default(),
            };
            let limit = limits[usize::from(block.has(MANUAL))];
            let name = format!("{name}:L{}", block.fence.line);
            let tools: Vec<_> = block.tools().collect();
            probes.push(json!({
                "name": name, "source": source, "tools": tools, "retryOverMs": limit,
                "mode": mode, "goal": first, "later": later,
            }));
            asked.push((name, page, block, goal.map(|_| first), limit));
        }
    }
    assert!(probes.len() > 500, "{} blocks", probes.len());
    let Some(answers) = answers(&probes)? else {
        return Ok(());
    };
    let mut wrong = Vec::new();
    let mut times = Vec::new();
    for ((name, page, block, goal, limit), answer) in asked.iter().zip(&answers) {
        if let Err(why) = holds(page, block, goal.as_deref(), answer) {
            wrong.push(format!("{name}: {why}"));
        }
        let took = answer["ms"].as_f64().unwrap_or_default();
        if took > *limit && is_set("NOMI_TOUR_RUN_BUDGET") {
            wrong.push(format!(
                "{name}: it runs for {took:.0} ms, the page stops one that runs for {:.0} ms, and a browser is slower: make it cheaper, or a {MANUAL} block",
                2.0 * limit
            ));
        }
        times.push((took, name));
    }
    times.sort_by(|x, y| y.0.total_cmp(&x.0));
    for (took, name) in times.iter().take(5) {
        println!("{took:6.0} ms  {name}");
    }
    println!("{} blocks, {} wrong", answers.len(), wrong.len());
    match wrong.is_empty() {
        true => Ok(()),
        false => Err(format!("{}\n{REBUILD}", wrong.join("\n"))),
    }
}

/// How many processes answer the editors of the reference.
const SHARDS: usize = 4;

/// The page runs an editor when a reader comes to it, so one that fails does for
/// each reader. One that reaches what a browser lacks is code on the page.
#[test]
fn the_bundle_answers_the_editors_of_the_reference() -> Result<(), String> {
    if staged()?.is_none() {
        return Ok(());
    }
    let mut probes = Vec::new();
    for (module, page) in reference::pages()? {
        let Source::Page(page) = page else { continue };
        for (label, body) in page.live() {
            probes.push(json!({
                "name": format!("{module}: {label}"), "module": module, "source": body,
            }));
        }
    }
    let size = probes.len().div_ceil(SHARDS).max(1);
    let all = std::thread::scope(|scope| {
        let of = probes.chunks(size);
        let threads: Vec<_> = of.map(|x| scope.spawn(|| answers(x))).collect();
        let ended = threads.into_iter().map(|x| x.join());
        let ended = ended.map(|x| x.unwrap_or_else(|_| Err("a thread ended".to_string())));
        ended.collect::<Result<Vec<_>, String>>()
    })?;
    let all: Vec<Value> = all.into_iter().flatten().flatten().collect();
    if all.is_empty() {
        return Ok(());
    }
    let failed = all.iter().filter(|x| !text(x, "error").is_empty());
    let failed = failed.map(|x| format!("{}: {}", text(x, "name"), text(x, "error")));
    let failed: Vec<String> = failed.collect();
    println!("{} editors", all.len());
    assert!(all.len() > 1000, "{} editors", all.len());
    match failed.is_empty() {
        true => Ok(()),
        false => Err(format!("{}\n{REBUILD}", failed.join("\n"))),
    }
}

#[test]
fn the_bundle_reports_a_main_that_fails() -> Result<(), String> {
    let source = "import std::io\n\nfn main() -> Result<Unit, String>\n    io.print(\"before\")\n    Err(\"boom\")\nend\n";
    if let Some(all) = answers(&[json!({"name": "a failed main", "source": source})])? {
        let shown = ["output", "error", "stage"].map(|x| text(&all[0], x));
        assert_eq!(shown, ["before\n", "error: boom", "run"]);
    }
    Ok(())
}

/// A game, as run-worker.js runs one: it draws while it waits for its ticks,
/// ends when it is stopped, and then its tests run. A run with a goal is told
/// once whether it draws that.
#[test]
fn the_bundle_draws_and_stops() -> Result<(), String> {
    let game = naming(
        "// FILE: main.nomi\nimport\n    std::picture.{self, Picture}\n    play.{self, Input}\nend\n\nfn update(x: Float, input: Input) -> Float\n    if input.right then x + 4 else x\nend\n\nfn view(x: Float) -> Picture\n    picture.circle(10) |> picture.move(x, 0)\nend\n\nfn main()\n    play.game(0.0, update, view)\nend\n\ntest \"the right arrow moves it\"\n    assert update(0, {..play.idle, right: True}) == 4\nend\n",
        "game",
        "play",
    );
    let stage = "Stage{width: 400, height: 300}\n";
    let circle = |radius: u64| {
        format!("Circle{{radius: {radius}.0, fill: Some(Paint{{red: 0, green: 0, blue: 0}}), outline: None}}\n")
    };
    let at = |x: u64| {
        format!(
            "{stage}Save\nMove{{x: {x}.0, y: 0.0}}\n{}Restore\n",
            circle(10)
        )
    };
    let (first, later) = (at(0), at(2 * TICKS));
    let other = format!("{stage}{}", circle(20));
    let program = |main: &str| {
        format!("import\n    std::canvas\n    std::picture\nend\n\nfn main()\n    {main}\nend\n")
    };
    let moving = |x: &str| {
        program(&format!(
            "canvas.animate(fn tick -> picture.circle(10) |> picture.move({x}, 0))"
        ))
    };
    let right = moving("Int.to_float(tick) * 2");
    let left = moving("0 - Int.to_float(tick) * 2");
    let once = program("canvas.show(picture.circle(10) |> picture.move(0, 0))");
    let beside = |name: &str, source: &str| {
        let draw = json!({"stopAfter": TICKS + 10, "goal": first, "later": later, "beside": right});
        json!({"name": name, "source": source, "draw": draw})
    };
    let all = answers(&[
        json!({"name": "a game", "source": game, "draw": {"stopAfter": 5}}),
        json!({"name": "its goal", "source": game, "draw": {"stopAfter": 5, "goal": first}}),
        json!({"name": "another goal", "source": game, "draw": {"stopAfter": 5, "goal": other}}),
        json!({"name": "a frame", "still": first}),
        json!({"name": "no frame", "still": "Stage{width: 4, height: 3}\nSquare{size: 3}"}),
        beside("the goal's movement", &right),
        beside("another movement", &left),
        beside("no movement", &once),
    ])?;
    let Some(all) = all else { return Ok(()) };
    let told = |i: usize| {
        let answer: &Value = &all[i];
        let difference = text(answer, "difference").to_string();
        let error = text(answer, "error").to_string();
        let compares = answer["compares"].as_u64();
        let matches = answer["matches"].as_bool();
        (compares, matches, difference, error)
    };
    let expect = |compares, matches, difference: &str| {
        let difference = difference.to_string();
        (Some(compares), Some(matches), difference, String::new())
    };
    for answer in &all[..3] {
        let is_run = answer["frames"].as_u64() >= Some(5) && answer["drawn"] == true;
        let report = "test result: ok. 1 passed, 0 failed";
        assert!(
            is_run && text(answer, "output").contains(report),
            "{answer:#}"
        );
    }
    assert_eq!(told(0), expect(0, false, ""));
    assert_eq!(told(1), expect(1, true, ""));
    assert_eq!(text(&all[1], "frame").trim_end(), first.trim_end());
    let (compares, matches, difference, _) = told(2);
    assert_eq!((compares, matches), (Some(1), Some(false)));
    assert_ne!(difference, "");
    let calls = text(&all[3], "output");
    assert!(calls.contains("arc") && calls.contains("fill"), "{calls}");
    assert_eq!(text(&all[4], "error"), "line 2: \"Square\" is no step");
    // A goal that moves runs beside the reader's program, tick by tick.
    assert_eq!(told(5), expect(1, true, ""));
    let place = "It starts right, but a moment later a shape is in a different place.";
    assert_eq!(told(6), expect(1, false, place));
    assert_eq!((&all[6]["tick"], &all[6]["held"]), (&json!(1), &json!([])));
    let stops = "It starts right, but your picture should keep moving, and it stops.";
    assert_eq!(told(7), expect(1, false, stops));
    assert_eq!(all[7]["tick"], json!(TICKS));
    Ok(())
}

/// The line and the column, from 1, of `part` in the file `name` of a block.
fn place(source: &str, name: &str, part: &str) -> Result<(usize, usize), String> {
    let files = nomi_web::block::sections(source);
    let file = files.iter().find(|x| x.name == name);
    let mut lines = file.map_or("", |x| x.text).lines().zip(1..);
    let at = lines.find_map(|(text, line)| Some((line, text.find(part)? + 1)));
    at.ok_or_else(|| format!("{name} has no {part:?}"))
}

#[test]
fn the_bundle_hovers_across_the_files_of_a_block() -> Result<(), String> {
    let source = "// FILE: cart.nomi\n/// The cart badge of a page.\nphrase cart_count(count: Int) `{$count} in your cart`\n\n// FILE: main.nomi\nimport\n    cart\n    std::io\nend\n\nfn main()\n    Iter.each([1, 2], fn n -> io.print(Phrase.format(cart.cart_count(n), Locale\"en\")))\nend\n\n// FILE: nomi.toml\n[package]\nname = \"cart\"\nentry_points = [\"main\"]\n";
    let hover = |file: &str, part: &str| {
        let (line, col) = place(source, file, part)?;
        let hover = json!({"file": file, "line": line, "col": col});
        Ok::<_, String>(json!({"name": part, "source": source, "hover": hover}))
    };
    let probes = [
        hover("main.nomi", "cart_count")?,
        hover("cart.nomi", "cart_count")?,
        hover("main.nomi", "fn n ->")?,
        hover("nomi.toml", "package")?,
    ];
    let Some(all) = answers(&probes)? else {
        return Ok(());
    };
    let shown: Vec<&str> = all.iter().map(|x| text(x, "output")).collect();
    for shown in &shown[..2] {
        let is_it = shown.contains("cart_count(count: Int)") && shown.contains("The cart badge");
        assert!(is_it, "{shown}");
    }
    let is_it = shown[2].contains("fn n: Int -> Unit") && shown[2].contains("#lambdas");
    assert!(is_it, "{}", shown[2]);
    assert_eq!([shown[3], text(&all[3], "error")], ["", ""]);
    Ok(())
}

/// What a completion of text that is being typed is to have: a name and its
/// kind, the columns that it takes the place of, and a name that is not there.
#[test]
fn the_bundle_completes_in_a_file_of_a_block() -> Result<(), String> {
    let typing = |line: &str| {
        let main = format!("// FILE: main.nomi\nimport\n    std::picture\n    play\nend\n\nfn main()\n    radius = 40\n{line}\nend\n");
        (naming(&main, "picture", "play"), 8, line.len())
    };
    let one = "// FILE: main.nomi\nfn main()\n    total = 3\n    to\nend\n".to_string();
    let all = [
        (typing("    play."), "game", 0, "function", "Add"),
        (typing("    play.ga"), "game", 2, "function", "near"),
        (
            typing("    picture.circle(radius) |> picture.fill(."),
            "Yellow",
            0,
            "variant",
            "circle",
        ),
        (
            typing("    picture.circle(rad"),
            "radius",
            3,
            "local",
            "main",
        ),
        ((one, 3, 6), "total", 2, "local", "main"),
    ];
    let probe = |((source, line, width), label, ..): &((String, usize, usize), &str, _, _, _)| {
        let complete = json!({"file": "main.nomi", "line": line, "col": width + 1});
        json!({"name": label, "source": source, "complete": complete})
    };
    let probes: Vec<Value> = all.iter().map(probe).collect();
    let Some(answers) = answers(&probes)? else {
        return Ok(());
    };
    for (((_, _, width), label, typed, kind, other), answer) in all.iter().zip(&answers) {
        let answer = text(answer, "output");
        let read: Value = serde_json::from_str(answer).map_err(|why| format!("{why}: {answer}"))?;
        let items = read["items"].as_array().ok_or(answer)?;
        let replaces = |x: &&Value| x["from"] == json!(width - typed) && x["to"] == json!(width);
        assert_eq!(
            items.iter().filter(replaces).count(),
            items.len(),
            "{answer}"
        );
        let of = |name: &str| items.iter().find(|x| x["label"] == json!(name));
        assert_eq!(
            of(label).map(|x| &x["kind"]),
            Some(&json!(kind)),
            "{answer}"
        );
        assert_eq!(of(other), None);
    }
    Ok(())
}

/// The tests of the sqlite driver, whose engine is a module of its own that the
/// page's script runs (engine/webassembly.mjs).
#[test]
fn the_bundle_runs_the_tests_of_the_sqlite_driver() -> Result<(), String> {
    let own = repository()?.join("lib/sql/sqlite/sqlite_test.nomi");
    let own = fs::read_to_string(own).map_err(|why| why.to_string())?;
    let source = naming(
        &format!("// FILE: sqlite_test.nomi\n{own}"),
        "driver_tests",
        "sqlite",
    );
    let source = source.replace("entry_points = [\"main\"]\n", "");
    let Some(all) = answers(&[json!({"name": "sqlite_test.nomi", "source": source})])? else {
        return Ok(());
    };
    let tests = own
        .lines()
        .filter(|x| x.trim_start().starts_with("test \""));
    let tests = tests.count();
    let output = text(&all[0], "output");
    let passed = output.lines().filter(|x| x.starts_with("ok ")).count();
    println!("{passed} tests");
    assert_eq!(text(&all[0], "error"), "", "{output}");
    assert_eq!(
        (passed, output.contains("test result: ok. ")),
        (tests, true),
        "{output}"
    );
    Ok(())
}

/// Tests on a clock of their own that reach the page's script: a zone by its
/// name, an import that a module calls, which waits on that clock, and the
/// sqlite driver.
#[test]
fn the_bundle_runs_tests_on_a_clock_of_their_own() -> Result<(), String> {
    let group = |imports: &str, body: &str| {
        format!("import\n{imports}    std::testing.Clock\nend\n\ngroup \"virtual\"\n    clock Clock.Virtual\n\n    test \"one\"\n{body}    end\nend\n")
    };
    let module = repository()?.join("internal/stdwasm/testdata/twice.wasm");
    let module = fs::read(module).map_err(|why| why.to_string())?;
    let module: String = module.iter().map(|x| format!("{x:02x}")).collect();
    let zone = group(
        "    std::calendar.DateTime\n    std::instant.Instant\n",
        "        assert DateTime.from_instant_in(Instant.from_seconds(0), \"Europe/Paris\") is Ok(_)\n",
    );
    let import = group(
        "    std::duration.Duration\n    std::hex\n    std::timer\n    std::wasm.{self, Import, Instance}\n",
        &format!("        module = must wasm.compile(must hex.decode(\"{module}\"))\n        twice: Import = Import.plain(\n            module:  \"env\",\n            name:    \"twice\",\n            params:  [.I64],\n            results: [.I64],\n            run: fn _, args ->\n                timer.sleep(Duration.seconds(1))\n\n                case args\n                    [.I64(n)] -> Ok([.I64(n * 2)])\n                    _         -> Err(\"twice takes one I64\")\n                end\n            end,\n        )\n        instance = must wasm.instantiate(module, [twice])\n        defer Instance.drop(instance)\n        assert Instance.call(instance, \"twice\", [.I64(21)]) == Ok([.I64(42)])\n"),
    );
    let sqlite = group(
        "    std::sql.{self, Conn}\n    sqlite\n",
        "        concurrent scope\n            db = must sqlite.memory(scope)\n            defer sql.close_quietly(db)\n            assert Conn.ping(db) == Ok(Unit)\n        end\n",
    );
    let sqlite = naming(
        &format!("// FILE: sqlite_test.nomi\n{sqlite}"),
        "driver_tests",
        "sqlite",
    );
    let sqlite = sqlite.replace("entry_points = [\"main\"]\n", "");
    let probe = |(name, source): (&str, String)| json!({"name": name, "source": source});
    let probes = [("zone", zone), ("import", import), ("sqlite", sqlite)].map(probe);
    for answer in answers(&probes)?.unwrap_or_default() {
        let is_ok = text(&answer, "output").contains("test result: ok. 1 passed, 0 failed");
        assert!(is_ok && text(&answer, "error").is_empty(), "{answer:#}");
    }
    Ok(())
}

/// A browser takes what a module worker imports for a URL, and refuses a word.
#[test]
fn the_worker_imports_by_relative_paths() -> Result<(), String> {
    let worker = repository()?.join("tour/src/lib/run-worker.js");
    let worker = fs::read_to_string(worker).map_err(|why| why.to_string())?;
    let import = Regex::compile(r#"(?m)^import\b[^"]*"([^"]*)""#)?;
    let all = import.capture_groups_all(&worker);
    let named: Vec<&str> = all.iter().filter_map(|x| x[0]).collect();
    assert!(!named.is_empty(), "run-worker.js imports nothing");
    let is_bare = |x: &&&str| !x.starts_with("./") && !x.starts_with("../");
    let bare: Vec<&&str> = named.iter().filter(is_bare).collect();
    assert!(bare.is_empty(), "run-worker.js imports {bare:?}");
    Ok(())
}
