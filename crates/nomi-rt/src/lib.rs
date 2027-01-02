//! Run-time values: what a Nomi value is, with the one definition each of
//! equality, ordering and rendering.
//!
//! A [`Value`] is immutable. What it shares sits behind [`Shared`], the one
//! place that says how. A struct, anonymous record, tuple, enum variant,
//! distinct and boxed existential are all a [`Record`]. So are std's Set, which
//! holds a Map of its members, and its Range.
//!
//! [`Values`] holds a function's captures and a sequence's operands. Up to four
//! stand in the holder itself, so making one is a single allocation.
//!
//! # Records
//!
//! A record is its fields in order, a [`TypeDesc`] that says what they are, and
//! the tag of its variant. All of it is one allocation: two counts, the
//! descriptor, the tag and how many fields there are, then room for 2, 4, 8, 16
//! or 32 fields, the least that holds them. The place of a field is a fixed
//! distance from the start, so reading one follows one pointer.
//!
//! A `Value` is two words, and a program copies values more than it does
//! anything else, so it stays that size. That decides the rest. A reference to
//! memory of any length is two words in Rust, and with a kind beside it a
//! `Value` would be three. So the size of the room is in the kind: `Value` has
//! one for each (`Record2` to `Record32`), whose reference is one word. An enum
//! of the sizes inside one kind of `Value` would again be three words, since
//! an Int has already used the spare values of the first. A record of more than
//! 32 fields, `RecordMany`, keeps them in a `Vec`, which is a second allocation.
//! The list of the sizes is once in `record.rs` (`sizes!`), and what differs by
//! size is made from it.
//!
//! No other code sees the sizes. [`Value::as_record`] answers a [`Record`],
//! which borrows the descriptor and the fields as a slice. A [`Shape`] is a
//! descriptor and a tag, checked once, and only a shape makes a record. So a
//! record always has the fields its descriptor says, and the engine keeps the
//! shape in the step that makes one. A record of a known shape
//! ([`Record::is_of`]) has each field at a known place, and no name is compared.
//!
//! A change is made in place when nothing else holds the record, and to a copy
//! otherwise ([`Record::to_change`]). Freeing one looks at its fields once: those
//! that are plain ([`Value::is_plain`]) need nothing, and the rest go on a list
//! of their own, so that a deep value is freed without deep calls.
//!
//! # Memory that serves again
//!
//! The memory of a record or a list cell that is freed is kept for the next one
//! of its size (`spare.rs`), which a program makes sooner than the system's
//! allocator answers. Each thread keeps its own, up to a megabyte of a size. A
//! spare one holds nothing that has to be freed but its last descriptor, which a
//! new record of the same type leaves as it is. A record of more than 32 fields
//! is not kept. [`Value::free`] is how the engine lets go of a value, and what a
//! plain drop frees goes back to the system.
//!
//! # Collections
//!
//! A [`List`] is cons cells, whose memory serves again. A [`Vector`] is a window onto a tree of shared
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
//! compiler works out ahead of a run may read none. An Int's own hash is its
//! bits, so the index of a [`Map`] mixes the key into every hash once more.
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
mod spare;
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
