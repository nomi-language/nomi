//! What effects a program can have, what reaches each, and whether the lists
//! in `nomi.toml` allow them.
//!
//! The crate reads an image and plain data. It parses and checks no Nomi, and
//! `nomi_compile::effects` gives it a program from its sources.
//!
//! [`Walk`] follows an image from where the program starts to every function
//! it can run. [`Calls`] names each call among them that has an effect, by the
//! module of std that the code outside std called. [`Program::walk`] does both
//! and says which package each call is charged to.
//!
//! # What the callers ask
//!
//! - [`refused`] holds a program to its lists, before it is run, tested,
//!   checked or built.
//! - [`Reach`] is what the programs of a project have together, and
//!   [`Reach::report`] what `nomi effects` prints of it.
//!   [`report::of_members`] is that for each member of a workspace.
//!   For an editor that shows the manifest, [`Reach::unused`] has the names in
//!   its lists that nothing needs, and [`Reach::needed_by`] the calls that need
//!   one.
//! - [`held_by_host`] holds a program to the lists of a host that loads it.
//! - [`dependency`] is what `nomi add` and `nomi update` say of a dependency.
//! - [`Cases`] says of each test alone whether its code decides its result,
//!   what that code is, and whether it reaches a function.
//! - [`Program::marks`] is what an editor says of the effects at each place in
//!   the text, from the walks of [`Program::every_walk`].
//! - [`Evaluation`] says what stops a function from being run where nothing may
//!   happen, such as a debugger's expression.
//!
//! No function here prints, and none writes a file but through the
//! [`report::Host`] it is given.
//!
//! # The order
//!
//! Functions and calls are in the order of the source. The instances of one
//! generic function are at one place with one name, and they are in the order
//! that the walk reached them, so a report is the same each time.

mod calls;
mod case;
mod classes;
mod crossings;
pub mod dependency;
mod diagnostic;
mod edge;
mod evaluate;
mod fix;
mod held;
mod host;
mod json;
mod linked;
pub mod lists;
mod marks;
mod names;
mod problems;
mod program;
mod reach;
mod refusal;
pub mod report;
mod tree;
mod unused;
mod walk;
mod write;

pub use calls::{Calls, EffectCall, Lead, Place};
pub use case::{CaseCode, CaseReach, Cases};
pub use classes::{class_uses, unsupported, Class, ClassUse};
pub use crossings::{crossing, Cost, Crossing, Kind};
pub use diagnostic::{Diagnostic, Related, Spot};
pub use edge::{reach_text, Edge, Step};
pub use evaluate::Evaluation;
pub use fix::Fix;
pub use host::{held_by_host, HostList};
pub use marks::Mark;
pub use names::{allows, is_listed, std_names};
pub use program::{Charged, Declared, From, Home, Program, Syntax, Walked};
pub use reach::{EntryReach, Reach, Why};
pub use refusal::{refused, Refused, Undetermined, ALL_CALLS};
pub use unused::{nothing_has, Unused};
pub use walk::{host_roots, lacks, main_roots, test_roots, Roots, Walk};
pub use write::written;
