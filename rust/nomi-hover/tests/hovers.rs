//! What a hover and the help for a call say over small programs, beside std.
//!
//! The answers for every program of the repository are held to Go's by
//! `nomi-lsp/tests/export`. These say what each kind of place shows.

use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use nomi_check::arena::FileId;
use nomi_check::program::Program;
use nomi_check::source::Sources;
use nomi_hover::help::{help_at, Help};
use nomi_hover::{hover_at, At, Hover};
use nomi_syntax::token::Pos;

fn add_modules(sources: &mut Sources, dir: &Path, module: &str) {
    for entry in fs::read_dir(dir).expect("a directory of std") {
        let path = entry.expect("an entry").path();
        let name = path.file_stem().and_then(|x| x.to_str()).expect("a name");
        let module = format!("{module}/{name}");
        if path.is_dir() {
            if name != "_fixtures" {
                add_modules(sources, &path, &module);
            }
        } else if path.extension().is_some_and(|x| x == "nomi") {
            let text = fs::read_to_string(&path).expect("a module's text");
            sources.add_broken("std", &module, &text);
        }
    }
}

static STD: LazyLock<Sources> = LazyLock::new(|| {
    let mut sources = Sources::default();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../std");
    add_modules(&mut sources, &dir, "std");
    sources
});

struct Checked {
    sources: Sources,
    program: Program,
    file: FileId,
}

/// Checks `text`, which has no error, and no body of std.
fn check(text: &str) -> Checked {
    let of = check_broken(text);
    assert!(of.sources[of.file].errors.is_empty());
    let said = &of.program.diagnostics;
    assert!(said.is_empty(), "the program has an error: {said:?}");
    of
}

fn check_broken(text: &str) -> Checked {
    let mut sources = STD.clone();
    let file = sources.add_broken("", "main", text);
    sources.entry = Some(file);
    let program = nomi_check::check_bodies_of(&sources, |x| &*sources[x].package != "std");
    Checked {
        sources,
        program,
        file,
    }
}

impl Checked {
    /// The byte `more` after the start of the `nth` time `text` is written,
    /// the first being 0.
    fn at(&self, text: &str, nth: usize, more: usize) -> At<'_> {
        let all = &self.sources[self.file].text;
        let (start, _) = all.match_indices(text).nth(nth).expect("the text has it");
        let start = start + more;
        let before = &all[..start];
        let line = before.matches('\n').count() + 1;
        let col = start - before.rfind('\n').map_or(0, |x| x + 1) + 1;
        At {
            program: &self.program,
            sources: &self.sources,
            file: self.file,
            pos: Pos::new(line as u32, col as u32),
        }
    }

    fn hover(&self, text: &str, nth: usize, more: usize) -> Hover {
        let at = self.at(text, nth, more);
        hover_at(at).unwrap_or_else(|| panic!("no hover on {text:?}"))
    }

    /// The hover's text at the `nth` `text` has each of `parts`.
    fn says(&self, (text, nth, more): (&str, usize, usize), parts: &[&str]) {
        let markdown = self.hover(text, nth, more).markdown;
        for part in parts {
            assert!(
                markdown.contains(part),
                "{text:?} has no {part:?}:\n{markdown}"
            );
        }
    }

    fn help(&self, text: &str, nth: usize, more: usize) -> Option<Help> {
        help_at(self.at(text, nth, more))
    }
}

const POINTS: &str = "\
import std::io

/// A place.
struct Point
    /// How far right.
    x: Int
    y: Int = 0

    /// The point `by` further right.
    //! assert Point.moved(Point{x: 1, y: 0}, 2).x == 3
    fn moved(point: Point, by: Int) -> Point
        x = point.x + by
        {..point, x:}
    end
end

enum Shape
    /// A round one.
    Circle(Int)
    Dot
end

fn twice<T>(value: T, change: (T) -> T) -> T
    change(change(value))
end

fn main()
    start = Point{x: 1, y: 2}
    end_ = start |> Point.moved(by: 2)
    grow = fn n: Int, by: Int -> n * by
    size = twice(3, fn n -> grow(n, 2))
    shape = if size > 2 then Shape.Circle(size) else Shape.Dot
    case shape
        Shape.Circle(r) -> io.inspect(r)
        Shape.Dot -> io.inspect(end_.x)
    end
end
";

#[test]
fn the_name_of_each_kind_of_thing() {
    let of = check(POINTS);
    let moved = of.hover("Point.moved(by", 0, 6);
    assert!(moved
        .markdown
        .starts_with("```nomi\nfn moved(point: Point, by: Int) -> Point\n```"));
    assert!(moved.markdown.contains("The point `by` further right."));
    assert_eq!(moved.end.col - moved.start.col, 5);
    of.says(("Point{", 1, 0), &["struct Point", "x: Int", "A place."]);
    of.says(("point.x", 0, 6), &["x: Int", "How far right."]);
    of.says(
        ("Shape.Circle(size)", 0, 6),
        &["Shape.Circle(Int)", "A round one."],
    );
    of.says(("start |>", 0, 0), &["start: Point"]);
    of.says(("size > 2", 0, 0), &["size: Int"]);
    of.says(("change(change", 0, 0), &["change: (T) -> T"]);
    of.says(("std::io", 0, 5), &["module `std::io`"]);
}

#[test]
fn a_word_a_mark_and_a_literal() {
    let of = check(POINTS);
    of.says(("if size", 0, 0), &["Shape"]);
    of.says(("case shape", 0, 0), &["case"]);
    of.says(("|>", 0, 0), &["Point"]);
    of.says(("point.x + by", 0, 8), &["Int"]);
    of.says(("fn n -> grow", 0, 0), &["n: Int"]);
    assert!(hover_at(of.at("\nstruct", 0, 0)).is_none());
}

#[test]
fn the_help_of_a_call() {
    let of = check(POINTS);
    let help = of.help("twice(3, fn", 0, 6).expect("help");
    assert_eq!(
        help.signature.label,
        "fn twice<T>(value: T, change: (T) -> T) -> T"
    );
    assert_eq!(help.active, 0);
    assert_eq!(of.help("twice(3, fn", 0, 9).expect("help").active, 1);
    // A local has no declaration, and the checker knows its type.
    let help = of.help("grow(n, 2)", 0, 8).expect("help");
    assert_eq!(help.active, 1);
    assert_eq!(help.signature.parameters.len(), 2);
    // What a pipe passes takes the first parameter.
    let help = of.help("moved(by: 2)", 0, 10).expect("help");
    assert_eq!(help.active, 1);
    assert_eq!(help.doc, "The point `by` further right.");
    assert!(of.help("start = Point", 0, 0).is_none());
}

/// A text that is being written is cut anywhere, and every place in it can be
/// asked about.
#[test]
fn a_cut_text_has_answers() {
    let mut asked = 0;
    let starts: Vec<usize> = POINTS.char_indices().map(|x| x.0).collect();
    for end in starts.iter().skip(20).step_by(37) {
        let of = check_broken(&POINTS[..*end]);
        for (line, text) in POINTS[..*end].lines().enumerate() {
            for col in 1..=text.len() + 1 {
                let at = At {
                    program: &of.program,
                    sources: &of.sources,
                    file: of.file,
                    pos: Pos::new(line as u32 + 1, col as u32),
                };
                hover_at(at);
                help_at(at);
                asked += 1;
            }
        }
    }
    assert!(asked > 5_000, "{asked}");
}
