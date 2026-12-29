//! The declared types that a value may be or hold, which decide the bodies an
//! operation on it may run.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use nomi_image::*;

use crate::linked::{base, ByType, Linked};

/// What the runtime shows a `Bytes` value as.
const BYTES: &str = "bytes.Bytes";

/// Types by the names that a table of bodies keeps them under.
#[derive(Clone, Debug, Default)]
pub(crate) struct Held {
    names: HashSet<String>,
    /// Some part's type says nothing of what it holds, so every type counts.
    any: bool,
}

impl Held {
    pub fn any() -> Held {
        Held {
            names: HashSet::new(),
            any: true,
        }
    }

    pub fn join(&mut self, other: &Held) {
        self.any |= other.any;
        self.names.extend(other.names.iter().cloned());
    }

    /// The bodies of `table` for the types held.
    pub fn of(&self, table: &ByType) -> Vec<SymbolId> {
        let on = |x: &str| self.any || self.names.contains(base(x));
        let rows = table.iter().filter(|(name, _)| on(name));
        rows.map(|(_, &func)| func).collect()
    }
}

/// What each type holds, and whether the value is rendered. Rendering an Iter
/// shows its source, which its type does not name.
#[derive(Default)]
pub(crate) struct Types {
    known: HashMap<(Option<ValTypeId>, bool), Rc<Held>>,
}

impl Types {
    pub fn held(&mut self, l: &Linked, ty: Option<ValTypeId>, rendered: bool) -> Rc<Held> {
        if let Some(known) = self.known.get(&(ty, rendered)) {
            return known.clone();
        }
        let mut out = Held::default();
        let mut entered = HashSet::new();
        let mut todo = vec![ty];
        while let Some(next) = todo.pop() {
            let Some(id) = next else {
                out.any = true;
                break;
            };
            if entered.insert(id) && !parts(l, id, rendered, &mut out, &mut todo) {
                out.any = true;
                break;
            }
        }
        let out = Rc::new(out);
        self.known.insert((ty, rendered), out.clone());
        out
    }
}

/// Puts what `id` names in `out` and the types of its parts in `todo`. False
/// when it does not say what it holds.
fn parts(
    l: &Linked,
    id: ValTypeId,
    rendered: bool,
    out: &mut Held,
    todo: &mut Vec<Option<ValTypeId>>,
) -> bool {
    let ty = &l.image[id];
    let mut named = |sym: Option<SymbolId>| {
        out.names.extend(sym.map(|x| l.symbol(x).to_string()));
    };
    match ty.kind {
        ValKind::Any | ValKind::Iface => return false,
        ValKind::Seq if rendered => return false,
        ValKind::Bytes => {
            out.names.insert(BYTES.to_string());
        }
        ValKind::Struct | ValKind::Enum => {
            named(ty.sym);
            let Some(layout) = &ty.layout else {
                return false;
            };
            let variants = layout.variants.iter().flat_map(|x| x.fields.iter());
            todo.extend(layout.fields.iter().chain(variants).map(|x| Some(x.ty)));
        }
        ValKind::Distinct | ValKind::Handle => named(ty.sym),
        _ => {}
    }
    todo.extend(ty.elems.iter().chain(ty.result.iter()).map(|&x| Some(x)));
    true
}
