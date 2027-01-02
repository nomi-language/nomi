//! What effects a program can have, over the committed cases.
//!
//! `cases/walks.txt` has what the walk finds in the images of nomi-image's
//! cases, and `cases/reports.txt` what each command says of the projects in
//! `cases/projects.txt`.

mod programs;
mod reports;
mod walks;

#[allow(dead_code)]
#[path = "../../../nomi-text/tests/json/mod.rs"]
mod json;
#[allow(dead_code)]
#[path = "../../../nomi-syntax/tests/sources/mod.rs"]
mod sources;

use std::path::PathBuf;

fn read(path: PathBuf) -> String {
    std::fs::read_to_string(&path).unwrap_or_else(|x| panic!("{}: {x}", path.display()))
}
