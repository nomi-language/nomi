//! The tasks that a reader finishes (`checkTourLesson` in vmhost).
//!
//! A lesson is a block that starts the task, and below it fences of its own:
//! hints, the same files solved, and for some a bug. There are three kinds.
//!
//! - **With tests**: the block compiles and fails a test, and the solution
//!   passes them all. The solution has either other code or other tests, for a
//!   mistake that is in a test.
//! - **Whose reader writes the tests**: it has a bug, the same files with a
//!   mistake and no tests. The tests of the block pass with its own code and
//!   with the bug's, and those of the solution find the bug.
//! - **With a goal**: it has no tests, and draws. The goal is what the solution
//!   draws, which the block does not draw yet.
//!
//! A lesson shows nothing until its reader runs it, but for the picture of one
//! that draws. The comment below the solution has the goal.

use std::collections::BTreeMap;

use nomi_web::block::{is_nomi, sections, with_sections};
use nomi_web::screen::Seen;

use super::shown::{drawn, frames, Runner};
use super::{Block, Page};

pub const SOLUTION: &str = "nomi-solution";
const BUG: &str = "nomi-bug";
const HINT: &str = "nomi-hint";

/// A file of a lesson: its name, "" for the only one of a source that names
/// none, and its text without the blank lines around it.
type File<'s> = (&'s str, &'s str);

fn files(source: &str) -> Vec<File<'_>> {
    let all: Vec<File> = sections(source)
        .iter()
        .map(|x| (x.name, x.text.trim_matches('\n')))
        .collect();
    match all.is_empty() {
        true => vec![("", source.trim_matches('\n'))],
        false => all,
    }
}

fn is_code(name: &str) -> bool {
    name.is_empty() || is_nomi(name)
}

fn listed(files: &[File]) -> String {
    match files {
        [("", _)] => "one file".to_string(),
        _ => files.iter().map(|x| x.0).collect::<Vec<_>>().join(", "),
    }
}

/// How the files of `other` are not those of `source` in the same order, which
/// only the Nomi files may differ in.
pub fn unlike(source: &str, other: &str) -> Option<String> {
    let (own, other) = (files(source), files(other));
    if !own.iter().map(|x| x.0).eq(other.iter().map(|x| x.0)) {
        return Some(format!(
            "it has {}, and not {}",
            listed(&other),
            listed(&own)
        ));
    }
    let mut both = own.iter().zip(&other);
    let differs = both.find(|(own, other)| !is_code(own.0) && own.1 != other.1);
    differs.map(|(own, _)| format!("its {} is another", own.0))
}

/// A file's code, and its tests: from the first line that starts one.
fn parted(text: &str) -> (&str, &str) {
    let at = match text.starts_with("test ") {
        true => Some(0),
        false => text.find("\ntest ").map(|x| x + 1),
    };
    let (code, tests) = text.split_at(at.unwrap_or(text.len()));
    (code.trim_end_matches('\n'), tests)
}

/// The file with the tests of a lesson, and them.
pub fn tests(source: &str) -> Option<(&str, &str)> {
    let all = files(source).into_iter().filter(|x| is_code(x.0));
    all.map(|x| (x.0, parted(x.1).1)).find(|x| !x.1.is_empty())
}

/// The files of a lesson without its tests.
fn code(source: &str) -> Vec<File<'_>> {
    let tested = tests(source).map(|x| x.0);
    let mut all = files(source);
    for file in all.iter_mut().filter(|x| Some(x.0) == tested) {
        file.1 = parted(file.1).0;
    }
    all
}

/// `source` with `tests` at the end of its file `name`.
fn with_tests(source: &str, name: &str, tests: &str) -> String {
    let own = files(source).into_iter().find(|x| x.0 == name);
    let text = format!("{}\n\n{tests}", own.map_or("", |x| x.1));
    match name {
        "" => text,
        _ => with_sections(source, &BTreeMap::from([(name.to_string(), text)])),
    }
}

pub fn solution<'a, 'p>(page: &'a Page<'p>, lesson: &Block) -> Option<&'a Block<'p>> {
    page.below(lesson, |x| x.is(SOLUTION))
}

