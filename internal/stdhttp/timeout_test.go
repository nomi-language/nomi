package stdhttp_test

import (
	"fmt"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"
)

// A client's timeout limits a fetch until its body is read, and a stream
// only until its headers arrive: a body that takes longer than the timeout
// is read to its end, and a response whose headers do not come is Timeout.
func TestClient_ATimeoutLimitsAStreamUntilItsHeaders(t *testing.T) {
	mux := http.NewServeMux()
	mux.HandleFunc("/body", func(w http.ResponseWriter, r *http.Request) {
		fmt.Fprint(w, "first,")
		w.(http.Flusher).Flush()
		select {
		case <-time.After(900 * time.Millisecond):
		case <-r.Context().Done():
			return
		}
		fmt.Fprint(w, "last")
	})
	mux.HandleFunc("/headers", func(_ http.ResponseWriter, r *http.Request) {
		select {
		case <-time.After(20 * time.Second):
		case <-r.Context().Done():
		}
	})
	s := httptest.NewServer(mux)
	t.Cleanup(s.Close)
	got := run(t, strings.ReplaceAll(`import std::duration.Duration
import std::http.{Client, ClientOptions, Error, Request, StreamedResponse}
import std::io.{self, Reader}
import std::url.Url

fn streamed(client: Client, path: String) -> Result<String, Error>
    url = Url.join_path(must Url.parse("BASE"), [path])
    response = try Client.stream(client, Request{url:})
    defer StreamedResponse.close(response)
    Reader.read_all_text(response.body) |> Result.map_err(fn e -> Error.Body{error: e})
end

fn main()
    quick = Client.new(ClientOptions{timeout: Some(Duration.milliseconds(300))})
    io.print("stream: ${streamed(quick, "body")}")
    io.print("no headers: ${Result.map_err(streamed(quick, "headers"), Error.timeout?)}")
    whole = Client.get(quick, Url.join_path(must Url.parse("BASE"), ["body"]))
    io.print("fetch: ${Result.map_err(whole, Error.timeout?) |> Result.map(fn _ -> "read")}")
end
`, "BASE", s.URL))
	want := "stream: Ok(first,last)\nno headers: Err(True)\nfetch: Err(True)\n"
	if got != want {
		t.Fatalf("got:\n%s\nwant:\n%s", got, want)
	}
}

// A connection that sends nothing is closed at the server's read_timeout
// when that is shorter than read_header_timeout, whose default is 10
// seconds.
func TestServer_AShorterReadTimeoutLimitsTheHeaders(t *testing.T) {
	start := time.Now()
	got := run(t, `import std::duration.Duration
import std::http.{Response, Server}
import std::http::testing
import std::io.{self, Reader}
import std::net
import std::net.Connection

fn main()
    server = Server{read_timeout: Some(Duration.milliseconds(100))}
    read = testing.with_server(fn _ -> Response{}, server:, fn running ->
        conn = must net.dial(running.url.host)
        defer Connection.close(conn)
        Reader.read_all_text(Connection.reader(conn)) |> Result.ok?()
    end)
    io.print("closed: ${read}")
    io.print("${Server{}.read_header_timeout}")
end
`)
	if took := time.Since(start); took > 8*time.Second {
		t.Errorf("the connection stayed open for %v", took)
	}
	if want := "closed: True\nSome(10s)\n"; got != want {
		t.Fatalf("got:\n%s\nwant:\n%s", got, want)
	}
}
