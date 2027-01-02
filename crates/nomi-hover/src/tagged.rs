//! What a literal with a tag is, as `Html"<p>${name}</p>"`: what builds it,
//! and what each of its slots takes. It reads like a string and is not one.

use nomi_check::arena::DeclId;
use nomi_check::elaborate::Tagged;
use nomi_check::known::Item;
use nomi_check::program::Meaning;
use nomi_check::types::TypeKind;
use nomi_query::{self as query, Around};
use nomi_syntax::ast::{Node, StringPart, TaggedString};
use nomi_syntax::shape::cast;
use nomi_syntax::token::Pos;

use crate::names;
use crate::signature::{self, For};
use crate::site::{a_type, Site};
use crate::{fence, At, Hover};

/// What a literal adds to the hover at a place in it.
pub(crate) enum Note {
    /// The place is in the text of the literal: this hover, alone or below
    /// the one of its tag.
    Whole(Hover),
    /// The place is in a slot, and the slot takes this.
    Slot(String),
}

/// The literal around a place, from its tag through its closing quote.
struct Literal<'a> {
    around: Around<'a>,
    of: &'a TaggedString,
    start: Pos,
    end: Pos,
}

impl Literal<'_> {
    /// The values of its slots.
    fn slots(&self) -> impl Iterator<Item = &Node> {
        self.of.parts.iter().filter_map(|x| match x {
            StringPart::Expr(x) => Some(&*x.expr),
            _ => None,
        })
    }
}

fn literal<'a>(site: &Site<'a>) -> Option<Literal<'a>> {
    let own = |around: &Around<'a>| {
        let of = cast::<TaggedString>(around.shape)?;
        let (start, end) = (around.head.pos, around.head.span.end);
        let start = Pos::new(start.line, start.col.checked_sub(of.tag.len() as u32)?);
        let is_in = around.head.span.is_known() && start <= site.at.pos && site.at.pos < end;
        is_in.then_some(Literal {
            around: *around,
            of,
            start,
            end,
        })
    };
    // The tag is before the place of its literal.
    let of_tag = || {
        let (start, tag) = query::name_at(&site.at.sources[site.at.file], site.at.pos)?;
        let text = Site::new(site.moved(start.right(tag.len())));
        text.path.iter().rev().find_map(own)
    };
    of_tag().or_else(|| site.path.iter().rev().find_map(own))
}

/// What the literal around a place says there.
pub(crate) fn note(at: At) -> Option<Note> {
    let site = Site::new(at);
    let literal = literal(&site)?;
    let id = literal.around.head.id;
    let tables = &at.program.elaboration;
    let read = tables.tagged.get(&(at.file, id));
    let in_slot = |x: &&Node| {
        let span = x.head.span;
        let start = if span.is_known() {
            span.start
        } else {
            x.head.pos
        };
        let end = if span.is_known() { span.end } else { start };
        start <= at.pos && at.pos < end || site.path.iter().any(|y| y.head.id == x.head.id)
    };
    let slot = literal.slots().find(in_slot);
    if let Some(slot) = slot {
        let takes = match read {
            Some(read) => read.slot.map(|x| site.text(x)),
            None => html_slot(&site, slot),
        };
        let of = &literal.of.tag;
        return takes.map(|x| {
            Note::Slot(format!(
                "a slot of the `{of}` literal: takes {}",
                a_type(&x)
            ))
        });
    }
    // The rule of the type that a place expects checks the value.
    let ruled = || {
        let (start, end) = (literal.start, literal.end);
        let line = at.sources[at.file].line(start.line)?;
        let text = line.get(start.col as usize - 1..end.col as usize - 1);
        let text = text.filter(|_| start.line == end.line && at.pos >= literal.around.head.pos);
        crate::literals::ruled_text(&site, id, text?)
    };
    Some(Note::Whole(Hover {
        markdown: ruled().or_else(|| whole(&site, &literal, read))?,
        start: literal.start,
        end: literal.end,
    }))
}

