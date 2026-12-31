//! Nomi's numbers: Int at any size, Decimal and Float, with their arithmetic
//! and their text.
//!
//! Every rule about a number has its one place here, and the engine, the host's
//! functions and what reads a literal all call it. An operation that a program
//! can make fail returns `Err` with a [`Fault`], which has the text of the
//! trap.
//!
//! An [`Int`] is exact. One that fits an `i64` is held as one and any other as
//! a big integer, never the other way around. So two equal Ints are held alike,
//! and neither equality nor a hash has to look at both forms. A sum, a
//! difference and a product never fail. A division fails for a zero divisor,
//! and a shift or a power for an answer of more than [`MAX_SHIFT`] bits.
//!
//! A [`Decimal`] keeps the digits after its point, so `1.50` prints as it was
//! written and equals `1.5`. Only `/` and what takes a [`RoundingMode`] round.
//!
//! [`float`] has the rules of Float that are not `f64`'s own: its text, reading
//! one, and an equality that holds for two NaNs. [`math`] and [`trig`] compute
//! what `f64` leaves to the platform's C library, so a program prints the same
//! digits on every machine.
//!
//! `tests/cases.rs` holds all of it to results that the Go runtime wrote, but
//! for [`math`] and [`trig`], which `nomi-host`'s tests check.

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
