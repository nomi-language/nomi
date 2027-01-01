use std::path::PathBuf;

use super::*;

const UP: &str = "\x1b[A";
const DOWN: &str = "\x1b[B";
const LEFT: &str = "\x1b[D";

/// A history file of the test's own, which is gone when this is.
struct Kept(PathBuf);

impl Kept {
    fn of(name: &str, text: &str) -> Kept {
        let name = format!("nomi-history-{}-{name}", std::process::id());
        let path = std::env::temp_dir().join(name);
        std::fs::write(&path, text).unwrap();
        Kept(path)
    }

    fn editor(&self) -> Editor {
        Editor::new(History::open(self.0.clone()))
    }

    fn text(&self) -> String {
        std::fs::read_to_string(&self.0).unwrap()
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// A terminal that shows what it is told to, as far as the editor tells it.
struct Drawn {
    columns: usize,
    rows: Vec<Vec<char>>,
    row: usize,
    /// One past the last column when the row is full.
    column: usize,
    bells: usize,
    suspended: usize,
    /// The rows and the cursor before the last key.
    before: (Vec<String>, (usize, usize)),
}

impl Drawn {
    fn new(columns: usize) -> Drawn {
        Drawn {
            columns,
            rows: vec![Vec::new()],
            row: 0,
            column: 0,
            bells: 0,
            suspended: 0,
            before: Default::default(),
        }
    }

    fn shown(&self) -> Vec<String> {
        let rows = self.rows.iter().map(|x| x.iter().filter(|c| **c != '\0'));
        rows.map(|x| x.collect::<String>()).collect()
    }

    fn put(&mut self, c: char) {
        let width = nomi_host::display_width(&c.to_string());
        if self.column + width > self.columns {
            (self.row, self.column) = (self.row + 1, 0);
        }
        self.rows
            .resize(self.rows.len().max(self.row + 1), Vec::new());
        let row = &mut self.rows[self.row];
        row.resize(row.len().max(self.column + width), ' ');
        row[self.column] = c;
        // The second column of a wide character is that character's.
        row[self.column + 1..self.column + width].fill('\0');
        self.column += width;
    }
}

impl Terminal for Drawn {
    fn write(&mut self, octets: &[u8]) {
        self.before = (self.shown(), (self.row, self.column));
        let text = std::str::from_utf8(octets).unwrap();
        let mut chars = text.chars();
        while let Some(c) = chars.next() {
            match c {
                '\r' => self.column = 0,
                '\n' => {
                    (self.row, self.column) = (self.row + 1, 0);
                    self.rows
                        .resize(self.rows.len().max(self.row + 1), Vec::new());
                }
                '\x08' => self.column -= 1,
                '\x07' => self.bells += 1,
                '\x1b' => {
                    assert_eq!(chars.next(), Some('['));
                    let mut count = String::new();
                    let letter = loop {
                        match chars.next().unwrap() {
                            c if c.is_ascii_digit() => count.push(c),
                            c => break c,
                        }
                    };
                    let count: usize = count.parse().unwrap_or(1);
                    match letter {
                        'A' => self.row -= count,
                        'C' => self.column += count,
                        'H' => (self.row, self.column) = (0, 0),
                        'J' => {
                            self.rows.truncate(self.row + 1);
                            self.rows[self.row].truncate(self.column);
                        }
                        'm' => {}
                        other => panic!("ESC [ {other}"),
                    }
                }
                c => self.put(c),
            }
        }
    }

    fn columns(&self) -> usize {
        self.columns
    }

    fn suspend(&mut self) {
        self.suspended += 1;
    }
}

/// The lines that `typed` enters, up to the one that ends the REPL.
fn lines(editor: &mut Editor, typed: &str) -> (Vec<String>, Line, Drawn) {
    let mut typed = typed.as_bytes();
    let mut drawn = Drawn::new(80);
    let mut entered = Vec::new();
    loop {
        match editor.read(">> ", &mut typed, &mut drawn) {
            Line::Entered(line) => entered.push(line),
            other => return (entered, other, drawn),
        }
    }
}

/// What a line comes to that is typed with no history.
fn typed(keys: &str) -> String {
    let kept = Kept::of(&format!("typed-{:x}", hash(keys)), "");
    let (entered, _, _) = lines(&mut kept.editor(), &format!("{keys}\r"));
    entered.concat()
}

fn hash(text: &str) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

#[test]
fn keys_edit_the_line() {
    for (keys, wanted) in [
        ("abc", "abc"),
        ("né 漢", "né 漢"),
        ("ac\x1b[Db", "abc"),
        ("ac\x1bODb\x1bOCd", "abcd"),
        ("bc\x01a\x05d", "abcd"),
        ("bc\x1b[Ha\x1b[Fd", "abcd"),
        ("ab\x02\x02\x06x", "axb"),
        ("abx\x7fc\x08d", "abd"),
        ("abc\x01\x7f", "abc"),
        ("abc\x01\x04", "bc"),
        ("abc\x1b[D\x1b[3~", "ab"),
        ("abc\x04", "abc"),
        ("one two.three\x1bbx", "one two.xthree"),
        ("one two.three\x1bb\x1bb\x1bfx", "one two.xthree"),
        ("one two\x01\x1bf\x1bfx", "one twox"),
        ("one two\x01\x1b[1;5Cx", "oxne two"),
        ("one two\x17x", "one x"),
        ("one two\x17\x17x", "x"),
        ("one two\x01\x1bf\x02\x17\x19", "one two"),
        ("one two\x1b\x7f\x19\x19", "one twotwo"),
        ("one two three\x01\x1bd", " two three"),
        ("one two three\x01\x1bd\x1bd\x05\x19", " three two"),
        ("one two\x1bb\x0b\x01\x19", "twoone "),
        ("one two\x1bb\x15\x05\x19", "twoone "),
        ("abc\x14", "acb"),
        ("abc\x01\x14", "bac"),
        ("a\x01\x14b", "ab"),
        ("ab\x1b[5~\x1b[20;3~c", "abc"),
        ("ab\x09\x0f\x1b\x1b[Dc", "acb"),
        ("one two\x01\x1bf\x02\x17x", "x two"),
    ] {
        assert_eq!(typed(keys), wanted, "{keys:?}");
    }
}

#[test]
fn lines_of_the_history_are_shown_and_edited() {
    let kept = Kept::of("shown", "one\ntwo\n");
    for (keys, wanted) in [
        (format!("{UP}\r"), vec!["two"]),
        (format!("{UP}{UP}{UP}\r"), vec!["one"]),
        (format!("ab{UP}{DOWN}{DOWN}c\r"), vec!["abc"]),
        ("\x10\x10\x0e\r".to_owned(), vec!["two"]),
        // An edit stays until a line is entered, and then is undone.
        (format!("{UP}x{UP}y{DOWN}\r{UP}{UP}\r"), vec!["twox", "two"]),
        (format!("three\r{UP}{UP}\r"), vec!["three", "two"]),
    ] {
        std::fs::write(&kept.0, "one\ntwo\n").unwrap();
        let (entered, end, _) = lines(&mut kept.editor(), &format!("{keys}\x04"));
        assert_eq!((entered, end), (own(&wanted), Line::End), "{keys:?}");
    }
}

fn own(lines: &[&str]) -> Vec<String> {
    lines.iter().map(|x| x.to_string()).collect()
}

#[test]
fn the_file_has_a_line_for_each_that_was_entered() {
    let kept = Kept::of("file", "  one \n\ntwo\nhalf");
    // Not an empty one, one that is the last again, or one that was given up.
    let (_, end, _) = lines(&mut kept.editor(), "three\r\rthree\r one\rno\x03");
    assert_eq!(end, Line::Interrupted);
    assert_eq!(kept.text(), "  one \n\ntwo\nhalfthree\n one\n");
}

#[test]
fn an_earlier_line_that_a_search_found_is_kept_as_what_ran() {
    let kept = Kept::of("found", "one\ntwo\n");
    let (entered, _, _) = lines(&mut kept.editor(), "\x12on\r\x12on\x05\r");
    assert_eq!(entered, ["one", "one"]);
    assert_eq!(kept.text(), "one\ntwo\none\n");
}

#[test]
fn the_file_is_written_again_when_it_is_too_long() {
    let of = |from: usize, to: usize| (from..to).map(|i| format!("{i}\n")).collect::<String>();
    let kept = Kept::of("long", &of(0, 500));
    kept.editor();
    assert_eq!(kept.text(), of(0, 500));
    std::fs::write(&kept.0, of(0, 501)).unwrap();
    let mut editor = kept.editor();
    assert_eq!(kept.text(), of(1, 501));
    lines(&mut editor, "last\r");
    assert_eq!(kept.text(), of(1, 501) + "last\n");
}

#[test]
fn a_missing_file_is_made_and_one_that_cannot_be_is_no_error() {
    let kept = Kept::of("missing", "");
    std::fs::remove_file(&kept.0).unwrap();
    lines(&mut kept.editor(), "one\r");
    assert_eq!(kept.text(), "one\n");
    let mut editor = Editor::new(History::open(kept.0.join("below")));
    let (entered, _, _) = lines(&mut editor, &format!("one\r{UP}\r"));
    assert_eq!(entered, ["one", "one"]);
}

#[test]
fn the_history_is_searched() {
    let kept = Kept::of("searched", "");
    for (keys, wanted) in [
        ("\x12an\r", "Banana and"),
        ("\x12ana\r", "Banana and"),
        ("\x12an\x12\x12\x12\x12\r", "an apple"),
        ("\x12an\x12\x12\x12\x12\x12\r", "an apple"),
        // A key that is none of the search's goes on in what was found, with
        // the cursor where that starts.
        ("\x12app\x01x\r", "xan apple"),
        ("\x12app\x1b[Dx\r", "anx apple"),
        ("\x12applx\x7f\r", "an apple"),
        ("\x12app\x13\x13\r", "an apple"),
        ("ab\x12app\x07c\r", "abc"),
        ("ab\x12app\x03c\r", "abc"),
        ("\x12zz\r", ""),
    ] {
        std::fs::write(&kept.0, "an apple\nplum\nBanana and\n").unwrap();
        let (entered, _, _) = lines(&mut kept.editor(), keys);
        assert_eq!(entered, [wanted], "{keys:?}");
    }
}

#[test]
fn the_input_ends() {
    let kept = Kept::of("ends", "");
    for (keys, entered, end, last) in [
        ("\x04", vec![], Line::End, ">> exit"),
        ("ab\x03", vec![], Line::Interrupted, ">> ab^C"),
        ("", vec![], Line::End, ">> exit"),
        // What is there when the input ends is a line.
        ("ab", vec!["ab"], Line::End, ">> exit"),
        ("ab\x1b[D\x03c", vec![], Line::Interrupted, ">> ab^C"),
        // The Delete key ends nothing.
        ("\x1b[3~ab\r", vec!["ab"], Line::End, ">> exit"),
    ] {
        let (did, ended, drawn) = lines(&mut kept.editor(), keys);
        assert_eq!((did, ended), (own(&entered), end), "{keys:?}");
        let rows = drawn.shown();
        assert_eq!(rows[rows.len() - 2..], [last, ""], "{keys:?}");
    }
}

#[test]
fn a_key_that_does_nothing_rings() {
    for (keys, bells) in [
        ("a\x09", 1),
        ("\x7f", 1),
        ("a\x04", 1),
        ("a\x1b[3~", 1),
        ("\x1b[3~", 1),
        (UP, 1),
        (DOWN, 1),
        ("a\x1b[D", 0),
    ] {
        let kept = Kept::of("rings", "");
        let (_, _, drawn) = lines(&mut kept.editor(), keys);
        assert_eq!(drawn.bells, bells, "{keys:?}");
    }
}

#[test]
fn ctrl_z_stops_the_process_and_the_line_goes_on() {
    let kept = Kept::of("stops", "");
    let (entered, _, drawn) = lines(&mut kept.editor(), "ab\x1ac\r");
    assert_eq!((entered, drawn.suspended), (own(&["abc"]), 1));
}

/// The rows after each key of `keys`, and where the cursor is.
fn drawn(columns: usize, history: &str, keys: &str) -> (Vec<String>, (usize, usize)) {
    let kept = Kept::of(&format!("drawn-{:x}", hash(keys)), history);
    let mut drawn = Drawn::new(columns);
    // The input's end draws the line once more.
    kept.editor().read(">> ", &mut keys.as_bytes(), &mut drawn);
    drawn.before
}

#[test]
fn the_line_is_drawn_over_its_rows() {
    for (keys, rows, cursor) in [
        ("", vec![">> "], (0, 3)),
        ("abc\x1b[D", vec![">> abc"], (0, 5)),
        // A full row, and what is left of one that was longer.
        ("abcdefg", vec![">> abcdefg", " "], (1, 0)),
        ("abcdefghi\x01", vec![">> abcdefg", "hi"], (0, 3)),
        ("abcdefghi\x02\x02", vec![">> abcdefg", "hi"], (1, 0)),
        ("abcdefghi\x02\x02\x02", vec![">> abcdefg", "hi"], (0, 9)),
        ("abcdefghi\x15xy", vec![">> xy"], (0, 5)),
        // A character of two columns does not stand on two rows.
        ("abcdef漢字\x02", vec![">> abcdef", "漢字"], (1, 2)),
        ("漢字\x02", vec![">> 漢字"], (0, 5)),
        ("a\x0c", vec![">> a"], (0, 4)),
        ("\x12ne", vec![">> one", "bck-i-sear", "ch: ne"], (0, 4)),
        (
            "\x12nez",
            vec![">> one", "failing bc", "k-i-search", ": nez"],
            (0, 4),
        ),
        ("\x12ne\x01", vec![">> one"], (0, 3)),
    ] {
        assert_eq!(drawn(10, "one\n", keys), (own(&rows), cursor), "{keys:?}");
    }
    let of_a_tab = drawn(10, "a\tb\n", UP);
    assert_eq!(of_a_tab, (own(&[">> a    b"]), (0, 9)));
}

#[test]
fn a_terminal_of_no_known_width_has_one_row() {
    let long = "a".repeat(200);
    let (rows, cursor) = {
        let kept = Kept::of("wide", "");
        let mut drawn = Drawn::new(1000);
        struct Unknown<'a>(&'a mut Drawn);
        impl Terminal for Unknown<'_> {
            fn write(&mut self, octets: &[u8]) {
                self.0.write(octets);
            }
            fn columns(&self) -> usize {
                0
            }
            fn suspend(&mut self) {}
        }
        let keys = format!("{long}{LEFT}\x03");
        kept.editor()
            .read(">> ", &mut keys.as_bytes(), &mut Unknown(&mut drawn));
        drawn.before
    };
    assert_eq!((rows, cursor), (vec![format!(">> {long}")], (0, 202)));
}
