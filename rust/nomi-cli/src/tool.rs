//! `nomi tool`: runs a program that a package has for the projects that use it,
//! `tools/<name>.nomi` at the package's root (cmd/nomi/tool_cmd.go).

use std::path::{Path, PathBuf};

use nomi_compile::command::{is_flag, run, Ended};
use nomi_compile::load::{project, shown};
use nomi_compile::std::locale_data;
use nomi_project::files::{joined, package_above};
use nomi_project::{Manifest, Settings, Workspace, MAIN_PACKAGE};
use nomi_text::quote::quote;

pub const USAGE: &str = "usage: nomi tool <package> <name> [args...]

tool runs the tool <name> of the package <package>: the program
tools/<name>.nomi at the package's root, with the arguments after its name.
<package> is the current package's name or a dependency's name in its nomi.toml,
which the tool finds in NOMI_TOOL_PACKAGE and reads its table by. A
tool runs in the current directory, with the same access to files, the
network and output that nomi run gives a program. It is how a package ships
a code generator, such as sqlkit's
`nomi tool sqlkit generate`.";

/// Tells a tool the name that the project gives the tool's package.
const TOOL_PACKAGE: &str = "NOMI_TOOL_PACKAGE";

pub fn tool(args: &[String]) -> Ended {
    let here = std::env::current_dir().map_err(|why| why.to_string())?;
    let settings = Settings::of_command(locale_data);
    // A tool runs for the package it runs in, and a workspace's root is none.
    let instead = "run nomi tool in the member it runs for";
    let refused = Workspace::refuse_root(&here, &settings, instead, &shown);
    refused.map_err(|why| format!("nomi tool: {why}"))?;
    let [package, name, args @ ..] = args else {
        return Err(USAGE.to_string());
    };
    if is_flag(package) || is_flag(name) {
        return Err(USAGE.to_string());
    }
    let (file, root) = file_of(&here, package, name, &settings)?;
    // Its packages are the ones that this project selects, whatever the
    // `nomi.toml` beside the tool says.
    std::env::set_var(MAIN_PACKAGE, root);
    std::env::set_var(TOOL_PACKAGE, package);
    run::program(&file.to_string_lossy(), args)
}

/// The file of the tool `name` of `package`, and the root of the project that
/// `here` is in.
fn file_of(
    here: &Path,
    package: &str,
    name: &str,
    settings: &Settings,
) -> Result<(PathBuf, PathBuf), String> {
    if name.is_empty() || name.contains('\\') || name.contains("..") || name.starts_with('/') {
        return Err(format!("{} is not a tool name", quote(name.as_bytes())));
    }
    let Some(root) = package_above(here) else {
        let here = here.display();
        return Err(format!(
            "{here} is in no package: there is no nomi.toml above it"
        ));
    };
    let Some(of) = root_of_package(root, package, settings)? else {
        return Err(format!("no package {package}: it is neither this package nor a dependency its nomi.toml names; add it with `nomi add <repository>`, or `nomi add <directory>` for one on disk"));
    };
    let file = joined(&of, &format!("tools/{name}.nomi"));
    if !file.exists() {
        return Err(format!(
            "package {package} has no tool {name}: there is no tools/{name}.nomi in {}",
            of.display()
        ));
    }
    Ok((file, root.to_path_buf()))
}

/// The root of the package that the one at `root` calls `name`.
fn root_of_package(
    root: &Path,
    name: &str,
    settings: &Settings,
) -> Result<Option<PathBuf>, String> {
    let own = Manifest::load(root, settings);
    if own.is_ok_and(|x| x.is_some_and(|x| x.name == name)) {
        return Ok(Some(root.to_path_buf()));
    }
    let project = project(root, settings).map_err(|why| why.to_string())?;
    let key = project.own().names.get(name).filter(|x| !x.is_empty());
    let found = key.and_then(|x| project.packages.iter().find(|y| y.key == *x));
    Ok(found.map(|x| x.root.clone()))
}
