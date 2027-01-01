//! The command that writes the locale data (`nomi_cldr`'s documentation).

use std::path::Path;
use std::process::ExitCode;

const USAGE: &str = "\
usage: nomi-cldr generate <sources> <out>
       nomi-cldr extract <packages> <sources>
       nomi-cldr extract-collation <release> <sources>

  generate           writes root.cldr, locales.cldr and collation-cjk.cldr
                     from the sources
  extract            writes the JSON sources from the unpacked packages of
                     cldr-json
  extract-collation  writes the sources of collation from an unpacked release
                     of CLDR
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let [command, from, to] = args[..] else {
        eprint!("{USAGE}");
        return ExitCode::from(2);
    };
    let (from, to) = (Path::new(from), Path::new(to));
    let done = match command {
        "generate" => nomi_cldr::write(from, to),
        "extract" => nomi_cldr::extract(from, to),
        "extract-collation" => nomi_cldr::extract_collation(from, to),
        _ => {
            eprint!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("nomi-cldr: {why}");
            ExitCode::FAILURE
        }
    }
}
