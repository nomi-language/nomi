//! The files that the command lines name. Some are not as the formatter writes
//! them, or do not parse, which no tracked `.nomi` file may be.

use crate::starts;

/// The text of [`HALVES_TEST`], which `concat!` takes.
macro_rules! halves_test {
    () => {
        r#"import
    std::io
    std::testing
    halves
end

test "halves"
    assert halves.half(4) == 2
end

test "doubles in a lambda"
    doubled = Iter.map([1, 2], fn n -> halves.double(n)) |> Iter.to_list()
    assert doubled == [2, 4]
end

test "says"
    io.print("said")
    assert halves.half(2) == 1
end

test "hashes"
    assert Hashable.hash("a") == Hashable.hash("a")
end

test "rows"
    subtests [(2, 1), (4, 2)], (n, want)
        assert halves.half(n) == want
    end
end

test "is wrong"
    assert halves.half(3) == 3
end

test "checks"
    case testing.check(halves.half(3) == 3)
        Ok(_)  -> assert False
        Err(_) -> assert True
    end
end
"#
    };
}

/// It has a value on one line, one on several, and an assertion that fails.
const DEBUGGED: &str = r#"import std::assertions.AssertionFailure

struct Point
    x: Int
    name: String
end

fn main() -> Result<Unit, AssertionFailure>
    p = Point { x: 1, name: "a" }
    n = dbg p.x + 2
    kept = [1, 2, 3]
        |> Iter.map(fn x: Int -> x * n)
        |> Iter.to_list()
        |> dbg
        |> List.length()
    assert kept == 4
    Ok(Unit)
end
"#;

