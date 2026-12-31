//! A command that reads what an earlier one kept says what it says with nothing
//! kept. A project is written to disk and one of its files gets other texts.
//! After each, `nomi check` runs, and `nomi test` when the project starts in a
//! test file, twice with a cache that lasts and once with none:
//!
//! * the three say the same, and end the same;
//! * when the first found or kept a record of the program, the second finds it;
//! * the run with no cache runs every test (`--all`), so a test that a kept pass
//!   answers for is one that passes.
//!
//! The run of a `main` keeps nothing, so it is not here.
//!
//! ```text
//! NOMI_FUZZ=1000 cargo test --release --manifest-path rust/Cargo.toml \
//!     -p nomi-cli --test fuzz -- --nocapture
//! ```

use std::path::Path;
use std::process::Command;

use serde_json::Value;

// The targets of several crates share it, and no one uses all of it.
#[allow(dead_code)]
#[path = "../../nomi-syntax/tests/fuzz/mod.rs"]
mod fuzz;

use fuzz::projects::{edited, Edited};
use fuzz::{generate, replay, Held};

const TARGET: &str = "FuzzCachedBuildMatchesFresh";

/// What a line starts with that says what the cache did.
const CACHE: &str = "artifact cache: ";

/// What a test says that the command stopped for its time.
const TOO_LONG: &str = "did not finish within";

struct Said {
    /// How it ended, and all that it wrote but what is of the cache.
    text: String,
    /// What the cache did with the record of the program.
    found: bool,
    stored: bool,
}

/// `line` without what says that a kept pass answered, for a line of
/// `nomi test --format json`.
fn without_the_cache(line: &str) -> String {
    let Ok(Value::Object(mut event)) = serde_json::from_str(line) else {
        return line.to_string();
    };
    for name in ["decided", "effects", "unchanged"] {
        event.remove(name);
    }
    if let Some(Value::String(report)) = event.get_mut("report") {
        *report = report
            .replace(" (unchanged)\n", "\n")
            .replace(", unchanged)\n", ")\n");
    }
    Value::Object(event).to_string()
}

/// What `nomi-rs` says with `words` in `dir`, over the cache `cache`.
fn nomi(dir: &Path, home: &Path, cache: Option<&Path>, words: &[&str]) -> Said {
    let mut run = Command::new(env!("CARGO_BIN_EXE_nomi-rs"));
    for name in ["HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME"] {
        run.env(name, home);
    }
    run.env("NOMI_PACKAGE_CACHE", home.join("packages"));
    run.env("NOMI_ARTIFACT_CACHE", cache.unwrap_or(Path::new("off")));
    run.env("NOMI_DEBUG_ARTIFACT_CACHE", "1");
    run.env("NOMI_COLOR", "never").env_remove("NOMI_ENV");
    let ran = run.args(words).current_dir(dir).output();
    let ran = ran.unwrap_or_else(|e| panic!("nomi-rs {words:?}: {e}"));
    let (out, err) = (
        String::from_utf8_lossy(&ran.stdout),
        String::from_utf8_lossy(&ran.stderr),
    );
    let out: Vec<String> = out.lines().map(without_the_cache).collect();
    let (cache, err): (Vec<&str>, Vec<&str>) = err.lines().partition(|x| x.starts_with(CACHE));
    let is = |end: &str| {
        // Those of the passes are of the tests, which may each run again.
        let mut of_programs = cache.iter().filter(|x| !x.contains(" (passes): "));
        of_programs.any(|x| x.ends_with(end))
    };
    Said {
        text: format!("{}\n{}\n{}", ran.status, out.join("\n"), err.join("\n")),
        found: is(": hit"),
        stored: is(": stored"),
    }
}

fn rule(dir: &Path, of: &Edited) -> Held {
    let (project, home, cache) = (dir.join("project"), dir.join("home"), dir.join("cache"));
    let entry = of.project.files.write(&project);
    let entry = entry.strip_prefix(&project).expect("it is of the project");
    let entry = entry.to_str().expect("a name in UTF-8");
    let check: &[&str] = &["check", entry];
    let test: &[&str] = &["test", "--format", "json", entry];
    let all: &[&str] = &["test", "--format", "json", "--all", entry];
    // Each with what runs the same with nothing kept.
    let commands = [(check, check), (test, all)];
    let commands = &commands[..1 + usize::from(entry.ends_with("_test.nomi"))];
    let texts = of.texts();
    let first = std::iter::once(("nothing", of.project.text(&of.file).to_string()));
    let mut is_kept = false;
    for (what, text) in first.chain(texts) {
        std::fs::write(project.join(&of.file), text).expect("a file is written");
        for (words, fresh) in commands {
            let one = nomi(&project, &home, Some(&cache), words);
            let two = nomi(&project, &home, Some(&cache), words);
            let fresh = nomi(&project, &home, None, fresh);
            // How far a test comes in its time is another thing in each run.
            if [&one, &two, &fresh]
                .iter()
                .any(|x| x.text.contains(TOO_LONG))
            {
                return Ok("too long");
            }
            for (which, kept) in [("first", &one), ("second", &two)] {
                if kept.text != fresh.text {
                    return Err(format!(
                        "after {what}, the {which} {words:?} says\n{}\nand with nothing kept\n{}",
                        kept.text, fresh.text
                    ));
                }
            }
            if (one.found || one.stored) && !two.found {
                return Err(format!(
                    "after {what}, the second {words:?} finds no record"
                ));
            }
            is_kept |= two.found;
        }
    }
    Ok(match is_kept {
        true => "read a record",
        false => "nothing kept",
    })
}

#[test]
fn saved_edits_say_the_same_with_records() {
    let tally = replay(TARGET, rule);
    assert!(tally.contains_key("read a record"), "no record is read");
}

#[test]
fn new_edits_say_the_same_with_records() {
    generate(TARGET, edited, rule);
}