/// The bug of a lesson, which is above the next lesson.
fn bug<'a, 'p>(page: &'a Page<'p>, lesson: &Block) -> Option<&'a Block<'p>> {
    let next = page.below(lesson, |x| x.is(BUG) || x.is_lesson());
    next.filter(|x| x.is(BUG))
}

/// Why a lesson is none, which needs no run.
pub fn refusal(page: &Page, lesson: &Block) -> Option<String> {
    let own = &lesson.fence.text;
    let Some(solution) = solution(page, lesson) else {
        return Some(format!("a lesson has no {SOLUTION} fence below it"));
    };
    let solution = &solution.fence.text;
    if let Some(why) = unlike(own, solution) {
        return Some(format!("the solution's files are not the lesson's: {why}"));
    }
    let bug = bug(page, lesson).map(|x| &x.fence.text);
    if let Some(why) = bug.and_then(|x| unlike(own, x)) {
        return Some(format!("the bug's files are not the lesson's: {why}"));
    }
    let has_other_code = code(solution) != code(own);
    let why = match (tests(own), tests(solution), bug) {
        (None, _, Some(_)) => "a lesson with a goal has no tests to find a bug",
        (None, Some(_), None) => "the solution of a lesson with a goal has tests",
        (None, None, None) => return hints(page, lesson),
        (Some(_), _, Some(bug)) if tests(bug).is_some() => {
            "the bug has tests, whose place is the reader's"
        }
        (Some(_), None, Some(_)) => "the solution has no test",
        (Some(_), _, Some(_)) if has_other_code => {
            "the reader writes the tests, and the solution has other code"
        }
        (Some(own), solved, None) if solved != Some(own) && has_other_code => {
            "the solution has other code and other tests"
        }
        (Some(_), _, _) => return hints(page, lesson),
    };
    Some(why.to_string())
}

/// Why the hints of a lesson are not together right below it.
fn hints(page: &Page, lesson: &Block) -> Option<String> {
    let below = page.blocks.iter();
    let below = below.filter(|x| x.fence.line > lesson.fence.line);
    let own: Vec<&Block> = below.take_while(|x| !x.is_lesson()).collect();
    let together = own.iter().take_while(|x| x.is(HINT)).count();
    let stray = own[together..].iter().find(|x| x.is(HINT));
    if let Some(stray) = stray {
        let line = stray.fence.line;
        return Some(format!("the hint at line {line} is below another fence"));
    }
    let empty = own[..together]
        .iter()
        .find(|x| x.fence.text.trim().is_empty())?;
    Some(format!("the hint at line {} is empty", empty.fence.line))
}

/// Whether the tests of `source` pass, which `what` names. The page runs its
/// `main` before them, but one that draws.
fn passes(runner: &Runner, what: &str, source: &str) -> Result<bool, String> {
    let ready = runner.compile(source)?;
    let ready = ready.map_err(|why| format!("{what} does not compile:\n{why}"))?;
    if ready.presents() == (false, false) {
        if let (_, Some(why), _) = ready.run() {
            return Err(format!("{what} fails before its tests run:\n{why}"));
        }
    }
    if !ready.has_tests() {
        return Err(format!("{what} has no tests"));
    }
    ready.tests(&mut Vec::new()).map(|x| x.1)
}

/// What the program of `source` draws, which `what` names, up to the last tick
/// of the recording.
fn seen(runner: &Runner, what: &str, source: &str) -> Result<Seen, String> {
    let ready = runner.compile(source)?;
    let ready = ready.map_err(|why| format!("{what} does not compile:\n{why}"))?;
    let (_, stopped, recorder) = ready.run();
    if let Some(why) = stopped {
        return Err(format!("{what} fails:\n{why}"));
    }
    let seen = recorder.take();
    match seen.first.is_some() {
        true => Ok(seen),
        false => Err(format!("{what} draws nothing")),
    }
}

