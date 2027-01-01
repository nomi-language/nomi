//! The edits that a problem carries, and the one that takes a `return` away.

use nomi_check::aside::Aside;
use nomi_check::diagnostic::{Problem, Severity};
use nomi_check::rules::returns::Idle;
use nomi_syntax::token::Pos;
use serde_json::{json, Value};

use super::{Action, Asked, Doc, Shown, QUICK_FIX};
use crate::diagnostics::Carried;
use crate::document::Document;
use crate::position::Lines;
use crate::reading::At;
use crate::rename::rename;
use crate::uri;

/// Something wrong in the document that has an edit.
struct Fixable<'v> {
    pos: Pos,
    message: String,
    title: &'v str,
    edits: Vec<(Pos, Pos, &'v str)>,
    /// Whether the one edit is of a name that is written elsewhere too.
    renames: bool,
    /// The file that the edits are of, when it is another.
    path: Option<&'v str>,
}

/// The fixes that the problems carry, in the order a reader would look for
/// them: of what refuses the program first.
pub fn carried<'r>(doc: &Doc<'r>, shown: &[Shown<'r>], asked: &Asked) -> Vec<Action<'r>> {
    let lowered = asked.lowerings.fixes(doc.path);
    let mut groups = [const { Vec::new() }; 5];
    let source = &doc.view.sources[doc.file];
    for error in &source.errors {
        let Some(fix) = error.fix.as_deref() else {
            continue;
        };
        let markers = fix.markers.iter();
        // A `///` or `//!` where a comment cannot document anything.
        let markers = markers.map(|&x| (x, x.right(3), "//"));
        let edits = fix.edits.iter().map(|x| (x.start, x.end, &*x.text));
        let title = match fix.markers.is_empty() {
            true => &*fix.title,
            false => "Use `//` comments",
        };
        groups[0].push(Fixable {
            pos: error.pos,
            message: error.message.clone(),
            title,
            edits: markers.chain(edits).collect(),
            renames: fix.rename,
            path: Some(&*fix.path).filter(|x| !x.is_empty()),
        });
    }
    let program = &doc.view.program;
    for x in doc.problems() {
        let Some(fix) = &x.fix else {
            continue;
        };
        let group = match (&x.problem, x.problem.severity()) {
            (_, Severity::Error) => 0,
            (Problem::Aside(x), _) if matches!(**x, Aside::AsInterface { .. }) => 1,
            (_, Severity::Hint) => 2,
            _ => 3,
        };
        groups[group].push(Fixable {
            pos: x.pos,
            message: x.problem.message(program),
            title: &fix.title,
            edits: { fix.edits.iter() }
                .map(|x| (x.start, x.end, &*x.text))
                .collect(),
            renames: fix.rename,
            path: fix.path.as_deref(),
        });
    }
    groups[4].extend(lowered.iter().map(of_carried));
    let mut out = Vec::new();
    for group in groups {
        for shown in shown {
            let of = group.iter().find(|x| shown.is_of(x.pos, &x.message));
            out.extend(of.and_then(|x| offered(doc, shown, x, asked)));
        }
    }
    out
}

fn of_carried(x: &Carried) -> Fixable<'_> {
    let edits = x.fix.edits.iter();
    Fixable {
        pos: x.pos,
        message: x.message.clone(),
        title: &x.fix.title,
        edits: edits.map(|x| (x.start, x.end, &*x.text)).collect(),
        renames: x.fix.rename,
        path: x.fix.path.as_deref(),
    }
}

/// Those of the `fixes` of a file that are of what is `shown` there, for a
/// file with no program to read. Each has the file that it is of.
pub fn in_input<'r>(fixes: &[Carried], shown: &[Shown<'r>], open: &[&Document]) -> Vec<Action<'r>> {
    let one = |shown: &Shown<'r>| {
        let of = fixes.iter().find(|x| shown.is_of(x.pos, &x.message))?;
        let of = of_carried(of);
        Some(Action {
            title: of.title.to_string(),
            kind: QUICK_FIX,
            of: vec![shown.json],
            is_preferred: Some(false),
            edit: in_file(of.path?, &of, open)?,
        })
    };
    shown.iter().filter_map(one).collect()
}

/// The `WorkspaceEdit` that `of` makes in the file at `path`.
fn in_file(path: &str, of: &Fixable, open: &[&Document]) -> Option<Value> {
    let text = match open.iter().find(|x| x.path.as_os_str() == path) {
        Some(document) => document.text.clone(),
        None => std::fs::read_to_string(path).ok()?,
    };
    let edits = edits(of, &Lines::new(&text));
    Some(json!({"changes": {uri::of(path.as_ref()): edits}}))
}

fn edits(of: &Fixable, lines: &Lines) -> Vec<Value> {
    let edits = of.edits.iter();
    let edits = edits.map(|x| json!({"range": lines.range(x.0, x.1).json(), "newText": x.2}));
    edits.collect()
}

/// The fix of a `return` that does nothing. Its line goes when it is alone
/// there, and the comment after it stays. The body of an arm and a branch on
/// one line need a value, so there it becomes `Unit`.
pub fn returns<'r>(doc: &Doc<'r>, shown: &[Shown<'r>]) -> Vec<Action<'r>> {
    let program = &doc.view.program;
    let idle: Vec<_> = { doc.problems() }
        .filter(|x| matches!(x.problem, Problem::Idle(Idle::Return { .. })))
        .map(|x| (x.pos, x.problem.message(program)))
        .collect();
    let mut out = Vec::new();
    for shown in shown {
        if !idle.iter().any(|x| shown.is_of(x.0, &x.1)) {
            continue;
        }
        let start = doc.lines.offset(shown.start);
        let line = doc.whole_lines(start..start);
        let before = &doc.text[line.start..start];
        let Some(after) = doc.text[start..line.end].strip_prefix("return") else {
            continue;
        };
        let end = start + "return".len();
        let gap = after.len() - after.trim_start_matches([' ', '\t']).len();
        let is_first = before.trim().is_empty();
        let (place, text) = match after.trim() {
            "" if is_first => (line, ""),
            x if is_first && x.starts_with("//") => (start..end + gap, ""),
            _ if before.ends_with(' ') => (start..end, "Unit"),
            _ => continue,
        };
        out.push(doc.fix("Remove the `return`", shown, vec![doc.edit(place, text)]));
    }
    out
}

fn offered<'r>(
    doc: &Doc<'r>,
    shown: &Shown<'r>,
    of: &Fixable,
    asked: &Asked,
) -> Option<Action<'r>> {
    if of.edits.is_empty() {
        return None;
    }
    let mut out = doc.fix(of.title, shown, edits(of, doc.lines));
    if let Some(path) = of.path {
        out.edit = in_file(path, of, &asked.inputs)?;
        // It is of another package's build, or of what the program may reach.
        out.is_preferred = Some(false);
    } else if let (true, [(pos, _, to)]) = (of.renames, &*of.edits) {
        let at = At {
            view: doc.at.view.clone(),
            file: doc.file,
            pos: *pos,
        };
        let all = rename(asked.reader, &at, doc.path, asked.folder, asked.open, to);
        if let Some(all) = all.ok().filter(|x| !x.is_null()) {
            out.edit = all;
        }
    }
    Some(out)
}
