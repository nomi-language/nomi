package stdhttp_test

import (
	"fmt"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
)

// http.reverse_proxy forwards to a Go server with X-Forwarded-For set,
// the target's path joined before the request's and hop-by-hop headers
// dropped, inside http_testing.with_server serving HTTPS with a
// certificate made for it.
func TestReverseProxy_ForwardsThroughATestServer(t *testing.T) {
	backend := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Connection", "close")
		fmt.Fprintf(w, "%s %s fwd=%q host=%q conn=%q", r.Method, r.URL.RequestURI(), r.Header.Get("X-Forwarded-For"),
			r.Header.Get("X-Forwarded-Host"), r.Header.Get("Keep-Alive"))
	}))
	defer backend.Close()
	got := run(t, strings.ReplaceAll(`import std/http.{self, Client, Headers, Request, Response, ReverseProxy}
import std/http_testing
import std/io
import std/url.Url

fn main() {
    proxy = http.reverse_proxy(ReverseProxy.to(Url.parse("BACKEND/base")!))
    http_testing.with_server(proxy, tls: True, fn server -> {
        request = #Request{url: Url.resolve_text(server.url, "/items?x=1")!, headers: Headers.set(Headers[], "Keep-Alive", "5")}
        response = Client.fetch(server.client, request)!
        io.print("${server.url.scheme} ${Response.text(response)!} ${Headers.get(response.headers, "Connection")}")
        io.print("cert ${server.certificate |> Maybe.map(fn c -> c.dns_names)}")
    })
}
`, "BACKEND", backend.URL))
	for _, w := range []string{
		`https GET /base/items?x=1 fwd="127.0.0.1" host="127.0.0.1:`,
		`conn="" None`,
		`cert Some([localhost])`,
	} {
		if !strings.Contains(got, w) {
			t.Errorf("output lacks %q:\n%s", w, got)
		}
	}
}