/// Each path from the directory that a command line runs in, and its text. No
/// command looks for programs in `dist`.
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
    ("dist/late_test.nomi", LATE_TEST),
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
    ("dist/effects/nomi.toml", EFFECTS),
    ("dist/effects/main.nomi", HELLO),
    ("dist/effects/refused.nomi", REFUSED),
    ("dist/effects/dated.nomi", DATED),
    ("dist/kept/halves.nomi", HALVES),
    ("dist/kept/halves.txt", OTHER_HALVES),
    ("dist/kept/halves_test.nomi", HALVES_TEST),
    ("dist/kept/lower.txt", concat!("// A line above them all.\n", halves_test!())),
    ("dist/held/nomi.toml", HELD),
    ("dist/held/main.nomi", HELD_MAIN),
    ("dist/held/main_test.nomi", HELD_TEST),
    ("dist/held/store/nomi.toml", "[package]\nname = \"store\"\n"),
    ("dist/held/store/files.nomi", STORE),
    ("dist/tight/nomi.toml", TIGHT),
    ("dist/tight/main.nomi", HELLO),
    ("dist/torn/nomi.toml", "[package]\nname = \"torn\"\n\n[effects.self]\neffects = \"std::io\"\n"),
    ("dist/torn/main.nomi", HELLO),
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
    ("warned.nomi", WARNED),
    ("torn.nomi", TORN),
    ("dist/dated.nomi", DATED),
    ("dist/spoken.nomi", DEBUGGED),
    ("dist/unnamed/.nomi", "import std::json.ToJson\n\npub struct Point\n    x: Int\nend\n\nderive ToJson for Point\n"),
    ("dist/hosted/main.nomi", HOSTED),
    ("dist/hosted/greeting.nomi", GREETING),
    ("dist/handles/alone.nomi", "host type Handle end\n\nfn main()\nend\n"),
    ("dist/handles/beside.nomi", BESIDE_STD),
    ("dist/gaps/up.nomi", NOT_LOWERED),
    ("dist/gaps/main.nomi", REACHES_IT),
    ("dist/gaps/apart.nomi", TEST_REACHES_IT),
    ("dist/lacking/nomi.toml", LACKING),
    ("dist/lacking/main.nomi", LACKS),
    ("dist/lacking/sub/part.nomi", "import gone::part\n\npub fn x() -> Int\n    1\nend\n"),
    ("dist/lacking/lib/near/nomi.toml", "[package]\nname = \"near\"\n"),
    ("dist/empty/README", "No nomi.toml is here.\n"),
    ("ported_test.nomi", PORTED),
    ("coined/nomi.toml", COINED),
    ("coined/main.nomi", COINED_MAIN),
    ("spoken/nomi.toml", SPOKEN),
    ("spoken/main.nomi", SPOKEN_MAIN),
    ("torn_files/nomi.toml", "[package]\nname = \"torn_files\"\nentry_points = [\"main\"]\n"),
    ("torn_files/main.nomi", TORN_FILES),
    ("torn_files/one.nomi", "import two\n\npub fn a() -> Int\n    (1\nend\n"),
    ("torn_files/two.nomi", "pub fn b( -> Int\n    2\nend\n\nstruct\n"),
    ("phrases/nomi.toml", PHRASES),
    ("phrases/main.nomi", PHRASES_MAIN),
    ("phrases/locales/pl/main.toml", PHRASES_PL),
    ("dist/said/nomi.toml", SAID),
    ("dist/said/a.nomi", "phrase greeting(name: String) `Hello, {$name}.`\n\nphrase bye() `Bye.`\n\nphrase bare()\n"),
    ("dist/said/lib/b.nomi", "phrase bye() `So long.`\n\nphrase short() `\n    One.\n    Two.\n    `\n\nphrase quoted() `It's '''so'''`\n"),
    ("dist/said/.hidden/c.nomi", "phrase short() `Hidden.`\n"),
    ("dist/said/words/d.nomi", "phrase short() `In a catalog's place.`\n"),
    ("dist/said/words/fr/a.toml", "# Of a.\n[greeting] # as said\ntext = 'Bonjour, {$name}.'\n\n[bye]\nsource = 'By.' # old\ntext = 'Au revoir.'"),
    ("dist/said/words/fr/lib/b.toml", "[short]\ntext = 'x'\n[quoted]\ntext = 'y'"),
    ("dist/said/words/de/a.toml", "[greeting]\ntext = 5\n"),
    ("dist/tooled/nomi.toml", TOOLED),
    ("dist/tooled/words.nomi", "pub fn word() -> String\n    \"tooled\"\nend\n"),
    ("dist/tooled/tools/own.nomi", OWN_TOOL),
    ("dist/tooled/below/notes.txt", "Not Nomi.\n"),
    ("dist/tooled/kit/nomi.toml", "[package]\nname = \"toolkit\"\n"),
    ("dist/tooled/kit/table.nomi", "pub fn table(name: String) -> String\n    \"the table of \" + name\nend\n"),
    ("dist/tooled/kit/tools/say.nomi", KIT_TOOL),
    ("dist/tooled/kit/tools/deep/fails.nomi", FAILED_MAIN),
    ("dist/tooled/kit/tools/refused.nomi", REFUSED),
    ("carrying/nomi.toml", "[package]\nname = \"carrying\"\nentry_points = [\"main\"]\n"),
    ("carrying/main.nomi", CARRYING),
    ("carrying/main_test.nomi", "import main\n\ntest \"none is there\"\n    assert main.count() == 0\nend\n"),
    ("holding/nomi.toml", HOLDING),
    ("holding/main.nomi", HOLDING_MAIN),
    ("holding/parts/nomi.toml", "[package]\nname = \"parts\"\n"),
    ("holding/parts/names.nomi", PARTS),
    ("needing/nomi.toml", NEEDING),
    ("needing/main.nomi", NEEDING_MAIN),
    ("locked/nomi.toml", NEEDING),
    ("locked/main.nomi", NEEDING_MAIN),
    ("locked/nomi.lock", LOCKED),
    ("astray/nomi.toml", "[package]\nname = \"astray\"\nentry_points = [\"main\"]\n"),
    ("astray/main.nomi", ASTRAY),
    ("astray/other.nomi", ASTRAY_OTHER),
    ("mainless/nomi.toml", "[package]\nname = \"mainless\"\nentry_points = [\"main\"]\n"),
    ("mainless/main.nomi", "pub fn one() -> Int\n    \"1\"\nend\n"),
    ("mainless/tools/count.nomi", "pub fn one() -> Int\n    1\nend\n"),
    ("leading/nomi.toml", "[package]\nname = \"leading\"\nentry_points = [\"main\"]\n\n[dependencies]\nled = { dir = \"led\" }\n"),
    ("leading/main.nomi", HELLO),
    ("leading/led/nomi.toml", "[package]\nname = \"led\"\n  licence = \"MIT\"  \n"),
    ("later/nomi.toml", "[package]\nname = \"later\"\nnomi = \"99.0.0\"\n"),
    ("later/main.nomi", HELLO),
    ("ring/a.nomi", "import b\n\npub fn a() -> Int\n    1\nend\n\npub fn c() -> Int\n    b.b()\nend\n"),
    ("ring/b.nomi", "import a\n\npub fn b() -> Int\n    a.a()\nend\n"),
    ("shared/helper.nomi", "pub fn one() -> Int\n    \"1\"\nend\n"),
    ("shared/x.nomi", "import helper\n\npub fn x() -> Int\n    helper.one()\nend\n"),
    ("shared/y.nomi", "import helper\n\npub fn y() -> Int\n    helper.one()\nend\n"),
    // By their texts the second comes first, and by their names the first does.
    ("paths/search/helper.nomi", "pub fn one() -> Int\n    1\nend\n"),
    ("paths/search/x.nomi", "import helper\n\npub fn x() -> Int\n    helper.one()\nend\n"),
    ("paths/search-tree/helper.nomi", "pub fn one() -> Int\n    1\nend\n"),
    ("paths/search-tree/x.nomi", "import helper\n\npub fn x() -> Int\n    helper.one()\nend\n"),
    ("many_crlf/nomi-workspace.toml", "members = [\"a\"]\r\n"),
    ("many_crlf/a/nomi.toml", "[package]\nname = \"a\"\n"),
    ("many_listed/nomi-workspace.toml", "# The members.\nexclude = [\"old\"]\nmembers = [\n    \"a\", # the first\n]\n"),
    ("many_listed/a/nomi.toml", "[package]\nname = \"a\"\n"),
    ("bare/a.nomi", HELLO),
    ("bare/lib/b.nomi", HELLO),
    ("bare/lib/c.nomi", PARTS),
    ("bare/lib/b_test.nomi", HELLO),
    ("bare/node_modules/d.nomi", HELLO),
    ("bare/.hidden/e.nomi", HELLO),
    ("bare/apart/nomi.toml", "[package]\nname = \"apart\"\n"),
    ("bare/apart/f.nomi", HELLO),
    ("tooled/tools/make.nomi", HELLO),
    ("typed/nomi.toml", "[package]\nname = \"typed\"\nentry_points = [\"main\"]\n"),
    ("typed/main.nomi", HELLO),
    ("typed/kinds.nomi", KINDS),
    ("typed/broken_test.nomi", "import kinds\n\ntest \"one\"\n    assert kinds.nothing() == 1\nend\n"),
    ("untyped/users/account.nomi", "import std::json.ToJson\n\nstruct Account\n    id: Int\nend\n\nderive ToJson for Account\n"),
    ("untyped/teams/account.nomi", "import std::json.ToJson\n\nprivate struct Member\n    id: Int\nend\n\nderive ToJson for Member\n\nstruct Account\n    members: List<Member>\nend\n\nderive ToJson for Account\n"),
    ("untyped/main.nomi", UNTYPED_MAIN),
    ("untyped/shapes.nomi", SHAPES),
    ("caches/artifacts/records/ab/abcd.record", "A record that nothing uses.\n"),
    ("caches/artifacts/records/ab/abff.record", "A record.\n"),
    ("caches/artifacts/std/00ff.unit", "std\n"),
    ("caches/artifacts/wasm/00ff.module", "WebAssembly\n"),
    ("caches/packages/example.com/kit@v1.0.0/nomi.toml", "[package]\nname = \"kit\"\n"),
    ("caches/packages/example.com/kit@v1.0.0+files", "nomi.toml\n"),
    ("caches/packages/example.com/kit@v1.1.0/nomi.toml", "[package]\nname = \"kit\"\n"),
    ("caches/packages/example.com/.tmp-1/part", "a part\n"),
    ("caches/runners/0123456789abcdef/runner", "a runner that nothing uses\n"),
    ("caches/runners/0123456789abcdef/origin.json", "{\"compiler_root\": \"/\"}\n"),
    ("caches/runners/00000000000000ff/runner", "a runner\n"),
    ("caches/runners/nomi-vm/v0.0.1/nomi-vm", "a runner of a release\n"),
    ("caches/std/std/0123456789abcdef/unit", "a version of std\n"),
    ("caches/std/std/00000000000000ff/unit", "a version of std\n"),
    ("dist/profiled.nomi", PROFILED),
    ("dist/profiled_fault.nomi", PROFILED_FAULT),
    ("dist/watch/main.nomi", WATCHED),
    ("dist/watch/words.nomi", "pub fn word() -> String\n    \"one\"\nend\n"),
    ("dist/watch/two.txt", "pub fn word() -> String\n    \"number two\"\nend\n"),
    ("dist/watch/torn.txt", "pub fn two() -> Int\n    2\nend\n\npub fn word() -> String\n    \"one\n"),
    ("dist/watch/broken.txt", "pub fn word() -> String\n    \"one\n"),
    ("dist/starts/main_string.nomi", starts::MAIN_STRING),
    ("dist/starts/main_display.nomi", starts::MAIN_DISPLAY),
    ("dist/starts/main_debug.nomi", starts::MAIN_DEBUG),
    ("dist/starts/main_try.nomi", starts::MAIN_TRY),
    ("dist/starts/main_ok.nomi", starts::MAIN_OK),
    ("dist/starts/main_value.nomi", starts::MAIN_VALUE),
    ("dist/starts/boot_string.nomi", starts::BOOT_STRING),
    ("dist/starts/boot_display.nomi", starts::BOOT_DISPLAY),
    ("dist/starts/boot_debug.nomi", starts::BOOT_DEBUG),
    ("dist/starts/inputs.nomi", starts::INPUTS),
    ("dist/starts/later.nomi", starts::LATER),
    ("dist/starts/recurses.nomi", starts::RECURSES),
    ("dist/starts/advised.nomi", starts::ADVISED),
    ("dist/starts/deadlock.nomi", starts::DEADLOCK),
    ("dist/starts/named_test.nomi", starts::NAMED_TEST),
    ("dist/starts/report_test.nomi", starts::REPORT_TEST),
    ("dist/starts/orphans.nomi", starts::ORPHANS),
    ("dist/starts/own.nomi", starts::OWN),
    ("dist/starts/rows_test.nomi", starts::ROWS_TEST),
    ("dist/rooted/main.nomi", "fn main() end\n"),
    ("dist/rooted/greeting.nomi", "pub fn text() -> String\n    \"hello from the project root\"\nend\n"),
    ("dist/rooted/tools/say.nomi", "import\n    greeting\n    std::io\nend\n\nfn main()\n    io.print(greeting.text())\nend\n"),
    ("dist/secret/nomi.toml", "[package]\nname = \"app\"\n\n[dependencies]\ns3 = { dir = \"s3\" }\npostgres = { dir = \"postgres\" }\n"),
    ("dist/secret/secrets_test.nomi", starts::SECRETS_TEST),
    ("dist/picked/bad_test.nomi", starts::PICKED_BESIDE_AN_ERROR),
    ("dist/picked/imports_test.nomi", starts::PICKED_WITH_IMPORTS),
    ("dist/picked/attached.nomi", starts::ATTACHED),
    ("dist/picked/setup_test.nomi", starts::SETUP),
    ("dist/picked/env_test.nomi", starts::ENVIRONMENT),
    ("dist/rows/1.nomi", starts::ROWS[0]),
    ("dist/rows/2.nomi", starts::ROWS[1]),
    ("dist/rows/3.nomi", starts::ROWS[2]),
    ("dist/rows/4.nomi", starts::ROWS[3]),
    ("dist/rows/5.nomi", starts::ROWS[4]),
    ("dist/rows/6.nomi", starts::ROWS[5]),
    ("dist/rows/7.nomi", starts::ROWS[6]),
    ("dist/rows/8.nomi", starts::ROWS[7]),
    ("dist/rows/9.nomi", starts::ROWS[8]),
    ("dist/tearing/main.nomi", "import words\n\nfn main()\n    _ = words.word()\nend\n"),
    ("dist/tearing/words.nomi", "pub fn word() -> String\n    \"one\n"),
    ("dist/watch/three.txt", "pub fn word() -> String\n    \"number three\"\nend\n"),
    ("dist/watch/words_test.nomi", "import words\n\ntest \"word\"\n    assert words.word() == \"number two\"\nend\n"),
    ("dist/watch/more.txt", "test \"more\"\n    assert 1 == 2\nend\n"),
    ("dist/watch/endless/waits.nomi", WAITS),
    ("dist/watch/endless/spins.nomi", SPINS),
    ("dist/watch/endless/reads.nomi", READS),
    ("dist/watch/endless/quick.txt", HELLO),
    ("dist/watch/endless/reads.txt", READS_AGAIN),
    ("dist/watch/endless/t/slow_test.nomi", ENDLESS_TEST),
    ("dist/watch/endless/t/quick.txt", PASSING),
    ("dist/watch/endless/image.nomic", "NOMIC\0\0\0rest"),
    // The editors' programs. An `hx` that builds shows the configuration that it
    // is given.
    (
        "tools/hx",
        r#"#!/bin/sh
echo "hx $*"
if [ "$1" = --grammar ]; then
    while read -r line; do echo "  $line"; done < "$XDG_CONFIG_HOME/helix/languages.toml"
    for dir in "$XDG_CONFIG_HOME"/helix/runtime/*/*; do echo "  ${dir#"$XDG_CONFIG_HOME"}"; done
    echo built > "$XDG_CONFIG_HOME/helix/runtime/grammars/nomi.so"
fi
echo "hx is done" >&2
"#,
    ),
    (
        "tools/cc",
        r#"#!/bin/sh
echo "cc $*"
for to; do :; done
echo built > "$to"
"#,
    ),
    (
        "tools/code",
        r#"#!/bin/sh
case "$1" in
--list-extensions) echo other.one; echo Nomi-Language.nomi;;
--install-extension) echo "code $1 ${2##*/} $3"; while read -r line; do echo "  $line"; done < "$2";;
*) echo "code $*";;
esac
"#,
    ),
    // The start of an executable for Linux, which is all that a build reads of
    // the engine that it writes a program into.
    (
        "engines/linux_amd64/nomi-engine",
        "\x7fELF\x02\x01\x01\0\0\0\0\0\0\0\0\0\x02\0\x3e\0 an engine\n",
    ),
    ("engines/windows_amd64/nomi-engine.exe", "no engine\n"),
    ("failing/hx", "#!/bin/sh\necho no >&2\nexit 3\n"),
    ("failing/cc", "#!/bin/sh\necho no >&2\nexit 4\n"),
    ("failing/code", "#!/bin/sh\necho nomi-language.nomi\nexit 1\n"),
    // What the homes of some users have.
    (
        "helix_user/.config/helix/languages.toml",
        "use-grammars = { except = [ \"a\" ] }\n\n[[language]]\nname = \"a\"",
    ),
    (
        "helix_block/.config/helix/languages.toml",
        "a = 1\n\n# BEGIN NOMI HELIX SUPPORT  \nold = 1\n# END NOMI HELIX SUPPORT\r\nb = 2\n",
    ),
    (
        "helix_begin/.config/helix/languages.toml",
        "# BEGIN NOMI HELIX SUPPORT\n",
    ),
    (
        "helix_end/.config/helix/languages.toml",
        "# END NOMI HELIX SUPPORT\n",
    ),
    (
        "nvim_other/.local/share/nvim/site/pack/nomi/start/other/plugin/a.lua",
        "-- a\n",
    ),
    (
        "zed_other/Library/Application Support/Zed/extensions/installed/nomi/extension.toml",
        "id = \"nomi\"\n",
    ),
    (
        "zed_old/Library/Application Support/Zed/extensions/installed/nomi/nomi-version",
        "v0.0.1 (1a2b3c4)\n",
    ),
];

