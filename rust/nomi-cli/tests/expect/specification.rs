//! The programs of the specification: each block of `docs/spec.md` that has a
//! `main` at the start of a line and leaves nothing out. What one prints is in
//! its comments, which nothing reads, so there is no record of it. It is to
//! compile and to end well.
//!
//! The other blocks are parts of programs, and are held to parse
//! (`rust/nomi-repo`).

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use nomi_docgen::markdown::fences;

use crate::commands::Commands;
use crate::records::Program;

/// How many of the programs do not end well, each printed, and how many there
/// are.
pub fn run(commands: &Commands, repository: &Path) -> Result<(usize, usize), String> {
    let text = fs::read_to_string(repository.join("docs/spec.md"));
    let text = text.map_err(|why| format!("docs/spec.md: {why}"))?;
    let mut blocks = fences(&text);
    blocks.retain(|x| {
        let has_main = x.text.lines().any(|x| x.starts_with("fn main("));
        x.language() == "nomi" && has_main && !x.text.contains("...")
    });
    let ran = crate::each(&blocks, |block| {
        let files = BTreeMap::from([("main.nomi".to_string(), block.text.clone())]);
        let record = commands.program(&Program::new("run main.nomi".to_string(), &files))?;
        match record.exit == 0 && record.gap().is_none() {
            true => Ok(()),
            false => Err(record.transcript),
        }
    });
    let mut wrong = 0;
    for (block, ran) in blocks.iter().zip(ran) {
        if let Err(why) = ran {
            wrong += 1;
            println!("docs/spec.md:{}: does not run: {why}", block.line);
        }
    }
    Ok((wrong, blocks.len()))
}
