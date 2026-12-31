//! The files that an install writes, held as the Go command holds them
//! (`build.rs` lists them). `VSIX` and `ZED_WASM` are None but in the `nomi` of a
//! release.

pub struct File {
    /// Where it is below its directory in the repository, `src/parser.c`.
    pub path: &'static str,
    pub held: &'static [u8],
}

include!(concat!(env!("OUT_DIR"), "/editors.rs"));

/// The files of `all` below `dir`, each with its path from there.
pub fn below(
    all: &'static [File],
    dir: &str,
) -> impl Iterator<Item = (&'static str, &'static [u8])> {
    let dir = format!("{dir}/");
    all.iter()
        .filter_map(move |x| Some((x.path.strip_prefix(&*dir)?, x.held)))
}
