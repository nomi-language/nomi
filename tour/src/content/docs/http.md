---
title: "HTTP"
description: "Write handlers, route requests by checked patterns, serve them, read forms and JSON, build pages from checked templates, send requests, and test it all with no network."
---

[`std::http`](/reference/http/) is an HTTP server and client. A handler is a
function that takes a `Request` and returns a `Response`, so a test calls it
like any other function.

## Handlers and routes

A [`Router`](/reference/http/#struct-router) picks the handler for each
request by a `Route`, which is a method and a path pattern. `{id}` in a
pattern is a wildcard, and the route's type says what it holds: `GET
/users/{id}` with an `Int` id is a `Route<{id: Int}>`.

`Route.to` pairs a route that has no wildcards with its handler.
`Route.to_with` does the same for one that has them, and hands the handler
their values. The page cannot listen on a port, so `main` passes each request
to the router itself:

```nomi-run
import
    std::http.{Request, Response, Route, Router}
    std::http::testing
end

fn main()
    user: Route<{id: Int}> = "GET /users/{id}"
    router = must Router.new([Route.to("GET /health", health), Route.to_with(user, show)])
    get = fn path: String -> Router.serve(router, testing.request(.Get, path))

    dbg Response.text(get("/users/7"))
    dbg get("/users/ann").status
    dbg "${Route.path_with(user, {id: 8})}"
end

fn health(Request) -> Response
    Response{body: .Text("ok")}
end

fn show(Request, user: {id: Int}) -> Response
    Response{body: .Text("user ${user.id}")}
end
```
<!-- expect
dbg line 11: Response.text(get("/users/7")) = Ok("user 7")
dbg line 12: get("/users/ann").status = Status(404)
dbg line 13: "${Route.path_with(user, {id: 8})}" = "/users/8"
-->

`ann` is not an `Int`, so `/users/ann` gets a 404, as a path no route matches
does. A path that matches under another method only gets a 405.
`Route.path_with` fills the values into a link.

The route can also be written where it is used, as `"GET /health"` is above.
`Route.to_with("GET /users/{id}", show)` takes the wildcard's type from
`show`.

The compiler checks a route literal. A malformed pattern is an error, and so
is a wildcard that doesn't match the route's type:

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

`Router.new` returns an `Err` when two routes match the same requests, since
each literal is checked on its own.

## Serving

`http.listen` opens the port, and `http.serve` handles each request as a task
in a scope, here [the program's](/concurrency/#the-programs-scope):

```nomi-run compile-only
import std::http.{self, Request, Response, Route, Router, Server}

struct App
    scope: ConcurrentScope
end

fn boot(startup: Startup) -> Result<App, String>
    Ok(App{scope: Startup.scope(startup)})
end

fn main() -> Result<Unit, http.Error>
    router = try Router.new([Route.to_with("GET /users/{id}", show)])
    listener = try http.listen(Server{address: ":8080"})
    http.serve(listener, Router.handler(router), App.scope)
    Ok(Unit)
end

fn show(Request, user: {id: Int}) -> Response
    Response{body: .Text("user ${user.id}")}
end
```

`http.serve` blocks. It returns only when the program is told to stop, by
Ctrl-C or a signal. Then the server stops accepting requests at once, and the
requests it already took have up to five seconds to finish.

A request's task stops if the client goes away.
[`Server`](/reference/http/#struct-server) has the time limits:
`request_timeout`, for example, ends a handler that takes too long and sends
the client a 503.

## Reading a request

A query parameter is not part of the route. `Url.query_values` reads the
query from the request's URL, so this is `Some("2")` for `/posts?page=2`:

```nomi
page = Url.query_values(request.url) |> Query.get("page")
```

`Request.form_value(request, "email")` reads a field of a posted form, and
[Frontends](/frontends/#pages-rendered-on-the-server) shows a whole form.
`Request.json_as` decodes a JSON body into a type that derives `FromJson`:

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

This handler returns a `Result`. The router turns its `Err` into a response,
and the test does the same with `ToResponse.to_response`. A body with no
`title` is an `http.Error`, which becomes a 400.

These functions read at most 10 MB of a body, and 32 MB of a form with
files. `http.limit_body` sets another limit for a route.

## Pages

A handler can return a page as [`Html`](/reference/html/). An `Html"..."`
literal is a template that the compiler checks, so an unclosed tag is a
compile error:

```nomi-run
import
    std::html.Html
    std::io
end

fn main()
    io.print(Html.to_string(profile("<Ada>", 3)))
end

fn profile(name: String, unread: Int) -> Html
    Html"""
    <main>
      <h1>${name} ${badge(unread)}</h1>
    </main>
    """
end

fn badge(count: Int) -> Html
    Html"<span class='badge'>${count}</span>"
end
```
<!-- expect
<main>
  <h1>&lt;Ada&gt; <span class='badge'>3</span></h1>
</main>
-->

Each `${...}` is escaped for where it stands, so the `<Ada>` above arrives as
text, not as a tag. A `${...}` that holds `Html` is put in as it is.

A `${...}` can hold an `Option`, and shows nothing for `None`.
`${if unread > 0 then Some(badge(unread)) else None}` leaves the badge out
when there is nothing to read. The spec's
[HTML templates](/spec/typed-literals-and-keyword-declarations/#html-templates)
covers attributes, URLs and styles.

## Errors

A handler may return a `Response`, an `Html`, or a `Result` of them. Give
your error type an impl of
[`ToResponse`](/reference/http/#interface-toresponse), and a handler can pass
each failure up with `try`:

```nomi-run
import
    std::html.Html
    std::http.{Request, Response, Route, Router, Status, ToResponse}
    std::http::testing
end

enum AppError
    NotFound
    BadInput {reason: String}
end

impl ToResponse for AppError
    fn to_response(error: AppError) -> Response
        case error
            .NotFound          -> Response.not_found()
            .BadInput{reason:} -> Response.error(Status.bad_request, reason)
        end
    end
end

fn main()
    router = must Router.new([Route.to_with("POST /users/{id}", rename)])

    post =
        fn path: String, form: List<(String, String)> ->
            Router.serve(router, testing.form_request(.Post, path, form))
        end

    dbg Response.text(post("/users/7", [("name", "Grace")]))
    dbg Response.text(post("/users/7", []))
    dbg post("/users/8", [("name", "Grace")]).status
end

fn rename(request: Request, user: {id: Int}) -> Result<Html, AppError>
    name = try find_user(user.id)

    renamed =
        Request.form_value(request, "name")
        |> try Option.to_result(AppError.BadInput{reason: "the form has no name"})

    Ok(Html"<h1>${name} is now ${renamed}</h1>")
end

fn find_user(id: Int) -> Result<String, AppError>
    if id == 7 then
        Ok("Ada")
    else
        Err(AppError.NotFound)
    end
end
```
<!-- expect
dbg line 29: Response.text(post("/users/7", [("name", "Grace")])) = Ok("<h1>Ada is now Grace</h1>")
dbg line 30: Response.text(post("/users/7", [])) = Ok("the form has no name\n")
dbg line 31: post("/users/8", [("name", "Grace")]).status = Status(404)
-->

## Middleware

A middleware takes a handler and returns a new one that does something before
or after it. Std has the common ones, and a pipe stacks them, each stage
wrapping the stages above it. `require_user` below is the program's own. It
finds who is signed in and hands that to the handler as a second argument:

```nomi-run
import
    std::http.{self, Headers, Request, Response, Route, Router, Status, ToResponse}
    std::http::testing
end

struct User
    name: String
end

fn main()
    router = must Router.new([Route.to("GET /dashboard", require_user(dashboard))])
    app = Router.handler(router) |> http.security_headers() |> http.request_id()

    request = testing.request(.Get, "/dashboard")
    dbg app(request).status

    signed_in = {..request, headers: Headers[("Authorization", "Bearer ada")]}
    response = app(signed_in)
    dbg Response.text(response)
    dbg Headers.get(response.headers, "X-Frame-Options")
end

fn dashboard(Request, user: User) -> Response
    Response{body: .Text("hello, ${user.name}")}
end

fn require_user(handler: (Request, User) -> ToResponse) -> (Request) -> Response
    fn request ->
        case signed_in_user(request)
            Some(user) -> ToResponse.to_response(handler(request, user))
            None       -> Response.error(Status.unauthorized, "sign in first")
        end
    end
end

fn signed_in_user(request: Request) -> Option<User>
    case Headers.get(request.headers, "Authorization")
        Some("Bearer ada") -> Some(User{name: "Ada"})
        _                  -> None
    end
end
```
<!-- expect
dbg line 15: app(request).status = Status(401)
dbg line 19: Response.text(response) = Ok("hello, Ada")
dbg line 20: Headers.get(response.headers, "X-Frame-Options") = Some("DENY")
-->

`dashboard` takes a `User`, so a route that forgets `require_user` does not
compile. `http.wrap_routes` puts a middleware around a group of routes, such
as every `/admin` route. The [reference](/reference/http/#middleware) has the
rest, among them `cors`, `log_requests`, `compress`, `timeout` and
`basic_auth`.

Build the router in a top-level `once` when a middleware sets an app field
with `with`, such as a trace ID or the reader's locale. A handler
keeps the [app fields](/app-fields/) in force where its route was made, so one
routed in `main` keeps `main`'s. A `once` runs with no app fields, so its
handlers read the ones in force when the request comes in.

## Making requests

`http.get` fetches a URL and returns the whole response. `http.post` sends a
body, and `http.fetch` sends a `Request` you build. A status is not an error:
a 404 is a `Response` like a 200, and `Status.success?` tells them apart. An
`Err` means that no response arrived.

The page cannot reach the network, so `main` runs `greeting` under
[`std::http::testing.run`](/reference/http/testing/), as a test does. It
responds to each request with a function:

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

`Url"..."` is a [checked literal](/typed-literals/#checked-literals), which
escapes each `${...}`, so `ann b` goes out as `ann%20b`. A request that gets
no response within 30 seconds is an `Err`, and a `Client` made from
[`ClientOptions`](/reference/http/#struct-clientoptions) waits longer or
shorter.

A test that needs a real connection, to check redirects or cookies for
example, runs a server on a free port with
[`testing.with_server`](/reference/http/testing/#testingwith_server).

## What else is there

- **Sessions.** [`std::sessions`](/reference/sessions/) keeps a value of your
  own type across requests, in one encrypted cookie.
- **Passwords.** [`std::passwords`](/reference/passwords/) hashes a password
  to store and checks one typed at sign-in.
- **API tokens.** [`std::jwt`](/reference/jwt/) signs and checks JSON Web
  Tokens, for clients that send a token instead of a cookie.
- **Files.** `http.file_server` serves a folder, and
  [`std::storage`](/reference/storage/) keeps uploaded files in a directory or
  an S3 bucket.
- **WebSockets.** [`std::websocket`](/reference/websocket/) keeps a connection
  open, on which both ends send messages.
- **HTTPS.** `Server` takes a [`tls.Certificate`](/reference/tls/) loaded from
  PEM files.
- **Email.** [`std::mail`](/reference/mail/) sends a message through any SMTP
  server, and keeps what it is sent in a test.

[Frontends](/frontends/) is next. It shows the ways to build the pages of a
Nomi web app.
