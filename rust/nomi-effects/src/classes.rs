//! What a program needs of the machine that it runs on, which some targets of
//! `nomi build` lack (vmhost/effects.go).
//!
//! An effect list names what a call does by the module of std that is called.
//! This names it by the kind of thing that the machine does, and reports each
//! host function once, at the call outside std that the walk first reached it
//! from.

use nomi_image::{FuncId, Image};

use crate::calls::{called, crosses, std_module};
use crate::crossings::crossing;
use crate::edge::Edge;
use crate::walk::{host_roots, main_roots, Roots, Walk, Way};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Class {
    /// It opens a connection below HTTP, or asks a name resolver.
    Connect,
    /// It draws on a screen.
    Display,
    /// It reads or writes files.
    Files,
    /// It accepts connections.
    Listen,
    /// It makes HTTP requests.
    Network,
    /// It starts a program.
    Processes,
}

/// Each class, in the order of the names.
const CLASSES: [(Class, &str, &str); 6] = [
    (Class::Connect, "connect", "opens network connections"),
    (Class::Display, "display", "draws on a screen"),
    (Class::Files, "files", "reads or writes files"),
    (Class::Listen, "listen", "serves network requests"),
    (Class::Network, "network", "sends network requests"),
    (Class::Processes, "processes", "starts programs"),
];

impl Class {
    pub(crate) fn named(name: &str) -> Option<Class> {
        CLASSES.iter().find(|x| x.1 == name).map(|x| x.0)
    }

    /// What `--allow-unsupported` calls it.
    pub fn name(self) -> &'static str {
        CLASSES[self as usize].1
    }

    fn doing(self) -> &'static str {
        CLASSES[self as usize].2
    }
}

/// A call of a host function that has a class.
#[derive(Clone, Debug)]
pub struct ClassUse {
    pub class: Class,
    /// The host function.
    pub crossing: String,
    /// What the program's own code calls: a function of std, or the host
    /// function itself.
    pub callee: String,
    /// Where it does, as `file:line:col`.
    pub site: String,
    /// The functions from a root to the one that holds that call.
    pub chain: Vec<String>,
}

/// The calls that have one of `classes` in what the `main` of `image` and its
/// boot reach, by position. One that is built for a host `is_called`, and the
/// functions that it exports count too.
pub fn class_uses(image: &Image, is_called: bool, classes: &[Class]) -> Vec<ClassUse> {
    let of = |key: &str| crossing(key)?.class.filter(|x| classes.contains(x));
    // Few programs draw, and each run asks whether one does.
    if !image.texts().any(|x| of(&x).is_some()) {
        return Vec::new();
    }
    let (funcs, boots) = match is_called {
        true => host_roots(image),
        false => main_roots(image),
    };
    let walk = Walk::new(
        image,
        Roots {
            funcs: &funcs,
            kind: Edge::Root,
            boots: &boots,
            late: &[],
        },
    );
    let l = &walk.linked;
    let mut out = Vec::new();
    for &func in walk.functions() {
        for call in l.instrs(func).filter_map(crosses) {
            let key = call.callee.map_or("", |x| l.symbol(x));
            let Some(class) = of(key) else {
                continue;
            };
            let (mut at, mut callee, mut holder) = (call.pos, key.to_string(), func);
            // Out of std, by the calls that the walk came by.
            while at.stdlib {
                let Some((up, way)) = first_way(&walk, holder) else {
                    break;
                };
                at = way.at.pos();
                callee = match l.is_std(holder) {
                    true => called(l, way, &std_module(l.file(holder))),
                    false => l.name(holder).to_string(),
                };
                holder = up;
            }
            let place = walk.place(at);
            let order = (at.file, at.line, at.col);
            let chain = walk.chain(holder).into_iter().map(|x| x.func).collect();
            let of = ClassUse {
                class,
                crossing: key.to_string(),
                callee,
                site: format!("{}:{}:{}", place.file, place.line, place.col),
                chain,
            };
            out.push(((place.file, order.1, order.2, of.crossing.clone()), of));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out.into_iter().map(|x| x.1).collect()
}

/// The way by which the walk first reached `func`, and the function that it is
/// from.
fn first_way<'w, 'i>(walk: &'w Walk<'i>, func: FuncId) -> Option<(FuncId, &'w Way<'i>)> {
    let (_, from) = walk.arrival(func)?;
    let from = from?;
    let way = walk.ways(from).iter().find(|x| x.to == func)?;
    Some((from, way))
}

/// The refusal by `command` of a program with these `uses` for a `target` that
/// has none of what they need, or `None` when there are none. The program is
/// that of the file `entry`.
pub fn unsupported(command: &str, target: &str, entry: &str, uses: &[ClassUse]) -> Option<String> {
    let mut classes: Vec<Class> = Vec::new();
    for x in uses {
        if !classes.contains(&x.class) {
            classes.push(x.class);
        }
    }
    if classes.is_empty() {
        return None;
    }
    let draws = classes.contains(&Class::Display);
    let allow = classes.iter().filter(|x| **x != Class::Display);
    let allow: Vec<_> = allow
        .map(|x| format!("--allow-unsupported {}", x.name()))
        .collect();
    classes.sort();
    let doing: Vec<_> = classes.iter().map(|x| x.doing()).collect();
    let doing = doing.join(" and ");
    let mut out = format!("{command}: this program {doing}, which a {target} module cannot do:\n");
    for x in uses {
        let mut from = format!("fn {}", x.chain.first().map_or("", |x| x));
        if let Some(rest) = x.chain.get(1..).filter(|x| !x.is_empty()) {
            from += &format!(" through {}", rest.join(", "));
        }
        let mut what = format!("`{}`", x.callee);
        if x.callee != x.crossing {
            what += &format!(" calls `{}`", x.crossing);
        }
        out += &format!("  {}: {what} (reached from {from})\n", x.site);
    }
    // Only a browser has a screen, so no other build is offered.
    if draws {
        out += &format!("help: run it in a browser: nomi run --web --open {entry}\n");
    }
    if !allow.is_empty() {
        let allow = allow.join(" ");
        let (pass, then) = match command.contains("--web") {
            true => ("pass", " "),
            false => (
                "build for your platform without --target, or pass",
                "\n      ",
            ),
        };
        out += &format!("hint: {pass} {allow}{then}to build anyway; the calls then answer Err(.Unsupported{{...}})\n");
    }
    out.pop();
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_class_is_at_its_own_place() {
        for (at, of) in CLASSES.iter().enumerate() {
            assert_eq!(of.0 as usize, at);
            assert_eq!(Class::named(of.1), Some(of.0));
        }
    }
}
