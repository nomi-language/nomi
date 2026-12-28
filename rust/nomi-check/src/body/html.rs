//! An `Html` literal: each slot is passed to the function of std that writes
//! a value where the slot is in the page.

use nomi_syntax::ast::{Node, StringPart, TaggedString};
use nomi_syntax::token::Pos;

use crate::arena::{DeclId, TypeId};
use crate::diagnostic::Problem;
use crate::elaborate::{Attribute, HtmlSlot, Step};
use crate::known::Item;
use crate::program::{Means, Target};
use crate::template::{self, At, Context};
use crate::types::TypeKind;

use super::call::Arg;
use super::syntax::starts_at;
use super::{Checker, Ty};

/// Where a template's text is in its file.
struct Places<'a> {
    node: &'a Node,
    literal: &'a TaggedString,
    texts: Vec<String>,
    slots: Vec<&'a Node>,
}

impl<'a> Places<'a> {
    fn new(node: &'a Node, literal: &'a TaggedString) -> Self {
        let mut texts = vec![String::new()];
        let mut slots = Vec::new();
        for part in &literal.parts {
            match part {
                StringPart::Text(text) => {
                    if let Some(last) = texts.last_mut() {
                        last.push_str(&text.value);
                    }
                }
                StringPart::Expr(x) => {
                    slots.push(&*x.expr);
                    texts.push(String::new());
                }
            }
        }
        Places {
            node,
            literal,
            texts,
            slots,
        }
    }

    fn start(&self, part: usize) -> Pos {
        let Some(slot) = part.checked_sub(1).and_then(|x| self.slots.get(x)) else {
            let (pos, x) = (self.node.head.pos, self.literal);
            let lines = self.node.head.span.end.line > pos.line;
            return match x.triple {
                true if x.body_col > 0 && lines => Pos::new(pos.line + 1, x.body_col),
                true if !x.raw => pos.right(3),
                _ => pos.right(1),
            };
        };
        let end = slot.head.span.end;
        if end.is_known() {
            end.right(1)
        } else {
            starts_at(slot)
        }
    }

    /// The place `at` is, which is the slot's own past the end of a part.
    fn pos(&self, at: At) -> Pos {
        let text = &self.texts[at.part];
        if let Some(slot) = self.slots.get(at.part).filter(|_| at.offset >= text.len()) {
            return starts_at(slot);
        }
        let start = self.start(at.part);
        let before = &text.as_bytes()[..at.offset.min(text.len())];
        let lines = before.iter().filter(|&&x| x == b'\n').count();
        let Some(last) = before.iter().rposition(|&x| x == b'\n') else {
            return start.right(at.offset);
        };
        let first = self.literal.body_col.max(1);
        Pos::new(start.line + lines as u32, first).right(before.len() - last - 1)
    }
}

