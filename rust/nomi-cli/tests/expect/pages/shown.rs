//! What a block shows, as its page has it before a reader runs it: what it
//! prints with the report of its tests, or why it fails, and then what its
//! program draws or plays.
//!
//! The section of a program that draws, on a screen that hands out so many
//! ticks at which nothing is held and then closes ([`TICKS`]):
//!
//! ```text
//! first frame:
//! Stage{width: 400, height: 300}
//! Circle{radius: 10.0, ...}
//! later frame:             a program that still runs at the last tick
//! ...
//! sounds:                  each sound that starts, with its tick
//! tick 0: Playing{...}
//! reads input              a game
//! ```
//!
//! That of a program that plays one sound alone is `sound:` and the sound. The
//! site's build tells the kinds of block apart by these lines
//! (`tour/src/lib/rehype-shiki.mjs`).

use std::collections::BTreeSet;
use std::path::Path;

use nomi_regex::Regex;
use nomi_web::block::{clean, sections, Block as Files};
use nomi_web::run::{self, Ready};
use nomi_web::screen::{Seen, TICKS};

use super::rules::{files_of, matches};
use super::{Block, ERROR, MANUAL, PREDICT, READ_ONLY};
use crate::records::Record;

const FIRST: &str = "first frame:";
const LATER: &str = "later frame:";
const SOUNDS: &str = "sounds:";
const READS_INPUT: &str = "reads input";
const SOUND: &str = "sound:";

/// The first line of an error of the compiler's. The page tells it from the
/// output of a run by the same pattern (`COMPILE_ERROR` in tour-client.mjs).
pub const COMPILE_ERROR: &str = r"^[^\s:]+\.nomi:\d+:\d+: ";

/// The last line of a process that ended with a status, below its message.
const EXIT_STATUS: &str = r"^exit status \d+$";

pub fn has(pattern: &str, text: &str) -> bool {
    Regex::compile(pattern).is_ok_and(|x| x.contained_in(text))
}

/// Runs the blocks of a page in a directory of their own, one at a time.
pub struct Runner<'r> {
    pub root: &'r Path,
}

/// What a block's program is: one that runs, or what the compiler says of it.
type Compiled = Result<Ready, String>;

impl Runner<'_> {
    /// Compiles a block. It is an error when a part of it is not lowered.
    pub fn compile(&self, source: &str) -> Result<Compiled, String> {
        let is_alone = sections(source).is_empty();
        match Files::read(source) {
            Ok(files) => self.compile_files(files, is_alone),
            Err(why) => Ok(Err(why)),
        }
    }

    fn compile_files(&self, files: Files, is_alone: bool) -> Result<Compiled, String> {
        let ready = Ready::of_block(self.root, files, is_alone);
        if let Ok(ready) = &ready {
            let missing = ready.programs().iter().flat_map(|x| &x.missing);
            let missing: Vec<&str> = missing.map(|x| &x.message[..]).collect();
            if !missing.is_empty() {
                return Err(format!("it is not all lowered: {}", missing.join("; ")));
            }
        }
        Ok(ready)
    }

    /// Whether a source compiles, and else why not.
    pub fn compiles(&self, source: &str) -> Result<(), String> {
        let ready = self.compile(source)?;
        ready.map(drop).map_err(|why| not_compiled(&why))
    }

    /// What a block that is no lesson shows, once it is found to do what its
    /// words say.
    pub fn shown(&self, block: &Block) -> Result<String, String> {
        if block.only_compiles() {
            return self.compiles(&block.fence.text).map(|()| String::new());
        }
        let mut printed = String::new();
        let mut source = block.fence.text.clone();
        let mut read = BTreeSet::new();
        for (package, name) in block.tools() {
            let (mut ran, by_it) = run::tool(self.root, &source, package, name);
            read.extend(by_it);
            printed += ran["output"].as_str().unwrap_or_default();
            let why = ran["error"].as_str().unwrap_or_default();
            if !why.is_empty() {
                return failing(block, joined(&printed, why), why);
            }
            if let serde_json::Value::String(written) = ran["source"].take() {
                source = written;
            }
            // The page shows the block's files until it is run. Those that a
            // tool of the site's writes are to be the ones that it holds.
            let files = Files::read(&source)?;
            let of_site = format!("{}/{package}/", nomi_web::packages::DIR);
            if source != block.fence.text && files.files.keys().any(|x| x.starts_with(&of_site)) {
                return Err(format!(
                    "{package}/{name} writes other files than the block holds:\n{source}"
                ));
            }
        }
        let is_alone = sections(&source).is_empty();
        let ready = match Files::read(&source) {
            Ok(files) => self.compile_files(files, is_alone)?,
            Err(why) => Err(why),
        };
        let shown = self.shown_of(block, &printed, &ready)?;
        if let Ok(ready) = &ready {
            read.extend(ready.read());
            marked_as_read(block, &source, &read)?;
        }
        let waits = [MANUAL, PREDICT].into_iter().find(|x| block.has(x));
        match waits {
            Some(word) if shown.is_empty() => Err(format!(
                "it shows nothing, and the page of a {word} block shows its record when a reader asks"
            )),
            _ => Ok(shown),
        }
    }

    fn shown_of(&self, block: &Block, printed: &str, ready: &Compiled) -> Result<String, String> {
        let is_error = block.has(ERROR);
        let ready = match ready {
            Ok(ready) => ready,
            Err(why) if !is_error => return Err(not_compiled(why)),
            Err(why) if !has(COMPILE_ERROR, why) => {
                return Err(format!(
                    "the page would not know what it shows for an error of the compiler's, since its first line names no place:\n{why}"
                ))
            }
            Err(why) => return Ok(joined(printed, why)),
        };
        let (mut output, stopped, recorder) = ready.run();
        let seen = recorder.take();
        if let Some(why) = stopped {
            let output = String::from_utf8_lossy(&output);
            return failing(block, joined(&format!("{printed}{output}"), &why), &why);
        }
        if is_error {
            return Err("it runs to its end, and it is an error block".to_string());
        }
        if seen.later.is_some() {
            // The page of an animation shows what is written at a tick with the
            // tick's frame, and this is at the first.
            output.truncate(seen.written);
        }
        let mut late = Vec::new();
        let (report, passed) = ready.tests(&mut late)?;
        if !passed {
            return Err(format!("its tests do not pass:\n{report}"));
        }
        let output = [output, late].concat();
        let mut shown = format!("{printed}{}", String::from_utf8_lossy(&output));
        if !report.is_empty() {
            shown += &report;
            shown.push('\n');
        }
        let shown = drawn(block, ready, &seen, shown)?;
        is_whole(shown)
    }
}

