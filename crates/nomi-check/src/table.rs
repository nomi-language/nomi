//! The maps and sets of the checker.
//!
//! Their keys are ids and places in the text, a few bytes each, and a check
//! looks up millions of them, so they are hashed by `rustc-hash` and not by
//! std's hasher. The order of one means nothing: what goes over a map or a set
//! sorts what it finds, or asks what no order changes.

pub(crate) use rustc_hash::{FxHashMap as HashMap, FxHashSet as HashSet};