/// The paths of [`FILES`], and directories of theirs, that were last changed a
/// month ago.
pub const OLD: &[&str] = &[
    "caches/artifacts/records/ab/abcd.record",
    "caches/artifacts/std/00ff.unit",
    "caches/artifacts/wasm/00ff.module",
    "caches/packages/example.com/kit@v1.0.0/nomi.toml",
    "caches/packages/example.com/kit@v1.0.0",
    "caches/packages/example.com/kit@v1.0.0+files",
    "caches/packages/example.com/.tmp-1/part",
    "caches/packages/example.com/.tmp-1",
    "caches/runners/0123456789abcdef/runner",
    "caches/runners/0123456789abcdef/origin.json",
    "caches/runners/nomi-vm/v0.0.1/nomi-vm",
    "caches/runners/nomi-vm/v0.0.1",
    "caches/std/std/0123456789abcdef/unit",
    "caches/std/std/0123456789abcdef",
];

/// A program with the smallest module there is.
pub const COMPILES_A_MODULE: &str = r#"import
    std::io
    std::wasm
end

fn main()
    case wasm.compile(Bytes.from_list([0, 97, 115, 109, 1, 0, 0, 0]))
        Ok(_)  -> io.print("compiled")
        Err(_) -> io.print("not a module")
    end
