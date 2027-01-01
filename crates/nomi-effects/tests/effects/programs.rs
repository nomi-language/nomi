//! A program from its sources, as the commands have it.

use std::path::Path;

use nomi_check::render::Report;
use nomi_check::source::Sources;
use nomi_compile::effects::{names, report, Held, Whole};
use nomi_compile::load::{self, shown, Loaded};
use nomi_compile::{check, Refused, Setting};
use nomi_effects::refused;
use nomi_project::files::slashed;

pub struct Read {
    pub loaded: Loaded,
    pub whole: Whole,
}

pub fn read(std: &Sources, file: &Path) -> Result<Read, String> {
    let loaded = load::program(std, file).map_err(|x| x.lines())?;
    let names = names(&loaded, &|x| shown(x));
    let why = |x: Refused| match x {
        Refused::Checker(all) => nomi_compile::lines(&all),
        Refused::Builder(why) => format!("unsupported: {}", why.0),
    };
    let program = check(&loaded.sources, &names).map_err(why)?;
    let held = Held::new(&loaded, &names)?;
    let setting = Setting {
        names: &names,
        paths: &names,
        root: &slashed(&loaded.root),
        manifest: loaded.manifest.as_deref(),
    };
    let whole = held.lower(program, setting).map_err(why)?;
    if let Some(x) = whole.made.gaps.first() {
        return Err(format!("no body of {}: {}", x.name, x.why.0));
    }
    drop(held);
    Ok(Read { loaded, whole })
}

impl Read {
    /// What each command refuses the program for.
    pub fn refusals(&self) -> Vec<(&'static str, Vec<Report>)> {
        self.held(|held| {
            let image = &self.whole.made.image;
            let mut all = vec![
                ("check", held.refused_by_check(&self.whole)),
                ("run", held.refused_by_run(image)),
                ("test", held.refused_by_tests(image, &|_| true)),
            ];
            if self.loaded.require_main("build").is_ok() {
                all.push(("build", held.refused_by_build(image)));
            }
            all
        })
    }

    /// Every call that a check refuses.
    pub fn every(&self) -> Vec<Report> {
        self.held(|held| {
            let walks = self.whole.checked(held);
            let of = refused(&held.program(), &walks, &self.whole.undetermined);
            let all = of.map(|x| x.shown(true)).unwrap_or_default();
            all.iter().map(report).collect()
        })
    }

    pub fn held<T>(&self, with: impl FnOnce(&Held) -> T) -> T {
        let names = names(&self.loaded, &|x| shown(x));
        let held = Held::new(&self.loaded, &names).unwrap();
        with(&held)
    }
}
