//! `nomi build --web`: writes a program as a folder that a static host serves,
//! with a page that runs it (cmd/nomi/build_web.go). `serve` is `nomi run
//! --web`.
//!
//! The folder holds `app.wasm`, which is the engine for a page (`nomi-page`)
//! with the program's image in a custom section, `nomi.js`, which loads it, the
//! scripts below `engine/` that run it, `nomi.d.ts` and `index.html`. The
//! scripts are the ones that run the programs of the site, and are in this
//! command, so a folder needs nothing else. The author's static files are
//! copied in after those.

use std::path::{Path, PathBuf};

use nomi_effects::{class_uses, unsupported, Class};
use nomi_host::is_colored;
use nomi_project::{files as projects, manifest};

use super::build::{found, image_of, write_whole};
use super::files::{refusal, shown, whole};
use super::program::Unmade;
use super::{refused, say, Ended, Standard};

pub(super) mod serve;

/// Names the module of the engine.
const ENGINE: &str = "NOMI_ENGINE_WEB";

const MODULE: &str = "nomi-engine-web.wasm";

/// How the module is built, for one who has none.
const BUILDS_IT: &str = "build it in a checkout of Nomi with `cargo build --release --manifest-path rust/Cargo.toml --target wasm32-wasip1 -p nomi-page`, which needs `rustup target add wasm32-wasip1`, and put it beside nomi";

/// The section of `app.wasm` that has the program's image
/// (`vmrunner.WasmSectionName`).
const SECTION: &str = "nomi.image";

/// `nomi.js` up to where the page's script begins, and that script, which the
/// Go command's `nomi.js` has too.
const LOADER: &str = include_str!("../../../nomi-page/web/nomi.js");
const PAGE: &str = include_str!("../../../../cmd/nomi/web/nomi.js");
const PAGE_BEGINS: &str = "// serveThePage answers the page's messages";

/// The page, as a template of Go's.
const INDEX: &str = include_str!("../../../../cmd/nomi/web/index.html");

const DECLARATIONS: &str = include_str!("../../../nomi-page/web/nomi.d.ts");

/// The scripts that run a program.
const SCRIPTS: [(&str, &str); 7] = [
    (
        "engine/program.mjs",
        include_str!("../../../nomi-page/web/program.mjs"),
    ),
    (
        "engine/display.mjs",
        include_str!("../../../../tour/src/lib/engine/display.mjs"),
    ),
    (
        "engine/frame.mjs",
        include_str!("../../../../tour/src/lib/engine/frame.mjs"),
    ),
    (
        "engine/module.mjs",
        include_str!("../../../../tour/src/lib/engine/module.mjs"),
    ),
    (
        "engine/pads.mjs",
        include_str!("../../../../tour/src/lib/engine/pads.mjs"),
    ),
    (
        "engine/wasi.mjs",
        include_str!("../../../../tour/src/lib/engine/wasi.mjs"),
    ),
    (
        "engine/webassembly.mjs",
        include_str!("../../../../tour/src/lib/engine/webassembly.mjs"),
    ),
];

/// What a page's program cannot do.
const LACKS: [Class; 3] = [Class::Connect, Class::Listen, Class::Processes];

/// What is said of a program that uses files.
const FILES_NOTE: &str = "nomi build --web: this program uses files; in the browser it sees only the files run's \"files\" option gives it";

/// How large `app.wasm` is when a build says how to serve it.
const LARGE: usize = 24 << 20;

/// Whether the folder has a file called `name` that is no static file's. A
/// static `index.html` takes the place of the one that is written.
fn is_written(name: &str) -> bool {
    let own = ["app.wasm", "nomi.js", "nomi.d.ts"];
    own.contains(&name) || SCRIPTS.iter().any(|x| x.0 == name)
}

