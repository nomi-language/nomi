//! What a test proves of a local's type.

use nomi_syntax::ast::Node;

use crate::arena::{LocalId, TypeId};

use super::Checker;

impl<'a> Checker<'_, 'a> {
    pub(super) fn narrow_after(&mut self, _stmt: &'a Node) {}

    pub(super) fn narrow_by(&mut self, _cond: &'a Node, _holds: bool) {}

    pub(super) fn narrow_subtype(
        &mut self,
        _local: LocalId,
        _subject: TypeId,
        _pattern: &'a Node,
        _holds: bool,
    ) {
    }

    pub(super) fn narrow_literals(
        &mut self,
        joined: TypeId,
        _arms: &[(&'a Node, TypeId)],
    ) -> TypeId {
        joined
    }
}
