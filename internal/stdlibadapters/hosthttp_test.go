package stdlibadapters

import (
	"net/http"
	"net/url"
	"regexp"
	"strings"
	"time"

	"github.com/nomi-language/nomi/rt"
)

// hostRegistered is where Go says a pattern was registered: a line of
// internal/stdhttp, by its path on the machine that built it, which the Rust
// engine leaves out (rust/go-defects.md).
var hostRegistered = regexp.MustCompile(` \(registered at [^)]*\)`)

var (
	hostRouteMethods  = []string{"", "", "GET ", "GET ", "HEAD ", "POST ", "CONNECT "}
	hostRouteHosts    = []string{"", "", "", "a.com", "b.com"}
	hostRouteSegments = []string{"/a", "/a", "/b", "/{x}", "/{y}", "/%2F", "/%61", "/é", "/x"}
	hostRouteEnds     = []string{"", "", "", "/", "/{$}", "/{rest...}", "/{a...}"}
	hostTargetPieces  = []string{"/a", "/a", "/b", "/x", "/", "/", "//", "/..", "/.", "/%2F", "/%2f", "/%61", "/é", "/c%zz", "/%ff", "?q=1", "/a b"}
)

// hostLiteral finds a part of a pattern's path that is no wildcard.
var hostLiteral = regexp.MustCompile(`/[^/{]|/\{\$\}`)

// routePattern is a pattern Go's router takes, or nearly.
func (x *hostExport) routePattern() string {
	path := x.from(hostRouteSegments, 3) + x.from(hostRouteEnds, 1)
	if path == "" {
		path = "/"
	}
	return x.from(hostRouteMethods, 1) + x.from(hostRouteHosts, 1) + path
}

// httpCases is the argument lists of the functions of http/host that need more
// than a sample: a router and what it matches, and the content of a file.
func (x *hostExport) httpCases() map[string][][]any {
	cases := map[string][][]any{}
	call := func(name string, args ...any) { cases[name] = append(cases[name], args) }
	refused := func(patterns []any) bool {
		return x.told("http/host.new_mux", rtList(patterns...)).(*rt.Record).Variant().Name != "Ok"
	}
	for range 1500 {
		var patterns []any
		for range 1 + x.rnd.Intn(7) {
			more := append(patterns[:len(patterns):len(patterns)], x.routePattern())
			if !refused(more) {
				patterns = more
				continue
			}
			// Which of several conflicts Go names for a pattern of wildcards
			// alone is chance: it finds them in the order of a Go map.
			conflicts := 0
			for _, p := range patterns {
				if refused([]any{p, more[len(more)-1]}) {
					conflicts++
				}
			}
			if conflicts < 2 || hostLiteral.MatchString(more[len(more)-1].(string)) {
				call("http/host.new_mux", rtList(more...))
			}
		}
		if len(patterns) == 0 {
			continue
		}
		mux := x.made("http/host.new_mux", rtList(patterns...))
		for range 12 {
			target := x.from(hostTargetPieces, 4)
			if x.rnd.Intn(4) == 0 {
				target = x.pick([]any{"http://a.com", "http://b.com:80", "*", ""}).(string) + target
			}
			method := x.pick([]any{"GET", "GET", "HEAD", "POST", "CONNECT", "PUT", ""})
			// Go panics for an empty part of a CONNECT's path
			// (rust/go-defects.md).
			if u, err := url.Parse(target); err == nil && method == "CONNECT" && (strings.Contains(u.Path, "//") || strings.HasPrefix(u.Path, "*")) {
				continue
			}
			call("http/host.route", mux, method,
				x.pick([]any{"", "", "a.com", "a.com:80", "b.com", "c.com", "[::1", "a:b:c"}), target)
		}
	}
	for range 6000 {
		args := x.content()
		answer := x.told("http/host.answer_content", args...)
		if !strings.Contains(x.textOf(answer), hostMultipart) {
			call("http/host.answer_content", args...)
		}
	}
	return cases
}

// hostMultipart is, as textOf writes it, the start of the type of an answer of
// several ranges, whose boundary Go makes up at random.
var hostMultipart = (&hostExport{}).textOf("multipart/byteranges; boundary=")

var (
	hostFileNames = []any{"", "a", "a.txt", "a.TXT", "a.b/c", "x.svg", "x.unknown", ".html", "a.js", "d/x.json", "x."}
	hostTags      = []string{`"a"`, `"a"`, `W/"a"`, `"b"`, `W/"b"`, "*", ",", " ", ", ", `"`, "a", `"é"`, "\"a b\"", "W/"}
	hostRanges    = []string{"bytes=", "bytes=", "0", "1", "2", "5", "-", "-", "-", ",", " ", "99", "+1", "x", "9223372036854775808"}
)

// content is a request for a file, with conditions and ranges.
func (x *hostExport) content() []any {
	at := []int64{-1, 0, 5e8, 1e9, 1.7e18, 1.7e18 + 1, x.rnd.Int63n(4e18)}[x.rnd.Intn(7)]
	date := func() string {
		if x.rnd.Intn(5) == 0 {
			return x.httpDate(hostDateLayouts)
		}
		near := time.Unix(0, at).Add(time.Duration(x.rnd.Intn(3)-1) * time.Second).UTC()
		return near.Format([]string{http.TimeFormat, time.RFC850, time.ANSIC}[x.rnd.Intn(3)])
	}
	var headers, set []any
	add := func(to *[]any, odds int, name string, value func() string) {
		if x.rnd.Intn(odds) == 0 {
			*to = append(*to, name, value())
		}
	}
	tags := func() string { return x.from(hostTags, 4) }
	add(&headers, 6, "If-Match", tags)
	add(&headers, 6, "if-none-match", tags)
	add(&headers, 6, "If-Modified-Since", date)
	add(&headers, 6, "If-Unmodified-Since", date)
	add(&headers, 2, "Range", func() string { return x.from(hostRanges, 7) })
	if x.rnd.Intn(2) == 0 {
		headers = append(headers, "Range", x.pick([]any{"bytes=0-0", "bytes=1-", "bytes=-2", "bytes=0-1,3-4", "bytes=99-", "bytes=0-99", "bytes=2-1"}))
	}
	add(&headers, 8, "If-Range", tags)
	add(&headers, 8, "If-Range", date)
	add(&set, 3, "ETag", func() string { return x.pick([]any{`"a"`, `W/"a"`, `"b"`, ""}).(string) })
	add(&set, 6, "Content-Type", func() string { return "text/x" })
	add(&set, 6, "Content-Encoding", func() string { return "gzip" })
	add(&set, 6, "Cache-Control", func() string { return "no-store" })
	data := rt.Bytes(x.from([]string{"a", "bc", "hello", "é", "<html>", "\xff"}, 4))
	return []any{
		x.pick([]any{"GET", "GET", "GET", "HEAD", "POST"}), x.pick([]any{"/a", "/a", "/a", "http://a.com/b", "%zz"}), rtList(headers...),
		x.pick(hostFileNames), at, rtList(set...), data,
	}
}
