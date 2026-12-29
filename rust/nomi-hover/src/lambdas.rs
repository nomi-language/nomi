//! The hovers of a lambda's `fn` and `->`: its type, and where the types of
//! its parameters come from.

use nomi_syntax::ast::Lambda;
use nomi_syntax::shape::cast;

use crate::fence;
use crate::signature;
use crate::site::Site;

/// The hover of the lambda that is the node `i` around a place.
pub(crate) fn hover(site: &Site, i: usize, of: &Lambda) -> Option<String> {
    let types = &site.at.program.types;
    let ty = types.as_func(site.value(site.path[i].head.id)?)?;
    let known = |ty| site.known(Some(ty)).unwrap_or("_".to_string());
    let params = of.params.iter().enumerate().map(|(i, param)| {
        let ty = ty.params.get(i).map(|x| known(*x)).unwrap_or_default();
        let default = signature::default(param.default.as_deref());
        signature::parameter(param, Some(&ty)) + &default
    });
    let mut params = params.collect::<Vec<_>>().join(", ");
    if !params.is_empty() {
        params.push(' ');
    }
    let mut out = fence(&format!("fn {params}-> {}", known(ty.ret)));
    crate::add(&mut out, &source(site, i, of).unwrap_or_default());
    Some(out)
}

/// Where a lambda's parameters have their types from, and which parameter the
/// lambda fills.
fn source(site: &Site, i: usize, of: &Lambda) -> Option<String> {
    let has_params = !of.params.is_empty();
    let is_annotated = has_params && of.params.iter().all(|x| x.type_annotation.is_some());
    if let Some(filled) = site.filled(i) {
        let fills = match filled.text() {
            Some(text) => format!("`{}`'s `{text}`", filled.callee),
            None => format!("argument {} of `{}`", filled.slot + 1, filled.callee),
        };
        return Some(match (has_params, is_annotated) {
            (false, _) => format!("Fills {fills}."),
            (_, true) => format!("Fills {fills}; parameter types from the annotation."),
            _ => format!("Fills {fills}, which gives its parameter types."),
        });
    }
    let above = i.checked_sub(1).map(|x| site.path[x].shape);
    let stage = above.and_then(|x| match x.name() {
        "Then" => Some("then"),
        "Tap" => cast::<nomi_syntax::ast::Tap>(x).map(|_| "tap"),
        _ => None,
    });
    match stage {
        Some(stage) if has_params && !is_annotated => {
            return Some(format!(
                "The `{stage}` stage's lambda; its parameter is the piped value."
            ));
        }
        Some(stage) => return Some(format!("The `{stage}` stage's lambda.")),
        None if is_annotated => return Some("Parameter types from the annotation.".to_string()),
        None => {}
    }
    let asked = site.asked(site.path[i].head.id).filter(|_| has_params)?;
    let asked = site.known(Some(asked.ty))?;
    Some(format!("Parameter types from the expected type `{asked}`."))
}
