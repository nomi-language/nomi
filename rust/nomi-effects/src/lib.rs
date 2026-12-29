//! What effects a program can have, and what reaches each.
//!
//! [`Walk`] follows an image from where the program starts to every function
//! it can run, and [`Calls`] names each call among them that has an effect.
//! [`Evaluation`] says what stops a function from being run where nothing may
//! happen.

mod calls;
mod crossings;
mod diagnostic;
mod edge;
mod evaluate;
mod held;
mod linked;
pub mod lists;
mod names;
mod problems;
mod program;
mod refusal;
mod walk;

pub use calls::{Calls, EffectCall, Lead, Place};
pub use crossings::{crossing, Cost, Crossing, Kind};
pub use diagnostic::{printed, Diagnostic, Spot};
pub use edge::{reach_text, Edge, Step};
pub use evaluate::Evaluation;
pub use names::{allows, is_listed, std_names};
pub use program::{Charged, From, Home, Program, Syntax, Walked};
pub use refusal::{refused, Refused, Undetermined, ALL_CALLS};
pub use walk::{lacks, main_roots, test_roots, Roots, Walk};