end
"#;

const KINDS: &str = r#"import std::json.{FromJson, Json, ToJson}

/// An amount */ of money.
///
/// In cents.
type Cents Int end

derive ToJson for Cents

subtype Port Int
    when fn p -> p >= 1
end

subtype Low Port and NonZeroInt end

type Marker end

derive ToJson for Marker

type Size(Int, Int) end

derive ToJson for Size

struct Empty
end

derive ToJson for Empty

struct Server
    port: Port
    low: Low
    max: PositiveInt
    price: Cents
    max_size: Size
    marker: Marker
    kind: Kind
    labels: Map<String, List<Option<Int>>>
    empty: Empty
end

derive ToJson for Server with ToJson.Options{rename_all: Json.Case.Camel}

enum Kind
    Plain
    Pair(Int, String)
    Named{first_name: String}
end

derive ToJson for Kind with ToJson.Options{rename_all: Json.Case.ScreamingSnake}

struct Plain
    x: Int
end

struct Asked
    title: Option<String>
    page: Int = 1
    server: Plain
end

derive FromJson for Asked

derive FromJson for Plain

typealias Servers List<Server>
"#;

const UNTYPED_MAIN: &str = r#"import shapes
import std::io

fn boot(startup: Startup) -> Result<App, String>
    Ok(App{name: "a"})
