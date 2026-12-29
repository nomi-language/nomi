//! Writes the site's generated pages.

use std::collections::BTreeMap;

pub mod effects;
pub mod entries;
pub mod markdown;
pub mod reference;

/// The files that a mode writes, by the path of each below its directory.
pub type Files = BTreeMap<String, String>;
