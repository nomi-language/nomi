//! What effects a program can have, and what reaches each.
//!
//! [`Walk`] follows an image from where the program starts to every function
//! it can run, and [`Calls`] names each call among them that has an effect.
//! [`Evaluation`] says what stops a function from being run where nothing may
//! happen.

mod calls;
mod crossings;
mod edge;
mod evaluate;
mod held;
mod linked;
mod walk;

pub use calls::{Calls, EffectCall, Lead, Place};
pub use crossings::{crossing, Cost, Crossing, Kind};
pub use edge::{reach_text, Edge, Step};
pub use evaluate::Evaluation;
pub use walk::{main_roots, test_roots, Roots, Walk};