/// What the page has of a lesson before its reader runs it, once the lesson is
/// found to be one.
pub fn shown(page: &Page, lesson: &Block, runner: &Runner) -> Result<String, String> {
    let own = &lesson.fence.text;
    let Some(solution) = solution(page, lesson).map(|x| &x.fence.text) else {
        // `rules::broken` says so.
        return Ok(String::new());
    };
    match (tests(own), bug(page, lesson)) {
        (None, _) => {
            let goal = seen(runner, "the solution", solution)?;
            let yours = seen(runner, "the lesson", own)?;
            let is_later = goal.later.is_none() || goal.later == yours.later;
            if goal.first == yours.first && is_later {
                return Err("the lesson draws its goal before its reader starts".to_string());
            }
        }
        (Some(_), None) => {
            if passes(runner, "the lesson", own)? {
                return Err("the lesson passes its tests before its reader starts".to_string());
            }
            if !passes(runner, "the solution", solution)? {
                return Err("the solution does not pass its tests".to_string());
            }
        }
        (Some(started), Some(bug)) => {
            let solved = tests(solution).unwrap_or_default();
            for (what, source, of, finds) in [
                ("the lesson", own, started, false),
                ("the solution", solution, solved, true),
            ] {
                if !passes(runner, what, source)? {
                    return Err(format!("the tests of {what} do not pass with its code"));
                }
                let with_bug = with_tests(&bug.fence.text, started.0, of.1);
                let is_found = !passes(runner, &format!("the bug with {what}'s tests"), &with_bug)?;
                match (finds, is_found) {
                    (true, false) => {
                        return Err("the tests of the solution do not find the bug".to_string())
                    }
                    (false, true) => return Err("the tests of the lesson find the bug".to_string()),
                    _ => {}
                }
            }
        }
    }
    picture(lesson, runner)
}

/// What a lesson draws as its page has it, or nothing for one that does not.
fn picture(lesson: &Block, runner: &Runner) -> Result<String, String> {
    let ready = runner.compile(&lesson.fence.text)??;
    if ready.presents() == (false, false) {
        return Ok(String::new());
    }
    let (_, stopped, recorder) = ready.run();
    match stopped {
        Some(why) => Err(format!("the lesson draws, and fails:\n{why}")),
        None => drawn(lesson, &ready, &recorder.take(), String::new()),
    }
}

/// The goal that a solution draws, or nothing for that of a lesson with tests.
pub fn goal(page: &Page, solution: &Block, runner: &Runner) -> Result<String, String> {
    let line = solution.fence.line;
    let mut above = page.blocks.iter().rev().filter(|x| x.fence.line < line);
    let lesson = above.find(|x| x.is_lesson());
    let Some(lesson) = lesson else {
        return Err("a solution is below no lesson".to_string());
    };
    if tests(&lesson.fence.text).is_some() {
        return Ok(String::new());
    }
    seen(runner, "the solution", &solution.fence.text).map(|x| frames(&x))
}

#[cfg(test)]
mod tests {
    use super::super::rules::broken;
    use super::*;
    use crate::tour::in_a_directory;

    const TEST: &str = "test \"double doubles\"\n    assert double(2) == 4\nend";

    /// A lesson of two files, whose `double` has `body`.
    fn double(body: &str, tests: &str) -> String {
        let code = format!(
            "fn double(n: Int) -> Int\n    {body}\nend\n\nfn main()\n    dbg double(2)\nend"
        );
        let blank = if tests.is_empty() { "" } else { "\n\n" };
        format!("// FILE: main.nomi\n{code}{blank}{tests}\n\n// FILE: nomi.toml\n[package]\nname = \"double\"\nentry_points = [\"main\"]")
    }

    fn fence(language: &str, code: &str) -> String {
        format!("```{language}\n{code}\n```\n\n")
    }

    fn lesson(own: &str, solved: &str) -> String {
        fence("nomi-run lesson", own) + &fence(SOLUTION, solved)
    }

    /// What a page's lesson and its solution show.
    fn told(page: &str) -> Result<(String, String), String> {
        let page = Page::read(page);
        if let Some(why) = broken(&page).pop() {
            return Err(why);
        }
        in_a_directory(|root| {
            let runner = Runner { root };
            let own = shown(&page, &page.blocks[0], &runner)?;
            let solved = page.blocks.iter().find(|x| x.is(SOLUTION));
            let solved = solved.ok_or("it has no solution")?;
            Ok((own, goal(&page, solved, &runner)?))
        })
    }

