//! Run-time values: what a Nomi value is, with the one definition each of
//! equality, ordering and rendering.
//!
//! A [`Value`] is immutable. What it shares sits behind [`Shared`], the one
//! place that says how. A struct, anonymous record, tuple, enum variant,
//! distinct and boxed existential are all a [`Record`]: its fields in order,
//! and a [`TypeDesc`] that says what they are. So are std's Set, which holds a
//! Map of its members, and its Range.
//!
//! [`Values`] holds those fields, and a function's captures and a sequence's
//! operands. Up to four stand in the holder itself, so making one is a single
//! allocation.
//!
//! # Collections
//!
//! A [`List`] is cons cells. A [`Vector`] is a window onto a tree of shared
//! nodes of up to 32 parts, and a change copies the few nodes above its
//! element. A [`Map`] is a window onto a shared `Vec` of entries in the order
//! their keys were first put, with an index by hash. Its window leaves out
//! only entries at the start, so a program that takes a Map's first entry off
//! again and again copies nothing. A change to a Map copies all of it, unless
//! nothing else holds it.
//!
//! # Sequences
//!
//! An `Iter<T>` that has not run is a [`Seq`]: which source or stage it is and
//! the operands it was made from. The engine makes its elements.
//!
//! # Things of the host's
//!
//! A task, the scope it runs on and a compiled pattern are each a [`Handle`]:
//! one kind of value, a shared reference to an object behind the trait
//! [`Opaque`]. A program can hold one, render it and pass it to the functions
//! that take it. Equality is by which object it is of.
//!
//! Everything a value holds is `Send` and `Sync`, so tasks on different
//! threads can share one.
//!
//! # Work that a program's own code takes part in
//!
//! A type can have its own `Equatable`, `Hashable`, `Display` or `Debug`
//! impl, so comparing, hashing or rendering a value, or finding a key in a
//! Map, can need Nomi code to run. This crate never runs it. [`Equality`],
//! [`Hashing`], [`Find`] and [`Rendering`] are resumable: each keeps what is
//! left to do in its own data and answers a [`Step`], either its result or a
//! call for the engine to make, after which the engine steps it again with
//! the call's answer. Nothing waits on the Rust stack, so a value may nest as
//! deep as memory allows and a run may stop between any two steps. Two values
//! with no parts need no walk: [`equal_scalars`] answers for them, in an
//! [`Equality`] and outside one.
//!
//! # Names a value has
//!
//! A record's [`TypeDesc`] has the name of its declared type, qualified by the
//! module, and the short one that prints. Equality tells types apart by the
//! first and never by where a descriptor is in memory. For an instance of a
//! generic type it has a third, which only the choice of an impl reads
//! (nomi-vm crate doc, "Which impl answers for a value").
//!
//! A box, [`RecordKind::Boxed`], is a value held as an interface that does not
//! itself say whose impls it has. Its name is the type it was held at. Every
//! walk here looks through one.
//!
//! # Hashes
//!
//! A structural hash is keyed by [`hash_key`], which each process picks at
//! random as it starts, so nobody outside can choose keys that collide.
//! `NOMI_HASH_SEED` fixes it. So a hash is not the same in two runs, and what a
//! compiler works out ahead of a run may read none.
//!
//! # How a run ends early
//!
//! [`Halt`] is a program's own [`Fault`], a thing this engine does not run
//! yet, or a value the program's code cannot have made. Nothing here panics
//! on a value it is given.

mod desc;
mod elements;
mod equal;
mod halt;
mod handle;
mod hash;
mod keys;
mod list;
mod map;
mod order;
mod prelude;
mod record;
mod render;
mod seq;
mod stack;
mod value;
mod values;
mod vector;

pub use desc::{short_type_name, Layout, RecordKind, TypeDesc, VariantDesc, VariantShape};
pub use elements::Elements;
pub use equal::{equal_scalars, Equality};
pub use halt::{Fault, Halt, Step};
pub use handle::{Handle, Opaque};
pub use hash::{hash_decimal, hash_key};
pub use keys::{Find, Found, Hashing, KeyHooks};
pub use list::List;
pub use map::Map;
pub use nomi_text::grapheme::graphemes;
pub use nomi_text::hash::HashKey;
pub use order::{order, rank};
pub use prelude::{
    members, tuple, Prelude, Reported, OPTION, ORDERING, RANGE, RESULT, SET, STARTUP,
};
pub use record::{Record, Shape};
pub use render::{Leaves, Part, RenderHooks, Rendering, BYTES};
pub use seq::{Seq, SeqKind};
pub use stack::Stack;
pub use value::{Body, Bytes, Function, Str, Value};
pub use values::{Values, ValuesIter};
pub use vector::Vector;

/// How values share what they hold. Tasks on different threads share them,
/// so it counts its references atomically.
pub type Shared<T> = std::sync::Arc<T>;
