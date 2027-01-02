//! The ways to make a value of the type that a place expects.

use nomi_check::arena::{DeclId, TypeId};
use nomi_check::known::Item;
use nomi_check::program::{DeclKind, Means};

use crate::literals;
use crate::request::{escaped, Candidate, Request};
use crate::{Import, ItemKind};

/// The types that a literal of the language makes, and a list.
const BASIC: &[Item] = &[
    Item::Int,
    Item::Float,
    Item::Decimal,
    Item::String,
    Item::Codepoint,
    Item::Byte,
    Item::Unit,
    Item::List,
];

impl Request<'_> {
    /// The functions of the expected type that answer one and take none, those
    /// of the type in an expected `Option` or `Result`, the empty literal of a
    /// collection, and a typed literal.
    pub fn constructors(&self) -> Vec<Candidate> {
        let Some(want) = self.expected else {
            return Vec::new();
        };
        let Some(of) = self.built(want) else {
            return Vec::new();
        };
        let mut out = self.made_by(of, want);
        let is = |x| self.program.known.is(of, x);
        if is(Item::Option) || is(Item::Result) {
            let inner = {
                let types = self.types.borrow();
                types.as_named(want).and_then(|x| x.1.first().copied())
            };
            if let Some(inner) = inner.and_then(|x| self.built(x)) {
                out.extend(self.made_by(inner, want));
            }
        }
        for (item, text, name) in [
            (Item::Map, "{}", "Map"),
            (Item::Set, "[]", "Set"),
            (Item::Vector, "[]", "Vector"),
        ] {
            if is(item) {
                out.push(Candidate {
                    detail: format!("the empty {name}"),
                    ty: Some(want),
                    filter: Some(text.to_string()),
                    ..Candidate::new(text, ItemKind::Value)
                });
            }
        }
        out.extend(self.literal_of(of, want));
        out
    }

    /// The declaration of a type that functions may make.
    fn built(&self, ty: TypeId) -> Option<DeclId> {
        let decl = self.types.borrow().as_named(ty)?.0;
        let is_basic = BASIC.iter().any(|x| self.program.known.is(decl, *x));
        let kind = self.program.decls[decl].kind;
        (!is_basic && kind != DeclKind::Interface).then_some(decl)
    }

    /// The functions of the type `of` that answer a `want` and take no `of`.
    fn made_by(&self, of: DeclId, want: TypeId) -> Vec<Candidate> {
        let Some(import) = self.reach(of) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (name, decl) in self.functions_of(of) {
            let block = self.program.decls[decl].holder;
            let is_own = block.is_some_and(|x| self.program.impls[x].interface.is_none());
            let Some(ty) = self.value_type(Means::Decl(decl)).filter(|_| is_own) else {
                continue;
            };
            let Some(function) = self.types.borrow().as_func(ty).cloned() else {
                continue;
            };
            let is_of = |x: &TypeId| self.types.borrow().as_named(*x).map(|x| x.0) == Some(of);
            if !self.fits(function.ret, want) || function.params.iter().any(is_of) {
                continue;
            }
            out.push(Candidate {
                means: Some(Means::Decl(decl)),
                filter: Some(name.to_string()),
                locality: if import.is_some() { 3 } else { 2 },
                import: import.clone(),
                ..Candidate::new(format!("{}.{name}", self.name_of(of)), ItemKind::Function)
            });
        }
        out
    }

    /// A literal of the type `of`, from the first example in its docs.
    fn literal_of(&self, of: DeclId, want: TypeId) -> Option<Candidate> {
        let import = self.reach(of)?;
        let name = self.name_of(of);
        let examples = self.examples(of);
        let body = examples.first()?;
        let quote = quote(body)?;
        let text = format!("{name}{quote}{body}{quote}");
        let start = escaped(&format!("{name}{quote}"));
        Some(Candidate {
            detail: format!("example from {name} docs"),
            ty: Some(want),
            filter: Some(name.to_string()),
            snippet: Some(format!("{start}{}{quote}", literals::snippet(body))),
            locality: if import.is_some() { 3 } else { 2 },
            import,
            ..Candidate::new(text, ItemKind::Value)
        })
    }

    /// How the file names the type `of`: with no import, with the one that
    /// this answers, or not at all, when the name means something else or two
    /// modules have it.
    pub fn reach(&self, of: DeclId) -> Option<Option<Import>> {
        let name = self.name_of(of);
        if let Some(means) = self.lookup(name) {
            return (means == Means::Decl(of)).then_some(None);
        }
        let mut homes = self.importable().into_iter().filter(|x| {
            let types = self.members(x.file, |x| self.program.decls[x].kind.is_type());
            types
                .iter()
                .any(|y| y.label == name && self.declares(x.file, y))
        });
        let home = homes.next()?;
        let import = Import {
            path: home.path,
            member: Some(name.to_string()),
        };
        homes.next().is_none().then_some(Some(import))
    }
}

/// The quote that a body needs nothing escaped in.
fn quote(body: &str) -> Option<char> {
    if body.contains(['\n', '\r']) {
        return None;
    }
    if !body.contains(['"', '\\']) && !body.contains("${") {
        return Some('"');
    }
    (!body.contains('`')).then_some('`')
}
