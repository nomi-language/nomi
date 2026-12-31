//! The programs of Go's tests of how a program starts and ends, and of what `nomi
//! test` runs by name and reports.

pub const MAIN_STRING: &str = r#"import std::io

fn main() -> Result<Unit, String>
    io.print("before")
    Err("config file not found")
end
"#;

pub const MAIN_DISPLAY: &str = r#"struct Missing
    path: String
    line: Int
end

impl Display for Missing
    fn to_string(m: Missing) -> String
        "${m.path} is missing (line ${m.line})"
    end
end

fn main() -> Result<Unit, Missing>
    Err(Missing{path: "app.toml", line: 3})
end
"#;

pub const MAIN_DEBUG: &str = r#"struct Missing
    path: String
    line: Int
end

fn main() -> Result<Unit, Missing>
    Err(Missing{path: "app.toml", line: 3})
end
"#;

pub const MAIN_TRY: &str = r#"fn port(text: String) -> Result<Int, String>
    if text == "" then
        Err("no port given")
    else
        Ok(8080)
    end
end

fn main() -> Result<Unit, String>
    _ = try port("")
    Ok(Unit)
end
"#;

pub const MAIN_OK: &str = r#"import std::io

fn main() -> Result<Unit, String>
    io.print("fine")
    Ok(Unit)
end
"#;

pub const MAIN_VALUE: &str = r#"fn main() -> Result<String, String>
    Ok("hello")
end
"#;

pub const BOOT_STRING: &str = r#"import std::io

struct App
    port: Int
end

fn port(text: String) -> Result<Int, String>
    if text == "" then
        Err("no port given")
    else
        Ok(8080)
    end
end

fn boot(_startup: Startup) -> Result<App, String>
    defer io.print("first registered, last run")
    defer io.print("last registered, first run")
    p = try port("")
    Ok(App{port: p})
end

fn main()
    io.print("main ran on ${App.port}")
end
"#;

pub const BOOT_DISPLAY: &str = r#"struct App
    port: Int
end

struct Missing
    key: String
end

impl Display for Missing
    fn to_string(m: Missing) -> String
        "${m.key} is not set"
    end
end

fn boot(_startup: Startup) -> Result<App, Missing>
    Err(Missing{key: "PORT"})
end

fn main()
    _ = App.port
end
"#;

pub const BOOT_DEBUG: &str = r#"struct App
    port: Int
end

struct Missing
    key: String
end

fn boot(_startup: Startup) -> Result<App, Missing>
    Err(Missing{key: "PORT"})
end

fn main()
    _ = App.port
end
"#;

pub const INPUTS: &str = r#"import std::io

struct Settings
    name: String
end

fn boot(startup: Startup) -> Result<Settings, String>
    io.print(Map.get(Startup.env(startup), "STARTED_AS"))
    io.print(Startup.args(startup))
    Ok(Settings{name: "app"})
end

fn main()
    Unit
end
"#;

pub const LATER: &str = r#"import
    std::duration.Duration
    std::io
    std::tasks.Task
    std::timer
end

struct App
    name:  String
    scope: ConcurrentScope
end

fn boot(startup: Startup) -> Result<App, String>
    name = Map.get(Startup.env(startup), "NOMI_STARTUP_NAME") |> Option.with_default("none")
    _ = Task.spawn(Startup.scope(startup), fn -> greet_later(Startup.args(startup)))
    Ok(App{name:, scope: Startup.scope(startup)})
end

fn main()
    io.print("main ${App.name}")
end

fn greet_later(names: List<String>) -> Unit
    timer.sleep(Duration.milliseconds(50))
    io.print("later ${String.join(names, ", ")}")
end
"#;

pub const RECURSES: &str = r#"import std::io

fn down(n: Int) -> Int
    down(n + 1) + 1
end

fn main()
    io.print("start")
    down(0) |> io.print()
end

test "recurses"
    assert down(0) == 0
end

test "adds"
    assert 1 + 2 == 3
end
"#;

pub const ADVISED: &str = r#"import std::io

interface Named
    fn name(value: self) -> String
end

struct Box
    n: Int
end

impl Named for Box
    fn name(value: Box) -> String
        "box ${value.n}"
    end
end

fn label<T>(value: T) -> String where T: Named
    "a ${T.name(value)}"
end

fn main()
    io.print(label(Box{n: 1}))
end
"#;

pub const DEADLOCK: &str = r#"import
    std::actors.Actor
    std::actors.Change
    std::actors.Turn.{self, Wait}
    std::io
    std::tasks.Task
end

fn main()
    got =
        concurrent scope
            silent = Actor.new(scope, Unit)
            t = Task.spawn(scope, fn -> Actor.wait(silent, fn _ -> Wait as Turn<Change<Int, Unit>>))
            Task.await(t)
        end
    io.print("${got}")
end
"#;

pub const NAMED_TEST: &str = r#"import std::io

struct Config
    store: String
end

fn boot(startup: Startup) -> Result<Config, String>
    store = Map.get(Startup.env(startup), "STORE") |> Option.with_default("none")
    io.print("booting ${store}")
    Ok(Config{store:})
end

fn main() end

//! assert double(2) == 4
fn double(x: Int) -> Int
    x * 2
end

test "top level"
    assert double(1) == 2
end

group "plain"
    test "inner"
        assert True
    end
end

group "todo api"
    subtests ["memory", "sqlite"], store
        boot boot(Startup.new(env: {"STORE" => store}))

        test "creates"
            assert Config.store == store
        end

        test "counts"
            subtests [1, 2, 3], n
                assert n > 0
            end
        end
    end
end
"#;

pub const REPORT_TEST: &str = r#"test "ok"
    assert 1 == 1
end