    #[track_caller]
    fn refused(page: &str, expect: &str) {
        let told = told(page);
        assert!(told.as_ref().is_err_and(|x| x.contains(expect)), "{told:?}");
    }

    fn admitted(page: &str) {
        assert_eq!(told(page), Ok(Default::default()));
    }

    #[test]
    fn a_lesson_with_tests_is_solved_by_its_solution() {
        let (own, solved) = (double("n", TEST), double("n * 2", TEST));
        admitted(&lesson(&own, &solved));
        refused(&lesson(&solved, &solved), "passes its tests before");
        refused(&lesson(&own, &own), "the solution does not pass");
        refused(
            &lesson(&double("m", TEST), &solved),
            "the lesson does not compile",
        );
        refused(&fence("nomi-run lesson", &own), "no nomi-solution fence");
        // The mistake may be in a test, and not in both.
        let wrong = TEST.replace("== 4", "== 5");
        admitted(&lesson(&double("n * 2", &wrong), &solved));
        refused(
            &lesson(&double("n", &wrong), &solved),
            "other code and other tests",
        );
    }

    #[test]
    fn the_files_of_a_solution_are_the_lessons() {
        let own = double("n", TEST);
        let one = "fn double(n: Int) -> Int\n    n * 2\nend";
        refused(
            &lesson(&own, one),
            "it has one file, and not main.nomi, nomi.toml",
        );
        let solved = double("n * 2", TEST);
        let (first, second) = solved.split_once("\n\n// FILE: nomi.toml").unwrap();
        let turned = format!("// FILE: nomi.toml{second}\n\n{first}");
        refused(&lesson(&own, &turned), "it has nomi.toml, main.nomi");
        let renamed = solved.replace("\"double\"\nentry", "\"twice\"\nentry");
        refused(&lesson(&own, &renamed), "its nomi.toml is another");
    }

    #[test]
    fn the_tests_of_a_solution_find_the_bug() {
        let other = "test \"double\"\n    assert double(3) == 6\nend";
        let (own, solved) = (double("n * 2", TEST), double("n * 2", other));
        let with = |solved: &str, bug: &str| lesson(&own, solved) + &fence(BUG, bug);
        let bug = double("n + 2", "");
        assert_eq!(
            with_tests(&bug, "main.nomi", TEST).trim_end(),
            double("n + 2", TEST)
        );
        admitted(&with(&solved, &bug));
        refused(&with(&own, &bug), "do not find the bug");
        refused(
            &with(&solved, &double("n + 3", "")),
            "the tests of the lesson find the bug",
        );
        refused(&with(&solved, &double("n + 2", TEST)), "the bug has tests");
        refused(
            &with(&double("2 * n", other), &bug),
            "the solution has other code",
        );
        refused(
            &with(&solved, &format!("{bug}\n\n// FILE: a.txt\nx")),
            "a.txt, and not",
        );
    }

    #[test]
    fn hints_are_together_below_the_lesson() {
        let own = fence("nomi-run lesson", &double("n", TEST));
        let solved = fence(SOLUTION, &double("n * 2", TEST));
        let hint = fence(HINT, "Multiply.");
        let check = |page: String, expect: &[&str]| {
            let all = broken(&Page::read(&page));
            let is_it = all.iter().zip(expect).all(|(x, y)| x.contains(y));
            assert!(is_it && all.len() == expect.len(), "{all:?}\n{page}");
        };
        check(format!("{own}{solved}"), &[]);
        check(format!("{own}{hint}{hint}{solved}{own}{hint}{solved}"), &[]);
        check(
            format!("{own}{hint}{solved}{hint}"),
            &["is below another fence"],
        );
        let plain = fence("nomi", "x = 1");
        check(
            format!("{own}{plain}{hint}{solved}"),
            &["is below another fence"],
        );
        check(
            format!("{own}{hint}{}{solved}", fence(HINT, " ")),
            &["is empty"],
        );
    }