impl<'a> Checker<'_, 'a> {
    /// `Html"<p>${text}</p>"`. The functions it is built with are noted at
    /// its delimiters, since nothing else of it names them.
    pub(super) fn html(&mut self, node: &'a Node, x: &'a TaggedString, whole: TypeId) -> Ty {
        let places = Places::new(node, x);
        let read = template::read(&places.texts, &|at| places.pos(at).line);
        let contexts = match read {
            Ok(contexts) => contexts,
            Err(faults) => {
                for fault in faults {
                    let message = fault.message.into();
                    self.problem(places.pos(fault.at), Problem::BadTemplate { message });
                }
                for slot in &places.slots {
                    self.expr(slot);
                }
                return Some(whole);
            }
        };
        let slots: Vec<_> = places.slots.iter().copied().zip(contexts).collect();
        let mut found = Vec::new();
        for (slot, context) in &slots {
            found.push(self.slot_function(slot, context));
        }
        let end = node.head.span.end;
        let at = if self.beside_html() || end.col < 2 {
            node.head.pos
        } else {
            Pos::new(end.line, end.col - 1)
        };
        self.built_by_std(node.head.pos, at, "assemble");
        for ((slot, context), (name, checked)) in slots.into_iter().zip(found) {
            let attribute = match context {
                Context::OptionalAttribute(x) => Some(x),
                _ => None,
            };
            self.html_slot(slot, &name, checked, attribute);
        }
        Some(whole)
    }

    /// Whether this file is std's own `html`.
    fn beside_html(&self) -> bool {
        let html = self.known(Item::Html);
        html.is_some_and(|x| self.declared.program.decls[x].file == self.file())
    }

    /// Notes that std's `name` is called at `pos`, and that its module is
    /// named before it when this is another file.
    fn built_by_std(&mut self, module: Pos, pos: Pos, name: &str) -> Option<DeclId> {
        let html = self.known(Item::Html)?;
        let file = self.program().decls[html].file;
        let name = self.intern(name);
        let found = self.program().module_scope(file).names.get(&name)?.target;
        let Target::Decl(decl) = found else {
            return None;
        };
        if !self.beside_html() {
            self.used(module, Means::Module(file), None);
        }
        self.used(pos, Means::Decl(decl), None);
        Some(decl)
    }

    /// The function that writes the value of `slot`, and the slot's type
    /// when that is what decided. An `Option` has its value written or
    /// nothing, and other text any value that has a `Display`.
    fn slot_function(&mut self, slot: &'a Node, context: &Context) -> (String, Option<Ty>) {
        let name = match context {
            Context::Text => "slot_text",
            Context::PlainText => "slot_rcdata",
            Context::Attribute => "slot_attribute",
            Context::UrlStart => "slot_url_start",
            Context::UrlPath => "slot_url_path",
            Context::UrlQuery => "slot_url_query",
            Context::UrlFragment => "slot_url_fragment",
            Context::Css => "slot_css",
            Context::OptionalAttribute(_) => "slot_optional_attribute",
        };
        if matches!(
            context,
            Context::UrlStart | Context::Css | Context::OptionalAttribute(_)
        ) {
            return (name.to_string(), None);
        }
        let ty = self.expr(slot);
        let mut name = name.to_string();
        if let Some(found) = ty {
            let found = self.resolved(found);
            let inner = self.args_of(found, Item::Option).map(|x| x[0]);
            if *context == Context::Text {
                if self.is_shown(found) {
                    name.push_str("_display");
                }
            } else if let Some(inner) = inner {
                let open = matches!(self.kind(inner), TypeKind::Var(_));
                if open || self.has(inner, Item::Display) {
                    if self.is(Some(inner), Item::Option) {
                        let ty = found;
                        self.problem(slot, Problem::NestedOptionSlot { ty });
                    }
                    name.push_str("_option");
                }
            }
        }
        (name, Some(ty))
    }

    /// Whether `ty` has an impl of `interface`, solving nothing.
    pub(super) fn has(&mut self, ty: TypeId, interface: Item) -> bool {
        let Some(interface) = self.std(interface, &[]) else {
            return false;
        };
        self.would(crate::infer::Mode::Assign, interface, ty)
    }

    /// Whether an element's text shows a `ty` by its `Display`, as one that
    /// has no `ToHtml` and is no collection or wrapper of values.
    fn is_shown(&mut self, ty: TypeId) -> bool {
        let known = matches!(
            self.kind(ty),
            TypeKind::Named(..)
                | TypeKind::Intersection(_)
                | TypeKind::Func(_)
                | TypeKind::Record(_)
        );
        if !known || self.is_never(ty) || self.program().as_interface(ty).is_some() {
            return false;
        }
        let base = self.base(ty);
        let holds = [
            Item::List,
            Item::Map,
            Item::Set,
            Item::Vector,
            Item::Option,
            Item::Result,
        ];
        !holds.into_iter().any(|x| self.is(Some(base), x))
            && !self.has(ty, Item::ToHtml)
            && self.has(ty, Item::Display)
    }

    /// Notes the call of `name` that writes the value of `slot`, or the
    /// `attribute` that the value may leave out.
    fn html_slot(
        &mut self,
        slot: &'a Node,
        name: &str,
        checked: Option<Ty>,
        attribute: Option<Attribute>,
    ) {
        let start = starts_at(slot);
        let at = Pos::new(start.line, start.col.saturating_sub(2).max(1));
        let own = self.beside_html();
        let decl = self.built_by_std(at, if own { at } else { at.right(1) }, name);
        let Some(mut callee) = decl.and_then(|x| self.callee_of(x, None)) else {
            if checked.is_none() {
                self.expr(slot);
            }
            return;
        };
        // The attribute's name comes first, and is no value of the literal's.
        if let (Some(_), [_, value]) = (&attribute, &*callee.ty.params) {
            let value = *value;
            callee.ty.params = [value].into();
            callee.names.truncate(1);
        }
        let arg = Arg {
            node: slot,
            checked,
            piped: false,
        };
        let at = (slot.head.id, at);
        let found = self.apply(at, &[], Ok(callee), &[arg], None);
        if let Some(by) = found.call {
            self.note(slot.head.id, Step::Slot(HtmlSlot { by, attribute }));
        }
    }
}
