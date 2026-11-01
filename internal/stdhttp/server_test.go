package stdhttp_test

import (
	"strings"
	"testing"
)

// serverProgram serves handle on 127.0.0.1, port 0, under a supervisor boot
// makes, and runs main's requests against it with std/http's own client.
const serverProgram = `import std/http
import std/http.{Body, Headers, Listener, Request, Response, Server, Status}
import std/duration.Duration
import std/io.{self, Writer}
import std/supervisors.Supervisor
import std/url.Url

struct App {
    web: Supervisor
    context: Context
}

fn boot(_startup: Startup) -> Result<App, String> {
    Ok(#App{web: Supervisor.new(max_running: 8), context: Context.root()})
}

fn handle(request: Request) -> Response {
    case request.url.path {
        "/hello" ->
            #Response{body: Body.Text("hello ${Request.user_agent(request) |> Maybe.with_default("?")}")}

        "/echo" -> {
            text = Bytes.to_string(Body.read_all(request.body)!)!
            #Response{status: Status.created, body: Body.Text("${request.method} ${text}")}
        }

        "/stream" ->
            #Response{
                headers: Headers.set(Headers[], "Content-Type", "text/event-stream"),
                body: Body.Produce(fn w -> {
                    Writer.print(w, "data: one")?
                    Writer.flush(w)?
                    Writer.print(w, "data: two")
                }),
            }

        "/deadline" ->
            #Response{body: Body.Text("${Context.deadline(App.context) |> Maybe.is_some()} ${Context.deadline(request.context) |> Maybe.is_some()}")}

        "/trap" ->
            todo

        _ ->
            #Response{status: Status.not_found, body: Body.Text("no ${request.url.path}")}
    }
}

fn get(base: String, path: String) -> String {
    response = http.get(Url.parse("${base}${path}")!)!
    "${Status.code(response.status)} ${Response.text(response)!}"
}

fn main() {
    listener = http.listen(#Server{address: "127.0.0.1:0", request_timeout: Some(Duration.seconds(30))})!
    _ = Supervisor.spawn(App.web, fn -> http.serve(listener, handle, App.web))
    base = "http://${Listener.address(listener)}"
    io.print(get(base, "/hello"))
    posted = http.post(Url.parse("${base}/echo")!, Body.Text("hi"))!
    io.print("${Status.code(posted.status)} ${Response.text(posted)!}")
    io.print(get(base, "/stream"))
    io.print(get(base, "/deadline"))
    io.print(get(base, "/trap"))
    io.print(get(base, "/nope"))
    Listener.shutdown(listener)
}
`

// A server answers requests with a Nomi handler: a body read and echoed, a
// produced stream, the request's context under the app's Context field, a
// trapping handler's 500, and a 404 the handler chose.
func TestServer_AnswersWithAHandler(t *testing.T) {
	got := run(t, serverProgram)
	want := []string{
		"200 hello Go-http-client/1.1",
		"201 POST hi",
		"200 data: one\ndata: two",
		"200 True True",
		"500 Internal Server Error",
		"404 no /nope",
	}
	for _, w := range want {
		if !strings.Contains(got, w) {
			t.Errorf("output lacks %q:\n%s", w, got)
		}
	}
}
