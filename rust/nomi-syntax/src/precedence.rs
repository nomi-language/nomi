//! The binding levels of the operators, loosest first. A higher level binds
//! tighter; level 1 is any expression.

use crate::token::TokenKind;

pub const OR: u8 = 2;
pub const AND: u8 = 3;
pub const EQUALITY: u8 = 4;
pub const ORDERING: u8 = 5;
pub const PIPE: u8 = 6;
pub const RANGE: u8 = 7;
pub const ADDITIVE: u8 = 8;
pub const MULTIPLICATIVE: u8 = 9;
pub const PREFIX: u8 = 10;
pub const CALL: u8 = 11;
pub const FIELD: u8 = 12;

/// The loosest level the operand of `not` holds: `not a == b` is
/// `not (a == b)`.
pub const NOT_OPERAND: u8 = EQUALITY;

/// The loosest level the operand of a `then` or `tap` stage holds.
pub const STAGE_OPERAND: u8 = PREFIX;

/// How an operator reads beside another of its level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Assoc {
    /// `a - b - c` is `(a - b) - c`.
    Left,
    /// The operator does not chain. `is` and `in` chain with no comparison,
    /// and `as` with no `as`.
    None,
}

/// One infix operator.
#[derive(Clone, Copy, Debug)]
pub struct Operator {
    /// The operator's token, or `None` for `>>>`, which the lexer leaves as
    /// three `>`s.
    pub kind: Option<TokenKind>,
    pub text: &'static str,
    pub prec: u8,
    pub assoc: Assoc,
}

const fn left(kind: TokenKind, text: &'static str, prec: u8) -> Operator {
    Operator {
        kind: Some(kind),
        text,
        prec,
        assoc: Assoc::Left,
    }
}

const fn alone(kind: TokenKind, text: &'static str, prec: u8) -> Operator {
    Operator {
        kind: Some(kind),
        text,
        prec,
        assoc: Assoc::None,
    }
}

/// The infix operators, loosest first.
pub const INFIX_OPERATORS: &[Operator] = &[
    left(TokenKind::Or, "or", OR),
    left(TokenKind::And, "and", AND),
    left(TokenKind::EqEq, "==", EQUALITY),
    left(TokenKind::BangEq, "!=", EQUALITY),
    alone(TokenKind::Is, "is", EQUALITY),
    alone(TokenKind::In, "in", EQUALITY),
    left(TokenKind::Lt, "<", ORDERING),
    left(TokenKind::Gt, ">", ORDERING),
    left(TokenKind::LtEq, "<=", ORDERING),
    left(TokenKind::GtEq, ">=", ORDERING),
    // `as` shares the pipe's level, so `xs |> f() as T` ascribes the whole
    // pipeline and `a == b as T` is `a == (b as T)`.
    left(TokenKind::Pipe, "|>", PIPE),
    alone(TokenKind::As, "as", PIPE),
    left(TokenKind::DotDot, "..", RANGE),
    left(TokenKind::DotDotEq, "..=", RANGE),
    left(TokenKind::Plus, "+", ADDITIVE),
    left(TokenKind::Minus, "-", ADDITIVE),
    left(TokenKind::BitOr, "|||", ADDITIVE),
    left(TokenKind::BitXor, "^^^", ADDITIVE),
    left(TokenKind::Star, "*", MULTIPLICATIVE),
    left(TokenKind::Slash, "/", MULTIPLICATIVE),
    left(TokenKind::BitAnd, "&&&", MULTIPLICATIVE),
    left(TokenKind::Shl, "<<<", MULTIPLICATIVE),
    Operator {
        kind: None,
        text: ">>>",
        prec: MULTIPLICATIVE,
        assoc: Assoc::Left,
    },
];

fn by_text(text: &str) -> Option<&'static Operator> {
    INFIX_OPERATORS.iter().find(|op| op.text == text)
}

/// The level of the infix operator `kind` starts, a call's `(` and a field
/// access's `.` included, or 0 when it starts none.
pub fn infix(kind: TokenKind) -> u8 {
    match kind {
        TokenKind::LParen => CALL,
        TokenKind::Dot => FIELD,
        _ => INFIX_OPERATORS
            .iter()
            .find(|op| op.kind == Some(kind))
            .map_or(0, |op| op.prec),
    }
}

/// The level of the infix operator written `text`, or 0 when it is none.
pub fn of(text: &str) -> u8 {
    by_text(text).map_or(0, |op| op.prec)
}

/// Where an operand stands beside its operator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    /// The operand of prefix `-`, `~~~`, `try`, `must`, `not` or `dbg`.
    Prefix,
}

/// The loosest level the operand on `side` of the operator `op` holds without
/// parentheses, which is the level the parser parses it at.
pub fn operand(op: &str, side: Side) -> u8 {
    if side == Side::Prefix {
        return if op == "not" { NOT_OPERAND } else { PREFIX };
    }
    match by_text(op) {
        None => 0,
        Some(o) if o.assoc == Assoc::None && o.prec <= ORDERING => ORDERING + 1,
        Some(o) if side == Side::Right => o.prec + 1,
        Some(o) => o.prec,
    }
}

/// Whether an operand whose outermost operator is `child` (an infix operator,
/// `not` or `dbg`) needs parentheses on `side` of the operator `parent`: the
/// parser reads it differently, or refuses it, without them.
pub fn operand_needs_parens(parent: &str, side: Side, child: &str) -> bool {
    if parent == "dbg" && side == Side::Prefix {
        // `dbg` is a pipe stage of its own, so its operand holds no pipe.
        return child == "|>";
    }
    if child == "dbg" {
        // On the left, `dbg` would take in the operator and what follows it.
        return side == Side::Left;
    }
    let need = operand(parent, side);
    let p = if side == Side::Prefix {
        None
    } else {
        by_text(parent)
    };
    if child == "not" {
        // `not` takes everything to its right down to `==`.
        return match side {
            Side::Left => p.is_some_and(|p| p.prec >= NOT_OPERAND),
            _ => need > NOT_OPERAND,
        };
    }
    let Some(c) = by_text(child) else {
        return false;
    };
    if c.assoc == Assoc::None && c.prec <= ORDERING {
        return c.prec < need || p.is_some_and(|p| (EQUALITY..=ORDERING).contains(&p.prec));
    }
    if child == "as" && side == Side::Left {
        // `as` ends with its type, so what follows applies to the whole
        // ascription. Another `as` does not chain, and `<` would open the
        // type's arguments.
        return parent == "as" || parent == "<";
    }
    c.prec < need
}
