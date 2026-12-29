//! The hover of a literal that is one token: the type that its place gives it,
//! or the parameter it is for.

use nomi_syntax::ast::{
    Binary, CodepointLit, DecimalLit, FloatLit, IntLit, NamedArg, NodeId, PercentLit, StringLit,
};
use nomi_syntax::shape::{cast, Shape};

use crate::site::Site;
use crate::{add, fence, At, Hover};

/// The text of a literal as the file writes it, and whether it is a string.
fn written(of: &dyn Shape) -> Option<(String, bool)> {
    let number = |lexeme: &str| Some((lexeme.to_string(), false));
    if let Some(x) = cast::<IntLit>(of) {
        return match x.lexeme.is_empty() {
            true => number(&x.value.to_string()),
            false => number(&x.lexeme),
        };
    }
    if let Some(x) = cast::<FloatLit>(of) {
        return number(&x.lexeme);
    }
    if let Some(x) = cast::<DecimalLit>(of) {
        return number(&x.lexeme);
    }
    if let Some(x) = cast::<PercentLit>(of) {
        return number(&x.lexeme);
    }
    if let Some(x) = cast::<CodepointLit>(of) {
        return Some((format!("'{}'", x.lexeme), false));
    }
    let x = cast::<StringLit>(of)?;
    Some((format!("\"{}\"", x.value), true))
}

/// The literal `text`, whose type has a rule that the compiler checks it with.
pub(crate) fn ruled_text(site: &Site, id: NodeId, text: &str) -> Option<String> {
    let program = site.at.program;
    let ruled = program.elaboration.ruled.get(&(site.at.file, id))?;
    let mut out = fence(&format!("{text}: {}", site.text(ruled.ty)));
    let (decl, _) = program.types.as_named(ruled.ty)?;
    let name = program.text(program.decls[decl].name);
    let article = match name.starts_with(['A', 'E', 'I', 'O', 'U']) {
        true => "an",
        false => "a",
    };
    let rule = program.rules.get(&decl).map_or("", |x| x);
    add(
        &mut out,
        &format!("checked as {article} {name} when the program is compiled: `{rule}`"),
    );
    Some(out)
}

/// The hover of the literal at a place.
pub fn hover(at: At) -> Option<Hover> {
    let site = Site::new(at);
    let i = site.path.len().checked_sub(1)?;
    let head = site.path[i].head;
    let (text, is_string) = written(site.path[i].shape)?;
    let is_in = head.pos.line == at.pos.line && at.pos < head.pos.right(text.len());
    if !is_in || at.pos < head.pos {
        return None;
    }
    let ruled = at.program.elaboration.ruled.get(&(at.file, head.id));
    let hover = |markdown: String| {
        Some(Hover {
            markdown,
            start: head.pos,
            end: head.pos.right(text.len()),
        })
    };
    if ruled.is_some() {
        return hover(ruled_text(&site, head.id, &text)?);
    }
    let filled = site.filled(i);
    if let Some((call, decl)) = filled.as_ref().and_then(|x| x.makes) {
        // `Port(80)` is a literal that the rule of `Port` checks. The rule of
        // a subtype of `Id` checks `Id(4)`, and not the `4`.
        let program = at.program;
        let ruled = program.elaboration.ruled.get(&(at.file, call));
        let is_own = ruled
            .and_then(|x| program.types.as_named(x.ty))
            .map(|x| x.0)
            == Some(decl);
        if let Some(ruled) = ruled_text(&site, call, &text).filter(|_| is_own) {
            return hover(ruled);
        }
    } else if let Some(filled) = filled {
        let own = || site.asked(head.id).map(|x| x.ty).or(site.value(head.id));
        let asked = filled.ty.or_else(|| Some(site.text(own()?)))?;
        let above = site.path[i.checked_sub(1)?].shape;
        let name = match (cast::<NamedArg>(above), filled.param) {
            (Some(x), _) => x.name.to_string(),
            (None, Some(x)) => crate::signature::parameter(x, None),
            (None, None) if filled.is_made => "value".to_string(),
            // The payload of a variant has no name.
            (None, None) => "_".to_string(),
        };
        return hover(fence(&format!("{name}: {asked}")));
    }
    // Both sides of `in` are arguments of the collection's function.
    let passes = || {
        let of = cast::<Binary>(site.path[i.checked_sub(1)?].shape)?;
        let is_left = of.left.head.id == head.id;
        (of.op.0 == "in").then_some(if is_left { "x" } else { "c" })
    };
    if let Some(name) = passes() {
        return hover(fence(&format!(
            "{name}: {}",
            site.text(site.value(head.id)?)
        )));
    }
    if is_string {
        return None;
    }
    // A character in a pattern is of the type it is matched with.
    let ty = site.value(head.id).or_else(|| {
        let is_character = cast::<CodepointLit>(site.path[i].shape).is_some();
        site.matched(head.id).filter(|_| is_character)
    });
    let mut out = fence(&format!("{text}: {}", site.text(ty?)));
    add(&mut out, &percent(&site, i).unwrap_or_default());
    hover(out)
}

/// The value of a percent literal: "`10%` is `0.1`."
fn percent(site: &Site, i: usize) -> Option<String> {
    let of = cast::<PercentLit>(site.path[i].shape)?;
    let ty = site.value(site.path[i].head.id)?;
    let digits = of.lexeme.trim_end_matches('%').replace('_', "");
    let value = match site.args(ty, nomi_check::known::Item::Decimal) {
        Some(_) => format!("{}d", hundredth(&digits)),
        None => (digits.parse::<f64>().ok()? / 100.0).to_string(),
    };
    Some(format!("`{}` is `{value}`.", of.lexeme))
}

/// A decimal number with its point two places to the left.
fn hundredth(digits: &str) -> String {
    let (whole, part) = digits.split_once('.').unwrap_or((digits, ""));
    let whole = format!("{whole:0>3}");
    let (whole, moved) = whole.split_at(whole.len() - 2);
    format!("{whole}.{moved}{part}")
}
