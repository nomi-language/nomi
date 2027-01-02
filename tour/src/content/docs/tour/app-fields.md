---
title: "App Fields"
description: "Give a whole program its settings and services without passing them through every call, and replace a real service with a fake in a test."
---

Most programs have a few things that many functions need, such as settings, a
logger or a mailer. In Nomi you put them in a struct, and a function named
`boot` builds it when the program starts. Any function can then read one of its
fields, as in `App.port`. These are called **app fields**.

App fields are not global state. They are arguments the compiler passes for
you: every function gets them from its caller, and nothing can assign to one.

## The basic shape

```nomi-run
import std::io

struct App
    port: Int
end

fn boot(_startup: Startup) -> Result<App, String>
    Ok(App{port: 8080})
end

fn main()
    io.print("listening on :${App.port}")
end
```
<!-- expect
listening on :8080
-->

`boot` goes in the same file as `main`. The struct can have any name, such as
`App`, `Config` or `Shop`. Another file that reads its fields imports it like
any other type.

`boot` returns the struct in `Ok`, or an `Err` when the program cannot start,
for example because a setting is missing. The error type is yours to choose.

Its one parameter holds what the program starts with. This `boot` doesn't use
it, so the name starts with an underscore. Three functions read it:

- `Startup.env(startup)` is a `Map<String, String>` of the environment
  variables.
- `Startup.args(startup)` is a `List<String>` of the command-line arguments.
- `Startup.scope(startup)` is where a program starts work that lasts as long
  as it runs. [Background Work](/tour/background-work/) covers it.

App fields can't be read until `boot` has returned. So `boot` passes a helper
what it needs from `startup`, as an ordinary argument.

## `with` replaces a field for the rest of the block

`with App.field = value` replaces one app field from that line to the end of
its block. Every function called in that part of the block sees the new value:

```nomi-run
import std::io

struct App
    greeting: String
end

fn boot(_startup: Startup) -> Result<App, String>
    Ok(App{greeting: "hello"})
end

fn main()
    greet("Ada")
    whisper("Ben")
    greet("Cy")
end

fn greet(name: String)
    io.print("${App.greeting}, ${name}")
end

fn whisper(name: String)
    with App.greeting = "psst"
    greet(name)
end
```
<!-- expect
hello, Ada
psst, Ben
hello, Cy
-->

`whisper` replaces the greeting and calls `greet`, which reads the new one.
When `whisper` ends, the field has its old value again, so Cy gets "hello".
This happens however the block ends: at its last line, through `return`, or
through a `try`.

A value that follows one piece of work, such as a trace ID or the signed-in
user, is set this way where the work starts.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- One field per line. A later `with` sees the values set by the lines above
  it.
- `with` replaces a whole field. To change one part of it, build an updated
  copy: `with App.database = {..App.database, host: "localhost"}`.
- To replace a field for only part of a function, put the `with` line in a
  [`begin` block](/tour/bindings-and-expressions/) or a function of its own.
- An app struct can't declare a function or `once` in its body with a
  field's name, since `App.name` always reads the field.