end

struct App
    name: String
end

fn main()
    io.print(shapes.title())
end
"#;

const SHAPES: &str = r#"import main.App
import std::json.ToJson

struct Shape
    sides: Int
end

derive ToJson for Shape

pub fn title() -> String
    App.name
end
"#;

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

const HALVES: &str = r#"pub fn half(n: Int) -> Int
    n / 2
end

pub fn double(n: Int) -> Int
    n * 2
end
"#;

/// One of the two functions is another, and answers the same for what is even.
const OTHER_HALVES: &str = r#"pub fn half(n: Int) -> Int
    n - n / 2
end

pub fn double(n: Int) -> Int
    n * 2
end
"#;

/// Tests with no effect, one with, one that reads a hash, one that fails and
/// one that is given the line of an assertion.
const HALVES_TEST: &str = halves_test!();

const SLOW_TEST: &str = r#"fn forever(n: Int) -> Int
    forever(n + 1)
end

test "never ends"
    assert forever(0) == 1
end
"#;

/// A command answers none of its `host fn`s, nor that of the module it
/// imports.
const HOSTED: &str = r#"import
    std::io
    greeting
end

host fn add(a: Int, b: Int) -> Int
pub host fn double(n: Int) -> Int

test "adds"
    assert add(1, 2) == 3