fn not_compiled(why: &str) -> String {
    format!("it does not compile:\n{why}")
}

/// `output`, and why it ended there on the line below.
pub fn joined(output: &str, why: &str) -> String {
    match output {
        "" => why.to_string(),
        _ if output.ends_with('\n') => format!("{output}{why}"),
        _ => format!("{output}\n{why}"),
    }
}

/// What a run shows that failed, `why`, as its block is to.
fn failing(block: &Block, shown: String, why: &str) -> Result<String, String> {
    if !block.has(ERROR) {
        return Err(format!("it fails, and it is no error block:\n{shown}"));
    }
    if told_apart(&shown) != why {
        return Err(format!(
            "the page takes the end of its record for why it failed, {:?}, which is {why:?}",
            told_apart(&shown)
        ));
    }
    is_whole(shown)
}

/// What the page takes for the failure in a record (`showRecorded` in
/// tour-client.mjs): all of an error of the compiler's, and else the last line,
/// or the last two of a process that ended with a status.
fn told_apart(shown: &str) -> &str {
    let shown = shown.trim_end_matches('\n');
    if has(COMPILE_ERROR, shown) {
        return shown;
    }
    let (before, last) = shown.rsplit_once('\n').unwrap_or(("", shown));
    match has(EXIT_STATUS, last) && !before.is_empty() {
        true => &shown[before.rfind('\n').map_or(0, |x| x + 1)..],
        false => last,
    }
}

/// `shown`, when no line of it says that the engine could not run it all.
fn is_whole(shown: String) -> Result<String, String> {
    let record = Record {
        program: None,
        exit: 0,
        cases: 0,
        transcript: shown,
    };
    match record.gap() {
        Some(why) => Err(why.to_string()),
        None => Ok(record.transcript),
    }
}

