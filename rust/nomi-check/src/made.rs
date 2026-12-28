//! What the functions that no text writes do.
//!
//! The checker gives a type functions that nobody wrote: those of a `derive`,
//! the `Debug` of an opaque type, and the `option_from` of a type with a
//! rule. No syntax is made for them. Each stands in an impl like any other,
//! and these are what lowers one:
//!
//! - [`Impl`](crate::program::Impl): the interface, the type and the
//!   functions, and where the impl came from
//!   ([`ImplOrigin`](crate::program::ImplOrigin)). The interface decides
//!   which question the function answers.
//! - [`ImplHead`](crate::program::ImplHead): the type parameters, the type
//!   with them, and the interface's arguments.
//! - [`Shape`](crate::program::Shape): what the type is made of. Its fields
//!   and its variants are in the order of the text, which is the order they
//!   are compared, hashed, shown and written in.
//! - [`Made`]: what the shape does not say, by the impl.
//!
//! An impl whose functions the runtime works out from the shape alone, a
//! derived `Equatable`, `Hashable`, `Display` or `Debug`, has no function
//! declared. A use of one is [`Reach::Structure`](crate::elaborate::Reach).
//!
//! A `phrase`, a `noun` and an `embed` are declarations with a node. The node
//! holds the text or the patterns, the declaration's type says the rest, and
//! nothing is recorded beside them.

use nomi_syntax::ast::NodeKind;

use crate::arena::{DeclId, TypeId};
use crate::declare::Declaring;
use crate::known::Item;
use crate::program::ImplOrigin;
use crate::rules::derives::case;

/// What a function that no text writes does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Made {
    /// It goes over the parts of the type's shape in order, and asks the
    /// same interface of each part's type.
    Parts {
        /// The variant of `Json.Case` that a field is named by in JSON. None
        /// for a derive that writes none, whose fields keep their names.
        case: Option<DeclId>,
    },
    /// It gives the type's name.
    Name,
    /// It takes a value of `base` and gives it as one of the type when every
    /// rule holds, in order, and `None` when one does not.
    Checked {
        base: TypeId,
        /// The types whose rules hold of the value: the ones the type is
        /// over, and then its own. [`Shape::rule`](crate::program::Shape)
        /// is the lambda of each.
        rules: Vec<TypeId>,
    },
}

/// What the rule of a generic type is tried at where it is declared.
#[derive(Clone, Debug)]
pub struct Tried {
    pub args: Vec<TypeId>,
    /// What the rule takes with these arguments.
    pub base: TypeId,
}

/// Records what each impl that no text writes does.
pub(crate) fn run(declared: &mut Declaring<'_>) {
    for id in declared.program.impls.ids().collect::<Vec<_>>() {
        let of = declared.program.impls[id].clone();
        let made = match of.origin {
            ImplOrigin::Block | ImplOrigin::TypeBody => continue,
            ImplOrigin::NameOnlyDebug => Made::Name,
            ImplOrigin::Derive => {
                let options = declared.derive_of(&of).and_then(|x| x.options.as_deref());
                let json = of.interface.and_then(|x| declared.program.known.item(x));
                let json = matches!(json, Some(Item::ToJson | Item::FromJson));
                let case = match options.map(|x| &x.kind) {
                    Some(NodeKind::StructLit(x)) if json => case(declared.program, x),
                    _ => None,
                };
                Made::Parts { case }
            }
            ImplOrigin::OwnOptionFrom | ImplOrigin::OptionFrom => {
                let receiver = declared.program.head(id).map(|x| x.receiver);
                let base = receiver
                    .zip(of.receiver)
                    .and_then(|(receiver, decl)| declared.made_of(decl, receiver));
                let (Some(receiver), Some(base)) = (receiver, base) else {
                    continue;
                };
                let rules = declared.program.rules_of(receiver);
                Made::Checked { base, rules }
            }
        };
        declared.program.made.insert(id, made);
    }
}
