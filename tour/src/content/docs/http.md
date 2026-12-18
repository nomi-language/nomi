---
title: "HTTP"
description: "Send HTTP requests, write handlers, route requests by checked patterns, serve on a task pool, and test it all with no network."
---

## Making requests

[`std::http`](/reference/http/) sends HTTP requests and responds to them.
`http.get` fetches a URL and returns a `Response` with its whole body read,
`http.post` sends a body, and `http.fetch` sends a `Request` you build. A
status is not an error: a 404 is a `Response` like a 200, and
`Status.success?` says which it is. An `Err` means no response arrived,
such as a refused connection or a timeout:

```nomi-run
import
    std::http.{self, Response, Status}
    std::http::testing
    std::url.Url
end

fn main()
    ran = testing.run(fn request ->
        Ok(Response{body: .Text("hello from ${request.url.path}")})
    end, fn ->
        greeting("ann b")
    end)

    dbg ran.value
end

fn greeting(name: String) -> Result<String, http.Error>
    response = try http.get(Url"https://api.example.com/greet/${name}")
    if not Status.success?(response.status) then return Ok("no greeting: ${response.status}")
    Response.text(response)
end
```
<!-- expect
dbg line 14: ran.value = Ok("hello from /greet/ann b")
-->

The page cannot reach the network, so `main` runs `greeting` under
[`std::http::testing`](/reference/http/testing/), which responds to each request with
a function instead, as a test does. `Url"..."` is a [checked
literal](/typed-literals/#checked-literals): it is a `Url`, not a `Result`,
and it escapes each `${...}` for where it stands. `ann b` goes out as the
path segment `ann%20b`, and the handler's `request.url.path` reads it back
decoded. Canceling the task that makes a request stops it, and so does a
`timer.with_timeout` around it that runs out. Otherwise it ends after 30 seconds,
as `Error.Timeout`. `Client.new(ClientOptions{timeout: Some(Duration.minutes(2))})`
makes a client that waits longer, and `timeout: None` one that waits for as
long as it takes. For `http.stream` the limit covers the wait for the
response to start, and not its body. A `Client` made from `ClientOptions` connects as
its `Transport` says, and a transport's `unix_socket` sends every request
to a Unix socket, as Docker's API takes them.

## Handlers and routes

A handler is a plain function from a `Request` to a `Response`. A
[`Router`](/reference/http/#struct-router) picks the handler for each
request by a `Route`, a method and a path pattern. A route's type says
what its wildcards hold: `Route<{id: Uuid}>` for `GET /posts/{id}`, and
a plain `Route` (`Route<Unit>`) for a route with none. `Route.to_with`
hands the handler the parameters, each wildcard parsed into its field's
type, and `Route.to` takes a route with none. A request whose wildcard
does not parse gets a 404, as one no route matches does, and one that
matches only under another method gets a 405. `Route.path_with` fills the
parameters into a link. Since a handler is a function, a test calls it, or
the router, with a request and no network:

```nomi-run
import
    std::http.{Request, Response, Route, Router}
    std::http::testing
end

fn main()
    user: Route<{id: Int}> = "GET /users/{id}"
    router = must Router.new([Route.to_with(user, show)])
    found = Router.serve(router, testing.request(.Get, "/users/7"))
    dbg Response.text(found)
    dbg Router.serve(router, testing.request(.Get, "/users/ann")).status
    dbg "${Route.path_with(user, {id: 8})}"
end

fn show(Request, user: {id: Int}) -> Response
    Response{body: .Text("user ${user.id}")}
end
```
<!-- expect
dbg line 10: Response.text(found) = Ok("user 7")
dbg line 11: Router.serve(router, testing.request(.Get, "/users/ann")).status = Status(404)
dbg line 12: "${Route.path_with(user, {id: 8})}" = "/users/8"
-->

A route literal written as an argument takes its parameters from the
handler beside it: with the `show` above, `Route.to_with("GET
/users/{id}", show)` is a `Route<{id: Int}>`, and so is `"GET
/users/{id}" |> Route.to_with(show)`. With nothing to say what its
parameters are, such as a lambda handler that states no types, a route
literal has a `String` field per wildcard: `Route"GET /users/{id}"` is
a `Route<{id: String}>`.
`Request.path_value` reads a wildcard's text from the request too. A
query parameter is not part of the route:
`Url.query_values(request.url) |> Query.get("page")` returns the first
`page` of `/posts?page=2` as an `Option<String>`.

`std::http::testing.form_request(.Post, "/signup", [("email", "ada@example.com")])`
builds a request that posts a form, as
[Frontends](/frontends/#pages-rendered-on-the-server) does. An HTML form
sends only `GET` and `POST`, so `Router.handler(router) |>
http.method_override()` routes a posted form with a `_method` field of
`PUT`, `PATCH` or `DELETE` as that method.

A route literal is checked when the program is checked. A malformed
pattern is a compile error at the literal, and so is a wildcard that is
not one of the parameters' fields, a method other than the standard ones
in capitals, such as `GETX` (`Route.with_method` routes WebDAV's
`PROPFIND` and the like), and a brace outside a wildcard that is a whole
segment, such as `/token}`:

```nomi-run error
import std::http.Route

fn main()
    post: Route<{post_id: Int}> = "GET /posts/{id}"
    dbg post
end
```
<!-- expect
main.nomi:4:47: `Route` literal "GET /posts/{id}" is invalid: the pattern has `{id}`, but `{post_id: Int}` has no field `id`
-->

`Router.new` still returns an `Err` for two routes that match the same
requests, since each literal sees only its own pattern. `Route.parse`
checks a pattern built at run time.

A handler responds with a page through `Response.html`, which takes an
[`Html`](/reference/html/). Write one with an `Html"..."` literal, an HTML
template the compiler checks. Each `${...}` is escaped for where it stands,
so the `<nobody>` below arrives as text, and an unclosed tag or a slot in a
`<script>` is a compile error. A one-line fragment quotes its attributes
with `'`, since a `"` would end the literal. Markup of several lines goes in
triple quotes:

```nomi-run
import
    std::html.Html
    std::http.{Request, Response}
    std::http::testing
end

fn main()
    dbg Response.text(profile(testing.request(.Get, "/")))
end

fn profile(request: Request) -> Response
    name = Request.path_value(request, "name") |> Option.with_default("<nobody>")

    page = Html"""
        <main>
          <h1>${name} ${badge(3)}</h1>
        </main>
        """

    Response.html(page)
end

fn badge(count: Int) -> Html
    Html"<span class='badge'>${count}</span>"
end
```
<!-- expect
dbg line 8: Response.text(profile(testing.request(.Get, "/"))) = Ok("<main>\n  <h1>&lt;nobody&gt; <span class='badge'>3</span></h1>\n</main>")
-->

A slot shows an `Option`'s value or nothing, so
`${if unread > 0 then Some(Html"<b>${unread} new</b>") else None}` shows
its part only when the condition holds. Inside a quoted attribute value it
adds its text or nothing, as in
`class='tab ${if active then Some("active") else None}'`. An unquoted
`class=${if active then Some("active") else None}` writes the attribute or
leaves it out. What a slot in an attribute, a URL or a `style` takes is in
the spec's
[HTML templates](/spec/typed-literals-and-keyword-declarations/#html-templates).

A handler may return any value whose type implements
[`ToResponse`](/reference/http/#interface-toresponse): a `Response`, an
`Html` page, or a `Result` of two such types. A lambda handler that only
ever returns `Ok(...)` names no error type, and the one it leaves open is
`Infallible`, the type with no values. The handler's type,
`(Request) -> ToResponse`, is named
[`http.Handler`](/reference/http/#type-handler), which `Router.new`,
`http.serve` and middleware such as `http.limit_body` take. So a handler
with several steps that can fail returns a `Result` and passes each
failure up with `try`, and the app's error enum says what response each
failure gets. One route list holds both kinds of handler:

```nomi-run
import
    std::html.Html
    std::http.{Request, Response, Route, Router, Status, ToResponse}
    std::http::testing
    std::log.{self, Logger}
end

once logger = Logger.text()

enum AppError
    NotFound
    BadInput {reason: String}
    Internal {reason: String}
end

impl ToResponse for AppError
    fn to_response(error: AppError) -> Response
        case error
            .NotFound ->
                Response.not_found()

            .BadInput{reason:} ->
                Response.error(Status.bad_request, reason)

            .Internal{reason:} ->
                log.error(logger, reason)
                Response.error(Status.internal_server_error, "something went wrong")
        end
    end
end

fn main()
    router = must Router.new([
        Route.to("GET /health", health),
        Route.to_with("GET /users/{id}", show),
        Route.to_with("POST /users/{id}", rename),
    ])

    get = fn target: String -> Router.serve(router, testing.request(.Get, target))
    dbg Response.text(get("/users/7"))
    dbg get("/users/8").status
    dbg Response.text(Router.serve(router, testing.form_request(.Post, "/users/7", [])))
end

fn health(Request) -> Response
    Response{body: .Text("ok")}
end

fn show(Request, user: {id: Int}) -> Result<Html, AppError>
    name = try find_user(user.id)
    Ok(Html"<h1>${name}</h1>")
end

fn find_user(id: Int) -> Result<String, AppError>
    if id == 7 then
        Ok("Ada")
    else
        Err(AppError.NotFound)
    end
end

fn rename(request: Request, user: {id: Int}) -> Result<Html, AppError>
    name = try find_user(user.id)

    renamed =
        Request.form_value(request, "name")
        |> try Option.to_result(AppError.BadInput{reason: "the form has no name"})

    Ok(Html"<h1>${name} is now ${renamed}</h1>")
end
```
<!-- expect
dbg line 40: Response.text(get("/users/7")) = Ok("<h1>Ada</h1>")
dbg line 41: get("/users/8").status = Status(404)
dbg line 42: Response.text(Router.serve(router, testing.form_request(.Post, "/users/7", []))) = Ok("the form has no name\n")
-->

## Serving

`http.listen` binds the server's address, and `http.serve` serves each
request as a task of a [`TaskPool`](/background-work/), so its
`max_running` bounds the requests served at once. A handler's task stops
if the client goes away.
When the program shuts down, at a signal or when `main` returns, the
server stops accepting at once, and the requests it already took finish
within its `shutdown_timeout`:

```nomi-run compile-only
import
    std::http.{self, Request, Response, Route, Router, Server}
    std::supervisors.TaskPool
end

struct App
    web: TaskPool
end

fn boot(Startup) -> Result<App, String>
    Ok(App{web: TaskPool.new(max_running: 256)})
end

fn main() -> Result<Unit, http.Error>
    router = try Router.new([Route.to_with("GET /users/{id}", show)])
    listener = try http.listen(Server{address: ":8080"})
    http.serve(listener, Router.handler(router), App.web)
    Ok(Unit)
end

fn show(Request, user: {id: String}) -> Response
    Response{body: .Text("user ${user.id}")}
end
```

The page cannot listen on a port, so this one does not run here.
`nomi run` serves it on port 8080. `Server{listener: Some(l)}` serves on a
`net.Listener` instead: a Unix socket's, or one systemd's socket
activation passed (`net.inherited_listeners`).

A client has 10 seconds to send its request's headers
(`read_header_timeout:`). `request_timeout:` limits each handler, and past
it the client gets a 503. It does not limit writing the response, so a
WebSocket or a long download runs on.

`http.file_server(dir)` serves a folder from the disk.
`http.file_server_embedded(files)` serves files the program
[embeds](/building-and-shipping/#executables), so a built server needs no
folder beside it.

[Frontends](/frontends/) shows a React or Vue app served this way, with a
Nomi JSON API behind it.

### Request bodies

A handler that reads a posted form with `Request.form` reads at most
10 MB of it, and `Request.multipart_form` at most 32 MB; a larger body is
`Error.BodyTooLarge`. `Request.text` reads a body as text and
`Request.json_as<T>` decodes it as JSON into a `T`, under the 10 MB
limit too. A body that is not JSON of that shape is
`Error.MalformedBody`, and `http.Error` implements `ToResponse`, so a
handler returning `Result<Response, http.Error>` turns it into a 400
through `try`. `Server{max_body: Some(n)}` sets one limit for every
request, and `upload |> http.limit_body(n)` one for a route, such as an
upload route that needs more.

A JSON API handler decodes the body into a type that derives `FromJson`,
and a body without a `title` gets a 400:

```nomi-run
import
    std::http.{self, Request, Response, Status, ToResponse}
    std::http::testing
    std::json.{FromJson, ToJson}
end

struct NewTodo
    title: String
end

derive FromJson for NewTodo

struct Todo
    id:    Int
    title: String
end

derive ToJson for Todo

fn create_todo(request: Request) -> Result<Response, http.Error>
    input: NewTodo = try Request.json_as(request)
    todo = Todo{id: 1, title: input.title}
    Ok(Response.json(todo, status: Status.created))
end

test "a todo is created from its JSON"
    post = fn text: String -> {..testing.request(.Post, "/todos"), body: .Text(text)}

    created = ToResponse.to_response(create_todo(post(`{"title": "milk"}`)))
    assert created.status == Status.created
    assert Response.text(created) == Ok(`{"id":1,"title":"milk"}`)

    refused = ToResponse.to_response(create_todo(post(`{"name": "milk"}`)))
    assert refused.status == Status.bad_request
end
```
<!-- expect
ok a todo is created from its JSON
test result: ok. 1 passed, 0 failed
-->

## Middleware

A middleware takes a handler first and returns a new handler that does
something before or after it. Since a pipe passes its head as the first
argument, a stack of middleware reads top to bottom, each stage wrapping
the ones above it. `http.wrap_routes` wraps one group of routes, such as
every `/admin` route, before they join the others. std::http has `cors`,
`log_requests`, `security_headers`, `request_id`, `limit_body`, `timeout`,
`cross_origin_protection`, `compress`, `basic_auth` and
`method_override`; see the [reference](/reference/http/#httpcors) for
their options. `http.compress()` gzips a response for a client that
takes gzip; [std::compress](/reference/compress/) does the same for any
bytes or stream. `http.basic_auth("admin", check)` returns 401, naming the
realm `admin`, until the browser sends a user and password `check`
accepts. The password reaches `check` as a [`Secret`](/reference/secret/);
compare them with
`hash.equal_in_constant_time?`, never `==`, whose timing shows how much
of a guess was right.

A middleware that finds a value for the handler, such as the signed-in
user, takes a handler that accepts it, as `require_user` does below.
There is no map of values on the request. The handler's type says what it
needs, so the compiler rejects a route that needs a user and is not
wrapped by the middleware that finds one:

```nomi-run
import
    std::http.{self, Cors, Handler, Headers, Origin, Request, Response, Route, Router, Status, ToResponse}
    std::http::testing
end

struct User
    name:  String
    admin: Bool
end

fn main()
    admin = http.wrap_routes([Route.to("GET /admin/stats", stats)], require_admin)
    routes = [Route.to("GET /dashboard", require_user(dashboard))] + admin
    router = must Router.new(routes)

    app =
        Router.handler(router)
        |> http.cors(Cors{origins: [Origin"https://app.example.com"]})
        |> http.security_headers()
        |> http.request_id()

    get =
        fn token: String, path: String ->
            request = testing.request(.Get, path)
            app({..request, headers: Headers[("Authorization", "Bearer ${token}")]})
        end

    dbg Response.text(get("bob", "/dashboard"))
    dbg get("bob", "/admin/stats").status
    dbg Response.text(get("ada", "/admin/stats"))
    dbg app(testing.request(.Get, "/dashboard")).status
    dbg Headers.get(get("ada", "/dashboard").headers, "X-Frame-Options")
end

fn stats(Request) -> Response
    Response{body: .Text("42 users")}
end

fn require_admin(handler: Handler) -> (Request) -> Response
    require_user(fn request, user ->
        if user.admin then
            ToResponse.to_response(handler(request))
        else
            Response.error(Status.forbidden, "admins only")
        end
    end)
end

fn require_user(handler: (Request, User) -> ToResponse) -> (Request) -> Response
    fn request ->
        case signed_in(request)
            Some(user) -> ToResponse.to_response(handler(request, user))
            None       -> Response.error(Status.unauthorized, "sign in first")
        end
    end
end

fn signed_in(request: Request) -> Option<User>
    case Headers.get(request.headers, "Authorization")
        Some("Bearer ada") -> Some(User{name: "Ada", admin: True})
        Some("Bearer bob") -> Some(User{name: "Bob", admin: False})
        _                  -> None
    end
end

fn dashboard(Request, user: User) -> Response
    Response{body: .Text("hello, ${user.name}")}
end
```
<!-- expect
dbg line 28: Response.text(get("bob", "/dashboard")) = Ok("hello, Bob")
dbg line 29: get("bob", "/admin/stats").status = Status(403)
dbg line 30: Response.text(get("ada", "/admin/stats")) = Ok("42 users")
dbg line 31: app(testing.request(.Get, "/dashboard")).status = Status(401)
dbg line 32: Headers.get(get("ada", "/dashboard").headers, "X-Frame-Options") = Some("DENY")
-->

To give every handler a value as an app field, such as a trace ID, set it
with `with` in front of the router, as `traced` does below. A handler passed
to `Route.to` is a function value, so it keeps the app fields in force where
it was made. Build the routes in a top-level `once`, where none are in
force, and each handler reads the fields in force where its request is
served. Routes built in `main` keep `main`'s fields, and nothing reports it.

```nomi-run
import
    std::http.{Headers, Request, Response, Route, Router}
    std::http::testing
end

struct App
    trace_id: Option<String> = None
end

fn boot() -> Result<App, String>
    Ok(App{})
end

once routes = must Router.new([Route.to("GET /orders", orders)])

fn main()
    request = testing.request(.Get, "/orders")
    dbg Response.text(traced({..request, headers: Headers[("X-Trace-Id", "t-1")]}))
end

fn traced(request: Request) -> Response
    with App.trace_id = Headers.get(request.headers, "X-Trace-Id")
    Router.serve(routes, request)
end

fn orders(Request) -> Response
    trace = Option.with_default(App.trace_id, "none")
    Response{body: .Text("orders for trace ${trace}")}
end
```
<!-- expect
dbg line 18: Response.text(traced({..request, headers: Headers[("X-Trace-Id", "t-1")]})) = Ok("orders for trace t-1")
-->

`log_requests(logger)` writes one record per request with its method,
path, status and time. Put it before `request_id` in the pipe, so it runs
inside it and logs the id `request_id` gives the request.

### Sessions

[std::sessions](/reference/sessions/) keeps a value of your own type
across requests in one cookie, sealed with AES-256-GCM by [std::cipher](/reference/cipher/) under a key derived from a secret the app holds.
To encrypt other data at rest, such as a database field or a token, seal it with std::cipher directly.
`sessions.with_session(store)` is middleware that hands the handler the
session beside the request, as a `Session<T>`, so `require_user` can be
built on it. A handler changes the session with `Session.set` or
`Session.clear` and writes it onto its response with `sessions.write`; a
response that writes nothing leaves the cookie alone. `Session.add_flash`
leaves a message the next request reads once, in `session.flash`. A cookie
that was changed or has expired reads as no session:

```nomi-run
import
    std::html.Html
    std::http.{self, CrossOrigin, Headers, Request, Response, Route, Router, Status, ToResponse}
    std::http::testing
    std::json.{FromJson, ToJson}
    std::sessions.{self, CookieStore, Session, SessionKey}
end

struct Visit
    user: String
end

derive ToJson for Visit
derive FromJson for Visit

// A real app derives the key in boot, from a secret in its environment.
once store = CookieStore{
    key: must SessionKey.derive("a secret of 32 bytes or more, kept out of git"),
}

fn main()
    routes = [
        Route.to("POST /sign-in",  sessions.with_session(sign_in, store)),
        Route.to("POST /sign-out", sessions.with_session(sign_out, store)),
        Route.to("GET /dashboard", require_user(dashboard)),
    ]

    app = Router.handler(must Router.new(routes)) |> http.cross_origin_protection(CrossOrigin{})
    signed_in = app(testing.form_request(.Post, "/sign-in", [("user", "Ada")]))
    cookie = must List.first(Response.cookies(signed_in))
    dbg Response.text(app(Request.add_cookie(testing.request(.Get, "/dashboard"), cookie)))
    dbg app(testing.request(.Get, "/dashboard")).status

    forged = {
        ..testing.form_request(.Post, "/sign-out", []),
        headers: Headers[("Sec-Fetch-Site", "cross-site")],
    }

    dbg app(Request.add_cookie(forged, cookie)).status
end

fn sign_in(request: Request, session: Session<Visit>) -> Response
    user = Request.form_value(request, "user") |> Option.with_default("")

    Response.redirect(request, "/dashboard", Status.see_other)
    |> sessions.write(Session.set(session, Visit{user:}))
end

fn dashboard(Request, visit: Visit) -> Html
    Html"<h1>Hello, ${visit.user}</h1>"
end

fn sign_out(request: Request, session: Session<Visit>) -> Response
    Response.redirect(request, "/", Status.see_other) |> sessions.write(Session.clear(session))
end

fn require_user(handler: (Request, Visit) -> ToResponse) -> (Request) -> Response
    check =
        fn request: Request, session: Session<Visit> ->
            case session.value
                Some(visit) -> ToResponse.to_response(handler(request, visit))
                None        -> Response.redirect(request, "/sign-in", Status.see_other)
            end
        end

    sessions.with_session(check, store)
end
```
<!-- expect
dbg line 31: Response.text(app(Request.add_cookie(testing.request(.Get, "/dashboard"), cookie))) = Ok("<h1>Hello, Ada</h1>")
dbg line 32: app(testing.request(.Get, "/dashboard")).status = Status(303)
dbg line 39: app(Request.add_cookie(forged, cookie)).status = Status(403)
-->

There is no CSRF token. `cross_origin_protection` refuses a `POST`, `PUT`,
`PATCH` or `DELETE` that the browser says came from another origin, and
the session cookie is `SameSite=Lax`, so a browser leaves it off a form
another site posts. Keep `GET` routes free of changes, since neither
check stops them.

The sign-in above takes any name. A real one checks a password against
a hash stored with the user. [std::passwords](/reference/passwords/)
makes the hash, PBKDF2-SHA256 with a random salt, and checks it in
constant time; the stored string records how it was made, so
`passwords.needs_rehash?` says when to store a new one at sign-in:

```nomi
stored = try passwords.hash(form.password)

// at sign-in:
if passwords.verify(form.password, user.password_hash) == Ok(True) then ...
```

Pass `hasher: Argon2id{}` to hash with Argon2id instead. `Scrypt` and
`Bcrypt` are there too, and `verify` takes the list of hashers whose
hashes the app may hold. For an
API whose clients send a bearer token instead of a cookie,
[std::jwt](/reference/jwt/) signs and checks JSON Web Tokens.

## Storing files

Uploaded files go in a [`Store`](/reference/storage/), which keeps each
file whole under a key. `storage.local(root)` keeps them in a directory, and
`std::storage::testing.Memory` in memory for tests. To keep them in a bucket
on any S3-protocol server, run
`nomi add github.com/nomi-language/nomi/lib/storage/s3` and follow
[its manual](https://github.com/nomi-language/nomi/tree/main/lib/storage/s3#readme).
Code that stores files takes a `Store`, so boot picks the backend and the
rest of the code doesn't change. `Store.url` returns where a file can be fetched, and
`storage.handler` serves a store's files through the app with their stored
content type:

```nomi-run
import
    std::http.{Headers, Route, Router}
    std::http::testing
    std::storage.{self, Store}
    std::storage::testing.Memory
    std::url.Url
end

fn main()
    response =
        concurrent scope
            store = Memory.new(scope, public_base: Url"/files/")
            dbg "${must save_avatar(store, 7, String.to_bytes("png"))}"

            files = storage.handler(store)
            router = must Router.new([Route.to_with("GET /files/{key...}", fn r, _ -> files(r))])
            Router.serve(router, testing.request(.Get, "/files/avatars/7.png"))
        end

    dbg Headers.get(response.headers, "Content-Type")
end

fn save_avatar(store: Store, user: Int, image: Bytes) -> Result<Url, storage.Error>
    key = "avatars/${user}.png"
    try Store.put(store, key, image, "image/png")
    Store.url(store, key)
end
```
<!-- expect
dbg line 13: "${must save_avatar(store, 7, String.to_bytes("png"))}" = "/files/avatars/7.png"
dbg line 20: Headers.get(response.headers, "Content-Type") = Some("image/png")
-->

A key is segments separated by `/`. A segment may hold spaces,
punctuation and letters of any script, but not a control character or a
`\`, and it may not start with a dot. So a key taken from a request
cannot reach outside a local store's directory.

`Store.list(store, ListOptions{prefix: "avatars/", delimiter: "/"})`
returns a page of the keys under a prefix, in order, with the deeper keys
folded into their common prefixes, and `storage.list_all` follows the
pages to the end.

## WebSockets

A WebSocket keeps one connection open, and either end sends messages on
it whenever it likes. A handler accepts one with `websocket.accept`, which
returns the `101 Switching Protocols` response and then runs its function
over the connection, on the request's task, until the function returns.
`WebSocket.receive` returns `Ok(None)` once the client has closed, and any
task may call `WebSocket.send`, so an actor can hold a room's connections
and broadcast to them:

```nomi-run compile-only
import
    std::actors.Actor
    std::http.{self, Request, Response, Server}
    std::supervisors.{Supervisor, TaskPool}
    std::websocket.{self, WebSocket}
end

struct App
    web:     TaskPool
    members: Actor<Map<Int, WebSocket>>
end

fn boot(Startup) -> Result<App, String>
    Ok(App{web: TaskPool.new(max_running: 256), members: Actor.new(Supervisor.new(), {})})
end

fn main() -> Result<Unit, http.Error>
    listener = try http.listen(Server{address: ":8080"})
    http.serve(listener, chat, App.web)
    Ok(Unit)
end

fn chat(request: Request) -> Response
    websocket.accept(request, fn ws ->
        _ = Actor.send(App.members, fn members -> Map.put(members, WebSocket.id(ws), ws))

        _ = WebSocket.each(ws, fn message ->
            if .Text(text) = message then
                _ = Actor.send(App.members, fn members -> broadcast(members, text))
            end
        end)

        _ = Actor.send(App.members, fn members -> Map.remove(members, WebSocket.id(ws)))
    end)
end

// Sends `text` to everyone in the room, which stays as it is.
fn broadcast(members: Map<Int, WebSocket>, text: String) -> Map<Int, WebSocket>
    Iter.each(Map.values(members), fn ws ->
        _ = WebSocket.send_text(ws, text)
    end)

    members
end
```

`accept` refuses a page from another origin with `403` unless
`AcceptOptions.allowed_origins` lists it, and closes a connection whose
message is over `max_message_size`, 1 MiB unless set. A client connects
with `websocket.connect(Url"wss://example.com/chat")`. A test hands a
handler a connection in memory with `std::http::testing.open_websocket`:

```nomi-run
import
    std::http.{Request, Response}
    std::http::testing
    std::websocket.{self, Message, WebSocket}
end

fn shout(request: Request) -> Response
    websocket.accept(request, fn ws ->
        _ = WebSocket.each(ws, fn message ->
            if .Text(text) = message then
                _ = WebSocket.send_text(ws, String.uppercase(text))
            end
        end)
    end)
end

test "the server shouts back"
    heard = testing.open_websocket(shout, "/", fn ws ->
        _ = WebSocket.send_text(ws, "hello")
        WebSocket.receive(ws)
    end)

    assert Ok(reply) = heard
    assert reply == Ok(Some(Message.Text("HELLO")))
end
```
<!-- expect
ok the server shouts back
test result: ok. 1 passed, 0 failed
-->

Middleware sees the `101` response when the handler returns it, so
`log_requests` logs the handshake and `compress` leaves it alone. Neither
`timeout` nor `Server.request_timeout` stops the connection after it.

## Testing against a real server

A test that needs a real connection, for a client's redirects, cookies or
timeouts, runs a server with `std::http::testing.with_server`. It serves a
handler on a free port of 127.0.0.1 while its body runs, then shuts down:

```nomi-run compile-only
import
    std::http.{Client, Request, Response}
    std::http::testing
end

fn hello(Request) -> Response
    Response{body: .Text("hi")}
end

test "a client reaches the server"
    said = testing.with_server(hello, fn server ->
        Client.get(server.client, server.url) |> Result.map(Response.text)
    end)

    assert said == Ok(Ok("hi"))
end
```

## HTTPS

`Server{address: ":8443", tls: Some(ServerConfig{certificates: [certificate]})}`
serves HTTPS, with a [`tls.Certificate`](/reference/tls/) loaded from PEM
files. `with_server(handler, tls: True, ...)` makes a certificate for the
test, and `server.client` trusts it.

## Sending email

[`std::mail`](/reference/mail/) sends a `Message` through a `Mailer`. In
production the mailer is `mail.smtp(...)`, which reaches any SMTP relay or a
local catcher such as Mailpit. A test passes std::mail::testing's `Memory`,
which keeps what it is sent:

```nomi-run
import
    std::mail.{self, Address, Mailer, Message}
    std::mail::testing.Memory
end

fn send_receipt(mailer: Mailer, email: String, order: Int) -> Result<Unit, mail.Error>
    Mailer.send(mailer, Message{
        from:    try Address.parse("Shop <orders@example.com>"),
        to:      [try Address.new(email)],
        subject: "Receipt for order ${order}",
        text:    Some("Thanks for order ${order}."),
    })
end

test "the receipt goes to the customer"
    sent =
        concurrent scope
            memory = Memory.new(scope)
            must send_receipt(memory, "ana@example.com", 42)
            Memory.sent(memory)
        end

    assert [message] = sent
    assert message.subject == "Receipt for order 42"
end
```
<!-- expect
ok the receipt goes to the customer
test result: ok. 1 passed, 0 failed
-->

[Frontends](/frontends/) is next. It shows the ways to build the pages of a
Nomi web app.
