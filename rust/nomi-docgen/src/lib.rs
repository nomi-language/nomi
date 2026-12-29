//! Writes the site's generated pages (`cmd/nomi-docgen`).
//!
//! * [`reference`] is a page for each module of std, from the declarations that
//!   the checker has of it and their doc comments. [`entries`] says what a page
//!   has, `nomi-hover` how each reads, and [`effects`] which have an effect and
//!   which examples a browser cannot run.
//! * [`spec`] and [`guide`] are the documents of `docs/` as sections of the
//!   site, with [`tabs`] and what [`site`] has for both.
//! * [`llms`] is the cheat sheet's page and the files for models.
//! * [`examples`] is a page for each exercise, with the report of its tests.
//!
//! Each answers its files as text, by name, and the command writes them.

use std::collections::BTreeMap;

use nomi_compile::Refused;

use entries::Std;

pub mod effects;
pub mod entries;
pub mod examples;
pub mod guide;
pub mod llms;
pub mod markdown;
pub mod reference;
pub mod site;
pub mod spec;
pub mod tabs;

/// The files that a mode writes, by the path of each below its directory.
pub type Files = BTreeMap<String, String>;

/// What `make` answers of std, for one that has a deep stack
/// (`nomi_compile::command::on_its_own_stack`).
pub fn of_std<T>(make: fn(Std) -> Result<T, Refused>) -> Result<T, String> {
    let sources = nomi_compile::std::shared().map_err(|x| x.to_string())?;
    let program = nomi_check::check_bodies_of(sources, |_| false);
    let std = Std {
        sources,
        program: &program,
    };
    make(std).map_err(|x| match x {
        Refused::Checker(all) => nomi_compile::lines(&all),
        Refused::Builder(why) => why.0,
    })
}