end

fn main()
    io.print("${greeting.greet("a")} ${double(add(1, 2))}")
end
"#;

const GREETING: &str = r#"pub host fn greet(name: String) -> String
"#;

/// Each `up` calls the other at a larger type, which no builder lowers.
const NOT_LOWERED: &str = r#"pub interface Up
    fn up(value: self, n: Int) -> Int
end

pub struct Box<T>
    t: T
end

pub struct Wrap<T>
    w: T
end

impl Up for Box<T>
    fn up(b: Box<T>, n: Int) -> Int
        if n <= 0 then 0 else 1 + Up.up(Wrap{w: b}, n - 1)
    end
end

impl Up for Wrap<T>
    fn up(w: Wrap<T>, n: Int) -> Int
        if n <= 0 then 0 else 1 + Up.up(Box{t: w}, n - 1)
    end
end
"#;

const REACHES_IT: &str = r#"import
    std::io
    up.Box
    up.Up
end

fn main()
    io.print("${Up.up(Box{t: 1}, 3)}")
end
"#;

const TEST_REACHES_IT: &str = r#"import
    std::io
    up.Box
    up.Up
end

fn deep() -> Int
    Up.up(Box{t: 1}, 3)
end

test "reaches it"
    assert deep() == 3
end

test "reaches none of it"
    assert 1 + 1 == 2
end

fn main()
    io.print("reaches none of it")
end
"#;

const LACKING: &str = r#"[package]
name = "lacking"
entry_points = ["main"]

[dependencies]
empty = { dir = "../empty" }
"#;

/// Each import but that of `sub` names no file, for another reason.
const LACKS: &str = r#"import
    empty::x
    gone
    near::x
    sub::none
    sub::part
end

fn main()
    dbg part.x()
end
"#;

/// `std::http` has a host type of that name.
const BESIDE_STD: &str = r#"import std::http

host type Handle end

fn main()
    dbg http.Status.ok
end
"#;

/// Each is past its time in another way, but for the last.
const LATE_TEST: &str = r#"import
    std::duration.Duration
    std::tasks.Task
    std::testing.Clock
    std::timer
end

fn forever(n: Int) -> Int
    forever(n + 1)
end

fn deep(n: Int) -> Int
    if n == 0 then forever(0) else 1 + deep(n - 1)
end

fn wait()
    timer.sleep(Duration.hours(1))
end

test "is deep"
    assert deep(20) == 1
end

group "waits"
    test "at its end"
        assert 1 == 1
        timer.sleep(Duration.hours(1))
    end

    test "in a function"
        wait()
        assert 1 == 1
    end

    test "for a task that waits"
        concurrent scope
            x = Task.spawn(scope, fn -> wait())
            Task.await(x)
            assert 1 == 1
        end
    end
end

group "by a clock that waits for no one"
    clock Clock.Virtual

    test "computes"
        assert forever(0) == 1
    end

    test "passes"
        wait()
        assert 1 == 1
    end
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

/// What the lists allow less than is there, in the package and in what it
/// needs.
const HELD: &str = r#"[package]
name = "held"
entry_points = ["main"]

[dependencies]
store = { dir = "store", effects = [] }

[effects.self]
effects = ["std::io", "std::random"]

[effects.dependencies]
effects = ["std::fs"]
"#;

const HELD_MAIN: &str = r#"import
    std::fs
    std::io
    store::files
end

fn main()
    io.print(files.both("a.txt", "b.txt"))
end

pub fn size(path: String) -> Int
    String.length(files.text(path))
end

pub fn is_there?(path: String) -> Bool
    fs.exists(path) == Ok(True)
