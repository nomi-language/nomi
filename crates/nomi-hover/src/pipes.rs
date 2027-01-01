//! The hover of a pipe's `|>`: the value that goes in, the stage, and the
//! value that comes out.

use nomi_check::known::Item;
use nomi_check::program::{DeclKind, Means};
use nomi_query as query;
use nomi_syntax::ast::{Binary, Call, Head, Lambda, Node, NodeId, NodeKind, Syntax, TryOp};
use nomi_syntax::shape::cast;

use crate::names;
use crate::signature;
use crate::site::{callee_text, lambda_params, Site};

/// One stage: its text, what comes out of it, and what to say of it.
#[derive(Default)]
struct Stage {
    text: String,
    out: Option<String>,
    detail: Vec<String>,
}

/// Whether the text has a `|>` for a pipe. A stage with a word before it,
/// `|> try f()`, is two pipes, and the second has no mark of its own.
pub(crate) fn has_operator(head: &Head, of: &Binary) -> bool {
    let is_here = of.right.head.pos == head.pos;
    let is_word = match &of.right.kind {
        NodeKind::If(x) => x.stage_prefix,
        NodeKind::Case(x) => x.stage_prefix,
        NodeKind::TryOp(x) => x.expr.is_none(),
        _ => false,
    };
    head.pos.col != 0 && !(is_word && is_here)
}

/// The hover of the pipe that is the node `i` around a place.
pub(crate) fn hover(site: &Site, i: usize, of: &Binary) -> Option<String> {
    let value = site.known(site.value(of.left.head.id))?;
    let mut line = format!("`{value}`");
    let mut stages = vec![stage(site, site.path[i].head.id, &of.right, &value)];
    // The pipes that the parser puts around this one for a word before it.
    for around in site.path[..i].iter().rev() {
        let outer = cast::<Binary>(around.shape).filter(|x| x.op.0 == "|>");
        let Some(outer) = outer.filter(|x| !has_operator(around.head, x)) else {
            break;
        };
        let Some(value) = stages.last().and_then(|x| x.out.clone()) else {
            break;
        };
        stages.push(stage(site, around.head.id, &outer.right, &value));
    }
    let mut details = Vec::new();
    for stage in stages {
        line.push_str(&format!(" → `{}`", stage.text));
        details.extend(stage.detail);
        match stage.out {
            Some(out) => line.push_str(&format!(" → `{out}`")),
            None => break,
        }
    }
    details.insert(0, line);
    Some(details.join("\n\n"))
}

/// The stage `right` of the pipe `id`, for a value of the type `value`.
fn stage(site: &Site, id: NodeId, right: &Node, value: &str) -> Stage {
    let out = site.known(site.value(id));
    let of = |text: &str, detail: String| Stage {
        text: text.to_string(),
        out: out.clone(),
        detail: vec![detail],
    };
    let alone = |text: String| Stage {
        text,
        ..Stage::default()
    };
    let todo = || Stage {
        detail: vec![
            "Stops the program here when it runs; the pipeline has the type its position \
             expects."
                .to_string(),
        ],
        ..alone("todo".to_string())
    };
    match &right.kind {
        NodeKind::Call(x) => call(site, right.head.id, x, out),
        NodeKind::Unwrap(x) => match &x.expr.kind {
            NodeKind::Call(y) => {
                let mut stage = call(site, x.expr.head.id, y, out);
                stage.text = format!("must {}", stage.text);
                stage
            }
            _ => alone("…".to_string()),
        },
        NodeKind::Unary(x) if x.op.0 == "not" => {
            let mut stage = stage(site, id, &x.right, value);
            stage.text = format!("not {}", stage.text);
            stage
        }
        NodeKind::Then(x) => of(
            &format!("then fn {} -> …", lambda_params(&x.lambda)),
            format!(
                "{}; the stage returns the lambda's result.",
                takes(&x.lambda, value)
            ),
        ),
        NodeKind::Tap(x) => match (&x.name, &x.lambda) {
            (Some(name), _) => {
                let name = nomi_format::render_node(name);
                of(
                    &format!("tap {name}"),
                    format!(
                        "`{name}` runs on the `{value}` for its effect and the value passes on \
                         unchanged."
                    ),
                )
            }
            (None, Some(lambda)) => of(
                &format!("tap fn {} -> …", lambda_params(lambda)),
                format!(
                    "{}; the lambda runs for its effect and the value passes on unchanged.",
                    takes(lambda, value)
                ),
            ),
            (None, None) => alone("tap".to_string()),
        },
        NodeKind::TryOp(x) => tried(site, right.head.id, x, value, out),
        NodeKind::Dbg(x) if x.expr.is_some() => alone("dbg …".to_string()),
        NodeKind::Dbg(_) => of(
            "dbg",
            "Prints the value with its source line and passes it on unchanged.".to_string(),
        ),
        NodeKind::If(_) => of("if", format!("Branches on the piped `{value}`.")),
        NodeKind::Case(_) => of(
            "case",
            format!("Matches the piped `{value}` against the arms."),
        ),
        NodeKind::Todo(_) => todo(),
        NodeKind::Ident(x) if site.is_bare_todo(&x.name, right.head.pos) => todo(),
        NodeKind::Unreachable(_) => Stage {
            detail: vec![
                "Claims the program never gets here, and traps if it does; the pipeline has the \
                 type its position expects."
                    .to_string(),
            ],
            ..alone("unreachable".to_string())
        },
        NodeKind::Assertion(x) if x.refute => alone("refute".to_string()),
        NodeKind::Assertion(_) => alone("assert".to_string()),
        NodeKind::Lambda(x) => {
            let names = x.params.iter().map(|x| signature::parameter(x, None));
            alone(format!("fn {} -> …", names.collect::<Vec<_>>().join(", ")))
        }
        _ => alone(callee_text(right).unwrap_or("…".to_string())),
    }
}