/// `shown` with the section of what the program drew or played. The page gives
/// a block a picture, a sound or neither.
pub fn drawn(block: &Block, ready: &Ready, seen: &Seen, shown: String) -> Result<String, String> {
    let (draws, plays) = ready.presents();
    let prints = |line: &str| shown.lines().any(|x| x == line);
    if draws && plays {
        return Err("it draws, and it plays a sound alone".to_string());
    }
    if !draws && prints(FIRST) || !plays && prints(SOUND) {
        return Err("it prints a line that opens a section of its record".to_string());
    }
    if draws && (block.has(MANUAL) || block.tools().next().is_some()) {
        return Err("it draws, and a picture has a button of its own".to_string());
    }
    if plays {
        let sound = seen.played.as_ref().ok_or("its run plays no sound")?;
        return Ok(joined(&shown, &format!("{SOUND}\n{sound}")));
    }
    if !draws {
        return Ok(shown);
    }
    let mut section = frames(seen);
    let started = started(seen);
    if !started.is_empty() {
        section += &format!("{SOUNDS}\n{started}");
    }
    if ready.main().reads_input {
        section += &format!("{READS_INPUT}\n");
    }
    Ok(joined(&shown, &section))
}

/// The first frame, and the one at the last tick.
pub fn frames(seen: &Seen) -> String {
    let first = seen.first.as_deref().unwrap_or_default();
    let later = seen.later.as_ref();
    let later = later.map_or(String::new(), |x| format!("{LATER}\n{x}"));
    format!("{FIRST}\n{first}{later}")
}

/// A record, by its sections.
#[derive(Default)]
pub struct Recorded<'r> {
    /// The lines before them: the output, and the report of the tests.
    pub printed: &'r [&'r str],
    pub first: &'r [&'r str],
    pub later: &'r [&'r str],
    /// Whether it has a picture or a sound.
    pub is_presented: bool,
}

/// The sections of the lines of a record.
pub fn recorded<'r>(lines: &'r [&'r str]) -> Recorded<'r> {
    let before = |lines: &'r [&'r str], heads: &[&str]| {
        let at = lines.iter().position(|x| heads.contains(x));
        lines.split_at(at.unwrap_or(lines.len()))
    };
    let (printed, sections) = before(lines, &[FIRST, SOUND]);
    let Some((head, sections)) = sections.split_first() else {
        let printed = lines;
        return Recorded {
            printed,
            ..Recorded::default()
        };
    };
    let (frames, _) = match *head {
        FIRST => before(sections, &[SOUNDS, READS_INPUT]),
        _ => Default::default(),
    };
    let (first, later) = before(frames, &[LATER]);
    Recorded {
        printed,
        first,
        later: later.get(1..).unwrap_or_default(),
        is_presented: true,
    }
}

/// Each sound that did not sound when the program last said what does, with the
/// tick (`sounds.say` in internal/stdcanvas, and `Sounds` in frame.mjs).
fn started(seen: &Seen) -> String {
    let mut out = String::new();
    let mut before: Vec<&str> = Vec::new();
    for (tick, sounding) in &seen.sounding {
        let mut ended = before;
        for sound in sounding.lines() {
            match ended.iter().position(|x| *x == sound) {
                Some(i) => drop(ended.remove(i)),
                None => out += &format!("tick {}: {sound}\n", tick.min(&TICKS)),
            }
        }
        before = sounding.lines().collect();
    }
    out
}

/// Whether a file of a block is one that its program may read as it runs. The
/// compiler reads the others.
fn is_data(name: &str) -> bool {
    !name.ends_with(".nomi") && !name.ends_with(".toml")
}

