package stdhttp_test

import (
	"strings"
	"testing"
)

// serverProgram serves handle on 127.0.0.1, port 0, under a supervisor boot
// makes, and runs main's requests against it with std/http's own client.
const serverProgram = `import std::http
import std::http.{Body, Client, ClientOptions, Cookie, CookieJar, Headers, Listener, Request, Response, Server, Status}
import std::duration.Duration
import std::io.{self, Writer}
import std::supervisors.Supervisor
import std::tasks.Owner
import std::url.Url

struct App
    web: Supervisor
end

fn boot(_startup: Startup) -> Result<App, String>
    Ok(App{web: Supervisor.new(max_running: 8)})
end

fn handle(request: Request) -> Response
    case request.url.path
        "/hello" ->
            Response{body: Body.Text("hello ${Request.user_agent(request) |> Option.with_default("?")}")}

        "/echo" ->
            text = must Bytes.to_string(must Body.read_all(request.body))
            Response{status: Status.created, body: Body.Text("${request.method} ${text}")}

        "/stream" ->
            Response{
                headers: Headers.set(Headers[], "Content-Type", "text/event-stream"),
                body: Body.Produce(fn w ->
                    try Writer.print(w, "data: one")
                    try Writer.flush(w)
                    Writer.print(w, "data: two")
                end),
            }

        "/trap" ->
            todo

        "/login" ->
            Response.set_cookie(Response{body: Body.Text("in")}, Cookie{name: "user", value: "ann", path: Some("/")})

        "/whoami" ->
            Response{body: Body.Text(Request.cookie(request, "user") |> Option.map(fn c -> c.value) |> Option.with_default("nobody"))}

        _ ->
            Response{status: Status.not_found, body: Body.Text("no ${request.url.path}")}
    end
end

fn get(base: String, path: String) -> String
    response = must http.get(must Url.parse("${base}${path}"))
    "${Status.code(response.status)} ${must Response.text(response)}"
end

fn main()
    listener = must http.listen(Server{address: "127.0.0.1:0", request_timeout: Some(Duration.seconds(30))})
    _ = Owner.spawn(App.web, fn -> http.serve(listener, handle, App.web))
    base = "http://${Listener.address(listener)}"
    io.print(get(base, "/hello"))
    posted = must http.post(must Url.parse("${base}/echo"), Body.Text("hi"))
    io.print("${Status.code(posted.status)} ${must Response.text(posted)}")
    io.print(get(base, "/stream"))
    io.print(get(base, "/trap"))
    io.print(get(base, "/nope"))
    client = Client.new(ClientOptions{cookies: Some(CookieJar.new())})
    _ = must Client.get(client, must Url.parse("${base}/login"))
    who = must Client.get(client, must Url.parse("${base}/whoami"))
    io.print("cookie ${must Response.text(who)}")
    io.print(get(base, "/whoami"))
    Listener.shutdown(listener)
end
`

// A server answers requests with a Nomi handler, under a request_timeout
// none of them reaches: a body read and echoed, a produced stream, a
// trapping handler's 500, and a 404 the handler chose.
func TestServer_AnswersWithAHandler(t *testing.T) {
	got := run(t, serverProgram)
	want := []string{
		"200 hello nomi",
		"201 POST hi",
		"200 data: one\ndata: two",
		"500 Internal Server Error",
		"404 no /nope",
		"cookie ann",
		"200 nobody",
	}
	for _, w := range want {
		if !strings.Contains(got, w) {
			t.Errorf("output lacks %q:\n%s", w, got)
		}
	}
}

