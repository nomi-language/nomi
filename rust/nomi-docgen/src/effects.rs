//! What the functions of a module of std do outside the program, and which
//! of its examples a browser cannot run.
//!
//! The first is read from the module as a run of its tests lowers it, by the
//! walk that a check of a program's lists makes (`nomi-effects`). The second
//! starts from the same walk, and a run of the example decides.

use std::cell::OnceCell;
use std::collections::{BTreeSet, HashMap};

use nomi_build::lower::is_iter_operation;
use nomi_check::arena::DeclId;
use nomi_check::program::DeclKind;
use nomi_compile::command::test::OfStd;
use nomi_compile::{cases, effects, load, Refused};
use nomi_effects::{crossing, Cases, Edge, Kind, Roots, Walk};
use nomi_host::Asked;
use nomi_image::{FuncId, Image};
use nomi_syntax::token::Pos;

use crate::entries::{Entry, Module, Std};

/// The host functions that a machine in a browser has none of, each with what
/// it does. Go has them by the `Class` of a row
/// (`internal/stdlibbindings`), of which js/wasm lacks these three.
const NOT_IN_BROWSER: [(&str, Asked); 12] = [
    ("http/host.dial_with", Asked::Connect),
    ("http/host.lookup", Asked::Connect),
    ("http/host.tls_dial", Asked::Connect),
    ("http/host.udp_dial", Asked::Connect),
    ("http/host.inherited_listeners", Asked::Listen),
    ("http/host.inherited_sockets", Asked::Listen),
    ("http/host.listen", Asked::Listen),
    ("http/host.listen_tls", Asked::Listen),
    ("http/host.net_listen_with", Asked::Listen),
    ("http/host.tls_listen", Asked::Listen),
    ("http/host.udp_bind", Asked::Listen),
    ("process/host.start", Asked::Processes),
];

/// What the page calls a kind of thing that a browser cannot do, and what an
/// example that does it does.
pub fn names(of: Asked) -> (&'static str, &'static str) {
    match of {
        Asked::Connect => ("connect", "opens network connections"),
        Asked::Listen => ("listen", "serves network requests"),
        Asked::Processes => ("processes", "starts programs"),
    }
}

/// A module of std as a run of its tests lowers it.
pub struct Lowered {
    image: Image,
    /// Where each function starts that leads to an effect.
    acts: BTreeSet<(i32, i32)>,
    /// The name of the test at each line.
    tests: HashMap<u32, String>,
    module: String,
    /// The tests, once one is run.
    to_run: OnceCell<Option<OfStd>>,
}

impl Lowered {
    pub fn new(std: Std, module: Module) -> Result<Lowered, Refused> {
        let name = &std.sources[module.file].module;
        let image = effects::of_std(&load::std_module(std.sources, name))?;
        let file = format!("{name}.nomi");
        let places = image.funcs.iter().map(|x| x.pos);
        let is_own = |x: &(usize, nomi_image::Pos)| image[x.1.file] == *file.as_bytes();
        let own = places.enumerate().filter(is_own);
        let own: Vec<FuncId> = own.map(|x| FuncId(x.0 as u32)).collect();
        let walk = Walk::new(
            &image,
            Roots {
                funcs: &own,
                kind: Edge::Root,
                boots: &[],
                late: &[],
            },
        );
        let of = walk.effects_of_std();
        let acts = own.iter().filter(|x| of.contains_key(x));
        let acts = acts.map(|&x| (image[x].pos.line, image[x].pos.col));
        let acts = acts.collect();
        let tests = cases::listed(&std.sources[module.file].tree).into_iter();
        Ok(Lowered {
            acts,
            tests: tests.map(|x| (x.1.line, x.0)).collect(),
            image,
            module: name.to_string(),
            to_run: OnceCell::new(),
        })
    }

    /// Whether a call of `entry`, or a read of a `once`, has an effect.
    pub fn acts(&self, std: Std, module: Module, entry: &Entry) -> bool {
        match entry.kind {
            // What it does is what the machine does, whatever its body says.
            DeclKind::Function if entry.group.name == "Iter" && is_iter_operation(entry.name) => {
                false
            }
            DeclKind::HostFunction => is_effect(std, module, entry.decl),
            DeclKind::Function | DeclKind::Once => {
                let at = (entry.pos.line as i32, entry.pos.col as i32);
                self.acts.contains(&at)
            }
            _ => false,
        }
    }

    /// What the example at `at` does that a browser cannot.
    ///
    /// The walk tells what it could do. A call through an interface reaches
    /// each impl, and one that a fake answers counts. So an example that the
    /// walk names is run, as `nomi test` runs it, and does what its run asked
    /// of the system. One that fails does all that it could.
    pub fn lacks(&self, at: Pos) -> BTreeSet<Asked> {
        let Some(name) = self.tests.get(&at.line) else {
            return BTreeSet::new();
        };
        let cases = Cases::new(&self.image, &|x| x.into());
        let Some((_, case)) = cases.listed().find(|x| x.0 == name) else {
            return BTreeSet::new();
        };
        let reach = cases.reach(case);
        let of = |key: &str| NOT_IN_BROWSER.iter().find(|x| x.0 == key).map(|x| x.1);
        let could: BTreeSet<Asked> = reach.hosts().filter_map(of).collect();
        if could.is_empty() {
            return could;
        }
        let tests = self.to_run.get_or_init(|| OfStd::new(&self.module).ok());
        let before = could.iter().map(|x| (*x, x.count()));
        let before: Vec<(Asked, u64)> = before.collect();
        if !tests.as_ref().is_some_and(|x| x.passes(name)) {
            return could;
        }
        let asked = before.into_iter().filter(|x| x.0.count() > x.1);
        asked.map(|x| x.0).collect()
    }
}

/// Whether the host function `decl` has an effect. The host knows it by its
/// module's path and its name, and a function of the machine by its name.
fn is_effect(std: Std, module: Module, decl: DeclId) -> bool {
    let name = std.program.text(std.program.decls[decl].name);
    let name = match nomi_hover::signature::owner(std.program, decl) {
        Some(owner) => format!("{owner}.{name}"),
        None => name.to_string(),
    };
    let keys = [format!("{}.{name}", module.name), name];
    keys.iter().any(|x| {
        let of = crossing(x).filter(|x| x.kind == Kind::Effect);
        of.is_some_and(|x| x.std == module.path())
    })
}