end
"#;

const HELD_TEST: &str = r#"import std::fs
import std::io
import main

test "says so"
    io.print("one")
    assert 1 == 1
end

test "looks"
    assert not main.is_there?("nothing.txt")
end

test "looks itself"
    assert fs.exists("nothing.txt") == Ok(False)
end

test "adds"
    assert 1 + 1 == 2
end
"#;

const STORE: &str = r#"import std::fs

pub fn text(path: String) -> String
    case fs.read_text(path)
        Ok(text) -> text
        Err(_) -> ""
    end
end

pub fn both(a: String, b: String) -> String
    first = case fs.read_text(a)
        Ok(text) -> text
        Err(_) -> ""
    end
    first + text(b)
end
"#;

const TIGHT: &str = r#"[package]
name = "tight"
entry_points = ["main"]

[effects.self]
effects = ["std::io"]

[effects.dependencies]
effects = []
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

/// A run prints the first of its warnings, and a check both.
const WARNED: &str = r#"import std::io

interface Named
    fn name(value: self) -> String
end

fn label<T>(value: T) -> String where T: Named
    "a ${T.name(value)}"
end

struct Box
    n: Int
end

impl Named for Box
    fn name(value: Box) -> String
        "box ${value.n}"
    end
end

fn greet(name: String) -> String
    "Hello, $name" + name
end

fn main()
    io.print(label(Box{n: 1}))
    io.print(greet("you"))
end
"#;

const TORN: &str = r#"import std::io

struct P
    x: Int
    y Int
end