Spec: [`with`](/spec/program-execution/#with),
[Reading a field](/spec/program-execution/#reading-a-field).

</div>

## Testing code that reads app fields

The main use of `with` is in a test, to replace a real service with a fake.

Here `App.mailer` is any type that implements `Mailer`. The program uses one
that stands in for a mail server. The test wants to know what `sign_up` says
when the mail server is down, so it puts in a mailer that always fails:

```nomi-run
import std::io

interface Mailer
    fn send(mailer: self, to: String, text: String) -> Result<Unit, String>
end

struct App
    mailer: Mailer
end

fn boot(_startup: Startup) -> Result<App, String>
    Ok(App{mailer: ServerMailer})
end

fn main()
    io.print(sign_up("ada@example.com"))
end

fn sign_up(email: String) -> String
    case Mailer.send(App.mailer, email, "Welcome!")
        Ok(Unit)    -> "Check your inbox."
        Err(reason) -> "You're signed up, but the email failed: ${reason}"
    end
end

// A real one would talk to a mail server. This one prints.
type ServerMailer end

impl Mailer for ServerMailer
    fn send(_mailer: ServerMailer, to: String, text: String) -> Result<Unit, String>
        io.print("to ${to}: ${text}")
        Ok(Unit)
    end
end

type BrokenMailer end

impl Mailer for BrokenMailer
    fn send(_mailer: BrokenMailer, _to: String, _text: String) -> Result<Unit, String>
        Err("no connection")
    end
end

group "sign up"
    boot boot(Startup.new())

    test "says when the email failed"
        with App.mailer = BrokenMailer
        assert sign_up("ada@example.com") == "You're signed up, but the email failed: no connection"
    end
end
```
<!-- expect
to ada@example.com: Welcome!
Check your inbox.
ok sign up / says when the email failed
test result: ok. 1 passed, 0 failed
-->

`sign_up` is the same in both runs. It has no parameter for the mailer, and no
mocking library is involved.

Code that reads app fields needs a `boot` to run. In a test, the
[group](/tour/testing/#groups-and-setup) calls it on a `boot` line, and it runs again
for each test. Code that reads no app field needs no `boot` line.

`Startup.new` builds the `Startup` for a test, with empty `env` and `args`
unless you pass them. So `boot` doesn't read the real environment in a test:

```nomi-run
import std::io

struct Config
    env: String
end

fn boot(startup: Startup) -> Result<Config, String>
    Ok(Config{env: Map.get(Startup.env(startup), "APP_ENV") |> Option.with_default("dev")})
end

fn main()
    io.print("env: ${Config.env}")
end

group "in production"
    boot boot(Startup.new(env: {"APP_ENV" => "prod"}))

    test "reads the environment"
        assert Config.env == "prod"
    end
end
```
<!-- expect
env: dev
ok in production / reads the environment
test result: ok. 1 passed, 0 failed
-->

In a larger project, tests live in their own file. It imports the file that
holds `main` and calls that file's boot, as in
`boot server.boot(Startup.new())`. When every test in a group needs the same
fake, put the `with` line in the group's `setup`.

### A boot that fails

When `boot` returns `Err`, each test in the group fails before its body runs.
To test the failure itself, call `boot` in a test like any function and
assert on the `Result`:

```nomi-run
import std::io

struct App
    port: Int
end

fn boot(startup: Startup) -> Result<App, String>
    text = Map.get(Startup.env(startup), "PORT") |> Option.with_default("8080")
    port = String.to_int(text) |> try Option.to_result("PORT is not a number: ${text}")
    Ok(App{port:})
end

fn main()
    io.print("listening on :${App.port}")
end

test "PORT must be a number"
    startup = Startup.new(env: {"PORT" => "http"})
    assert boot(startup) == Err("PORT is not a number: http")
end
```
<!-- expect
listening on :8080
ok PORT must be a number
test result: ok. 1 passed, 0 failed
-->

Only a test and a group's `boot` line can call `boot` or `Startup.new`.

## App fields are not globals

`App.port` can be read from anywhere, which looks like a global variable. It
differs from one in four ways:

- **Nothing assigns to an app field.** `boot` builds the struct once, and no
  statement changes it afterward.
- **`with` is scoped.** It gives the rest of its block, and the functions
  that block calls, a value of their own. Code outside the block never sees
  it, so a function you call can't change the fields you see.
- **Tasks cannot race on one.** A `with` in one
  [task](/tour/tasks/) changes nothing another task reads.
- **The compiler checks the reads.** Code that reads `App.port` only runs
  under a `boot` that returns an `App`, so a field is never missing at run
  time.

A lambda keeps the app fields in force where it is written, as it keeps any
other value it uses. It runs under them wherever it is called:

```nomi-run
import std::io

struct App
    greeting: String
end

fn boot(_startup: Startup) -> Result<App, String>
    Ok(App{greeting: "hello"})
end

fn main()
    later = quiet_greeter()
    io.print(later())
end

fn quiet_greeter() -> () -> String
    with App.greeting = "psst"
    fn -> greet()
end

fn greet() -> String
    "${App.greeting}, world"
end
```
<!-- expect
psst, world
-->

A task's body is a lambda too, so a task runs under the app fields in force
where it was started.

Spec: [Closures and tasks](/spec/program-execution/#closures-and-tasks).

## Settings per environment

Settings are ordinary code: field defaults for development, and a `boot` that
reads the environment variables that override them. Here `NOMI_ENV` names the
environment:

```nomi-run
import std::io

struct Config
    deployment:      String = "dev"
    database_url:    String = "postgres://localhost/myapp_dev"
    max_connections: Int = 5
end

fn boot(startup: Startup) -> Result<Config, String>
    env = Startup.env(startup)
    deployment = Map.get(env, "NOMI_ENV") |> Option.with_default("dev")
    config = configure(deployment)
    database_url = Map.get(env, "DATABASE_URL") |> Option.with_default(config.database_url)

    Ok({..config, database_url:})
end

fn main()
    io.print("${Config.deployment}: ${Config.database_url}, ${Config.max_connections} connections")
end

fn configure(deployment: String) -> Config
    base = Config{deployment:}

    case deployment
        "prod" -> {..base, max_connections: 20}
        "test" -> {..base, database_url: "postgres://localhost/myapp_test", max_connections: 2}
        _      -> base
    end
end
```
<!-- expect
dev: postgres://localhost/myapp_dev, 5 connections
-->

A test picks the test settings with
`boot boot(Startup.new(env: {"NOMI_ENV" => "test"}))`.

## Cleanup and failure in `boot`

A [`defer`](/tour/defer/) written directly in the body of `boot` runs after `main`
has returned. When `boot` returns `Err`, `main` doesn't run. The cleanup that
`boot` deferred still does:

```nomi-run error
import std::io

struct App
    database: String
end

fn boot(startup: Startup) -> Result<App, String>
    io.print("opening the log")
    defer io.print("closing the log")
    database = try setting(startup, "TOUR_DATABASE_PATH")
    Ok(App{database:})
end

fn main()
    io.print("using ${App.database}")
end

fn setting(startup: Startup, key: String) -> Result<String, String>
    Map.get(Startup.env(startup), key) |> Option.to_result("${key} is not set")
end
```
<!-- expect
opening the log
closing the log
error: TOUR_DATABASE_PATH is not set
-->

The program prints the error and exits with status 1, as when `main` returns
`Err`. To exit with a code of your own, return an
[`Exit`](/tour/input-and-output/#exit-codes) in the `Err`.

If a helper opens something and returns it, `boot` must defer its cleanup,
because a `defer` in the helper runs when the helper ends. The work `boot`
started in the background stops before the cleanup runs
([Shutdown](/tour/background-work/#shutdown)).

[Generating Code](/tour/generating-code/) is next. It writes Nomi source from a
program, for code that would be tedious to write by hand.
