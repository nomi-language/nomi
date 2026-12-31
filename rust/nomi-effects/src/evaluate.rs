//! What stops a function from being evaluated where nothing may happen: for a
//! debugger's expression, or a rule.

use std::collections::BTreeSet;

use nomi_image::*;

use crate::crossings::{crossing, Cost, Kind};
use crate::edge::Edge;
use crate::linked::Linked;
use crate::walk::{Roots, Walk};

/// What the functions that an evaluation can reach do, each sorted.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Evaluation {
    /// Each effect, as `F calls K`, and each declaration with no body.
    pub effects: BTreeSet<String>,
    /// Calls whose cost grows with the value of what they are given, which a
    /// limit on steps does not stop.
    pub unbounded: BTreeSet<String>,
    /// Calls that answer otherwise in another run.
    pub seeded: BTreeSet<String>,
    /// The app fields that are read or replaced.
    pub app_fields: BTreeSet<String>,
}

impl Evaluation {
    pub fn of(image: &Image, funcs: &[FuncId]) -> Evaluation {
        let roots = Roots {
            funcs,
            kind: Edge::Root,
            boots: &[],
            late: &[],
        };
        let walk = Walk::new(image, roots);
        let l = &walk.linked;
        let mut out = Evaluation::default();
        for ((name, _), of) in &walk.missing {
            let from = &of.from;
            let text = format!("{name} cannot run here (reached from {from})");
            out.effects.insert(text);
        }
        for &func in walk.functions() {
            for instr in l.instrs(func) {
                let call = match instr {
                    Instr::Call(x) => x,
                    Instr::Defer(x) => &x.call,
                    _ => {
                        out.app_fields.extend(app_field(l, instr));
                        continue;
                    }
                };
                let Some(key) = call.callee.filter(|_| call.crosses) else {
                    continue;
                };
                let key = l.symbol(key);
                let found = crossing(key);
                let list = match found.map(|x| (x.kind, x.cost)) {
                    Some((Kind::Pure, Cost::None)) => continue,
                    Some((Kind::Pure, Cost::Unbounded)) => &mut out.unbounded,
                    Some((Kind::Pure, Cost::Seeded)) => &mut out.seeded,
                    _ => &mut out.effects,
                };
                let key = found.map_or(key, |x| x.written);
                list.insert(format!("{} calls {key}", l.name(func)));
            }
        }
        out
    }

    /// Why a debugger does not evaluate an expression, or `None` when it may.
    pub fn refusal(&self) -> Option<String> {
        let of = |head: &str, calls: &BTreeSet<String>| {
            let calls: Vec<_> = calls.iter().map(String::as_str).collect();
            let text = format!("{head}:\n  {}", calls.join("\n  "));
            (!calls.is_empty()).then_some(text)
        };
        let effects = of("the expression has effects", &self.effects);
        let costs = "the expression calls functions whose cost grows with their arguments";
        effects.or_else(|| of(costs, &self.unbounded))
    }
}

/// The app field that `instr` reads or replaces, as the app type names it.
pub(crate) fn app_field(l: &Linked, instr: &Instr) -> Option<String> {
    let sym = match instr {
        Instr::Ref(x) if x.kind == RefKind::AppField => x.sym,
        Instr::Store(x) if x.kind == StoreKind::AppField => x.sym,
        _ => return None,
    };
    let name = l.symbol(sym);
    Some(name.strip_prefix('$').unwrap_or(name).to_string())
}
