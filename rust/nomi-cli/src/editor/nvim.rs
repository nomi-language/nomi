//! Neovim, which gets the plugin and a parser that the C compiler makes.

use std::path::{Path, PathBuf};

use nomi_compile::command::build::on_path;

use super::files::{below, GRAMMAR, NVIM};
use super::places::{self, is_there, marker, Found};
use super::plan::{Plan, Planned};

pub fn find() -> Result<Found, String> {
    let dir = places::nvim()?;
    let holds = marker(&dir);
    Ok(Found { dir, holds })
}

pub fn install(plan: &mut Plan) -> Planned {
    let package = places::nvim()?;
    // A Neovim that runs keeps the parser it has loaded when its file is
    // removed, and not when another is written over it.
    plan.remove_if_there(package.clone());
    plan.write_all(NVIM.iter().map(|x| (x.path, x.held)), &package);
    plan.mark(&package);
    let (compiler, mut args) = match compiler() {
        Ok(found) => found,
        Err(why) => {
            plan.undone = Some(format!(
                "there is no C compiler: {why}, so Neovim's Nomi parser is not built; the rest \
                 is installed.\nInstall a C compiler (on macOS, `xcode-select --install`), then \
                 run `nomi editor install nvim` again."
            ));
            return Ok(());
        }
    };
    let parser = package.join("parser");
    let source = parser.join("src");
    plan.write_all(below(GRAMMAR, "src"), &source);
    args.extend(["-shared", "-fPIC", "-O2", "-I"].map(String::from));
    args.push(source.display().to_string());
    let files = below(GRAMMAR, "src").map(|x| x.0);
    let files = files.filter(|x| x.ends_with(".c"));
    args.extend(files.map(|x| source.join(x).display().to_string()));
    let to = parser.join("nomi.so").display().to_string();
    args.extend(["-o".to_string(), to]);
    plan.run(compiler, args);
    plan.remove(source);
    Ok(())
}

/// The C compiler, with the arguments that `CC` has for it.
fn compiler() -> Result<(PathBuf, Vec<String>), String> {
    let set = std::env::var("CC").unwrap_or_default();
    let mut words = set.split_whitespace();
    let name = words.next();
    let found = on_path(Path::new(name.unwrap_or("cc"))).filter(|x| x.is_absolute());
    let absent = || match name {
        Some(name) => format!("CC names {name}, which is not on PATH"),
        None => "CC is not set and cc is not on PATH".to_string(),
    };
    let found = found.ok_or_else(absent)?;
    Ok((found, words.map(String::from).collect()))
}

pub fn uninstall(plan: &mut Plan) -> Planned {
    let package = places::nvim()?;
    plan.nothing = format!("Neovim has no Nomi support in {}", package.display());
    if !is_there(&package) {
        return Ok(());
    }
    // The two directories above it are Nomi's too, when nothing else is in them.
    let mut target = &*package;
    for _ in 0..2 {
        let Some(parent) = target.parent() else { break };
        let entries = std::fs::read_dir(parent).map_or(0, Iterator::count);
        if entries != 1 {
            break;
        }
        target = parent;
    }
    plan.remove(target.to_path_buf());
    Ok(())
}
