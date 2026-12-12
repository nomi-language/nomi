package stdhttp_test

import (
	"bytes"
	"compress/gzip"
	"context"
	"fmt"
	"io"
	"net"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"

	"github.com/nomi-language/nomi/vmhost"
)

// run loads src and runs its main, answering what it printed.
func run(t *testing.T, src string) string {
	t.Helper()
	var errs bytes.Buffer
	p, err := vmhost.LoadSource("main.nomi", src, vmhost.WithErrorOutput(&errs))
	if err != nil {
		t.Fatalf("load: %v\n%s", err, errs.String())
	}
	var out bytes.Buffer
	ctx, cancel := context.WithTimeout(context.Background(), time.Minute)
	defer cancel()
	if err := p.Run(ctx, &out, nil, false); err != nil {
		t.Fatalf("run: %v\nstderr: %s\noutput: %s", err, errs.String(), out.String())
	}
	return out.String()
}

// server answers on 127.0.0.1 with a handful of paths the tests ask for.
func server(t *testing.T) *httptest.Server {
	t.Helper()
	mux := http.NewServeMux()
	mux.HandleFunc("/hello", func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("X-Seen-Agent", r.UserAgent())
		w.Header().Add("X-Many", "a")
		w.Header().Add("X-Many", "b")
		fmt.Fprintf(w, "hello %s", r.URL.Query().Get("name"))
	})
	mux.HandleFunc("/echo", func(w http.ResponseWriter, r *http.Request) {
		body, _ := io.ReadAll(r.Body)
		fmt.Fprintf(w, "%s %s %s", r.Method, r.Header.Get("Content-Type"), body)
	})
	mux.HandleFunc("/missing", func(w http.ResponseWriter, r *http.Request) {
		http.Error(w, "nope", http.StatusNotFound)
	})
	mux.HandleFunc("/moved", func(w http.ResponseWriter, r *http.Request) {
		http.Redirect(w, r, "/hello?name=moved", http.StatusFound)
	})
	mux.HandleFunc("/loop", func(w http.ResponseWriter, r *http.Request) {
		http.Redirect(w, r, "/loop", http.StatusFound)
	})
	mux.HandleFunc("/post-moved", func(w http.ResponseWriter, r *http.Request) {
		http.Redirect(w, r, "/echo", http.StatusSeeOther)
	})
	mux.HandleFunc("/post-kept", func(w http.ResponseWriter, r *http.Request) {
		http.Redirect(w, r, "/echo", http.StatusTemporaryRedirect)
	})
	mux.HandleFunc("/multipart", func(w http.ResponseWriter, r *http.Request) {
		if err := r.ParseMultipartForm(1 << 20); err != nil {
			http.Error(w, err.Error(), http.StatusBadRequest)
			return
		}
		f, fh, err := r.FormFile("doc")
		if err != nil {
			http.Error(w, err.Error(), http.StatusBadRequest)
			return
		}
		content, _ := io.ReadAll(f)
		fmt.Fprintf(w, "%s %s %s %s", r.FormValue("name"), fh.Filename, fh.Header.Get("Content-Type"), content)
	})
	mux.HandleFunc("/slow", func(w http.ResponseWriter, r *http.Request) {
		select {
		case <-time.After(5 * time.Second):
		case <-r.Context().Done():
		}
	})
	mux.HandleFunc("/big", func(w http.ResponseWriter, r *http.Request) {
		w.Write(bytes.Repeat([]byte("x"), 100))
	})
	s := httptest.NewServer(mux)
	t.Cleanup(s.Close)
	return s
}

// A request to a local server answers its status, headers and body, and a
// 404 is a response, not an error.
func TestClient_GetPostAndStatus(t *testing.T) {
	s := server(t)
	got := run(t, strings.ReplaceAll(`import std::http
import std::http.{Body, Headers, Request, Response, Status}
import std::io
import std::json.Json
import std::url.{Query, Url}

fn main() -> Result<Unit, http.Error>
    base = must Url.parse("BASE")
    r = try http.fetch(Request{url: Url.join_path(base, ["hello"]) |> Url.with_query(Query[("name", "ann")]), headers: Headers[("User-Agent", "nomi-test")]})
    io.print(Status.line(r.status))
    io.print(try Response.text(r))
    io.print(Headers.get(r.headers, "x-seen-agent") |> Option.with_default("-"))
    io.print(String.join(Headers.values(r.headers, "X-Many"), ","))
    io.print("${r.protocol}")
    p = try http.post(Url.join_path(base, ["echo"]), Body.Json(Json.String("hi")))
    io.print(try Response.text(p))
    f = try http.post_form(Url.join_path(base, ["echo"]), Query[("a", "1 2")])
    io.print(try Response.text(f))
    m = try http.get(Url.join_path(base, ["missing"]))
    io.print("${m.status} ${Status.client_error?(m.status)}")
    Ok(Unit)
end
`, "BASE", s.URL))
	want := "200 OK\nhello ann\nnomi-test\na,b\nHTTP/1.1\nPOST application/json \"hi\"\nPOST application/x-www-form-urlencoded a=1+2\n404 Not Found True\n"
	if got != want {
		t.Fatalf("got:\n%s\nwant:\n%s", got, want)
	}
}

