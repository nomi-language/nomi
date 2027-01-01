//! The benchmarks and their sizes.

use std::fmt;

use Input::{Args, Fasta};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Suite {
    Game,
    Awfy,
}

impl Suite {
    pub const ALL: [Suite; 2] = [Suite::Game, Suite::Awfy];

    pub fn title(self) -> &'static str {
        match self {
            Suite::Game => "Benchmarks Game",
            Suite::Awfy => "Are We Fast Yet",
        }
    }

    /// Its directory below `benchmarks`.
    pub fn dir(self) -> &'static str {
        match self {
            Suite::Game => "game",
            Suite::Awfy => "awfy",
        }
    }
}

/// What a program works on: its arguments, or a FASTA file of this size on
/// standard input.
#[derive(Clone, Copy)]
pub enum Input {
    Args(&'static [&'static str]),
    Fasta(u32),
}

impl Input {
    pub fn args(self) -> &'static [&'static str] {
        match self {
            Args(args) => args,
            Fasta(_) => &[],
        }
    }
}

/// As the column of sizes has it.
impl fmt::Display for Input {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Args(args) => f.write_str(&args.join(", ")),
            Fasta(size) => write!(f, "fasta {size}"),
        }
    }
}

pub struct Benchmark {
    pub suite: Suite,
    pub name: &'static str,
    /// The program's file without `.nomi`. In the Benchmarks Game, the Go
    /// baseline's directory and the published output are named by it too.
    pub file: &'static str,
    /// What its output is checked at.
    pub check: Input,
    /// What it is timed at.
    pub timed: Input,
}

const fn game(name: &'static str, file: &'static str, check: Input, timed: Input) -> Benchmark {
    Benchmark {
        suite: Suite::Game,
        name,
        file,
        check,
        timed,
    }
}

const fn awfy(name: &'static str, file: &'static str, check: Input, timed: Input) -> Benchmark {
    Benchmark {
        suite: Suite::Awfy,
        name,
        file,
        check,
        timed,
    }
}

/// The fixed sizes. Each is picked so the Nomi program runs for a few seconds;
/// the Benchmarks Game's own sizes would take minutes to hours.
#[rustfmt::skip]
pub const BENCHMARKS: [Benchmark; 24] = [
    game("binary-trees", "binarytrees", Args(&["10"]), Args(&["16"])),
    game("fannkuch-redux", "fannkuchredux", Args(&["7"]), Args(&["9"])),
    game("fasta", "fasta", Args(&["1000"]), Args(&["250000"])),
    game("k-nucleotide", "knucleotide", Fasta(1000), Fasta(25000)),
    game("mandelbrot", "mandelbrot", Args(&["200"]), Args(&["1000"])),
    game("n-body", "nbody", Args(&["1000"]), Args(&["200000"])),
    game("pidigits", "pidigits", Args(&["30"]), Args(&["10000"])),
    game("regex-redux", "regexredux", Fasta(1000), Fasta(500000)),
    game("reverse-complement", "revcomp", Fasta(1000), Fasta(1000000)),
    game("spectral-norm", "spectralnorm", Args(&["100"]), Args(&["400"])),

    awfy("Bounce", "bounce", Args(&["1", "1"]), Args(&["1", "200"])),
    awfy("List", "list", Args(&["1", "1"]), Args(&["1", "300"])),
    awfy("Mandelbrot", "mandelbrot", Args(&["1", "1"]), Args(&["1", "750"])),
    awfy("NBody", "nbody", Args(&["1", "1"]), Args(&["1", "250000"])),
    awfy("Permute", "permute", Args(&["1", "1"]), Args(&["1", "200"])),
    awfy("Queens", "queens", Args(&["1", "1"]), Args(&["1", "100"])),
    awfy("Sieve", "sieve", Args(&["1", "1"]), Args(&["1", "10"])),
    awfy("Storage", "storage", Args(&["1", "1"]), Args(&["1", "100"])),
    awfy("Towers", "towers", Args(&["1", "1"]), Args(&["1", "100"])),
    awfy("CD", "cd", Args(&["1", "10"]), Args(&["1", "250"])),
    awfy("DeltaBlue", "deltablue", Args(&["1", "1"]), Args(&["1", "3000"])),
    awfy("Havlak", "havlak", Args(&["1", "1"]), Args(&["1", "1"])),
    awfy("Json", "json", Args(&["1", "1"]), Args(&["1", "50"])),
    awfy("Richards", "richards", Args(&["1", "1"]), Args(&["1", "10"])),
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn each_benchmark_has_its_files() {
        let benchmarks = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        for bench in &BENCHMARKS {
            let (dir, file) = (bench.suite.dir(), bench.file);
            let mut files = vec![format!("{dir}/{file}.nomi")];
            if bench.suite == Suite::Game {
                files.push(format!("game/go/{file}/main.go"));
                files.push(format!("game/expected/{file}-output.txt"));
            }
            for file in files {
                assert!(benchmarks.join(&file).is_file(), "{}: {file}", bench.name);
            }
        }
    }
}
