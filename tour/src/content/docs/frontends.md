---
title: "Frontends"
description: "Build the frontend of a Nomi app: server-rendered HTML templates, a React or Vue app over a Nomi JSON API, or Nomi compiled to WebAssembly in the page."
---

A Nomi web app can draw its pages in three ways.

**Pages rendered on the server.** Handlers answer with `Html` built from
checked templates, and the browser gets finished pages. There is no build
step and no JavaScript toolchain. This is the default, and it covers most
apps. A page can still include a script for progressive enhancement, such
as htmx or Stimulus, which swaps in fragments your handlers render.

**A JavaScript frontend.** React, Vue, Svelte or any other framework built
with Vite runs in the browser, and Nomi serves its JSON API and its built
files from one executable. Pick this when the interface holds a lot of
client-side state, or when your team already writes one.

**Nomi in the page.** `nomi build --web` compiles a Nomi program to
WebAssembly, and a page runs it or calls its functions. Pick this for logic
you want to run on the client, such as a calculation the server already
does that the page should repeat offline. The download is the program and
the VM together, about 2 MB with brotli for hello world.

## Pages rendered on the server

A component is a function that returns `Html`, and a page is a component
that takes the others as arguments. A form posts to a route, and its
handler reads the fields with `Request.form_value`. When the input is
wrong, the handler renders the form again with the error. When it is
right, it redirects with a 303, so a reload does not post twice:

```nomi-run
import {
    std::html.Html
    std::http.{Body, Headers, Request, Response, Route, Router, Status}
    std::http_testing
    std::url.Query
}

fn layout(title: String, content: Html) -> Html {
    Html"""
    <html>
      <head>
        <title>${title}</title>
        <script src='/static/htmx.min.js' defer></script>
      </head>
      <body>${content}</body>
    </html>
    """
}

fn signup_form(email: String, error: Maybe<String>) -> Html {
    Html"""
    <form method='post' action='/signup'>
      <input name='email' value='${email}'>
      ${Maybe.map(error, fn e -> Html"<p class='error'>${e}</p>")}
      <button>Sign up</button>
    </form>
    """
}

fn show_signup(_request: Request) -> Html {
    layout("Sign up", signup_form("", None))
}

fn signup(request: Request) -> Response {
    email = Request.form_value(request, "email") |> Maybe.with_default("")

    if not String.contains(email, "@") {
        page = layout("Sign up", signup_form(email, Some("That is not an email address.")))
        return #{..Response.html(page), status: Status.unprocessable_entity}
    }

    Response.redirect(request, "/welcome", Status.see_other)
}

fn main() {
    router = Router.new([#(Route`GET /signup`, show_signup), #(Route`POST /signup`, signup)])!

    post = fn email: String -> {
        request = http_testing.request(.Post, "/signup")
        form = #("Content-Type", "application/x-www-form-urlencoded")

        Router.serve(
            router,
            #{..request, headers: Headers[form], body: Body.Form(Query[#("email", email)])},
        )
    }

    dbg post("ada@example.com").status
    bad = post("<ada>")
    dbg bad.status
    dbg Response.text(bad)
}
```
<!-- expect
dbg line 58: post("ada@example.com").status = Status(303)
dbg line 60: bad.status = Status(422)
dbg line 61: Response.text(bad) = Ok("<html>\n  <head>\n    <title>Sign up</title>\n    <script src='/static/htmx.min.js' defer></script>\n  </head>\n  <body><form method='post' action='/signup'>\n  <input name='email' value='&lt;ada&gt;'>\n  <p class='error'>That is not an email address.</p>\n  <button>Sign up</button>\n</form></body>\n</html>")
-->