/// Writes the program in the file at `entry` as the folder `out`, with the
/// static files of `folder`.
pub(super) fn build(entry: &Path, folder: Option<&str>, out: &Path, allowed: &[String]) -> Ended {
    let statics = Statics::of("build", entry, folder)?;
    let names = statics.names();
    statics
        .refuse(&names)
        .map_err(|why| format!("nomi build --web: {why}"))?;
    if !names.is_empty() && whole(out).starts_with(whole(&statics.dir)) {
        let (out, dir) = (shown(&whole(out)), shown(&statics.dir));
        return Err(format!("nomi build --web: the output folder {out} is inside the static folder {dir}; name another with -o"));
    }
    let files = match files_of(entry, allowed) {
        Ok(files) => files,
        Err(why) => {
            say(Standard::Error, &why.text(is_colored(Standard::Error)));
            return Ok(why.status());
        }
    };
    if out.exists() && !out.is_dir() {
        let out = out.display();
        return Err(format!(
            "nomi build: --web writes a folder, and {out} is a file"
        ));
    }
    let write = |name: &str, data: &[u8]| {
        let to = out.join(name);
        let dir = to.parent().unwrap_or(out);
        let made = std::fs::create_dir_all(dir).map_err(|e| refusal("mkdir", dir, &e));
        made.and_then(|()| write_whole(&to, &[data], false).map_err(|e| refusal("open", &to, &e)))
            .map_err(|why| format!("nomi build: {why}"))
    };
    let is_taken = |name: &str| names.iter().any(|x| x == name);
    for (name, data) in files.iter().filter(|x| !is_taken(&x.0)) {
        write(name, data)?;
    }
    for name in &names {
        let from = statics.dir.join(name);
        let data = std::fs::read(&from);
        let data = data.map_err(|e| format!("nomi build: {}", refusal("open", &from, &e)))?;
        write(name, &data)?;
    }
    let size = files.first().map_or(0, |x| x.1.len());
    if size > LARGE {
        let size = size as f64 / f64::from(1 << 20);
        say(Standard::Error, &format!("nomi build: app.wasm is {size:.1} MB; serve it compressed (brotli or gzip) with Content-Type: application/wasm"));
    }
    Ok(0)
}

/// Each file that a build of the program in the file at `entry` writes,
/// `app.wasm` first.
fn files_of(entry: &Path, allowed: &[String]) -> Result<Vec<(String, Vec<u8>)>, Unmade> {
    let own = |why: String| Unmade::Other(format!("nomi build: {why}"));
    let image = image_of(entry, true)?;
    if !image.image[image.image.root].is_empty() {
        let what = "--web for a program that uses std::compiler";
        return Err(refused("nomi build", what).into());
    }
    let lacks = LACKS.into_iter();
    let lacks: Vec<_> = lacks
        .filter(|x| allowed.iter().all(|y| y != x.name()))
        .collect();
    let uses = class_uses(&image.image, &lacks);
    if let Some(why) = unsupported("nomi build --web", "js/wasm", &shown(entry), &uses) {
        return Err(why.into());
    }
    let reaches = |class| !class_uses(&image.image, &[class]).is_empty();
    if reaches(Class::Files) {
        say(Standard::Error, FILES_NOTE);
    }
    let mut app = engine().map_err(own)?;
    add_section(&mut app, &image.bytes().map_err(own)?);
    let title = title(entry);
    let mut files = vec![
        ("app.wasm".to_string(), app),
        ("nomi.js".to_string(), loader().into()),
        ("nomi.d.ts".to_string(), DECLARATIONS.into()),
        (
            "index.html".to_string(),
            index(&title, reaches(Class::Display)).into(),
        ),
    ];
    files.extend(SCRIPTS.map(|(name, text)| (name.to_string(), text.into())));
    Ok(files)
}

/// What a page of the program in the file at `entry` is called.
fn title(entry: &Path) -> String {
    let name = entry.file_name().unwrap_or_default().to_string_lossy();
    name.strip_suffix(".nomi").unwrap_or(&name).to_string()
}

/// The octets of the engine's module.
fn engine() -> Result<Vec<u8>, String> {
    let path = found(ENGINE, MODULE, Path::is_file)?;
    let path = path.ok_or_else(|| {
        format!("no {MODULE} beside nomi-rs or on PATH, which --web needs; {ENGINE} can name it, or {BUILDS_IT}")
    })?;
    let module = std::fs::read(&path).map_err(|e| refusal("open", &path, &e))?;
    match module.starts_with(b"\0asm") {
        true => Ok(module),
        false => Err(format!("{} is not a WebAssembly module", path.display())),
    }
}

/// Adds a custom section that holds `image` to a module.
fn add_section(module: &mut Vec<u8>, image: &[u8]) {
    let sized = |mut n: usize| {
        let mut out = Vec::new();
        while n > 0x7f {
            out.push(n as u8 | 0x80);
            n >>= 7;
        }
        out.push(n as u8);
        out
    };
    let name = [&sized(SECTION.len()), SECTION.as_bytes()].concat();
    module.push(0);
    module.extend(sized(name.len() + image.len()));
    module.extend(name);
    module.extend(image);
}

