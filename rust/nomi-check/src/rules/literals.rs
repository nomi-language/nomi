//! Literals of a type with a rule that says a type parameter. The rule is
//! checked at the type's arguments, and a literal has one check, made where
//! it is written.

use nomi_syntax::ast::Call;
use nomi_syntax::shape::cast;

use crate::diagnostic::Problem;
use crate::source::starts_at;
use crate::types::TypeKind;
use crate::unproven::Unproven;

use super::{every, Rules};

impl Rules<'_, '_> {
    pub(super) fn open_literals(&mut self) {
        let mut open = Vec::new();
        every(self.tree(), &mut |at| {
            let Some(head) = at.head() else {
                return;
            };
            let ruled = &self.program().elaboration.ruled;
            let whole = ruled.get(&(self.file, head.id)).map(|x| x.ty);
            if let Some(whole) = whole.filter(|&x| self.program().types.has_params(x)) {
                let call = cast::<Call>(at.shape);
                let start = call.map_or(head.pos, |x| starts_at(&x.func));
                open.push((start, head, whole));
            }
        });
        open.sort_by_key(|x| x.0);
        for (start, head, whole) in open {
            let mut param = None;
            let types = &self.program().types;
            types.walk(whole, &mut |x| {
                if let (TypeKind::Param(x), None) = (x, param) {
                    param = Some(*x);
                }
            });
            let program = &mut *self.declared.program;
            program.elaboration.ruled.remove(&(self.file, head.id));
            if let Some(param) = param {
                let param = program.types.param(param);
                let what = Problem::Unproven(Unproven::Open { whole, param });
                self.declared
                    .report_to(self.file, start, head.span.end, what);
            }
        }
    }
}