/// Holds each data file of `source`, the block after its tools, to its word: a
/// reader can edit one where an edit can change what the block shows. So one
/// that is in `read`, whose contents the block's programs read, is not marked,
/// and any other is.
fn marked_as_read(block: &Block, source: &str, read: &BTreeSet<String>) -> Result<(), String> {
    for name in files_of(source).into_iter().filter(|x| is_data(x)) {
        let is_marked = block.all_of(READ_ONLY).any(|x| matches(x, name));
        match (is_marked, read.contains(&clean(name))) {
            (true, true) => {
                return Err(format!(
                    "{name} is marked {READ_ONLY}, and the block reads it"
                ))
            }
            (false, false) => {
                return Err(format!(
                    "{name} can be edited, and the block does not read it: it is {READ_ONLY}{name}"
                ))
            }
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::Page;
    use super::*;
    use crate::tour::in_a_directory;

    /// What the one block of `words` and `code` shows.
    fn shown(words: &str, code: &str) -> Result<String, String> {
        let page = format!("```nomi-run {words}\n{code}\n```\n");
        in_a_directory(|root| Runner { root }.shown(&Page::read(&page).blocks[0]))
    }

    fn drawing(what: &str) -> String {
        format!("import\n    std::canvas\n    std::picture\nend\n\nfn main()\n    {what}\nend")
    }

    fn circle(radius: &str) -> String {
        let paint = "Some(Paint{red: 0, green: 0, blue: 0})";
        format!("Circle{{radius: {radius}, fill: {paint}, outline: None}}\n")
    }

    const STAGE: &str = "Stage{width: 400, height: 300}\n";

    #[track_caller]
    fn refused(words: &str, code: &str, expect: &str) {
        let shown = shown(words, code);
        assert!(
            shown.as_ref().is_err_and(|x| x.contains(expect)),
            "{shown:?}"
        );
    }

    #[test]
    fn a_block_fails_as_its_words_say() {
        let stops = "import std::io\n\nfn main()\n    io.print(\"a\")\n    todo\nend";
        let runs = "fn main()\n    dbg 1\nend";
        let text = shown("error", stops).unwrap();
        assert!(
            text.starts_with("a\n") && text.lines().count() == 2,
            "{text}"
        );
        refused("", stops, "it is no error block");
        refused("error", runs, "it is an error block");
        assert_eq!(shown("", runs).unwrap(), "dbg line 2: 1 = 1\n");
        assert_eq!(shown("no-run", runs).unwrap(), "");
        let wrong = "fn main()\n    dbg nope\nend";
        assert!(shown("error", wrong)
            .unwrap()
            .starts_with("main.nomi:2:9: "));
        refused("", wrong, "it does not compile");
        refused("no-run", wrong, "it does not compile");
        refused("predict", "fn main()\nend", "it shows nothing");
        let test = "test \"two\"\n    assert 1 + 1 == 3\nend";
        refused("", test, "its tests do not pass");
    }

    #[test]
    fn a_failure_is_told_from_what_is_printed() {
        assert_eq!(told_apart("a\nb\n"), "b");
        assert_eq!(told_apart("a\nb\nexit status 3"), "b\nexit status 3");
        assert_eq!(told_apart("exit status 3"), "exit status 3");
        assert_eq!(told_apart("a.nomi:1:2: b\nc"), "a.nomi:1:2: b\nc");
    }

    #[test]
    fn a_data_file_is_read_or_marked() {
        let code = |main: &str| {
            format!("// FILE: main.nomi\nimport std::fs\n\nfn main()\n    {main}\nend\n\n// FILE: a.txt\nabc")
        };
        let reads = code("dbg fs.read_text(\"a.txt\")");
        let looks = code("dbg fs.exists(\"a.txt\")");
        assert!(shown("", &reads).unwrap().contains("abc"));
        assert!(shown("read-only:a.txt", &looks).is_ok());
        refused("read-only:a.txt", &reads, "the block reads it");
        refused("", &looks, "the block does not read it");
        // What it reads need not be in what it shows.
        let sizes = code("fs.read_text(\"a.txt\") |> Result.map(fn _ -> 1) |> dbg");
        assert!(!shown("", &sizes).unwrap().contains("abc"));
        refused("read-only:a.txt", &sizes, "the block reads it");
        let missing = code("fs.read_text(\"b.txt\") |> Result.map(fn _ -> 1) |> dbg");
        refused("", &missing, "the block does not read it");
    }

    #[test]
    fn a_file_that_the_compiler_reads_is_read() {
        let code = |pattern: &str| {
            format!("// FILE: main.nomi\nimport\n    std::embed.Files\nend\n\nembed site `{pattern}`\n\nfn main()\n    dbg Files.paths(site)\nend\n\n// FILE: a/b.txt\nabc\n\n// FILE: a/c.txt\nabc")
        };
        assert!(!shown("", &code("a")).unwrap().contains("abc"));
        refused("read-only:a/c.txt", &code("a"), "the block reads it");
        refused("", &code("a/b.txt"), "a/c.txt can be edited");
        assert!(shown("read-only:a/c.txt", &code("a/b.txt")).is_ok());
    }

    #[test]
    fn a_file_that_a_tool_reads_is_read() {
        let code = |read: &str| {
            format!("// FILE: nomi.toml\n[package]\nname = \"cafe\"\nentry_points = [\"main\"]\n\n// FILE: main.nomi\nfn main()\n    dbg 1\nend\n\n// FILE: tools/look.nomi\nimport std::fs\n\nfn main()\n    fs.read_text(\"{read}\") |> Result.map(fn _ -> 1) |> dbg\nend\n\n// FILE: a.txt\nabc")
        };
        let tool = "manual tool:cafe/look";
        assert!(!shown(tool, &code("a.txt")).unwrap().contains("abc"));
        refused(tool, &code("b.txt"), "the block does not read it");
    }

    #[test]
    fn a_picture_is_recorded_with_what_moves_it() {
        let still = shown("", &drawing("picture.circle(30) |> canvas.show()"));
        assert_eq!(
            still.unwrap(),
            format!("{FIRST}\n{STAGE}{}", circle("30.0"))
        );

        let at = |x: i64| {
            format!(
                "{STAGE}Save\nMove{{x: {x}.0, y: 0.0}}\n{}Restore\n",
                circle("10.0")
            )
        };
        let moves = "canvas.animate(fn tick -> picture.circle(10) |> picture.move(Int.to_float(tick) * 2 - 100, 0))";
        let moves = shown("", &drawing(moves)).unwrap();
        assert_eq!(moves, format!("{FIRST}\n{}{LATER}\n{}", at(-100), at(-40)));

        let game = "import\n    std::canvas.{self, Input}\n    std::picture\nend\n\nfn grow(radius: Float, input: Input) -> Float\n    if Set.contains?(input.keys, .Space) then radius + 1 else radius\nend\n\nfn main()\n    canvas.run(30, grow, fn radius -> picture.circle(radius))\nend";
        let frame = format!("{STAGE}{}", circle("30.0"));
        let game = shown("", game).unwrap();
        assert_eq!(
            game,
            format!("{FIRST}\n{frame}{LATER}\n{frame}{READS_INPUT}\n")
        );
        refused(
            "manual",
            &drawing("picture.circle(30) |> canvas.show()"),
            "a button of its own",
        );
    }

    #[test]
    fn a_sound_is_recorded_when_it_starts() {
        let sounding = |sounds: &str| {
            format!(
                "import\n    std::canvas\n    std::duration.Duration\n    std::picture\n    std::pitch.Pitch\n    std::sound\nend\n\nfn main()\n    low = sound.tone(Pitch\"A4\", Duration\"100ms\")\n    high = sound.tone(Pitch\"A5\", Duration\"50ms\", .Square)\n\n    canvas.animate(\n        sound: {sounds},\n        fn _ -> picture.circle(10),\n    )\nend"
            )
        };
        let voice = |length: &str, source: &str, hertz: &str| {
            format!("Voice{{start: 0.0, length: {length}, source: \"{source}\", hertz: {hertz}, slide_to: None, volume: 1.0, gains: []}}")
        };
        let frame = format!("{STAGE}{}", circle("10.0"));
        let frames = format!("{FIRST}\n{frame}{LATER}\n{frame}");
        let two = "fn tick -> if tick < 10 then [sound.at(low, 0)] else [sound.at(low, 0), sound.at(high, 10)]";
        assert_eq!(
            shown("", &sounding(two)).unwrap(),
            format!(
                "{frames}{SOUNDS}\ntick 0: Playing{{began: 0, voices: [{}]}}\ntick 10: Playing{{began: 10, voices: [{}]}}\n",
                voice("0.1", "sine", "440.0"),
                voice("0.05", "square", "880.0")
            )
        );
        let none =
            "fn tick -> if tick < 0 then [sound.at(low, tick), sound.at(high, tick)] else []";
        assert_eq!(shown("", &sounding(none)).unwrap(), frames);

        let alone = |imports: &str, main: &str| {
            format!("import\n{imports}    std::duration.Duration\n    std::pitch.Pitch\n    std::sound\nend\n\nfn main()\n{main}    sound.tone(Pitch\"A4\", Duration\"200ms\", .Square) |> sound.play()\nend")
        };
        assert_eq!(
            shown("", &alone("", "")).unwrap(),
            format!(
                "{SOUND}\nseconds: 0.2\n{}\n",
                voice("0.2", "square", "440.0")
            )
        );
        let both = alone(
            "    std::canvas\n    std::picture\n",
            "    canvas.show(picture.circle(10))\n",
        );
        refused("", &both, "it draws, and it plays a sound alone");
    }

    /// The site's build knows the sections by the lines that open them.
    #[test]
    fn the_site_reads_the_sections_by_the_same_lines() -> Result<(), String> {
        let build = crate::repository()?.join("tour/src/lib/rehype-shiki.mjs");
        let build = std::fs::read_to_string(build).map_err(|why| why.to_string())?;
        let all = [
            ("FRAME", FIRST),
            ("LATER_FRAME", LATER),
            ("SOUNDS", SOUNDS),
            ("INPUT", READS_INPUT),
            ("SOUND", SOUND),
        ];
        for (name, line) in all {
            let of = format!("const {name}_HEADING = \"{line}\";");
            assert!(build.contains(&of), "rehype-shiki.mjs has no `{of}`");
        }
        Ok(())
    }
}