// A handler past the server's request_timeout is stopped and its client
// gets a 503, and the server goes on to answer the next request: on a
// server http.serve runs under a supervisor, and on one
// testing.with_server runs as tasks of a block, which a request canceled
// by its deadline used to end. The timeout bounds the handler's return and
// not the writing of its response, so a body produced for longer than it
// arrives whole, and a WebSocket answers past it.
func TestServer_RequestTimeoutAnswers503AndTheServerGoesOn(t *testing.T) {
	got := run(t, `import std::duration.Duration
import std::http
import std::http.{Body, Client, Listener, Request, Response, Server, Status}
import std::http::testing
import std::io.{self, Writer}
import std::supervisors.Supervisor
import std::tasks.Owner
import std::timer
import std::url.Url
import std::websocket.{self, Message, WebSocket}

struct App
    web: Supervisor
end

fn boot(_startup: Startup) -> Result<App, String>
    Ok(App{web: Supervisor.new(max_running: 8)})
end

fn handle(request: Request) -> Response
    case request.url.path
        "/slow" ->
            timer.sleep(Duration.seconds(30))
            Response{body: Body.Text("late")}

        "/long" ->
            Response{
                body: Body.Produce(fn w ->
                    try Writer.print(w, "first ")
                    try Writer.flush(w)
                    timer.sleep(Duration.milliseconds(300))
                    Writer.print(w, "last")
                end),
            }

        "/socket" ->
            websocket.accept(request, fn ws ->
                timer.sleep(Duration.milliseconds(300))
                _ = WebSocket.send_text(ws, "still here")
            end)

        _ ->
            Response{body: Body.Text("fast")}
    end
end

// show is a response on one line, each newline of its body a "|".
fn show(path: String, response: Response) -> String
    "${path} ${Status.code(response.status)} ${String.replace(must Response.text(response), "\n", "|")}"
end

fn main()
    limited = Server{request_timeout: Some(Duration.milliseconds(100))}
    listener = must http.listen({..limited, address: "127.0.0.1:0"})
    _ = Owner.spawn(App.web, fn -> http.serve(listener, handle, App.web))
    base = "http://${Listener.address(listener)}"

    Iter.each(["/slow", "/fast", "/long"], fn path ->
        io.print("serve ${show(path, must http.get(must Url.parse("${base}${path}")))}")
    end)

    Listener.shutdown(listener)

    testing.with_server(handle, server: limited, fn server ->
        Iter.each(["/slow", "/fast", "/long"], fn path ->
            url = must Url.resolve_text(server.url, path)
            io.print("with_server ${show(path, must Client.get(server.client, url))}")
        end)

        ws = must websocket.connect(must Url.parse("ws://${server.url.host}/socket"))
        reply = WebSocket.receive(ws)
        _ = WebSocket.close(ws)
        io.print("socket ${reply == Ok(Some(Message.Text("still here")))}")
    end)
end
`)
	want := "serve /slow 503 Service Unavailable|\n" +
		"serve /fast 200 fast\n" +
		"serve /long 200 first |last|\n" +
		"with_server /slow 503 Service Unavailable|\n" +
		"with_server /fast 200 fast\n" +
		"with_server /long 200 first |last|\n" +
		"socket True\n"
	if got != want {
		t.Errorf("output:\n%s\nwant:\n%s", got, want)
	}
}

// http.file_server answers from std/fs, so a sandbox's files are what it
// serves: a file with its type, a range, a directory's redirect to its
// slashed path, index.html and a listing, and a 404. /docs and
// /docs/index.html both redirect to /docs/, as Go's FileServer does.
func TestServer_FileServerReadsThroughStdFs(t *testing.T) {
	got := run(t, `import std::fs::testing as fs_testing
import std::fs::testing.Sandbox
import std::http
import std::http.{Headers, Method, Response, Status}
import std::http::testing as http_testing
import std::io

fn show(r: Response) -> String
    "${Status.code(r.status)} ${Headers.get(r.headers, "Content-Type") |> Option.with_default("-")} ${Headers.get(r.headers, "Location") |> Option.with_default("-")} ${Response.text(r) |> Result.with_default("?")}"
end

fn main()
    files = {"site/a.txt" => "hello", "site/docs/index.html" => "<p>docs</p>", "site/pics/x.png" => "png", "site/pics/y z.txt" => "y"}
    ran = fs_testing.run(Sandbox{files:}, fn ->
        serve = http.file_server("site")
        get = fn target: String -> show(serve(http_testing.request(Method.Get, target)))
        ranged = http_testing.request(Method.Get, "/a.txt")
        [
            get("/a.txt"),
            show(serve({..ranged, headers: Headers.set(ranged.headers, "Range", "bytes=1-3")})),
            get("/docs"),
            get("/docs/"),
            get("/docs/index.html"),
            get("/pics/"),
            get("/missing.txt"),
        ]
    end)
    Iter.each(ran.value, fn line -> io.print(line))
end
`)
	for _, w := range []string{
		"200 text/plain; charset=utf-8 - hello",
		"206 text/plain; charset=utf-8 - ell",
		"301 text/html; charset=utf-8 /docs/ <a href=\"/docs/\">Moved Permanently</a>",
		"200 text/html; charset=utf-8 - <p>docs</p>",
		`<a href='./x.png'>x.png</a>`,
		`<a href='./y%20z.txt'>y z.txt</a>`,
		"404 text/plain; charset=utf-8 - 404 page not found",
	} {
		if !strings.Contains(got, w) {
			t.Errorf("output lacks %q:\n%s", w, got)
		}
	}
}

