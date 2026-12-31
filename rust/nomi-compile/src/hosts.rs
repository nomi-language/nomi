//! The `host fn`s of a program that nothing answers
//! (internal/frontend/hosts.go). A command has the host functions of std
//! alone. A program that embeds Nomi answers its own.

use crate::load::Loaded;
use nomi_syntax::ast::NodeKind;

/// Says which `host fn`s the files of the program declare, when they declare
/// one. One in an impl is not said, since no program's own file has it lowered.
pub fn unmet(loaded: &Loaded) -> Option<String> {
    let sources = &loaded.sources;
    let mut all = Vec::new();
    for &file in loaded.paths.keys().filter(|&&x| !sources.is_std(x)) {
        let module = match sources.entry == Some(file) {
            true => "",
            false => &sources[file].module,
        };
        for node in &sources[file].tree {
            let NodeKind::ExternFunc(of) = &node.kind else {
                continue;
            };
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
         standard library's `host` declarations; a Go program that embeds Nomi answers its own \
         from a host table passed with vmhost.WithHosts.",
        all.len(),
        all.concat()
    ))
}