fn loader() -> String {
    let page = PAGE.find(PAGE_BEGINS).map_or("", |at| &PAGE[at..]);
    format!("{LOADER}{page}")
}

/// The page of a program, which has a canvas when that draws.
fn index(title: &str, draws: bool) -> String {
    let mut page = INDEX.replace("\n      {{- if .Draws}}", "");
    page = page.replace("\n      {{- end}}", "");
    if !draws {
        page = page.replace("\n      <canvas></canvas>", "");
    }
    page.replace("{{.Title}}", &escaped(title))
}

/// `text` as a page's text.
fn escaped(text: &str) -> String {
    let text = text.replace('&', "&amp;").replace('<', "&lt;");
    let text = text.replace('>', "&gt;").replace('"', "&#34;");
    text.replace('\'', "&#39;")
}

/// The author's files that a folder has as they are.
struct Statics {
    dir: PathBuf,
}

impl Statics {
    /// Those of `folder`, which `--static` names, or else of `web` at the root
    /// of the project of `entry`, or beside `entry` when it is in none. The
    /// latter need not be there.
    fn of(cmd: &str, entry: &Path, folder: Option<&str>) -> Result<Statics, String> {
        if let Some(folder) = folder {
            let dir = whole(Path::new(folder));
            let no = |why| Err(format!("nomi {cmd} --web: --static {folder}{why}"));
            return match dir.metadata() {
                Err(_) => no(": no such folder"),
                Ok(x) if !x.is_dir() => no(" is a file; it takes a folder"),
                Ok(_) => Ok(Statics { dir }),
            };
        }
        let root = projects::root_of(entry, None);
        let beside = entry.parent().unwrap_or(Path::new(""));
        let dir = match root.join(manifest::FILE).is_file() {
            true => root.join("web"),
            false => beside.join("web"),
        };
        Ok(Statics { dir })
    }

    /// The path of each from the folder, in order. None starts with a dot, or
    /// is in a folder that does. A link to a file is one, and a link to a folder
    /// is not looked in.
    fn names(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut dirs = vec![String::new()];
        while let Some(dir) = dirs.pop() {
            let entries = std::fs::read_dir(self.dir.join(&dir));
            for entry in entries.into_iter().flatten().flatten() {
                let Ok(name) = entry.file_name().into_string() else {
                    continue;
                };
                if name.starts_with('.') {
                    continue;
                }
                let is_dir = entry.file_type().is_ok_and(|x| x.is_dir());
                let path = format!("{dir}{name}");
                if is_dir {
                    dirs.push(path + "/");
                } else if entry.path().is_file() {
                    out.push(path);
                }
            }
        }
        out.sort();
        out
    }

    /// Why one of `names` cannot be in the folder.
    fn refuse(&self, names: &[String]) -> Result<(), String> {
        for name in names {
            let shown = shown(&self.dir.join(name));
            if is_written(name) {
                return Err(format!(
                    "{shown}: the build writes {name}, so a static file cannot have that name"
                ));
            }
            if name.starts_with("__nomi/") {
                return Err(format!(
                    "{shown}: __nomi/ is nomi run --web's own, so a static file cannot be in it"
                ));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_loader_is_whole() {
        let text = loader();
        for part in [
            "import { runProgram }",
            "const SECTION =",
            "export async function run(",
        ] {
            assert_eq!(text.matches(part).count(), 1, "{part}");
        }
        assert!(!text.contains("installGo"));
    }

    #[test]
    fn a_page_has_a_canvas_when_its_program_draws() {
        let page = index("a <b> & 'c'", true);
        assert!(page.contains("<title>a &lt;b&gt; &amp; &#39;c&#39;</title>"));
        assert!(page.contains("\n      <canvas></canvas>\n      <noscript>"));
        let page = index("x", false);
        assert!(page.contains("data-nomi-program=\"app.wasm\">\n      <noscript>"));
        assert!(!page.contains("{{"));
    }

    #[test]
    fn a_section_says_how_long_it_is() {
        let mut module = b"\0asm\x01\0\0\0".to_vec();
        add_section(&mut module, &[7; 200]);
        assert_eq!(module[8..11], [0, 0xd3, 0x01]);
        assert_eq!(&module[11..22], b"\x0anomi.image");
        assert_eq!(module.len(), 11 + 0xd3);
    }
}
