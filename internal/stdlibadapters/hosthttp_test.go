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
	x.messageCases(call)
	return cases
}

// messageCases calls the functions that read and write HTTP messages.
func (x *hostExport) messageCases(call func(name string, args ...any)) {
	reader := func(message string) hostMade { return x.made("io.Reader.from_bytes", rt.Bytes(message)) }
	read := func(name, message string, args ...any) {
		all := func() []any { return append([]any{reader(message)}, args...) }
		call(name, all()...)
		if x.told(name, hostValues(all())...).(*rt.Record).Variant().Name == "Ok" {
			call("http/host.wire_parts", x.made(name, all()...))
		}
	}
	for range 15000 {
		read("http/host.wire_read_request", x.message(hostRequestLines))
		read("http/host.wire_read_response", x.message(hostStatusLines), x.pick([]any{"GET", "GET", "POST", "HEAD", "CONNECT"}))
	}
	for _, body := range []string{
		"5;" + strings.Repeat("x", 4089) + "\r\nhello\r\n0\r\n\r\n", "5;" + strings.Repeat("x", 4095) + "\r\nhello\r\n0\r\n\r\n",
		strings.Repeat("1;"+strings.Repeat("x", 100)+"\r\na\r\n", 190) + "0\r\n\r\n",
		strings.Repeat("1;"+strings.Repeat("x", 80)+"\r\na\r\n", 190) + "0\r\n\r\n",
		"0\r\nA: " + strings.Repeat("x", 4086) + "\r\n\r\n", "0\r\nA: " + strings.Repeat("x", 4090) + "\r\n\r\n",
		"fffffffffffffffff\r\n", "ffffffffffffffff\r\nab", "0000000000000005\r\nhello\r\n0\r\n\r\n", "00000000000000005\r\nhello",
	} {
		read("http/host.wire_read_request", "POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n"+body)
	}
	writer := x.made("io.memory_writer")
	for range 15000 {
		method := x.pick([]any{"GET", "GET", "POST", "PUT", "DELETE", "HEAD", "CONNECT", "", "a b"})
		headers, trailers := x.headerPairs(4), x.headerPairs(2)
		if x.rnd.Intn(2) == 0 {
			trailers = nil
		}
		body := x.pick([]any{"", "", "a", "hello", strings.Repeat("x", 300)}).(string)
		length := x.pick([]any{int64(-1), int64(-1), int64(len(body)), int64(0), int64(3)}).(int64)
		encoding := x.pick([]any{rtList(), rtList(), rtList(), rtList("chunked"), rtList("chunked"), rtList("identity"), rtList("gzip"), rtList("gzip", "chunked")})
		closes := x.rnd.Intn(4) == 0
		op := int64(2 + x.rnd.Intn(4))
		if op > 3 && (!fits(length, body, encoding) || unsendable(headers) > 1) {
			// What a client says of the first depends on which end of the
			// connection finds out first, and of the second on the order of
			// a map.
			op -= 2
		}
		call("http/host.wire_request", op, writer, method,
			x.pick([]any{"http://a.com/b?c=d", "http://a.com", "https://a.com:81/é", "/x", "http://u:p@[::1%25en0]:80/", "ftp://a.com/", "http://a.com?q", "mailto:x", "*", "%zz", "http://a.com//b", "http:x"}),
			rtList(headers...), x.pick([]any{"", "", "", "b.com", "b.com:80", "a b"}), length, encoding, closes, rtList(trailers...), rt.Bytes(body))
		call("http/host.wire_response", int64(1+x.rnd.Intn(2)), writer,
			x.pick([]any{int64(200), int64(200), int64(200), int64(204), int64(304), int64(100), int64(404), int64(599), int64(7)}), int64(1), x.pick([]any{int64(1), int64(1), int64(1), int64(0)}),
			rtList(headers...), length, encoding, closes, rtList(trailers...), rt.Bytes(body), method)
	}
}

// unsendable is how many of the headers no message may have.
func unsendable(headers []any) int {
	count := 0
	for at := 0; at < len(headers); at += 2 {
		if headers[at] == "a b" || headers[at+1] == "a\r\nb: c" {
			count++
		}
	}
	return count
}

// fits is whether a body is as long as a message says.
func fits(length int64, body string, encoding any) bool {
	return length <= 0 || length == int64(len(body)) || strings.HasPrefix((&hostExport{}).textOf(encoding), (&hostExport{}).textOf("chunked"))
}

