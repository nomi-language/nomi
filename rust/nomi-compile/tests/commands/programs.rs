//! The files that the command lines name. Some are not as the formatter writes
//! them, or do not parse, which no tracked `.nomi` file may be.

/// Each path from the directory that a command line runs in, and its text.
pub const FILES: &[(&str, &str)] = &[
    ("hello.nomi", HELLO),
    ("args.nomi", ARGS),
    ("script", SCRIPT),
    ("fault.nomi", FAULT),
    ("failed_main.nomi", FAILED_MAIN),
    ("exit.nomi", EXIT),
    ("refused.nomi", REFUSED),
    ("malformed.nomi", MALFORMED),
    ("compiles.nomi", COMPILES),
    ("no_main.nomi", NO_MAIN),
    ("no_main_tested.nomi", NO_MAIN_TESTED),
    ("unfinished.nomi", UNFINISHED),
    ("input.nomi", INPUT),
    ("loose.nomi", LOOSE),
    ("notes.txt", "Not Nomi.\n"),
    ("some_test.nomi", SOME_TEST),
    ("slow_test.nomi", SLOW_TEST),
    ("refused_test.nomi", REFUSED_TEST),
    ("empty/readme.md", "Nothing.\n"),
    ("one/nomi.toml", ONE),
    ("one/main.nomi", ONE_MAIN),
    ("one/lib/words.nomi", WORDS),
    ("one/lib/words_test.nomi", WORDS_TEST),
    (
        "two/nomi.toml",
        "[package]\nname = \"two\"\nentry_points = [\"a\", \"b\"]\n",
    ),
    ("two/a.nomi", HELLO),
    ("two/b.nomi", HELLO),
    ("none/nomi.toml", "[package]\nname = \"none\"\n"),
    ("none/main.nomi", HELLO),
    (
        "wrong/nomi.toml",
        "[package]\nname = \"wrong\"\nentry_point = \"main\"\n",
    ),
    ("wrong/main.nomi", HELLO),
    ("effects/nomi.toml", EFFECTS),
    ("effects/main.nomi", HELLO),
    ("many/nomi-workspace.toml", "members = [\"a\", \"b\"]\n"),
    (
        "many/a/nomi.toml",
        "[package]\nname = \"a\"\nentry_points = [\"main\"]\n",
    ),
    ("many/a/main.nomi", LOOSE),
    ("many/a/main_test.nomi", PASSING),
    ("many/b/nomi.toml", "[package]\nname = \"b\"\n"),
    ("many/b/b_test.nomi", PASSING),
    ("many/apart_test.nomi", PASSING),
];

const HELLO: &str = r#"import std::io

fn main()
    io.print("hello")
end
"#;

const ARGS: &str = r#"import std::io

struct App
    words: List<String>
end

fn boot(startup: Startup) -> Result<App, String>
    Ok(App{words: Startup.args(startup)})
end

fn main()
    io.print(String.join(App.words, ", "))
end
"#;

const SCRIPT: &str = r#"#!/usr/bin/env nomi
import std::io

fn main()
    io.print("a script")
end
"#;

const FAULT: &str = r#"import std::io

fn item(xs: List<Int>) -> Int
    must List.first(xs)
end

fn main()
    io.print("before")
    io.print("${item([])}")
end
"#;

const FAILED_MAIN: &str = r#"import std::io

fn main() -> Result<Unit, String>
    io.print("before")
    Err("it did not work")
end
"#;

const EXIT: &str = r#"import std::process.Exit

fn main() -> Result<Unit, Exit>
    Err(Exit{code: 7, message: "usage: exit"})
end
"#;

const REFUSED: &str = r#"import std::io

fn double(n: Int) -> Int
    n * 2
end

fn main()
    io.print("${double("two")}")
    x: String = 3
    io.print(y)
end
"#;

const MALFORMED: &str = r#"import std::io

