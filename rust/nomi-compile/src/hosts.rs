//! The `host fn`s of a program that nothing answers
//! (internal/frontend/hosts.go). A command has the host functions of std
//! alone. A program that embeds Nomi answers its own.

use nomi_syntax::ast::{Node, NodeKind};

use crate::load::Loaded;

/// Says which `host fn`s the files of the program declare, when they declare
/// one. One in an impl is not said, since no program's own file has it lowered.
pub fn unmet(loaded: &Loaded) -> Option<String> {
    let sources = &loaded.sources;
    let own = loaded.paths.keys().filter(|&&x| !sources.is_std(x));
    let files = own.map(|&file| {
        let module = match sources.entry == Some(file) {
            true => "",
            false => &*sources[file].module,
        };
        (module, &sources[file].tree[..])
    });
    unmet_in(files, |_| false)
}

/// [`unmet`], of files that are each a module, which is empty for the entry,
/// and its tree. `is_answered` says which names have an answer.
pub fn unmet_in<'a>(
    files: impl Iterator<Item = (&'a str, &'a [Node])>,
    is_answered: impl Fn(&str) -> bool,
) -> Option<String> {
    let mut all = Vec::new();
    for (module, tree) in files {
        for node in tree {
            let NodeKind::ExternFunc(of) = &node.kind else {
                continue;
            };
            if is_answered(&of.name) {
                continue;
            }
            let (key, label) = match module {
                "" => (of.name.to_string(), "entry".to_string()),
                _ => (format!("{module}.{}", of.name), format!("{module}.nomi")),
            };
            let pos = node.pos();
            all.push(format!("  - {key}\t({label}:{}:{})\n", pos.line, pos.col));
        }
    }
    if all.is_empty() {
        return None;
    }
    all.sort();
    let plural = if all.len() == 1 { "" } else { "s" };
    Some(format!(
        "nomi: no host table answers {} `host` declaration{plural}:\n{}`nomi` answers only the \
         standard library's `host` declarations; a program with an `export fn` that is built \
         with --no-vm or --target wasip1/wasm has its own answered by the host that loads it.",
        all.len(),
        all.concat()
    ))
}