Each `${...}` is escaped for where it stands, so the `<ada>` typed into the
form comes back as text in the `value` attribute. A slot holding a `Maybe`
shows its value or nothing. Static files such as the htmx script and a
stylesheet go in a folder the program embeds and serves with
`http.file_server_embedded`, as the next section does with a Vite build.
[HTTP](/http/#handlers-and-routes) covers templates, routes and errors in
depth.

## A JavaScript frontend

Keep the frontend in a `web/` folder beside the Nomi code. Vite builds it
into `web/dist`, and the Nomi program embeds that folder:

```
todo/
  app.nomi            routes, serving, main
  api.nomi            the JSON types and their handlers
  web/
    package.json
    vite.config.ts
    src/
      api.ts          written by nomi types
      main.tsx
    dist/             written by npm run build
```

### The API

An API handler answers with a `Json` body. A type the frontend reads
derives `ToJson`, and is `pub` so that `nomi types` declares it:

```nomi-run
import {
    std::http.{Request, Response}
    std::http_testing
    std::json.ToJson
}

pub struct Todo {
    id: Int
    title: String
    done: Bool
}

derive ToJson for Todo

pub fn list_todos(_request: Request) -> Response {
    todos = [
        Todo{id: 1, title: "Write the API", done: True},
        Todo{id: 2, title: "Write the page", done: False},
    ]

    Response{body: .Json(ToJson.to_json(todos))}
}

fn main() {
    dbg Response.text(list_todos(http_testing.request(.Get, "/api/todos")))
}
```
<!-- expect
dbg line 25: Response.text(list_todos(http_testing.request(.Get, "/api/todos"))) = Ok("[{\"id\":1,\"title\":\"Write the API\",\"done\":true},{\"id\":2,\"title\":\"Write the page\",\"done\":false}]")
-->

### Shared types

`nomi types` writes a TypeScript declaration for each `pub` type of the
files it is given that crosses as JSON. `nomi types api.nomi -o
web/src/api.ts` writes:

```ts
export interface Todo {
  id: number;
  title: string;
  done: boolean;
}
```

Run it from an npm script before Vite starts or builds, so a change to a
Nomi type shows up as a TypeScript error in the frontend. npm runs scripts
in `web/`, so the path goes up a level:

```json
{
  "scripts": {
    "types": "nomi types ../api.nomi -o src/api.ts",
    "dev": "npm run types && vite",
    "build": "npm run types && tsc -b && vite build"
  }
}
```

The frontend imports the types and calls the API with a plain `fetch`:

```ts
import type { Todo } from "./api";

export async function listTodos(): Promise<Todo[]> {
  const response = await fetch("/api/todos");
  if (!response.ok) throw new Error(`GET /api/todos: ${response.status}`);
  return response.json();
}
```

The [tooling reference](/tooling/commands/#typescript-types-nomi-types)
says how each Nomi type maps to TypeScript.

### Developing

Run the two servers side by side: `nomi run app.nomi` serves the API on
port 8080, and `npm run dev` in `web/` serves the frontend on Vite's port
with hot reloading. Vite's `server.proxy` forwards every `/api` request to
Nomi, so the page calls the API on its own origin and needs no CORS
headers. The compression plugin, `vite-plugin-compression2`, is for the
release build below:

```ts
// web/vite.config.ts
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import { compression } from "vite-plugin-compression2";

export default defineConfig({
  plugins: [react(), compression()],
  server: {
    proxy: { "/api": "http://localhost:8080" },
  },
});
```

`app.nomi` embeds `web/dist`. Until the first `npm run build` writes it,
`nomi run` warns that `web/dist` does not exist and serves the API with an
empty frontend; the next run after a build embeds it.

### Serving the build

`app.nomi` routes `/api` to the handlers and everything else to the
embedded build:

```nomi-run compile-only
// FILE: app.nomi
import {
    std::embed.Files
    std::http.{self, Route, Router, Server}
    std::supervisors.Supervisor
    api
}

embed web `web/dist`

struct App {
    server: Supervisor
}

fn boot(_startup: Startup) -> Result<App, String> {
    Ok(App{server: Supervisor.new(max_running: 256)})
}

fn main() -> Result<Unit, http.Error> {
    frontend = http.file_server_embedded(
        Files.sub(web, "web/dist")!,
        single_page: True,
        immutable: ["assets"],
    )

    routes = [#(Route`GET /api/todos`, api.list_todos), #(Route`/`, frontend)]
    listener = http.listen(Server{address: ":8080"})?
    http.serve(listener, Router.handler(Router.new(routes)?), App.server)
    Ok(Unit)
}

// FILE: api.nomi
import {
    std::http.{Request, Response}
    std::json.ToJson
}

pub struct Todo {
    id: Int
    title: String
    done: Bool
}

derive ToJson for Todo

pub fn list_todos(_request: Request) -> Response {
    todos = [
        Todo{id: 1, title: "Write the API", done: True},
        Todo{id: 2, title: "Write the page", done: False},
    ]

    Response{body: .Json(ToJson.to_json(todos))}
}

// FILE: web/dist/index.html
<div id="root"></div>
```

`single_page: True` answers a browser's request for a page route such as
`/settings` with `index.html`, so the client-side router takes it from
there, while a missing `/assets/x.js` stays a 404. Every file goes out
with its SHA-256 as its `ETag`, so an unchanged `index.html` costs a 304.
Vite names the files under `assets` by their contents' hash, and
`immutable: ["assets"]` lets a browser keep them for a year. The
compression plugin writes a `.br` and a `.gz` beside each file, and the
server sends one in its place to a browser that takes it
([reference](/reference/http/#httpserve_embedded)).

### Releasing

`npm run build` in `web/` writes `web/dist`, and then `nomi build app.nomi`
embeds it into one executable. The frontend must be built first:
`nomi build` carries whatever `web/dist` holds when it runs, and refuses
to build while `web/dist` does not exist:

```console
$ (cd web && npm run build)
$ nomi build app.nomi
```

The executable needs no `web/` folder beside it.

## Nomi in the page

`nomi build --web` writes a folder a static host serves, holding the program
as WebAssembly and the JavaScript that runs it, and `nomi run --web` serves
it while you work. A function marked `export fn` can be called from the
page's own JavaScript, with values passed as JSON. [Building &
Shipping](/building-and-shipping/#web-pages) covers both, and [Calling Nomi
from a page](/building-and-shipping/#calling-nomi-from-a-page) shows a page
calling a program's functions.

[Background Work](/background-work/) is next. It keeps work running after
the call that started it.
