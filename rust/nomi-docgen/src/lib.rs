//! Writes the site's generated pages (`cmd/nomi-docgen`).
//!
//! * [`mod@reference`] is a page for each module of std, from the declarations
//!   that the checker has of it and their doc comments. [`entries`] says what a
//!   page has, `nomi-hover` how each reads, and [`effects`] which have an
//!   effect and which examples a browser cannot run.
//! * [`spec`] and [`guide`] are the documents of `docs/` as sections of the
//!   site, with [`tabs`] and what [`site`] has for both.
//! * [`llms`] is the cheat sheet's page and the files for models.
//! * [`examples`] is a page for each exercise, with the report of its tests.
//!
//! Each answers its files as text, by name, and the command writes them.
//!
//! # Effects
//!
//! A function that has an effect says so on its page, with the name that a list
//! in `nomi.toml` has for it: the module that declares it, since that is the
//! module that a program calls. No table names those functions. Each is walked
//! from its own body, as a check of a program is (`nomi-effects`), so what it
//! could do counts, as each implementation of an interface that it calls.
//! `Iter`'s functions that the builder makes operations of the machine have
//! none, whatever their bodies say.
//!
//! # Examples
//!
//! Each `//!` example of a public declaration can be run on its page. One that
//! does what a browser cannot is shown as text, with the reason. The walk finds
//! those that could, and a run of the example then says whether it does, since
//! what a fake answers never reaches the system.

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
    let sources = nomi_compile::std::shared();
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