// Redirects are followed up to the client's limit, or not at all; a
// client's timeout and its max_body answer errors; a refused connection is
// Connect; Client.stream streams the body.
func TestClient_OptionsAndErrors(t *testing.T) {
	s := server(t)
	l, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	}
	closed := "http://" + l.Addr().String()
	l.Close()
	got := run(t, strings.ReplaceAll(strings.ReplaceAll(`import std::duration.Duration
import std::http
import std::http.{Client, ClientOptions, Error, Redirects, Request, Response, StreamedResponse}
import std::io
import std::url.Url

fn kind(e: Error) -> String
    case e
        .TooManyRedirects{count:} -> "too many ${count}"
        .Timeout{during: _} -> "timeout ${Error.timeout?(e)}"
        .BodyTooLarge{limit:} -> "too large ${limit}"
        .Connect{address: _, reason: _} -> "connect"
        other -> "other ${other}"
    end
end

fn failure(r: Result<Response, Error>) -> String
    case r
        Ok(response) -> "no error: ${response.status}"
        Err(e) -> kind(e)
    end
end

fn main()
    base = must Url.parse("BASE")
    moved = must http.get(Url.join_path(base, ["moved"]))
    io.print("${moved.status} ${must Response.text(moved)} ${moved.url |> Option.map(fn u -> u.path)}")
    never = Client.new(ClientOptions{redirects: Redirects.Never})
    stay = must Client.get(never, Url.join_path(base, ["moved"]))
    io.print("${stay.status} ${must Response.location(stay) |> Option.map(fn u -> u.path)}")
    io.print(failure(Client.get(Client.new(ClientOptions{redirects: Redirects.Follow{max: 3}}), Url.join_path(base, ["loop"]))))
    quick = Client.new(ClientOptions{timeout: Some(Duration.milliseconds(50))})
    io.print(failure(Client.get(quick, Url.join_path(base, ["slow"]))))
    small = Client.new(ClientOptions{max_body: Some(10)})
    io.print(failure(Client.get(small, Url.join_path(base, ["big"]))))
    io.print(failure(http.get(must Url.parse("CLOSED"))))
    streamed = must Client.stream(small, Request{url: Url.join_path(base, ["big"])})
    defer StreamedResponse.close(streamed)
    io.print("streamed ${io.Reader.read_all(streamed.body) |> Result.map(Bytes.length)}")
    Client.close_idle(never)
end
`, "BASE", s.URL), "CLOSED", closed))
	want := "200 OK hello moved Some(/hello)\n302 Found Some(/hello)\ntoo many 4\ntimeout True\ntoo large 10\nconnect\nstreamed Ok(100)\n"
	if got != want {
		t.Fatalf("got:\n%s\nwant:\n%s", got, want)
	}
}

// gzipped is n zero bytes, gzipped.
func gzipped(t *testing.T, n int) []byte {
	t.Helper()
	var packed bytes.Buffer
	w, _ := gzip.NewWriterLevel(&packed, gzip.BestCompression)
	if _, err := w.Write(make([]byte, n)); err != nil {
		t.Fatal(err)
	}
	if err := w.Close(); err != nil {
		t.Fatal(err)
	}
	return packed.Bytes()
}

