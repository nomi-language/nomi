//! Each recorded run (`records.rs`), of an image this crate makes of what the
//! Go checker says of the record's program. `tests/runs.txt` lists the
//! records that print the same transcript and exit with the same status. The
//! test fails when another does or one of them does not.

use std::collections::BTreeSet;
use std::path::Path;

use nomi_build::input::Gap;
use nomi_build::program;

use super::export::world::World;
use super::export::Export;
use super::records::{hold, Exports};

#[test]
fn records_run_the_same() -> Result<(), String> {
    let (Some(exports), Some(export)) = (Exports::named(), Export::named()) else {
        return Ok(());
    };
    let came = exports.run(|dir, own| {
        let made = export.read(dir, |p| {
            let world = World::new(p, export.std).map_err(|Gap(why)| why)?;
            let made = program::image(&world).map_err(|Gap(why)| why)?;
            Ok::<_, String>((written(&export, dir, &made, own)?, made.gaps))
        })?;
        made.unwrap_or_else(|| Err("not in the checker's export".into()))
    })?;
    if exports.some() {
        return Ok(());
    }
    let same = came.into_iter().filter(|x| x.ran.is_ok()).map(|x| x.id);
    let list = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/runs.txt");
    hold(&list, same.collect::<BTreeSet<_>>())
}

/// The bytes of an image, with the files it carries after its code. The
/// locales a program lists are the host's to add: they are those of `own`, the
/// image Go made.
fn written(
    export: &Export,
    dir: &Path,
    made: &program::Made,
    own: &[u8],
) -> Result<Vec<u8>, String> {
    let own = nomi_image::decode(own).map_err(|e| e.to_string())?;
    let mut image = made.image.clone();
    image.strings.push(own[own.locales].into());
    image.locales = nomi_image::StrId(image.strings.len() as u32 - 1);
    let mut out = nomi_image::encode(&image);
    for file in &made.files {
        out.extend(export.contents(dir, &file.source)?);
    }
    Ok(out)
}