/// What the lambda of a stage calls the piped value.
fn takes(of: &Syntax<Lambda>, value: &str) -> String {
    match &of.kind.params[..] {
        [one] if one.destructure.is_some() => {
            format!(
                "`{}` matches the `{value}`",
                signature::parameter(one, None)
            )
        }
        [one] => format!("`{}` is the `{value}`", one.name),
        _ => format!("The lambda takes the `{value}`"),
    }
}

fn tried(site: &Site, id: NodeId, of: &TryOp, value: &str, out: Option<String>) -> Stage {
    if of.expr.is_some() {
        return Stage {
            text: "try …".to_string(),
            ..Stage::default()
        };
    }
    let failure = match value {
        x if x.starts_with("Result<") => "the `Err`",
        x if x.starts_with("Option<") => "`None`",
        _ => "the failure",
    };
    let step = site.at.program.elaboration.tries.get(&(site.at.file, id));
    let from = match step.and_then(|x| site.within(x.within)) {
        Some(x) if x == "lambda" => " from the enclosing lambda".to_string(),
        Some(x) => format!(" from `{x}`"),
        None => String::new(),
    };
    let detail = format!("Answers the success value, or returns {failure}{from}.");
    Stage {
        text: "try".to_string(),
        detail: out.iter().map(|_| detail.clone()).collect(),
        out,
    }
}

/// The first code of a hover.
fn first_fence(of: &str) -> Option<String> {
    let start = of.find("```nomi\n")?;
    let end = of[start..].find("\n```")?;
    Some(of[start..start + end + 4].to_string())
}

fn call(site: &Site, id: NodeId, of: &Call, out: Option<String>) -> Stage {
    let name = callee_text(&of.func).unwrap_or("…".to_string());
    let program = site.at.program;
    let named = site.callee(&of.func);
    let card = named.and_then(|x| names::hover(site.moved(x.pos)));
    let card = card.and_then(|x| first_fence(&x.markdown));
    let decl = named.and_then(|x| match x.means {
        Means::Decl(decl) => Some(decl),
        _ => None,
    });
    let kind = decl.map(|x| program.decls[x].kind);
    let mut detail: Vec<String> = card.into_iter().collect();
    let made = match kind {
        Some(DeclKind::Variant) => Some("The piped value is the payload."),
        Some(x) if x.is_type() => Some("Builds the type from the piped value."),
        _ => None,
    };
    if let Some(made) = made {
        detail.push(made.to_string());
        let text = format!("{name}(…)");
        return Stage { text, out, detail };
    }
    // An impl's function names its parameters as it likes.
    let runs = site
        .call(id)
        .and_then(|x| query::runs_for(program, x))
        .or(decl);
    let function = runs.and_then(|x| site.declared(x));
    let is_made = runs.is_some_and(|x| names::is_option_from(program, x));
    let params: Option<Vec<String>> = match function {
        _ if is_made => Some(vec!["value".to_string()]),
        Some(x) => Some(
            x.params
                .iter()
                .map(|x| signature::parameter(x, None))
                .collect(),
        ),
        None => {
            let ty = named.and_then(|x| match x.means {
                Means::Local(id) => x.ty.or(program.locals[id].ty),
                _ => x.ty,
            });
            let ty = ty.or(site.value(of.func.head.id));
            let ty = ty.and_then(|x| program.types.as_func(x));
            ty.map(|x| {
                let each = x.params.iter();
                each.map(|x| site.known(Some(*x)).unwrap_or("_".to_string()))
                    .collect()
            })
        }
    };
    if params.is_some() {
        detail.push(match function.and_then(|x| x.params.first()) {
            Some(x) => format!("The piped value fills `{}`.", signature::parameter(x, None)),
            None if is_made => "The piped value fills `value`.".to_string(),
            None => "The piped value fills argument 1.".to_string(),
        });
    }
    let text = format!("{name}({})", params.unwrap_or_default().join(", "));
    Stage { text, out, detail }
}

/// Whether a value of the type is a `Result` or an `Option`, with what a
/// success of it holds and what its failure is called.
pub(crate) fn outcome(site: &Site, ty: nomi_check::arena::TypeId) -> Option<(String, String)> {
    if let Some([ok, err]) = site.args(ty, Item::Result) {
        return Some((site.text(*ok), format!("Err: {}", site.text(*err))));
    }
    let [some] = site.args(ty, Item::Option)? else {
        return None;
    };
    Some((site.text(*some), "None".to_string()))
}
