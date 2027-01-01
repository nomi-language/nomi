//! From a program's source to the bytes that a load takes.

use std::collections::BTreeMap;
use std::path::Path;

use nomi_compile::command::build::compiled_of;
use nomi_compile::command::on_its_own_stack;
use nomi_compile::command::program::{read, Unmade};
use nomi_compile::load::{held, slashed, Held, Loaded};

use crate::Error;

/// The directory that texts are in. There is none of that name, so nothing of
/// the disk is beside them. Every system allows the name: one that Windows
/// refuses is an error to read below, and not a file that is not there.
const NOWHERE: &str = "/(nomi texts)";

/// Compiles the program that starts in the file at `entry`, with the files that
/// it imports and the packages that its `nomi.toml` names, to the bytes of a
/// `.nomic` file. It is what `nomi build --no-vm` does, and refuses what that
/// refuses, a `todo` or a `dbg` among them. It fetches no package.
///
/// ```no_run
/// use nomi_embed::{compile, Options, Program};
///
/// let compiled = compile("rules/main.nomi".as_ref())?;
/// let program = Program::from_compiled(&compiled, Options::new())?;
/// # Ok::<(), nomi_embed::Error>(())
/// ```
pub fn compile(entry: &Path) -> Result<Vec<u8>, Error> {
    compiled(entry, || read(entry)).map_err(Error::Compile)
}

/// Compiles the program of `files`, each a path and the text there, as
/// [`compile`] does. The first is the one that the program starts in, and the
/// paths are from the root of its package. An import finds only these files and
/// std.
///
/// ```
/// use nomi_embed::compile_texts;
///
/// let main = "import helpers::words\n\nexport fn greet() -> String\n    words.hello()\nend\n";
/// let words = "pub fn hello() -> String\n    \"hello\"\nend\n";
/// let compiled = compile_texts(&[("main.nomi", main), ("helpers/words.nomi", words)])?;
/// # Ok::<(), nomi_embed::Error>(())
/// ```
pub fn compile_texts(files: &[(&str, &str)]) -> Result<Vec<u8>, Error> {
    let module = |path: &str| path.strip_suffix(".nomi").unwrap_or(path).to_string();
    let Some((first, _)) = files.first() else {
        return Err(Error::Compile("there are no files to compile".to_string()));
    };
    let entry = module(first);
    let texts = files
        .iter()
        .map(|(path, text)| (module(path), text.to_string()));
    let texts: BTreeMap<_, _> = texts.collect();
    let of = || Held {
        root: Path::new(NOWHERE),
        entry: &entry,
        files: &texts,
        manifest: None,
        takes_broken: false,
    };
    let read = || Ok(held(nomi_compile::std::shared(), of())?);
    compiled(Path::new(first), read).map_err(|why| {
        let root = std::path::absolute(NOWHERE).unwrap_or_else(|_| NOWHERE.into());
        let above = format!("{}/", slashed(&root));
        Error::Compile(why.replace(&above, ""))
    })
}

/// The bytes of the program that `read` reads and that starts in `entry`.
fn compiled(
    entry: &Path,
    read: impl FnOnce() -> Result<Loaded, Unmade> + Send,
) -> Result<Vec<u8>, String> {
    let made = on_its_own_stack(|| compiled_of(read()?, entry));
    match made {
        Ok(Ok(parts)) => Ok(parts.concat()),
        Ok(Err(why)) => Err(why.text(false)),
        Err(why) => Err(why.to_string()),
    }
}
