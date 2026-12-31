//! The projects that an edit is made in: those of `tests/` with more than one
//! file, and three small ones.

use std::collections::BTreeMap;
use std::process::Command;
use std::sync::LazyLock;

use super::mutate::changed;
use super::random::Random;
use super::{numbered, root, Files, Input, Saved, Value};

/// How large a text is worth an edit.
const MOST_BYTES: usize = 24 << 10;

pub struct Project {
    /// The directory below `tests/`.
    pub name: String,
    /// All of its files, the entry first.
    pub files: Files,
}

/// In the order that Go's tests have them (`fuzzProjects` in
/// `internal/analysis`), which a saved input counts in.
pub static PROJECTS: LazyLock<Vec<Project>> = LazyLock::new(|| {
    let small = |name: &str, text: &str| Project {
        name: name.to_string(),
        files: Files::of(text.as_bytes()).expect("a project is an input"),
    };
    let mut out = vec![small("order", ORDER)];
    out.extend(of_the_repository());
    out.push(small("layered", LAYERED));
    out.push(small("unseen interface", UNSEEN));
    out
});

/// The directories two below `tests/` that have more than one Nomi file, and a
/// `main.nomi` or a test file to start in.
fn of_the_repository() -> Vec<Project> {
    let mut git = Command::new("git");
    git.arg("-C").arg(root());
    let list = git.args(["ls-files", "-z", "tests"]).output();
    let list = String::from_utf8(list.expect("git lists the files").stdout);
    let list = list.expect("names in UTF-8");
    let mut dirs: BTreeMap<(&str, &str), Vec<&str>> = BTreeMap::new();
    for path in list.split_terminator('\0') {
        if let [_, part, name, file] = path.splitn(4, '/').collect::<Vec<_>>()[..] {
            dirs.entry((part, name)).or_default().push(file);
        }
    }
    let project = |((part, name), mut files): ((&str, &str), Vec<&str>)| {
        let is_nomi = |x: &&&str| x.ends_with(".nomi");
        let main = files.iter().position(|x| *x == "main.nomi");
        let entry = main.or_else(|| files.iter().position(|x| x.ends_with("_test.nomi")))?;
        if files.iter().filter(is_nomi).count() < 2 {
            return None;
        }
        files[..=entry].rotate_right(1);
        let name = format!("{part}/{name}");
        let dir = root().join("tests").join(&name);
        // A file that is tracked and deleted is not there to read.
        let read = |x: &str| Some((x.to_string(), std::fs::read(dir.join(x)).ok()?));
        let files = Files(files.into_iter().filter_map(read).collect());
        Some(Project { name, files })
    };
    dirs.into_iter().filter_map(project).collect()
}

impl Project {
    /// The names of its Nomi files without the `.nomi`, in order.
    fn modules(&self) -> Vec<&str> {
        let names = self
            .files
            .0
            .iter()
            .filter_map(|x| x.0.strip_suffix(".nomi"));
        let mut names: Vec<&str> = names.collect();
        names.sort_unstable();
        names
    }

    pub fn text(&self, file: &str) -> &str {
        let of = self.files.0.iter().find(|x| x.0 == file);
        of.map_or("", |x| std::str::from_utf8(&x.1).unwrap_or_default())
    }
}

/// A project of which one file gets a new text, and then a few more
/// ([`Edited::texts`]).
#[derive(Clone)]
pub struct Edited {
    pub project: &'static Project,
    /// The path of the file in the project.
    pub file: String,
    pub text: String,
    /// Whether something else than the editor writes the text, for the target
    /// that has both.
    pub on_disk: Option<bool>,
}

impl Saved for Edited {
    fn of(values: Vec<Value>) -> Option<Edited> {
        let mut values = values.into_iter();
        let (
            Some(Value::Place(_, project)),
            Some(Value::Place(_, module)),
            Some(Value::Text(text)),
        ) = (values.next(), values.next(), values.next())
        else {
            return None;
        };
        let on_disk = match (values.next(), values.next()) {
            (None, _) => None,
            (Some(Value::Flag(on_disk)), None) => Some(on_disk),
            _ => return None,
        };
        let project = PROJECTS.iter().find(|x| x.name == project)?;
        let is_there = project.modules().contains(&&*module);
        is_there.then_some(Edited {
            project,
            file: format!("{module}.nomi"),
            text: String::from_utf8(text).ok()?,
            on_disk,
        })
    }

    fn values(&self) -> Vec<Value> {
        let place = |x: Option<usize>, name: &str| Value::Place(x.unwrap_or_default(), name.into());
        let module = self.file.trim_end_matches(".nomi");
        let modules = self.project.modules();
        let mut out = vec![
            place(
                PROJECTS.iter().position(|x| x.name == self.project.name),
                &self.project.name,
            ),
            place(modules.iter().position(|x| *x == module), module),
            Value::Text(self.text.clone().into_bytes()),
        ];
        out.extend(self.on_disk.map(Value::Flag));
        out
    }

    fn shown(&self) -> String {
        let (project, file) = (&self.project.name, &self.file);
        format!("{file} in {project}:\n{}", numbered(&self.text))
    }
}

impl Edited {
    /// The texts that the file gets, each with what the edit is: the input's,
    /// that without a stretch of it, with a character typed in its place, with a
    /// block of its lines pasted, and the project's own.
    pub fn texts(&self) -> Vec<(&'static str, String)> {
        let mut out = steps(&self.text, &mut of_text(&self.text));
        out.push(("the first text again", self.project.text(&self.file).into()));
        out
    }
}

