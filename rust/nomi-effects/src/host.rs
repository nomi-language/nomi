//! A program held to the lists of the host that loads it (vmrunner/effects.go).

use nomi_image::Image;
use nomi_project::manifest::effect_problem;
use nomi_text::quote::quote;

use crate::calls::Calls;
use crate::edge::Edge;
use crate::names::{allows, message, unknown, REMOVE};
use crate::walk::{host_roots, Roots, Walk};

/// A list that a host has, by what it calls the list.
pub struct HostList<'a> {
    pub name: &'a str,
    pub allowed: &'a [String],
}

/// Whether `image` has only effects that a host's lists allow: `std` for the
/// modules of std, and `own` for the host functions that are not std's. What has
/// no list is not held. The error has three lines for each call that is over one.
pub fn held_by_host(
    image: &Image,
    std: Option<HostList>,
    own: Option<HostList>,
) -> Result<(), String> {
    for list in [&std, &own].into_iter().flatten() {
        names_are_right(list)?;
    }
    let (funcs, boots) = host_roots(image);
    let roots = Roots {
        funcs: &funcs,
        kind: Edge::Root,
        boots: &boots,
        late: &[],
    };
    let mut out = Vec::new();
    for call in &Calls::new(Walk::new(image, roots)).calls {
        let name = call.name();
        let list = match call.std.is_empty() {
            true => own.as_ref(),
            false => std.as_ref(),
        };
        let Some(list) = list.filter(|x| !allows(x.allowed, &name)) else {
            continue;
        };
        let site = format!("{}:{}", call.at.file, call.at.line);
        let what = message("this program has", &name, "the host", "", list.allowed);
        let add = quote(name.as_bytes());
        out.push(format!("{site}: {what}"));
        out.push(format!("{site}: help: {}", call.reach()));
        out.push(format!(
            "{site}: help: add {add} to the names the host passes to {}{REMOVE}",
            list.name
        ));
    }
    match out.is_empty() {
        true => Ok(()),
        false => Err(out.join("\n")),
    }
}

/// Whether each name of `list` is one that a list may hold, and is there once.
fn names_are_right(list: &HostList) -> Result<(), String> {
    let of = list.name;
    for (at, name) in list.allowed.iter().enumerate() {
        if list.allowed[..at].contains(name) {
            return Err(format!("{of} lists {name} twice"));
        }
        if let Some(problem) = effect_problem(name) {
            return Err(format!("{of}: {} {problem}", quote(name.as_bytes())));
        }
        if let Some(hint) = unknown(name) {
            return Err(format!(
                "{of} names {name}, which is not a std module ({hint})"
            ));
        }
    }
    Ok(())
}