fn one( -> Int
    1
end

fn two() -> Int
    if true
        [1, 2
    end
end

fn main()
    io.print("a"
end
"#;

/// The date is none, which is found as the program loads.
const DATED: &str = r#"import std::io
import std::calendar.Date

fn main()
    io.print("${Date"2026-02-30"}")
end
"#;

const PORTED: &str = r#"subtype Port Int
    when fn n -> n >= 1 and n <= 65535
end

fn main()
    dbg Port(70000)
end

test "a port"
    port: Port = 0
    assert port == 0
end
"#;

const COINED: &str = r#"[package]
name = "coined"
entry_points = ["main"]

[money]
custom_currencies = ["PTS:0", "GEM:2"]
"#;

const COINED_MAIN: &str = r#"import
    std::currency.Currency
    std::money.Money
end

fn main()
    dbg Currency"PTS:0"
    dbg Currency"PTS:2"
    dbg Currency"PTX:0"
    dbg Currency"COINS:3"
    dbg Money"5 GEM:2"
    dbg Money"5 GEM:0"
    dbg Currency.custom("PTS", 0)
    dbg Currency.custom("PTS", 3)
    dbg Currency.custom(minor_digits: 1, code: "ZZZZ")
    dbg Currency.custom("USD", 2)
end
"#;

const SPOKEN: &str = r#"[package]
name = "spoken"
entry_points = ["main"]

[i18n]
source_locale = "en"
locales = ["en", "fr"]
"#;

const SPOKEN_MAIN: &str = r#"fn main()
    dbg Locale"fr-CA"
    dbg Locale"de"
    dbg Locale"und"
    dbg Locale"xx-bad-bad-bad-1"
end
"#;

const TORN_FILES: &str = r#"import std::io
import one

fn main()
    io.print(one.a())
end
"#;

const SAID: &str = r#"[package]
name = "said"

[i18n]
source_locale = "en"
locales = ["en", "fr"]
partial_locales = ["de"]
catalogs = "words"
"#;

const TOOLED: &str = r#"[package]
name = "tooled"

[dependencies]
kit = { dir = "kit" }
"#;

const OWN_TOOL: &str = r#"import std::io
import words

fn main()
    io.print("a tool of " + words.word())
end
"#;

/// Prints the name that the project gives its package, and its arguments.
const KIT_TOOL: &str = r#"import std::io
import table

struct App
    name: String
    args: List<String>
end

fn boot(startup: Startup) -> Result<App, String>
    name = Map.get(Startup.env(startup), "NOMI_TOOL_PACKAGE") |> Option.with_default("none")
    Ok(App{name: name, args: Startup.args(startup)})
end

fn main()
    io.print(table.table(App.name))
    io.print(String.join(App.args, ", "))
end
"#;

const PHRASES: &str = r#"[package]
name = "phrases"
entry_points = ["main"]

[i18n]
source_locale = "en"
locales = ["en", "pl"]
"#;

const PHRASES_MAIN: &str = r#"import std::io
import std::locale.Locale

phrase items(count: Int) `
    .input {$count :integer}
    .match $count
    one {{{$count} item}}
    few {{{$count} items}}
    * {{{$count} items}}
    `

phrase gone() `Gone.`

fn main()
    io.print(Phrase.format(items(1), Locale"en"))
    io.print(Phrase.format(gone(), Locale"en"))
end
"#;

const PHRASES_PL: &str = r#"[items]
source = '''
.input {$count :integer}
.match $count
one {{{$count} item}}
few {{{$count} items}}
* {{{$count} items}}
'''
text = '''
.input {$count :integer}
.match $count
one {{{$count} rzecz}}
* {{{$count} rzeczy}}
'''
"#;

const CARRYING: &str = r#"import std::embed.Files
import std::io

embed site `web/dist`

pub fn count() -> Int
    List.length(Files.paths(site))
end

fn main()
    io.print("${count()}")
end
"#;

const HOLDING: &str = r#"[package]
name = "holding"
entry_points = ["main"]

[dependencies]
parts = { dir = "parts" }
"#;

const HOLDING_MAIN: &str = r#"import std::io
import parts::names

fn main()
    io.print(names.greet("you"))
end
"#;

const PARTS: &str = r#"pub fn greet(name: String) -> String
    "Hello, $name" + name
end
"#;

/// What needs a package of a host, and has no lock of it or has one.
const NEEDING: &str = r#"[package]
name = "needing"
entry_points = ["main"]

[dependencies]
kit = { repo = "example.com/owner/kit", version = "v1.0.0" }
"#;

const NEEDING_MAIN: &str = r#"import std::io
import kit::words

fn main()
    io.print(words.one())
end
"#;

const LOCKED: &str = "example.com/owner/kit . v1.0.0 \
0123456789012345678901234567890123456789 \
sha256:0123456789012345678901234567890123456789012345678901234567890123 direct\n";

const ASTRAY: &str = r#"import std::io
import other

fn main()
    io.print(other.one())
end
"#;

const ASTRAY_OTHER: &str = r#"pub fn one() -> Int
    1
end

fn main()
    _ = 1
end
"#;

const WATCHED: &str = r#"import
    std::io
    words
end

struct App
    args: List<String>
end

fn boot(startup: Startup) -> Result<App, String>
    Ok(App { args: Startup.args(startup) })
end

fn main()
    io.print(words.word())
    io.inspect(App.args)
end
"#;

/// Each of its cleanups leaves a file.
const WAITS: &str = r#"import
    std::duration.Duration
    std::fs
    std::io
    std::timer
end

struct App
    name: String
end

fn note(name: String)
    case fs.write_text("${name}.txt", "ran")
        _ -> Unit
    end
end

fn boot(_startup: Startup) -> Result<App, String>
    defer note("boot")
    Ok(App { name: "waits" })
end

fn main()
    defer note("main")
    io.print("ready")
    timer.sleep(Duration.seconds(600))
    note("after")
end
"#;

const SPINS: &str = r#"import std::io

fn spin(n: Int) -> Int
    spin(n + 1)
end

fn main()
    io.print("ready")
    io.print(spin(0))
end
"#;

const READS: &str = r#"import std::io

fn main()
    case io.read_line()
        Ok(Some(line)) -> io.print("got ${line}")
        _ -> io.print("nothing")
    end
end
"#;

const READS_AGAIN: &str = r#"import std::io

fn main()
    case io.read_line()
        Ok(Some(line)) -> io.print("then got ${line}")
        _ -> io.print("nothing")
    end
end
"#;

const ENDLESS_TEST: &str = r#"import
    std::duration.Duration
    std::io
    std::timer
end

test "is quick"
    assert 1 == 1
end

test "goes on"
    io.eprint("ready")
    timer.sleep(Duration.seconds(600))
    assert True
end
"#;

/// Most of its time is in `hot`, some in the sleep and some in a lambda that
/// `inner` runs for each number.
const PROFILED: &str = r#"import
    std::duration.Duration
    std::io
    std::timer
end

fn hot(n: Int, acc: Int) -> Int
    if n == 0 then acc else hot(n - 1, Int.remainder(acc + n * 7, 1000003))
end

fn inner(i: Int) -> Int
    Iter.reduce(0..2000, i, fn acc, k -> Int.remainder(acc + k, 1000003))
end

fn outer(n: Int) -> Int
    0..n |> Iter.map(fn i -> inner(i)) |> Iter.sum()
end

fn cold() -> Int
    1
end

fn main()
    timer.sleep(Duration.milliseconds(40))
    io.print(hot(8000000, 0) + outer(200) + cold())
end
"#;

const PROFILED_FAULT: &str = r#"import
    std::duration.Duration
    std::timer
end

fn main()
    timer.sleep(Duration.milliseconds(100))
    _ = must List.first<Int>([])
end
"#;