var (
	hostRequestLines = []string{
		"GET / HTTP/1.1", "GET / HTTP/1.1", "GET / HTTP/1.1", "POST /a?b=c HTTP/1.1", "POST /a?b=c HTTP/1.1", "POST / HTTP/1.0", "GET http://b.com/x HTTP/1.1",
		"CONNECT a.com:80 HTTP/1.1", "CONNECT /x HTTP/1.1", "OPTIONS * HTTP/1.1", "PRI * HTTP/2.0", "GET / HTTP/0.0", "GET / HTTP/0.9", "GET / HTTP/3.7",
		"GET /", "GET", "", "G@T / HTTP/1.1", " / HTTP/1.1", "GET  HTTP/1.1", "GET x HTTP/1.1", "GET / HTTP/1.12", "GET / http/1.1", "GET /%zz HTTP/1.1", "GET / x HTTP/1.1",
	}
	hostStatusLines = []string{
		"HTTP/1.1 200 OK", "HTTP/1.1 200 OK", "HTTP/1.1 200 OK", "HTTP/1.0 200 OK", "HTTP/1.1 204 No Content", "HTTP/1.1 304", "HTTP/1.1 404 ", "HTTP/1.1   201 x",
		"HTTP/1.1 100 Continue", "HTTP/1.1", "HTTP/1.1 20", "HTTP/1.1 2000 x", "HTTP/1.1 abc", "HTTP/1.1 -12 x", "HTTP/1.1 +12 x", "HTTP/9.9 200", "x 200 OK", "", "HTTP/0.9 200 OK",
	}
	hostMessageHeaders = []string{
		"Host: a.com", "host: b.com", "Content-Length: 5", "Content-Length: 5", "content-length:  5 ", "Content-Length: 3", "Content-Length:", "Content-Length: x", "Content-Length: -1", "Content-Length: 99999999999999999999",
		"Transfer-Encoding: chunked", "Transfer-Encoding: chunked", "Transfer-Encoding: Chunked", "Transfer-Encoding: gzip", "Trailer: X-T, x-u", "Trailer: Content-Length", "Connection: close", "Connection: keep-alive", "Connection: Upgrade, Close",
		"Pragma: no-cache", "Cache-Control: x", "X-A: 1", "X-a:  2 ", "X-B: é", "X-C", "X D: 1", "X-E: a\x01", ": x", "X-F: a\r\n b",
	}
	hostMessageBodies = []string{
		"", "", "hello", "hello", "hel", "hello and more", "5\r\nhello\r\n0\r\n\r\n", "5\r\nhello\r\n0\r\n\r\n", "2\r\nhe\r\n3 ;x=y\r\nllo\r\n0\r\nX-T: 1\r\nx-v: 2\r\n\r\nmore",
		"5\r\nhello\r\n0\r\n", "5\r\nhello\r\n", "5\r\nhel", "5\nhello\r\n0\r\n\r\n", "5\r\nhelloo\r\n", "\r\n", "g\r\n", "5\r\r\nhello", "0\r\nX-T\r\n\r\n", "0\r\nX-T: 1\r\n", "0\r\n\n\r\n\r\n", "A\r\nhellohello\r\n000\r\n\r\n",
	}
)

// message is an HTTP message, or nearly.
func (x *hostExport) message(first []string) string {
	end := "\r\n"
	if x.rnd.Intn(12) == 0 {
		end = "\n"
	}
	message := first[x.rnd.Intn(len(first))] + end
	for range x.rnd.Intn(4) {
		message += hostMessageHeaders[x.rnd.Intn(len(hostMessageHeaders))] + end
	}
	message += end + hostMessageBodies[x.rnd.Intn(len(hostMessageBodies))]
	if x.rnd.Intn(12) == 0 {
		message = message[:x.rnd.Intn(len(message)+1)]
	}
	return message
}

// headerPairs is up to so many names and values, one after another.
func (x *hostExport) headerPairs(most int) []any {
	var pairs []any
	for range x.rnd.Intn(most) {
		pairs = append(pairs,
			x.pick([]any{"X-A", "x-a", "x-b", "Content-Type", "Connection", "User-Agent", "Host", "Content-Length", "Transfer-Encoding", "Trailer", "Accept-Encoding", "Range", "a b"}),
			x.pick([]any{"1", " 2 ", "", "close", "x, Close", "a\r\nb: c", "é"}))
	}
	return pairs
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
