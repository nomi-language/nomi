//! Nomi's numbers: Int at any size, Decimal and Float, with the arithmetic
//! and text forms the Go runtime (`rt`) gives them.
//!
//! The Go code is the specification, and the program output both engines
//! print must agree byte for byte. [`Int`] is `rt/bigint.go` and the Int
//! functions of `rt/stdlib.go` and `rt/fixedwidth.go`; [`Decimal`] is
//! `rt/decimal.go` and `rt/decimalstd.go`; [`float`] is `rt/text.go`'s
//! `FormatFloat` and the Float rules of `rt/arith.go`, `rt/convert.go` and
//! `rt/stdlib.go`; [`math`] and [`trig`] are the parts of Go's `math` package
//! that Float's and Angle's functions call. `tests/cases.rs` checks them
//! against results the Go functions wrote, and [`math`] and [`trig`] are
//! checked by `nomi-host`'s.
//!
//! An operation that Go ends with a trap returns `Err` with a [`Fault`]
//! holding the trap's text.

mod decimal;
mod decimalstd;
mod fault;
mod fixedwidth;
pub mod float;
mod int;
pub mod math;
mod rounding;
pub mod trig;

pub use decimal::{Decimal, QUO_DIGITS};
pub use fault::Fault;
pub use int::{Int, MAX_SHIFT};
pub use num_bigint::BigInt;
pub use rounding::RoundingMode;
