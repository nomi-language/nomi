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
// than a sample: a router and what it matches, the content of a file, and a
// form in parts.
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
	for range 12000 {
		call("http/host.parse_multipart", x.form()...)
	}
	part := "--b\r\nContent-Disposition: form-data; name=a\r\n\r\n1\r\n"
	for _, body := range []string{
		strings.Repeat(part, 1000) + "--b--", strings.Repeat(part, 1001) + "--b--",
		strings.Repeat("x", 4095) + "\n" + part + "--b--", strings.Repeat("x", 4096) + "\n" + part + "--b--",
		strings.Repeat("x", 4096), strings.Repeat("x", 4095),
		"--b\r\n" + strings.Repeat("A: 1\r\n", 10000) + "\r\n--b--", "--b\r\n" + strings.Repeat("A: 1\r\n", 10001) + "\r\n--b--",
		"--b\r\n " + strings.Repeat("x", 79) + "\r\n", "--b\r\n " + strings.Repeat("x", 80) + "\r\n",
		strings.Replace(part, "\r\n\r\n1", "\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n"+strings.Repeat("=41", 1500), 1) + "--b--",
	} {
		call("http/host.parse_multipart", "multipart/form-data; boundary=b", rt.Bytes(body))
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

var (
	hostFormTypes = []any{
		"multipart/form-data; boundary=b", "multipart/form-data; boundary=b", "multipart/form-data; boundary=b",
		"multipart/form-data; boundary=b", "multipart/form-data; boundary=b", " Multipart/Form-Data ;boundary = \"b\";",
		"multipart/form-data; boundary*0=b; boundary*1=\"\"", "multipart/form-data; boundary*=utf-8''b", "multipart/form-data",
		"multipart/form-data; boundary=\"\"", "multipart/mixed; boundary=b", "multipart/form-data; boundary", "", "multipart/form-data; boundary=c; boundary=b",
	}
	hostDispositions = []string{
		"form-data", "form-data", "form-data", "attachment", "Form-Data", "x/y", "; name=a", "; name=a", "; name=\"b c\"", "; name=\"\"",
		"; filename=a.txt", "; filename=\"d/\\\"e.txt\"", "; filename=\"C:\\dev\\f\"", "; filename=\"/\"", "; filename=\"a/b//\"", "; filename=\"é\"",
		"; filename*=utf-8''%c3%a9", "; filename*0*=utf-8''%41; filename*1=b; filename*2*=%4", "; name", ";", "; NAME=z", "; name=\"\xff\"", "; name*=latin1''a",
	}
	hostPartHeaders = []string{
		"Content-Type: text/plain", "content-type:  a/b ", "X-A: 1", "X-A: 2", "x-a : 3", "Content-Transfer-Encoding: quoted-printable",
		"Content-Transfer-Encoding: Quoted-Printable", "Content-Transfer-Encoding: base64", "X-Fold: a\r\n\t b", "X-Fold: a\r\n \r\n", "bad", ": 1", " : 1", "é: 1", "A: \x01", "A: \xff", " a: 1",
	}
	hostPartBodies = []string{"a", "bc", "\r\n", "\n", "--b", "\r\n--b", "--bc", "-", "=41", "=", "=\r\n", " ", "=\t\r\n", "=4", "=\r", "\xff", "\x00", "é"}
	hostPartLines  = []string{"--b\r\n", "--b\r\n", "--b \t\r\n", "--b\n", "--b--\r\n", "\r\n", "x\r\n", "--bc\r\n"}
)

// form is a form in parts, most of it as a browser sends one.
func (x *hostExport) form() []any {
	end := "\r\n"
	if x.rnd.Intn(5) == 0 {
		end = "\n"
	}
	var body strings.Builder
	if x.rnd.Intn(6) == 0 {
		body.WriteString("before" + end)
	}
	for range x.rnd.Intn(4) {
		if x.rnd.Intn(12) == 0 {
			body.WriteString(x.from(hostPartLines, 2))
		}
		body.WriteString("--b" + end)
		var headers []string
		if x.rnd.Intn(10) != 0 {
			disposition := hostDispositions[x.rnd.Intn(3)] + hostDispositions[6+x.rnd.Intn(4)]
			if x.rnd.Intn(2) == 0 {
				disposition += x.from(hostDispositions[6:], 3)
			}
			if x.rnd.Intn(8) == 0 {
				disposition = x.from(hostDispositions, 4)
			}
			headers = append(headers, "Content-Disposition: "+disposition)
		}
		for range x.rnd.Intn(4) {
			// Most of the wrong ones are at the end.
			headers = append(headers, hostPartHeaders[min(x.rnd.Intn(len(hostPartHeaders)), x.rnd.Intn(len(hostPartHeaders)))])
		}
		x.rnd.Shuffle(len(headers), func(i, j int) { headers[i], headers[j] = headers[j], headers[i] })
		body.WriteString(strings.Join(headers, end) + end)
		if len(headers) > 0 && x.rnd.Intn(20) != 0 {
			body.WriteString(end)
		}
		body.WriteString(x.from(hostPartBodies, 6) + end)
	}
	if x.rnd.Intn(8) != 0 {
		body.WriteString("--b--" + x.pick([]any{"", end, " ", "\r\nafter"}).(string))
	}
	text := body.String()
	if x.rnd.Intn(8) == 0 {
		text = text[:x.rnd.Intn(len(text)+1)]
	}
	return []any{x.pick(hostFormTypes), rt.Bytes(text)}
}
