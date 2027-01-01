//! Prints what an image holds: its modules, how many functions, and how many
//! of each instruction and terminator.

use std::collections::BTreeMap;
use std::process::ExitCode;

use nomi_image::{decode, Image, Instr, Term};

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [path] = args.as_slice() else {
        eprintln!("usage: nomi-image-dump <image>");
        return ExitCode::from(2);
    };
    let image = std::fs::read(path)
        .map_err(|e| e.to_string())
        .and_then(|bytes| decode(&bytes).map_err(|e| e.to_string()));
    match image {
        Ok(image) => {
            dump(&image);
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{}: {e}", path.display());
            ExitCode::FAILURE
        }
    }
}

fn dump(image: &Image) {
    println!("{} modules", image.modules.len());
    for m in &image.modules {
        println!("  {}", String::from_utf8_lossy(&image[m.name]));
    }
    println!("{} functions", image.funcs.len());

    let blocks = || image.funcs.iter().flat_map(|f| f.blocks.iter());
    let instrs = blocks().flat_map(|b| b.instrs.iter()).map(Instr::kind);
    counts("instructions", instrs);
    let terms = blocks().map(|b| b.term.as_ref().map_or("none", Term::kind));
    counts("terminators", terms);
}

/// Prints how many of each kind there are, the most frequent first.
fn counts(what: &str, kinds: impl Iterator<Item = &'static str>) {
    let mut count = BTreeMap::new();
    for kind in kinds {
        *count.entry(kind).or_insert(0usize) += 1;
    }
    let mut rows: Vec<_> = count.into_iter().collect();
    rows.sort_by_key(|&(_, n)| std::cmp::Reverse(n));
    println!("{} {what}", rows.iter().map(|&(_, n)| n).sum::<usize>());
    for (kind, n) in rows {
        println!("  {n:>8} {kind}");
    }
}