/// What the function that writes a slot of an `Html` literal takes for it.
fn html_slot(site: &Site, slot: &Node) -> Option<String> {
    let program = site.at.program;
    let of = program
        .elaboration
        .slots
        .get(&(site.at.file, slot.head.id))?;
    let Meaning::Function(by) = program.meaning(of.by.decl?) else {
        return None;
    };
    let by = program.types.as_func(by.ty)?;
    let takes = *by.params.last()?;
    // An attribute that an `Option` may leave out takes what the `Option` has.
    if let Some([held]) = site.args(takes, Item::Option) {
        if let TypeKind::Param(x) = program.types.kind(*held) {
            return Some(signature::bounds_of(program, *x, &by.wheres).join(" and "));
        }
    }
    Some(site.text(takes))
}

fn whole(site: &Site, literal: &Literal, read: Option<&Tagged>) -> Option<String> {
    let program = site.at.program;
    let slots = literal.slots().count();
    let mut out = "*typed literal*: ".to_string();
    if let Some(ty) = site.value(literal.around.head.id) {
        let shown = site.text(ty);
        out.push_str(&a_type(&shown));
        if shown != "String" {
            out.push_str(", not a `String`,");
        }
        out.push(' ');
    }
    let interface = |x: &Tagged| program.impls[x.by].interface;
    out.push_str(&match read {
        Some(read) => {
            let by = program.text(program.decls[interface(read)?].name);
            format!("built by `{}`'s `{by}` impl", literal.of.tag)
        }
        None => "read by the compiler as an HTML template".to_string(),
    });
    if slots == 0 {
        return Some(out + " from its text");
    }
    let plural = |n: usize| if n == 1 { "" } else { "s" };
    out.push_str(&format!(
        " from {} text parts and {slots} slot{}",
        slots + 1,
        plural(slots)
    ));
    let mut takes: Vec<String> = Vec::new();
    match read {
        Some(read) => takes.extend(read.slot.map(|x| a_type(&site.text(x)))),
        None => {
            for kind in literal.slots().filter_map(|x| html_slot(site, x)) {
                let kind = a_type(&kind);
                if !takes.contains(&kind) {
                    takes.push(kind);
                }
            }
        }
    }
    match &takes[..] {
        [] => {}
        [one] => out.push_str(&format!("; each `${{}}` takes {one}")),
        [first @ .., last] => out.push_str(&format!(
            "; each `${{}}` takes, by where it stands, {} or {last}",
            first.join(", ")
        )),
    }
    Some(out)
}

/// The hover of a literal's tag: the function that builds the literal, or for
/// an `Html` the type.
pub(crate) fn tag(at: At) -> Option<Hover> {
    let program = at.program;
    let (start, name) = query::name_at(&at.sources[at.file], at.pos)?;
    let end = start.right(name.len());
    if let Some(decl) = query::literal_at(program, at.sources, at.file, at.pos) {
        return Some(Hover {
            markdown: built(at, decl)?,
            start,
            end,
        });
    }
    let site = Site::new(At { pos: end, ..at });
    let is_it = |x: &Around| x.head.pos == end && cast::<TaggedString>(x.shape).is_some();
    let literal = site.path.iter().find(|x| is_it(x))?;
    let decl = query::declared(program, site.value(literal.head.id)?)?;
    let shape = crate::tree::declaration(program, at.sources, decl)?;
    let text = signature::type_of(shape.last()?.shape, None)?;
    Some(Hover {
        markdown: names::with_docs(at, decl, fence(&text)),
        start,
        end,
    })
}

fn built(at: At, decl: DeclId) -> Option<String> {
    let owner = signature::owner(at.program, decl);
    let of = signature::function(at.program, at.sources, decl, For::Declared(owner))?;
    Some(names::with_docs(at, decl, fence(&of.text())))
}
