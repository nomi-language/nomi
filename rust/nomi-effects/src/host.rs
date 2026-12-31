//! A program held to the lists of the host that loads it (vmrunner/effects.go).

use nomi_image::{Image, StrId};
use nomi_project::manifest::effect_problem;
use nomi_text::quote::quote;

use crate::calls::Calls;
use crate::edge::Edge;
use crate::names::{allows, message, unknown, REMOVE};
use crate::walk::{host_roots, Roots, Walk};

/// What the name of the effect of a program's own `host fn` starts with, before
/// its key.
const HOST: &str = "host:";

/// A list that a host has, by what it calls the list.
pub struct HostList<'a> {
    pub name: &'a str,
    pub allowed: &'a [String],
}

/// Whether `image` has only effects that a host's lists allow: `std` for the
/// modules of std, and `own`, which has their keys, for the program's own `host
/// fn`s. What has no list is not held. The error has three lines for each call
/// that is over one.
pub fn held_by_host(
    image: &Image,
    std: Option<HostList>,
    own: Option<HostList>,
) -> Result<(), String> {
    if let Some(list) = &std {
        names_are_right(list)?;
    }
    let keys = own.iter().flat_map(|x| x.allowed);
    let effects: Vec<String> = keys.map(|x| format!("{HOST}{x}")).collect();
    let own = own.map(|x| HostList {
        allowed: &effects,
        ..x
    });
    if let Some(list) = &own {
        functions_are_right(list, image)?;
    }
    let (mut funcs, boots) = host_roots(image);
    // What turns the values that cross to the host and back runs too.
    for x in &image.exports {
        funcs.extend(x.params.iter().map(|x| x.decode).chain(x.encode));
    }
    for x in &image.host_fns {
        funcs.extend(x.params.iter().filter_map(|x| x.encode).chain(x.decode));
    }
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
        let add = quote(name.strip_prefix(HOST).unwrap_or(&name).as_bytes());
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

/// Whether each function that `list` names is one of the program in `image`, and
/// is there once.
fn functions_are_right(list: &HostList, image: &Image) -> Result<(), String> {
    let of = list.name;
    let key = |&id: &StrId| format!("{HOST}{}", String::from_utf8_lossy(&image[id]));
    let declared: Vec<String> = image.host_keys.iter().map(key).collect();
    for (at, name) in list.allowed.iter().enumerate() {
        if list.allowed[..at].contains(name) {
            return Err(format!("{of} lists {name} twice"));
        }
        if !declared.contains(name) {
            let declares = match &declared[..] {
                [] => "none".to_string(),
                all => all.join(", "),
            };
            return Err(format!(
                "{of} names {name}, which is no `host fn` of the program (it declares {declares})"
            ));
        }
    }
    Ok(())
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