test "bad"
    x = 2
    assert x == 3
end
"#;

pub const ORPHANS: &str = r#"import std::io

impl Debug for Bool
    fn inspect(_b: Bool) -> String
        "mine"
    end
end

impl Debug for List<Int>
    fn inspect(_xs: List<Int>) -> String
        "mine"
    end
end

fn main()
    io.print(Debug.inspect(True))
    io.inspect([1, 2])
end
"#;

pub const OWN: &str = r#"import std::io

interface Show
    fn show(value: self) -> String
end

impl Show for Bool
    fn show(_b: Bool) -> String
        "mine"
    end
end

fn main()
    io.print(Show.show(True))
end
"#;

pub const ROWS_TEST: &str = r#"struct Config
    store: String
end

fn boot(startup: Startup) -> Result<Config, String>
    Ok(Config{store: Map.get(Startup.env(startup), "STORE") |> Option.with_default("none")})
end

fn main() end

group "todo api"
    // one row per store
    subtests ["memory", "sqlite"], store
        boot boot(Startup.new(env: {"STORE" => store}))

        test "boots the row's store"
            assert Config.store == "memory"
        end

        test "counts"
            subtests [1, 2], n
                assert n > 0
            end
        end
    end
end
"#;

pub const SECRETS_TEST: &str = r#"import
    std::secret.Secret
    std::url.Url
    postgres::config
    postgres::wire.CancelKey
    s3.{Config, Credentials}
end

fn bucket() -> Config
    Config{
        endpoint:    Url"http://localhost:9000",
        bucket:      "photos",
        credentials: Credentials{access_key: "minio", secret_key: Secret.new("s3-key-text")},
    }
end

fn database() -> config.Config
    must config.parse("postgres://ann:pg-password-text@db/shop")
end

fn key() -> CancelKey
    CancelKey{config: database(), tls: False, process: 7, secret: Bytes.from_list([222, 173])}
end

fn fail<E>(e: E) -> Result<Int, E>
    Err(e)
end

test "values"
    dbg bucket()
    dbg database()
    assert [bucket()] == [] or [database()] == [] or [key()] == []
end

test "returned"
    _ = try fail((bucket(), database(), key()))
    assert True
end
"#;

/// A group with this in it, which no group can hold.
macro_rules! rows {
    ($body:literal) => {
        concat!(
            "fn rows() -> List<Int>\n    [1]\nend\n\n",
            "fn parse(s: String) -> Result<Int, String>\n",
            "    Err(s)\nend\n\n",
            "group \"g\"\n    ",
            $body,
            "\nend\n"
        )
    };
}

pub const ROWS: [&str; 9] = [
    // Rows_1.
    rows!(
        r#"subtests rows(), n
        test "t"
            assert n > 0
        end
    end"#
    ),
    // Rows_2.
    rows!(
        r#"subtests [1, 1 + 1], n
        test "t"
            assert n > 0
        end
    end"#
    ),
    // Rows_3.
    rows!(
        r#"subtests [1, try parse("2")], n
        test "t"
            assert n > 0
        end
    end"#
    ),
    // Rows_4.
    rows!(
        r#"subtests [(1, 2)], (1, n)
        test "t"
            assert n > 0
        end
    end"#
    ),
    // Rows_5.
    rows!(
        r#"subtests [(1, "a")], (n, s), "x"
        test "t"
            assert n > 0 and s != ""
        end
    end"#
    ),
    // Rows_6.
    rows!(
        r#"subtests [(1, "a")], (n, s), n
        test "t"
            assert n > 0 and s != ""
        end
    end"#
    ),
    // Rows_7.
    rows!(
        r#"setup 1

    subtests [1, 2], n
        test "t"
            assert n > 0
        end
    end"#
    ),
    // Rows_8.
    rows!(
        r#"subtests [1, 2], n
        test "t"
            assert n > 0
        end
    end

    test "u"
        assert True
    end"#
    ),
    // Rows_9.
    rows!(
        r#"subtests [1, 2], n
        subtests [3], m
            test "t"
                assert n < m
            end
        end
    end"#
    ),
];

pub const PICKED_BESIDE_AN_ERROR: &str = r#"test "selected"
    assert True
end

test "unselected bad analysis"
    Missing.value
    assert True
end
"#;

pub const PICKED_WITH_IMPORTS: &str = r#"import
    std::comparable.Direction
    std::comparable.Ordering.Less
end

test "selected"
    assert Display.to_string(Direction.Ascending) == "Ascending"
end

test "unselected uses Less"
    assert Less == Less
end
"#;

pub const ATTACHED: &str = r#"//! value = answer()
//! assert value == 41
fn answer() -> Int
    42
end

//! assert False
fn unrelated() -> Int
    0
end
"#;

pub const SETUP: &str = r#"import std::io

struct Conn
    label: String
end

fn close(conn: Conn) -> Unit
    io.print("close ${conn.label}")
end

group "setup cleanup"
    setup begin
        conn = Conn{label: "db"}
        defer close(conn)
        {conn:}
    end

    test "one", {conn:}
        io.print("body one")
        assert conn.label == "db"
    end

    test "two", {conn:}
        io.print("body two")
        assert conn.label == "db"
    end
end
"#;

pub const ENVIRONMENT: &str = r#"import std::compiler

test "a run of tests says so"
    assert compiler.run(
        """
        import std::io

        struct Env
            name: String
        end

        fn boot(startup: Startup) -> Result<Env, String>
            case Map.get(Startup.env(startup), "NOMI_ENV")
                Some(name) -> Ok(Env{name:})
                None       -> Err("none")
            end
        end

        fn main()
            io.print(Env.name)
        end
        """
    ) == Ok("test\n")
end
"#;
