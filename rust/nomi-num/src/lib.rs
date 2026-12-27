//! Nomi's numbers: Int at any size, Decimal and Float, with the arithmetic
//! and text forms the Go runtime (`rt`) gives them.
//!
//! The Go code is the specification, and the program output both engines
//! print must agree byte for byte. [`Int`] is `rt/bigint.go` and the Int
//! functions of `rt/stdlib.go` and `rt/fixedwidth.go`; [`Decimal`] is
//! `rt/decimal.go` and `rt/decimalstd.go`; [`float`] is `rt/text.go`'s
//! `FormatFloat` and the Float rules of `rt/arith.go`, `rt/convert.go` and
//! `rt/stdlib.go`. `tests/cases.rs` checks them against results the Go
//! functions wrote.
//!
//! An operation that Go ends with a trap returns `Err` with a [`Fault`]
//! holding the trap's text.
//!
//! Float's transcendental functions (`Float.pow`, `Float.exp`, the
//! logarithms, `Float.hypot`, the angles) are not here.

mod decimal;
mod decimalstd;
mod fault;
mod fixedwidth;
pub mod float;
mod int;
mod rounding;

pub use decimal::{Decimal, QUO_DIGITS};
pub use fault::Fault;
pub use int::{Int, MAX_SHIFT};
pub use num_bigint::BigInt;
pub use rounding::RoundingMode;