fn main()
    io.print("a"
end
"#;

const NO_MAIN: &str = "pub fn one() -> Int\n    1\nend\n";

const NO_MAIN_TESTED: &str = r#"pub fn one() -> Int
    1
end

test "one"
    assert one() == 1
end
"#;

const UNFINISHED: &str = r#"import std::io

fn later() -> Int
    todo "count them"
end

fn other() -> Int
    todo
end

fn main()
    dbg 1 + 2
    io.print("${later() + other()}")
end
"#;

const INPUT: &str = r#"import std::io

fn main()
    case io.read_line()
        Ok(Some(line)) -> io.print("read ${line}")
        _              -> io.print("read nothing")
    end
end
"#;

const LOOSE: &str = r#"import std::io
fn main()
  x=1+2


  io.print( "loose ${x}" )
end
"#;

const SOME_TEST: &str = r#"import std::io

//! assert half(4) == 2
fn half(n: Int) -> Int
    n / 2
end

test "passes"
    io.print("said by a test")
    assert half(10) == 5
end

group "halves"
    test "is wrong"
        got = half(9)
        assert got == 5
    end

    test "falls"
        xs: List<Int> = []
        assert must List.first(xs) == 1
    end
end

test "rows"
    subtests [(2, 1), (4, 3), (6, 3)], (n, want)
        assert half(n) == want
    end
end
"#;

const SLOW_TEST: &str = r#"fn forever(n: Int) -> Int
    forever(n + 1)
end

test "never ends"
    assert forever(0) == 1
end
"#;

const REFUSED_TEST: &str = r#"test "does not check"
    assert missing(1) == 1
end
"#;

const PASSING: &str = "test \"passes\"\n    assert 1 + 1 == 2\nend\n";

const ONE: &str = "[package]\nname = \"one\"\nentry_points = [\"main\"]\n";

const ONE_MAIN: &str = r#"import std::io
import lib::words

fn main()
    io.print(words.greeting("one"))
end
"#;

const WORDS: &str = r#"pub fn greeting(name: String) -> String
    "hello, ${name}"
end
"#;

const WORDS_TEST: &str = r#"import lib::words

test "greets"
    assert words.greeting("a") == "hello, a"
end
"#;

const EFFECTS: &str = r#"[package]
name = "effects"
entry_points = ["main"]

[effects.self]
"#;

/// Checks, formats and runs source. What it runs fails in each way that a
/// program can.
const COMPILES: &str = r##"import
    std::compiler.{self, Diagnostic, Project, RunFile}
    std::io
end

fn show(what: String, result: Result<String, String>)
    io.print("== ${what}")
    case result
        Ok(text) -> io.print("Ok [${text}]")
        Err(text) -> io.print("Err [${text}]")
    end
end

fn list(what: String, found: List<Diagnostic>)
    io.print("== ${what}")
    Iter.each(found, fn x -> io.print("${x.line}:${x.col}: ${x.message}"))
end

fn main()
    show("prints", compiler.run("import std::io\n\nfn main()\n  io.eprint(\"apart\")\n  io.print(\"out\")\nend\n"))
    show("asserts", compiler.run("import std::assertions.AssertionFailure\n\nfn main() -> Result<Unit, AssertionFailure>\n  a = 1\n  assert a == 2\n  Ok(Unit)\nend\n"))
    show("errs", compiler.run("fn main() -> Result<Unit, String>\n  Err(\"bad\")\nend\n"))
    show("exits", compiler.run("import std::process.Exit\n\nfn main() -> Result<Unit, Exit>\n  Err(Exit{code: 3, message: \"\"})\nend\n"))
    show("cleans up", compiler.run("struct App\n  a: Int\nend\n\nfn close()\n  unreachable \"closed\"\nend\n\nfn boot(startup: Startup) -> Result<App, String>\n  defer close()\n  Ok(App{a: List.length(Startup.args(startup))})\nend\n\nfn main() -> Result<Unit, String>\n  Err(\"in main\")\nend\n"))
    show("declares no main", compiler.run("pub fn unused() -> Int\n  1\nend\n"))
    show("nests", compiler.run("import std::compiler\n\nfn main()\n  _ = dbg compiler.run(\"fn main()\\n  _ = dbg 1\\nend\\n\")\nend\n"))
    show("is a file", compiler.run_file(RunFile{entry_point: "exit"}))
    show("is no file", compiler.run_file(RunFile{entry_point: "missing"}))
    show("formats", compiler.format("fn  double(n:Int)->Int\nn*2\nend\n"))
    list("checks", compiler.check("fn main()\n  _ = missing\nend\n"))
    list("does not parse", compiler.check("fn main()\n  x = \nend\nfn (\n"))
    list("a project", compiler.check_project(Project{
        entry_point: "a",
        files:       {"a" => "import b\n\npub fn x() -> Int\n  b.x() + no\nend\n", "b" => "pub fn x() -> Int\n  missing\nend\n"},
    }))
    list("no project", compiler.check_project(Project{entry_point: "a", files: {}, manifest: Some("[package]\nwhat = 1\n")}))
end
"##;