    /// The page of the finished game has the program that the last chapter ends
    /// with.
    #[test]
    fn the_finished_game_is_the_last_chapters() -> Result<(), String> {
        let book = crate::repository()?.join(super::super::DIR).join("book");
        // The last program of a page that is a whole game, not a part of one.
        let program = |name: &str| {
            let text = std::fs::read_to_string(book.join(name));
            let text = text.map_err(|why| format!("{name}: {why}"))?;
            let page = Page::read(&text);
            let is_game = |x: &&Block| {
                (x.is(crate::tour::RUNS) || x.is(super::super::STEP))
                    && files(&x.fence.text).len() > 5
            };
            let mut games = page.blocks.iter().filter(is_game);
            let last = games
                .next_back()
                .ok_or_else(|| format!("{name} has no game"))?;
            Ok::<_, String>((last.fence.text.clone(), games.count()))
        };
        let (chapters, _) = program("a-different-game-each-time.md")?;
        let (page, others) = program("the-finished-game.md")?;
        assert_eq!(others, 0, "the page has several games");
        assert_eq!(unlike(&chapters, &page), None);
        let both = files(&chapters).into_iter().zip(files(&page));
        let differ: Vec<&str> = both.filter(|(x, y)| x != y).map(|x| x.0 .0).collect();
        assert_eq!(differ, [""; 0], "the finished game has other files");
        Ok(())
    }

    fn circle(radius: &str) -> String {
        format!("import\n    std::canvas\n    std::picture\nend\n\nfn main()\n    picture.circle({radius}) |> canvas.show()\nend")
    }

    #[test]
    fn a_goal_is_what_its_solution_draws() {
        let (own, goal) = told(&lesson(&circle("30"), &circle("100"))).unwrap();
        assert!(
            own.starts_with("first frame:\n") && own.contains("radius: 30.0,"),
            "{own}"
        );
        assert!(goal.contains("radius: 100.0,"), "{goal}");
        refused(
            &lesson(&circle("30"), &circle("30")),
            "draws its goal before",
        );
        refused(
            &lesson(&circle("30"), &circle("\"a\"")),
            "the solution does not compile",
        );
        let none = "import std::picture\n\nfn main()\n    _ = picture.circle(30)\nend";
        refused(&lesson(&circle("30"), none), "the solution draws nothing");
        let bug = fence(BUG, &circle("20"));
        refused(
            &(lesson(&circle("30"), &circle("100")) + &bug),
            "no tests to find a bug",
        );

        // What it draws later is a part of it.
        let moving = |speed: &str| {
            format!("import\n    std::canvas\n    std::picture\nend\n\nfn main()\n    canvas.animate(fn tick -> picture.circle(10) |> picture.move(Int.to_float(tick) * {speed} - 100, 0))\nend")
        };
        refused(&lesson(&moving("2"), &moving("2")), "draws its goal before");
        let (_, goal) = told(&lesson(&moving("3"), &moving("0"))).unwrap();
        assert_eq!(goal.matches("Move{x: -100.0, y: 0.0}").count(), 2, "{goal}");
    }

    /// The picture of a lesson with tests is what it draws, and its tests run
    /// without it.
    #[test]
    fn a_lesson_with_tests_may_draw() {
        let game = |body: &str| {
            let code = format!("import\n    std::picture.{{self, Picture}}\n    play.{{self, Input}}\nend\n\nstruct Ship\n    x: Float\nend\n\n{body}\nend\n\nfn view(ship: Ship) -> Picture\n    picture.text(\"a\") |> picture.move(ship.x, -100)\nend\n\nfn main()\n    play.game(Ship{{x: 0}}, update, view)\nend\n\ntest \"right moves the ship\"\n    assert update(Ship{{x: 0}}, {{..play.idle, right: True}}).x == 4\nend");
            format!("// FILE: main.nomi\n{code}\n\n// FILE: nomi.toml\n[package]\nname = \"picture\"\nentry_points = [\"main\"]\n\n[dependencies]\nplay = {{ dir = \"tour_packages/play\" }}")
        };
        let own = game("fn update(ship: Ship, Input) -> Ship\n    ship");
        let solved = game("fn update(ship: Ship, input: Input) -> Ship\n    if input.right then {..ship, x: ship.x + 4} else ship");
        let (own, goal) = told(&lesson(&own, &solved)).unwrap();
        assert!(
            own.starts_with("first frame:\n") && own.ends_with("reads input\n"),
            "{own}"
        );
        assert_eq!(goal, "");
    }
}
