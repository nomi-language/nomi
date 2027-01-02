//! The names whose values an editor shows beside the code while a program is
//! paused. It looks each name up in the frame that the debugger is in, so one
//! that the frame does not have shows nothing.

use std::collections::{BTreeMap, BTreeSet};

use nomi_check::arena::LocalId;
use nomi_check::names::is_discard;
use nomi_check::program::Means;
use nomi_syntax::ast::{FuncDef, Node, TestDecl};
use nomi_syntax::shape::{cast, walk, Field};
use nomi_syntax::token::Pos;
use serde_json::{json, Value};

use crate::position::Lines;
use crate::reading::At;

/// The answer to `textDocument/inlineValue`: each parameter and binding on the
/// lines of `range`, once on a line, in the function or the test that is
/// `stopped`, down to the line it is on.
pub fn inline_values(at: &At, range: &Value, stopped: &Value) -> Value {
    let (program, sources) = (&at.view.program, &at.view.sources);
    let line = |x: &Value| x["line"].as_u64().map_or(0, |x| x as u32 + 1);
    let stop = line(&stopped["start"]);
    let Some(start) = body(&sources[at.file].tree, stop) else {
        return json!([]);
    };
    let shown = start.max(line(&range["start"]))..=stop.min(line(&range["end"]));

    let locals = program.locals.iter().filter(|x| x.1.file == at.file);
    let mut places: BTreeMap<Pos, LocalId> = locals.map(|(id, x)| (x.pos, id)).collect();
    for (&(file, pos), of) in &program.uses {
        if let (true, Means::Local(local)) = (file == at.file, of.means) {
            places.insert(pos, local);
        }
    }
    places.retain(|x, _| shown.contains(&x.line));

    let lines = Lines::new(at.view.text(at.file));
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for (pos, local) in places {
        let name = program.text(program.locals[local].name);
        // The `it` of a lambda that names no parameter is in no text, and
        // neither is the name of a parameter that is a type alone.
        if is_discard(name) || at.view.name((at.file, pos)) != Some(name) {
            continue;
        }
        if seen.insert((pos.line, name)) {
            out.push(json!({
                "range": lines.range(pos, pos.right(name.len())).json(),
                "variableName": name,
                "caseSensitiveLookup": true,
            }));
        }
    }
    Value::Array(out)
}

/// The first line of the innermost function or test that `line` is in.
fn body(nodes: &[Node], line: u32) -> Option<u32> {
    let mut best = None;
    for node in nodes {
        walk(node.view(), &mut |head, shape| {
            let is_body = cast::<FuncDef>(shape).is_some() || cast::<TestDecl>(shape).is_some();
            if let Some(head) = head.filter(|x| is_body && x.span.is_known()) {
                let extent = head.span;
                if (extent.start.line..=extent.end.line).contains(&line) {
                    best = best.max(Some(extent.start.line));
                }
            }
            true
        });
    }
    best
}
