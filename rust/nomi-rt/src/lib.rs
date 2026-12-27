//! Run-time values: what a Nomi value is, with the one definition each of
//! equality, ordering and rendering (`rt` in the Go tree).
//!
//! A [`Value`] is immutable. What it shares sits behind [`Shared`], the one
//! place that says how. A struct, anonymous record, tuple, enum variant,
//! distinct and boxed existential are all a [`Record`]: its fields in order,
//! and a [`TypeDesc`] that says what they are.
//!
//! # Work that a program's own code takes part in
//!
//! A type can have its own `Equatable`, `Display` or `Debug` impl, so
//! comparing or rendering a value can need Nomi code to run. This crate never
//! runs it. [`Equality`] and [`Rendering`] are resumable: each keeps what is
//! left to do in its own data and answers a [`Step`], either its result or a
//! call for the engine to make, after which the engine steps it again with
//! the call's answer. Nothing waits on the Rust stack, so a value may nest as
//! deep as memory allows and a run may stop between any two steps.
//!
//! # How a run ends early
//!
//! [`Halt`] is a program's own [`Fault`], a thing this engine does not run
//! yet, or a value the program's code cannot have made. Nothing here panics
//! on a value it is given.

mod desc;
mod equal;
mod halt;
mod list;
mod literal;
mod order;
mod prelude;
mod render;
mod value;

pub use desc::{short_type_name, Layout, RecordKind, TypeDesc, VariantDesc, VariantShape};
pub use equal::{EqualHooks, Equality};
pub use halt::{Fault, Halt, Step};
pub use list::List;
pub use literal::string_literal;
pub use order::{order, rank};
pub use prelude::{Prelude, OPTION, ORDERING, RESULT};
pub use render::{Leaves, Part, RenderHooks, Rendering, BYTES};
pub use value::{Bytes, Function, Record, Str, Value};

/// How values share what they hold. A build with one thread can make this
/// `Rc` without touching anything else.
pub type Shared<T> = std::sync::Arc<T>;