// A client's max_body limits a fetched body by its size once decoded: a
// gzip response of a few kilobytes that expands to a megabyte, and one of
// about 65 KiB that expands past the 64 MiB default, are BodyTooLarge, as
// a plain body past the limit is. A larger limit on the client, or on one
// fetch by the client with its options updated, reads it, and a streamed
// body is read to its end whatever the limit.
func TestClient_MaxBodyLimitsTheDecodedBody(t *testing.T) {
	mega := gzipped(t, 1<<20)
	past := gzipped(t, 64<<20+1)
	serve := func(packed []byte) http.HandlerFunc {
		return func(w http.ResponseWriter, r *http.Request) {
			if r.Header.Get("Accept-Encoding") != "gzip" {
				http.Error(w, "the client did not ask for gzip", http.StatusBadRequest)
				return
			}
			w.Header().Set("Content-Encoding", "gzip")
			w.Write(packed)
		}
	}
	mux := http.NewServeMux()
	mux.HandleFunc("/mega", serve(mega))
	mux.HandleFunc("/past", serve(past))
	mux.HandleFunc("/plain", func(w http.ResponseWriter, r *http.Request) {
		w.Write(make([]byte, 2000))
	})
	s := httptest.NewServer(mux)
	t.Cleanup(s.Close)
	got := run(t, strings.ReplaceAll(`import std::http
import std::http.{Client, ClientOptions, Error, Request, Response, StreamedResponse}
import std::io
import std::url.Url

fn size(r: Result<Response, Error>) -> String
    case r
        Ok(response) -> "${response.status} ${Response.bytes(response) |> Result.map(Bytes.length)}"
        Err(e) -> "${e}"
    end
end

fn main()
    base = must Url.parse("BASE")
    small = Client.new(ClientOptions{max_body: Some(1000)})
    io.print(size(Client.get(small, Url.join_path(base, ["mega"]))))
    io.print(size(Client.get(small, Url.join_path(base, ["plain"]))))
    io.print(size(http.get(Url.join_path(base, ["past"]))))
    io.print(size(http.get(Url.join_path(base, ["mega"]))))
    raised = Client.with_max_body(small, Some(1_048_576))
    io.print(size(Client.get(raised, Url.join_path(base, ["mega"]))))
    unlimited = Client.new(ClientOptions{max_body: None})
    io.print(size(Client.get(unlimited, Url.join_path(base, ["past"]))))
    streamed = must Client.stream(small, Request{url: Url.join_path(base, ["mega"])})
    defer StreamedResponse.close(streamed)
    io.print("streamed ${io.Reader.read_all(streamed.body) |> Result.map(Bytes.length)}")
end
`, "BASE", s.URL))
	want := "the body is larger than 1000 bytes\n" +
		"the body is larger than 1000 bytes\n" +
		"the body is larger than 67108864 bytes\n" +
		"200 OK Ok(1048576)\n" +
		"200 OK Ok(1048576)\n" +
		"200 OK Ok(67108865)\n" +
		"streamed Ok(1048576)\n"
	if got != want {
		t.Fatalf("got:\n%s\nwant:\n%s", got, want)
	}
}

// A Redirects.Decide function is asked before each redirect, with the
// request it would send and the requests already sent; it can follow,
// stop at the redirect response, or refuse. A 303 sends a GET with no
// body, and a 307 sends the same method and body again.
func TestClient_RedirectsDecide(t *testing.T) {
	s := server(t)
	got := run(t, strings.ReplaceAll(`import std::http
import std::http.{Body, Client, ClientOptions, Redirect, Redirects, Request, Response, Status}
import std::io
import std::url.Url

fn log_and_follow(next: Request, via: List<Request>) -> Redirect
    io.print("to ${next.method} ${next.url.path} after ${Iter.count(via)}")
    Redirect.Follow
end

fn main() -> Result<Unit, http.Error>
    base = must Url.parse("BASE")
    following = Client.new(ClientOptions{redirects: Redirects.Decide(log_and_follow)})
    r = try Client.get(following, Url.join_path(base, ["moved"]))
    io.print(try Response.text(r))
    p = try Client.post(following, Url.join_path(base, ["post-moved"]), Body.Text("x"))
    io.print(try Response.text(p))
    k = try Client.post(following, Url.join_path(base, ["post-kept"]), Body.Text("x"))
    io.print(try Response.text(k))
    stopping = Client.new(ClientOptions{redirects: Redirects.Decide(fn _, _ -> Redirect.Stop)})
    stopped = try Client.get(stopping, Url.join_path(base, ["moved"]))
    io.print("${Status.code(stopped.status)}")
    refusing = Client.new(ClientOptions{redirects: Redirects.Decide(fn _, via -> if Iter.count(via) < 3 then Redirect.Follow else Redirect.Refuse("too deep"))})
    refused = case Client.get(refusing, Url.join_path(base, ["loop"]))
        Ok(_) -> "followed"
        Err(e) -> "${e}"
    end

    io.print(refused)
    Ok(Unit)
end
`, "BASE", s.URL))
	want := "to GET /hello after 1\nhello moved\nto GET /echo after 1\nGET  \nto POST /echo after 1\nPOST text/plain; charset=utf-8 x\n302\nthe redirect to " + s.URL + "/loop was refused: too deep\n"
	if got != want {
		t.Fatalf("got:\n%s\nwant:\n%s", got, want)
	}
}

// Body.Multipart sends a multipart/form-data form that Go's own parser
// reads: its fields and its files with their names and content types.
func TestClient_MultipartBody(t *testing.T) {
	s := server(t)
	got := run(t, strings.ReplaceAll(`import std::http
import std::http.{Body, FormPart, Response}
import std::io
import std::url.Url

fn main() -> Result<Unit, http.Error>
    parts = [
        FormPart.Field{name: "name", value: "ann"},
        FormPart.File{field: "doc", filename: "a.txt", content_type: "text/plain", content: String.to_bytes("hello")},
    ]

    r = try http.post(Url.join_path(must Url.parse("BASE"), ["multipart"]), Body.Multipart(parts))
    io.print(try Response.text(r))
    Ok(Unit)
end
`, "BASE", s.URL))
	if want := "ann a.txt text/plain hello\n"; got != want {
		t.Fatalf("got %q, want %q", got, want)
	}
}