/// Choices that follow from a text.
pub fn of_text(text: &str) -> Random {
    let mix = |hash: u64, byte: u8| (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
    Random::new(text.bytes().fold(0xcbf2_9ce4_8422_2325, mix))
}

/// A place in `text` between two characters.
pub fn place(text: &str, random: &mut Random) -> usize {
    text.floor_char_boundary(random.below(text.len() + 1))
}

/// `text`, and what comes of three edits of it.
pub fn steps(text: &str, random: &mut Random) -> Vec<(&'static str, String)> {
    let mut out = vec![("the text", text.to_string())];
    if text.is_empty() {
        return out;
    }
    let (one, other) = (place(text, random), place(text, random));
    let (before, after) = (&text[..one.min(other)], &text[one.max(other)..]);
    out.push(("a stretch deleted", format!("{before}{after}")));
    out.push(("a character typed", format!("{before}.{after}")));
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let first = random.below(lines.len());
    let end = (first + 1 + random.below(8)).min(lines.len());
    let to = random.below(lines.len());
    let (before, block) = (lines[..to].concat(), lines[first..end].concat());
    let after = lines[to..].concat();
    out.push(("a block pasted", format!("{before}{block}{after}")));
    out
}

/// The input of the number `n`: a file of a project with one to four changes,
/// or with none.
pub fn edited(n: u64) -> Input<Edited> {
    let mut random = Random::new(n);
    let project = random.pick(&PROJECTS);
    let modules = project.modules();
    let module = random.pick(&modules);
    let file = format!("{module}.nomi");
    let own = project.text(&file);
    let mut text = match random.below(4) {
        0 => own.to_string(),
        _ => changed(own, &mut random),
    };
    text.truncate(text.floor_char_boundary(MOST_BYTES));
    Input {
        name: format!("{n}, an edit of {} in {file}", project.name),
        text: Edited {
            project,
            file,
            text,
            on_disk: None,
        },
    }
}

/// Files that import one another in a ring, a `boot` that they all read, and an
/// impl that is written twice.
const ORDER: &str = r#"// FILE: main.nomi
import
    std::io
    shapes.{Shape, Circle}
    report
    settings.Settings
end

pub fn greeting() -> String
    "hello"
end

pub fn boot(_startup: Startup) -> Result<Settings, String>
    Ok(Settings{name: "app", tag: "root"})
end

fn main()
    io.print(report.describe(Circle{radius: shapes.unit}))
    io.print(report.title())
end
// FILE: report.nomi
import
    main
    shapes.{Shape, Circle}
    settings.Settings
end

pub once base = Iter.count(main.greeting())

pub struct Labeled
    circle: Circle
end

derive Display for Labeled

impl Shape for Circle
    fn area(value: Circle) -> Int
        value.radius
    end
end

pub fn describe(shape: Shape) -> String
    "area ${Shape.area(shape)}"
end

pub fn title() -> String
    Settings.tag
end

test "area"
    assert Shape.area(Circle{radius: 1}) > 0
end
// FILE: settings.nomi
import main

pub struct Settings
    name: String

    tag: String
end

pub fn default_tag() -> String
    main.greeting()
end
// FILE: shapes.nomi
import
    report
    settings.Settings
end

pub interface Shape
    fn area(value: self) -> Int
end

pub struct Circle
    radius: Int
end

impl Shape for Circle
    fn area(value: Circle) -> Int
        value.radius + Iter.count(Settings.tag)
    end
end

pub once unit = report.base * 2
"#;

/// Files that import one another in layers, so that an edit of one does not reach
/// every other.
const LAYERED: &str = r#"// FILE: main.nomi
import
    std::io
    model
    view
    util
    palette
end

fn main()
    item = model.make("anvil", model.default_weight)
    io.print(view.show(item))
    io.print(NonEmptyList.first(model.sizes))
    io.print("${util.clamp(-1)} ${model.heavy?(item)} ${palette.name()}")
end
// FILE: model.nomi
import util

pub struct Item
    name: String
    weight: Int
end

pub fn make(name: String, weight: Int) -> Item
    Item{name:, weight: util.clamp(weight)}
end

pub fn heavy?(item: Item) -> Bool
    item.weight > 10
end

pub once default_weight = util.clamp(3)

pub once label = "weight ${default_weight}"

pub once sizes = ["s", "m"]
// FILE: palette.nomi
pub fn name() -> String
    "red"
end

pub fn unused(n: Int) -> Int
    n
end
// FILE: util.nomi
pub fn clamp(n: Int) -> Int
    if n < 0 then 0 else n
end

pub struct Span
    from: Int
    to: Int
end
// FILE: view.nomi
import
    model.Item
    util
end

pub fn show(item: Item) -> String
    "${item.name}: ${util.clamp(item.weight)}"
end
"#;

/// A file, `lib`, that sees an impl which `other` has of the `Sized` of `iface`,
/// imports neither, and has a `Sized` of its own.
const UNSEEN: &str = r#"// FILE: main.nomi
import
    iface.{Sized}
    lib
    other
    shape.{Box}
    util
end

fn main()
    dbg lib.count() + util.one()
    dbg Sized.len(Box{n: 1})
end
// FILE: iface.nomi
pub interface Sized
    fn len(value: self) -> Int
end
// FILE: lib.nomi
import shape.{Box}

interface Sized
    fn size(value: self) -> Int
end

impl Sized for Box
    fn size(b: Box) -> Int
        b.n
    end
end

pub fn count() -> Int
    Box.size(Box{n: 2})
end
// FILE: other.nomi
import
    iface.{Sized}
    shape.{Box}
end

impl Sized for Box
    fn len(b: Box) -> Int
        b.n
    end
end
// FILE: shape.nomi
pub struct Box
    n: Int
end
// FILE: util.nomi
pub fn one() -> Int
    1
end
"#;
