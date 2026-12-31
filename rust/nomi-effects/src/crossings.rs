//! What each host function is to an effect list.

use std::collections::HashMap;
use std::sync::LazyLock;

use crate::classes::Class;

/// A line for each function that a host answers for std, as the Go compiler
/// declares it (`internal/stdlibbindings`, and the table in
/// `internal/vm/vm.go`): its key, what it is, the module of std that declares
/// it, what an evaluation that acts on nothing cannot call it for, the name it is
/// written by when that is not its key, and what it needs of the machine.
const TABLE: &str = include_str!("crossings.txt");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// It has no effect.
    Pure,
    /// It acts through a value that it is given, and a list names the effect
    /// where that value is made.
    Held,
    /// `dbg`. No list names it, since no built program holds one.
    Unlisted,
    Effect,
}

/// What stops an evaluation that must end, and answer as a run would.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cost {
    None,
    /// Its cost grows with the value of what it is given.
    Unbounded,
    /// It answers a hash, which has another key in another run.
    Seeded,
}

#[derive(Clone, Copy, Debug)]
pub struct Crossing {
    pub kind: Kind,
    /// The module of std that declares it, as an import names it after
    /// `std::`.
    pub std: &'static str,
    pub cost: Cost,
    pub written: &'static str,
    /// What it needs that some machine lacks.
    pub class: Option<Class>,
}

static CROSSINGS: LazyLock<HashMap<&'static str, Crossing>> = LazyLock::new(|| {
    let row = |line: &'static str| {
        let mut parts = line.split('\t').map(|x| if x == "-" { "" } else { x });
        let mut part = || parts.next().unwrap_or_default();
        let (key, kind, std, cost, written) = (part(), part(), part(), part(), part());
        let class = Class::named(part());
        let kind = match kind {
            "pure" => Kind::Pure,
            "held" => Kind::Held,
            "unlisted" => Kind::Unlisted,
            _ => Kind::Effect,
        };
        let cost = match cost {
            "unbounded" => Cost::Unbounded,
            "seeded" => Cost::Seeded,
            _ => Cost::None,
        };
        let written = if written.is_empty() { key } else { written };
        let of = Crossing {
            kind,
            std,
            cost,
            written,
            class,
        };
        (key, of)
    };
    TABLE.lines().map(row).collect()
});

/// What the function a host answers under `key` is, or `None` for one of the
/// program's own, which is an effect.
pub fn crossing(key: &str) -> Option<Crossing> {
    CROSSINGS.get(key).copied()
}

/// What a key of the program's own `host fn` starts with in an image.
const PROJECT: &str = "project:";

/// `key` as a reader knows it.
pub(crate) fn shown(key: &str) -> &str {
    key.strip_prefix(PROJECT).unwrap_or(key)
}
