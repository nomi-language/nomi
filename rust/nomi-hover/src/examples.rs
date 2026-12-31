//! The tests in a declaration's doc comment, as its examples.

use nomi_format::render_attached;
use nomi_syntax::ast::{
    AttachedTest, EnumDef, ExternFunc, ExternType, FuncDef, InterfaceDef, OnceBinding, StructDef,
    Syntax, TypeAlias, TypeDef,
};
use nomi_syntax::shape::{cast, Shape};

/// How many a hover shows.
const MOST: usize = 5;

/// The examples of the declaration `shape`, under their heading. Nothing for
/// one without any.
pub fn examples(shape: &dyn Shape) -> Option<String> {
    let codes: Vec<String> = attached(shape)
        .iter()
        .map(|x| render_attached(&x.kind))
        .filter(|x| !x.is_empty())
        .collect();
    if codes.is_empty() {
        return None;
    }
    let mut out = "**Examples**".to_string();
    for code in codes.iter().take(MOST) {
        out.push_str(&format!("\n\n```nomi\n{code}\n```"));
    }
    match codes.len().saturating_sub(MOST) {
        0 => {}
        1 => out.push_str("\n\n*1 more example at the declaration*"),
        n => out.push_str(&format!("\n\n*{n} more examples at the declaration*")),
    }
    Some(out)
}

/// The tests in the doc comment of the declaration `shape`.
pub fn attached(shape: &dyn Shape) -> &[Syntax<AttachedTest>] {
    macro_rules! of {
        ($($kind:ty),*) => {
            $(if let Some(x) = cast::<$kind>(shape) {
                return &x.attached_tests;
            })*
        };
    }
    of!(
        FuncDef,
        ExternFunc,
        StructDef,
        EnumDef,
        TypeDef,
        TypeAlias,
        InterfaceDef,
        ExternType,
        OnceBinding
    );
    &[]
}
