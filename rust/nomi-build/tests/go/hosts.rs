//! What an image has for the host of a program that declares `host fn`s,
//! held on the one program the export has with them.

use nomi_build::input::Gap;
use nomi_build::program;
use nomi_image::{FuncId, Image, StrId};

use crate::export::world::World;
use crate::export::Export;

#[test]
fn a_host_is_told_what_it_answers() -> Result<(), String> {
    let Some(export) = Export::named() else {
        eprintln!("skipped: NOMI_CHECK_CASES names no export");
        return Ok(());
    };
    let dir = export.dir.join("embedded").join("hosts");
    let made = export.read(&dir, |p| {
        let world = World::new(p, export.std)?;
        program::image(&world)
    })?;
    let made = made.ok_or("the program is not lowered")?;
    let made = made.map_err(|Gap(why)| why)?;
    assert!(made.gaps.is_empty(), "{:?}", made.gaps);
    let image = &made.image;
    let text = |id: StrId| String::from_utf8_lossy(&image[id]).into_owned();
    let keys: Vec<_> = image.host_keys.iter().map(|&k| text(k)).collect();
    assert_eq!(keys, ["apply", "helpers/util.shout", "mirror", "note"]);
    let all = image.host_fns.iter().map(|f| {
        let params = f.params.iter();
        let params =
            params.map(|p| format!("{}: {}{}", text(p.name), text(p.ty), by(image, p.encode)));
        let params = params.collect::<Vec<_>>().join(", ");
        let (key, name, result) = (text(f.key), text(f.name), text(f.result));
        format!(
            "{key} {name}({params}) {result}{} {}",
            by(image, f.decode),
            text(f.no_json)
        )
    });
    let all: Vec<_> = all.collect();
    let refused = "parameter `f` of host function `apply` cannot cross as JSON: \
                   `(Int) -> Int` does not implement `ToJson`";
    assert_eq!(
        all,
        [
            "mirror mirror(p: Point by json.export_result<Point>, \
             times: Int by json.export_result<Int>) Point by json.export_argument<Point> "
                .to_string(),
            "note note(text: String by json.export_result<String>)  ".into(),
            format!("apply apply(n: Int, f: (Int) -> Int) Int {refused}"),
            "helpers/util.shout shout(text: String by json.export_result<String>) \
             String by json.export_argument<String> "
                .into(),
        ]
    );
    // Nothing in it calls std/compiler.
    assert_eq!(text(image.root), "");
    Ok(())
}

/// The function that turns a value, when there is one.
fn by(image: &Image, func: Option<FuncId>) -> String {
    let name =
        |f: FuncId| String::from_utf8_lossy(&image[image.funcs[f.0 as usize].name]).into_owned();
    func.map_or(String::new(), |f| format!(" by {}", name(f)))
}