// The form readers' defaults: a URL-encoded body of exactly 10 MB is read
// and one byte more refused, with no more than one byte past the limit
// taken from the stream; limit_body raises the default; a multipart body
// one byte past 32 MB is refused.
func TestServer_FormReadersHaveDefaultLimits(t *testing.T) {
	got := run(t, `import std::http.{Body, Headers, Method, Request}
import std::http::testing
import std::io.{self, Reader}

fn posted(body: Reader) -> Request
    {
        ..testing.request(Method.Post, "/"),
        headers: Headers[("Content-Type", "application/x-www-form-urlencoded")],
        body: Body.Stream(body),
    }
end

fn form(size: Int) -> Request
    posted(Reader.from_text("a=${String.repeat("x", must NonNegativeInt.option_from(size - 2))}"))
end

fn main()
    io.print("at ${Request.post_form(form(10_485_760)) |> Result.ok?()}")
    io.print("over ${Request.post_form(form(10_485_761))}")
    io.print("raised ${Request.post_form(Request.limit_body(form(10_485_761), 20_000_000)) |> Result.ok?()}")

    huge = Reader.from_text("a=${String.repeat("x", 19_999_998)}")
    io.print("huge ${Request.post_form(posted(huge))}")
    io.print("left ${Bytes.length(must Reader.read_all(huge))}")

    upload = {
        ..testing.request(Method.Post, "/upload"),
        headers: Headers[("Content-Type", "multipart/form-data; boundary=b")],
        body: Body.Stream(Reader.from_bytes(String.to_bytes(String.repeat("x", 33_554_433)))),
    }

    io.print("multipart ${Request.multipart_form(upload) |> Result.map(fn _ -> "read")}")
end
`)
	for _, w := range []string{
		"at True",
		"over Err(the body is larger than 10485760 bytes)",
		"raised True",
		"huge Err(the body is larger than 10485760 bytes)",
		"left 9514239",
		"multipart Err(the body is larger than 33554432 bytes)",
	} {
		if !strings.Contains(got, w) {
			t.Errorf("output lacks %q:\n%s", w, got)
		}
	}
}

// A Server's max_body limits every request's body, as Request.limit_body
// does: a form of exactly the limit is read, one byte more is
// Error.BodyTooLarge, and a route's own limit only lowers the server's.
func TestServer_MaxBodyLimitsEveryRequest(t *testing.T) {
	got := run(t, `import std::http.{Body, Client, Request, Response, Server, Status}
import std::http::testing
import std::io
import std::url.{Query, Url}

fn echo(request: Request) -> Response
    limited = if request.url.path == "/small" then Request.limit_body(request, 3) else request

    case Request.form(limited)
        Ok(form) -> Response{body: Body.Text(Query.get(form, "a") |> Option.with_default(""))}
        Err(e) -> Response.error(Status.request_entity_too_large, "${e}")
    end
end

fn main()
    testing.with_server(echo, server: Server{max_body: Some(5)}, fn server ->
        post = fn path: String, a: String ->
            url = must Url.resolve_text(server.url, path)
            r = must Client.post_form(server.client, url, Query[("a", a)])
            io.print("${path} ${a}: ${Status.code(r.status)} ${must Response.text(r)}")
        end

        post("/", "123")
        post("/", "1234")
        post("/small", "1")
        post("/small", "12")
    end)
end
`)
	for _, w := range []string{
		"/ 123: 200 123",
		"/ 1234: 413 the body is larger than 5 bytes",
		"/small 1: 200 1",
		"/small 12: 413 the body is larger than 3 bytes",
	} {
		if !strings.Contains(got, w) {
			t.Errorf("output lacks %q:\n%s", w, got)
		}
	}
}
