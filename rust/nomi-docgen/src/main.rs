//! `nomi-docgen`, the command.

use std::fs;
use std::path::Path;
use std::process::ExitCode;

use nomi_compile::command::files::refusal;
use nomi_compile::command::{on_its_own_stack, Broken};
use nomi_docgen::site::{Made, SIDEBAR};
use nomi_docgen::{examples, guide, llms, of_std, reference, spec, Files};

const USAGE: &str = "usage: nomi-docgen <reference-output-dir>
       nomi-docgen -examples <exercism-dir> <examples-output-dir>
       nomi-docgen -spec <spec.md> <spec-output-dir>
       nomi-docgen -style <style.md> <writing-output-dir>
       nomi-docgen -tooling <tooling.md> <tooling-output-dir>
       nomi-docgen -llms <repository-root> <tour-dir>";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(|x| &x[..]).collect();
    match on_its_own_stack(|| run(&args)) {
        Ok(Ok(())) => ExitCode::SUCCESS,
        Ok(Err(why)) => {
            eprintln!("{why}");
            ExitCode::FAILURE
        }
        // A panic has said why.
        Err(Broken::Panic) => ExitCode::FAILURE,
        Err(Broken::Thread(why)) => {
            eprintln!("nomi-docgen: {why}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[&str]) -> Result<(), String> {
    match args {
        ["-examples", from, to] => {
            let files = examples::files(Path::new(from))?;
            write_all(Path::new(to), &files)?;
            // The index and the sidebar are none.
            let count = files.len().saturating_sub(2);
            println!("nomi-docgen: wrote {count} example pages to {to}");
            Ok(())
        }
        ["-spec", from, to] => {
            section(from, to, spec::pages, "section or heading", "specification")
        }
        ["-style", from, to] => {
            let names = "rule, section or heading";
            section(from, to, guide::writing, names, "Writing Nomi")
        }
        ["-tooling", from, to] => {
            section(from, to, guide::tooling, "section or heading", "Tooling")
        }
        ["-llms", root, tour] => {
            let api = of_std(llms::api)?;
            let files = llms::files(Path::new(root), Path::new(tour), &api)?;
            write(Path::new(tour), &files)?;
            let count = files.len();
            println!("nomi-docgen: wrote {count} files for models to {tour}");
            Ok(())
        }
        [to] => {
            let files = of_std(reference::pages)?;
            write(Path::new(to), &files)?;
            // The index is none.
            let count = files.len().saturating_sub(1);
            println!("nomi-docgen: wrote {count} module pages to {to}");
            Ok(())
        }
        _ => return Err(USAGE.to_string()),
    }
    .map_err(|why: String| format!("nomi-docgen: {why}"))
}

/// Writes the pages of the document `from` to the directory `to`, and says
/// which of its references name none of `names`.
fn section(
    from: &str,
    to: &str,
    make: fn(&Path) -> Made,
    names: &str,
    of: &str,
) -> Result<(), String> {
    let (files, unresolved) = make(Path::new(from))?;
    if !unresolved.is_empty() {
        let unresolved = unresolved.join("; ");
        eprintln!("nomi-docgen: {from}: these references name no {names}: {unresolved}");
    }
    write_all(Path::new(to), &files)?;
    let count = files.keys().filter(|x| *x != SIDEBAR).count();
    println!("nomi-docgen: wrote {count} {of} pages to {to}");
    Ok(())
}

/// Makes the directory `dir` hold `files` and nothing else.
fn write_all(dir: &Path, files: &Files) -> Result<(), String> {
    write(dir, files)?;
    let unread = |x| refusal("open", dir, &x);
    for entry in fs::read_dir(dir).map_err(unread)? {
        let path = entry.map_err(unread)?.path();
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if !files.contains_key(&*name) {
            let removed = match path.is_dir() {
                true => fs::remove_dir_all(&path),
                false => fs::remove_file(&path),
            };
            removed.map_err(|x| refusal("remove", &path, &x))?;
        }
    }
    Ok(())
}

fn write(dir: &Path, files: &Files) -> Result<(), String> {
    for (name, text) in files {
        let path = dir.join(name);
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|x| refusal("mkdir", dir, &x))?;
        }
        fs::write(&path, text).map_err(|x| refusal("open", &path, &x))?;
    }
    Ok(())
}
