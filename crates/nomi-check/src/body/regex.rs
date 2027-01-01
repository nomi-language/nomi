//! The type of a `Regex` literal: what its capture groups give.

use nomi_syntax::ast::{StringPart, TaggedString};
use nomi_syntax::keyword::keyword;

use crate::arena::TypeId;
use crate::known::Item;
use crate::names::is_snake_case;
use crate::types::TypeKind;

use super::{Checker, Ty};

/// Whether each of `groups` has a name that a field can have, and no two the
/// same one.
fn is_record(groups: &[nomi_regex::Group]) -> bool {
    groups.iter().enumerate().all(|(i, x)| {
        let name = &*x.name;
        let is_field = name != "_"
            && !name.starts_with(|c: char| c.is_ascii_digit())
            && is_snake_case(name)
            && keyword(name).is_none();
        is_field && groups[..i].iter().all(|before| before.name != name)
    })
}

impl<'a> Checker<'_, 'a> {
    /// `ty`, what std's `Regex` handler returns, with the type of what the
    /// pattern's groups capture.
    pub(super) fn regex_literal(&mut self, x: &'a TaggedString, ty: TypeId) -> Ty {
        let &[regex, error] = self.args_of(ty, Item::Result)? else {
            return None;
        };
        let &[all] = self.args_of(regex, Item::Regex)? else {
            return None;
        };
        let &[optional] = self.args_of(all, Item::List)? else {
            return None;
        };
        let mut pattern = String::new();
        for part in &x.parts {
            match part {
                StringPart::Text(text) => pattern.push_str(&text.value),
                StringPart::Expr(_) => return None,
            }
        }
        let string = self.std(Item::String, &[])?;
        // A pattern that is none is refused when its handler runs.
        let groups = nomi_regex::groups(&pattern)?;
        let types: Vec<TypeId> = groups
            .iter()
            .map(|x| if x.optional { optional } else { string })
            .collect();
        let captured = match (&groups[..], &types[..]) {
            ([], _) => self.unit(),
            (groups, _) if is_record(groups) => {
                let names: Vec<_> = groups.iter().map(|x| self.intern(&x.name)).collect();
                let fields = names.into_iter().zip(types).collect();
                self.program().types.intern(TypeKind::Record(fields))
            }
            (_, &[only]) => only,
            (_, types) => self.program().types.tuple(types),
        };
        let regex = self.std(Item::Regex, &[captured])?;
        self.std(Item::Result, &[regex, error])
    }
}
