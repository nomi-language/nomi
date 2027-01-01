use std::cmp::Ordering;
use std::fmt;

/// Nomi's `std/decimal.RoundingMode`: which way an operation resolves a
/// value it cannot represent exactly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoundingMode {
    /// Away from zero.
    Up,
    /// Toward zero.
    Down,
    /// Toward positive infinity.
    Ceiling,
    /// Toward negative infinity.
    Floor,
    /// To the nearest, a tie away from zero.
    HalfUp,
    /// To the nearest, a tie toward zero.
    HalfDown,
    /// To the nearest, a tie to the even digit.
    HalfEven,
}

impl RoundingMode {
    /// The seven modes, in std/decimal.nomi's declaration order.
    pub const ALL: [RoundingMode; 7] = [
        RoundingMode::Up,
        RoundingMode::Down,
        RoundingMode::Ceiling,
        RoundingMode::Floor,
        RoundingMode::HalfUp,
        RoundingMode::HalfDown,
        RoundingMode::HalfEven,
    ];

    /// Whether an inexact quotient, truncated toward zero, moves one unit
    /// away from zero. `half` compares the discarded part with one half,
    /// `negative` is the exact value's sign and `odd` says the truncated
    /// quotient is odd.
    pub(crate) fn rounds_away(self, half: Ordering, negative: bool, odd: bool) -> bool {
        match self {
            RoundingMode::Up => true,
            RoundingMode::Down => false,
            RoundingMode::Ceiling => !negative,
            RoundingMode::Floor => negative,
            RoundingMode::HalfUp => half.is_ge(),
            RoundingMode::HalfDown => half.is_gt(),
            RoundingMode::HalfEven => half.is_gt() || (half.is_eq() && odd),
        }
    }
}

/// The variant's name, as std/decimal.nomi spells it.
impl fmt::Display for RoundingMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, f)
    }
}
