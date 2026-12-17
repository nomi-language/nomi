package stdhttp_test

import (
	"strings"
	"testing"
)

const hooksProgram = `import std::http
import std::http.{Body, Client, ConnState, Listener, Request, Response, Server, Headers, Tracer, TraceEvent}
import std::io.{self, Reader, Writer}
import std::net.{self, Connection}
import std::supervisors.{Supervisor, TaskPool}
import std::tls.{self, Certificate, ClientConfig, ClientHello, ConnectionState, Roots, ServerConfig}
import std::tasks.Task
import std::url.Url
import std::actors.Actor
import std::actors.Turn.Ready
import std::duration.Duration
import std::timer

struct App
    web:   TaskPool
    notes: Supervisor
end

fn boot(_startup: Startup) -> Result<App, String>
    Ok(App{web: TaskPool.new(max_running: 8), notes: Supervisor.new()})
end

// note adds event to what the hooks saw.
fn note(events: Actor<List<String>>, event: String)
    _ = Actor.update(events, fn seen -> Ready(seen + [event]))
end

// shut_down? answers whether on_shutdown has run, waiting up to tries
// times 10 ms for it, since it runs on the task serving.
fn shut_down?(events: Actor<List<String>>, tries: Int) -> Bool
    seen = Actor.get(events, fn es -> Ready(Iter.any_match?(es, fn e -> e == "shutdown"))) |> Result.with_default(False)
    if seen or tries == 0 then
        seen
    else
        timer.sleep(Duration.milliseconds(10))
        shut_down?(events, tries - 1)
    end
end

fn who(request: Request) -> Response
    secure = request.tls |> Option.map(fn s -> "${s.server_name} ${Option.some?(s.local_certificate)}") |> Option.with_default("plain")
    extended = Request.extend_read_deadline(request, Duration.seconds(5)) |> Result.ok?()
    Response{body: Body.Text("${secure} ${request.local_address != ""} ${extended}")}
end

fn main()
    certificate = must Certificate.load("CERT", "KEY")
    trusted = ClientConfig{roots: Roots.Files(["CERT"])}
    hooks: Actor<List<String>> = Actor.new(App.notes, [])

    server = Server{
        address: "127.0.0.1:0",
        tls: Some(ServerConfig{
            certificates: [],
            certificate_for: Some(fn hello: ClientHello ->
                note(hooks, "hello ${ClientHello.server_name(hello)} ${ClientHello.supports?(hello, certificate)}")
                Some(certificate)
            end),
        }),
        on_connection_state: Some(fn _address: String, state: ConnState ->
            note(hooks, "state ${state}")
        end),
        on_shutdown: Some(fn ->
            note(hooks, "shutdown")
        end),
    }

    listener = must http.listen(server)
    _ = Task.spawn(App.web, fn -> http.serve(listener, who, App.web))
    tracer = Tracer.new()

    client = Client.new() |> must Client.with_tls({
        ..trusted,
        server_name: Some("localhost"),
        verify: Some(fn s: ConnectionState -> if s.server_name == "localhost" then Ok(Unit) else Err("wrong name")),
    })

    url = must Url.parse("https://${Listener.address(listener)}/")
    response = must Client.fetch(client, Request{url:, trace: Some(tracer)})
    io.print("served ${must Response.text(response)}")
    io.print("response tls ${response.tls |> Option.map(fn s -> s.handshake_complete)}")
    events = Tracer.events(tracer)
    io.print("traced ${Iter.any_match?(events, fn e -> e == TraceEvent.TlsStart)} ${Iter.any_match?(events, fn e -> e == TraceEvent.FirstResponseByte)}")

    refusing = Client.new() |> must Client.with_tls({..trusted, server_name: Some("localhost"), verify: Some(fn _s: ConnectionState -> Err("no thanks"))})

    refused = Client.fetch(refusing, Request{url:}) |> Result.map(fn _ -> "fetched") |> Result.map_err(fn e -> String.contains?("${e}", "no thanks"))
    io.print("refused ${refused}")
    Listener.shutdown(listener)
    io.print("hello seen ${Actor.get(hooks, fn es -> Ready(Iter.find(es, fn x -> String.starts_with?(x, "hello "))))}")
    io.print("shutdown seen ${shut_down?(hooks, 500)}")

    upgrades = must http.listen(Server{address: "127.0.0.1:0"})
    _ = Task.spawn(App.web, fn ->
        http.serve(upgrades, fn _r: Request ->
            Response.upgrade(headers: Headers[("Upgrade", "echo")], on_connection: fn c: Connection ->
                line = must Reader.read_line(Connection.reader(c)) |> Option.with_default("")
                _ = Writer.write_text(Connection.writer(c), "upgraded ${line}\n")
            end)
        end, App.web)
    end)

    conn = must net.dial(Listener.address(upgrades))
    _ = Writer.write_text(Connection.writer(conn), "GET / HTTP/1.1\r\nHost: x\r\nConnection: Upgrade\r\nUpgrade: echo\r\n\r\nping\n")
    status_line = must Reader.read_line(Connection.reader(conn)) |> Option.with_default("")
    io.print("upgrade ${status_line}")
    _ = Reader.read_line(Connection.reader(conn))
    _ = Reader.read_line(Connection.reader(conn))
    io.print("over it ${must Reader.read_line(Connection.reader(conn)) |> Option.with_default("-")}")
    Connection.close(conn)
    Listener.shutdown(upgrades)

    plain = must net.listen("127.0.0.1:0")
    secure = must tls.wrap_listener(plain, ServerConfig{certificates: [certificate]})
    _ = Task.spawn(App.web, fn -> net.serve(secure, fn c: Connection ->
        _ = Writer.write_text(Connection.writer(c), "wrapped\n")
    end, App.web))
    (sconn, keys) = Writer.collect(fn log -> must tls.dial(net.Listener.address(secure), {..trusted, server_name: Some("localhost"), key_log: Some(log)}))
    io.print("key log ${String.contains?(must Bytes.to_string(keys), "SECRET")}")
    io.print("wrap ${must Reader.read_line(Connection.reader(sconn)) |> Option.with_default("-")}")
    Connection.close(sconn)
    net.Listener.close(secure)
end
`

// Go's hooks into a program run on the task waiting for the work that set
// them off: a server's certificate_for, connection states and on_shutdown,
// a client's verify, a tracer's events, an upgraded connection, and a
// wrapped TLS listener, end to end on 127.0.0.1.
func TestHooks_RunOnTheWaitingTask(t *testing.T) {
	src := withCertificate(t, hooksProgram)
	got := run(t, src)
	for _, w := range []string{
		"served localhost True True True",
		"response tls Some(True)",
		"traced True True",
		"refused Err(True)",
		"hello seen Ok(Some(hello localhost True))",
		"shutdown seen True",
		"upgrade HTTP/1.1 101 Switching Protocols",
		"over it upgraded ping",
		"key log True",
		"wrap wrapped",
	} {
		if !strings.Contains(got, w) {
			t.Errorf("output lacks %q:\n%s", w, got)
		}
	}
}
