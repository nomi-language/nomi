use std::fs;
use std::path::Path;

use nomi_docgen::entries::Std;
use nomi_docgen::reference;

fn main() {
    let dir = std::env::args().nth(1).unwrap_or_default();
    let sources = nomi_compile::std::shared().unwrap();
    let program = nomi_check::check_bodies_of(sources, |_| false);
    let std = Std {
        sources,
        program: &program,
    };
    let pages = nomi_compile::command::on_its_own_stack(|| {
        reference::pages(std).unwrap_or_else(|x| match x {
            nomi_compile::Refused::Checker(all) => panic!("{}", nomi_compile::lines(&all)),
            nomi_compile::Refused::Builder(why) => panic!("{}", why.0),
        })
    });
    for (name, text) in pages.unwrap_or_default() {
        let path = Path::new(&dir).join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
}
