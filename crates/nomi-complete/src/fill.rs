//! What a fix writes where something is missing: the functions of an `impl`,
//! the fields of a literal and the arms of a `case`, as completion writes
//! them.

use nomi_check::arena::{DeclId, TypeId};
use nomi_check::program::{Meaning, Shape};
use nomi_syntax::ast::ImplBlock;

use crate::place::{Kind, Place, Word};
use crate::request::Request;
use crate::text::Offsets;
use crate::Asked;

/// Writes what is missing at a place.
pub struct Fill<'a> {
    request: Request<'a>,
}

impl<'a> Fill<'a> {
    pub fn new(asked: &Asked<'a>) -> Fill<'a> {
        let at = Offsets::new(asked.text).of(asked.pos).unwrap_or_default();
        let word = Word {
            start: at,
            at,
            end: at,
        };
        let place = Place {
            kind: Kind::Expr,
            hit: None,
            param: None,
        };
        Fill {
            request: Request::new(asked, word, place),
        }
    }

    /// The functions that `block` must have and does not, each by its name and
    /// as a whole declaration. `body` gives the body of one, by its signature.
    pub fn functions(
        &self,
        block: &ImplBlock,
        body: &dyn Fn(&str) -> String,
    ) -> Vec<(String, String)> {
        self.request.missing_functions(block, body)
    }

    /// The fields that a value of `ty` must be made with, or one of the
    /// variant of it called `variant`.
    pub fn fields(&self, ty: TypeId, variant: &str) -> Vec<String> {
        let own = match self.request.variants(ty).is_empty() {
            true => Some(self.request.braced(ty)),
            false => self.request.payload(ty, variant),
        };
        let fields = own.map_or(Vec::new(), |x| self.request.fields(x));
        let needed = fields.into_iter().filter(|x| !x.has_default);
        needed.map(|x| x.name).collect()
    }

    /// The patterns of the variants of the enum `ty`, each with its name.
    /// Nothing for another type, which a subtype of an enum is.
    pub fn patterns(&self, ty: TypeId) -> Vec<(String, String)> {
        let program = self.request.program;
        let of = program.types.as_named(ty);
        let of = of.and_then(|x| program.type_decl(x.0)).map(|x| &x.shape);
        let Some(Shape::Enum { variants }) = of else {
            return Vec::new();
        };
        let pattern = |x: &DeclId| {
            let name = program.text(program.decls[*x].name);
            let Meaning::Variant(of) = program.meaning(*x) else {
                return None;
            };
            Some((name.to_string(), self.request.pattern(name, of, None)))
        };
        variants.iter().filter_map(pattern).collect()
    }
}
