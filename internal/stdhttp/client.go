package stdhttp

import (
	"bytes"
	"context"
	"crypto/tls"
	"errors"
	"fmt"
	"io"
	"math"
	"net"
	"net/http"
	"net/http/httptrace"
	"net/textproto"
	"net/url"
	"os"
	"strconv"
	"strings"
	"sync"
	"time"

	"github.com/nomi-language/nomi/internal/buildversion"
	"github.com/nomi-language/nomi/rt"
)

// client is what std/http/host's `Client` wraps: Go's client, which owns
// the connection pool, made once from the options std/http's ClientOptions
// gave.
type client struct {
	c *http.Client
	// b runs the transport's hooks, and its TLS configuration's, on the
	// task waiting in Send.
	b *broker
}

func clientOf(c rt.HTTPClient) *client {
	cl, ok := c.Value().(*client)
	if !ok {
		rt.Trap("http: a Client holds no client")
	}
	return cl
}

func dur(ns int64) time.Duration { return time.Duration(ns) }

// NewClient is `std::http::host.new_client`. A duration or count of 0 is Go's
// default (none); redirects is -1 for never following one, else the most
// it follows. proxy is 0 for the environment's, 1 for none, 2 for proxyURL.
// A unixSocket path, "" for none, is where every connection goes: the
// URL's host is then only the Host header, and no proxy is used.
//
// protocols is HTTP/1, HTTP/2 and unencrypted HTTP/2, used when
// hasProtocols; http2 and http2Flags are an Http2Options' parts
// (http2Config); proxyHeaders alternate name and value, sent with each
// CONNECT to a proxy. onProxyConnect, when set, sees each CONNECT's answer
// (the proxy URL, status and headers) and answers "" to go on or why not.
func NewClient(
	timeoutArg, redirectsArg, proxyArg rt.Int,
	proxyURL string,
	unixSocket string,
	tlsHandshakeTimeoutArg rt.Int,
	keepAlives, compression bool,
	maxIdleArg, maxIdlePerHostArg, maxPerHostArg, idleTimeoutArg, responseHeaderTimeoutArg, expectContinueTimeoutArg, maxResponseHeaderBytesArg, writeBufferSizeArg, readBufferSizeArg rt.Int,
	forceHTTP2 bool,
	protocols *rt.List[bool],
	hasProtocols bool,
	http2Arg *rt.List[rt.Int],
	http2Flags *rt.List[bool],
	proxyHeaders *rt.List[string],
	onProxyConnect func(*rt.Frame, string, int64, *rt.List[string]) string,
	hasOnProxyConnect bool,
	onCountError func(*rt.Frame, string) rt.Unit,
	hasOnCountError bool,
) rt.HTTPClient {
	http2 := saturatedList(http2Arg)
	timeout := timeoutArg.Saturated()
	redirects := redirectsArg.Saturated()
	proxy := proxyArg.Saturated()
	tlsHandshakeTimeout := tlsHandshakeTimeoutArg.Saturated()
	maxIdle := maxIdleArg.Saturated()
	maxIdlePerHost := maxIdlePerHostArg.Saturated()
	maxPerHost := maxPerHostArg.Saturated()
	idleTimeout := idleTimeoutArg.Saturated()
	responseHeaderTimeout := responseHeaderTimeoutArg.Saturated()
	expectContinueTimeout := expectContinueTimeoutArg.Saturated()
	maxResponseHeaderBytes := maxResponseHeaderBytesArg.Saturated()
	writeBufferSize := writeBufferSizeArg.Saturated()
	readBufferSize := readBufferSizeArg.Saturated()
	b := newBroker()
	tr := &http.Transport{
		DialContext:            (&net.Dialer{Timeout: 30 * time.Second, KeepAlive: 30 * time.Second}).DialContext,
		TLSHandshakeTimeout:    dur(tlsHandshakeTimeout),
		DisableKeepAlives:      !keepAlives,
		DisableCompression:     !compression,
		MaxIdleConns:           int(maxIdle),
		MaxIdleConnsPerHost:    int(maxIdlePerHost),
		MaxConnsPerHost:        int(maxPerHost),
		IdleConnTimeout:        dur(idleTimeout),
		ResponseHeaderTimeout:  dur(responseHeaderTimeout),
		ExpectContinueTimeout:  dur(expectContinueTimeout),
		MaxResponseHeaderBytes: maxResponseHeaderBytes,
		WriteBufferSize:        int(writeBufferSize),
		ReadBufferSize:         int(readBufferSize),
		ForceAttemptHTTP2:      forceHTTP2,
	}
	if hasProtocols {
		tr.Protocols = protocolsOf(protocols)
	}
	var countError func(*rt.Frame, string) rt.Unit
	if hasOnCountError {
		countError = onCountError
	}
	tr.HTTP2 = http2Config(http2, http2Flags, countError, b)
	tr.ProxyConnectHeader = withUserAgent(header(proxyHeaders))
	if hasOnProxyConnect {
		tr.OnProxyConnectResponse = func(ctx context.Context, proxyURL *url.URL, _ *http.Request, res *http.Response) error {
			reason := ""
			if !b.call(ctx.Done(), func(fr *rt.Frame) {
				reason = onProxyConnect(fr, proxyURL.String(), int64(res.StatusCode), headerList(res.Header))
			}) {
				return errors.New("http: no task ran on_proxy_connect")
			}
			if reason != "" {
				return errors.New(reason)
			}
			return nil
		}
	}
	switch proxy {
	case 0:
		tr.Proxy = http.ProxyFromEnvironment
	case 2:
		u, err := url.Parse(proxyURL)
		if err != nil {
			rt.Trap("http: the proxy URL is invalid: " + err.Error())
		}
		tr.Proxy = http.ProxyURL(u)
	}
	browserTransport(tr)
	if unixSocket != "" {
		tr.Proxy = nil
		tr.DialContext = unixDial(unixSocket)
	}
	c := &http.Client{Transport: tr, Timeout: dur(timeout)}
	switch {
	case redirects < 0:
		c.CheckRedirect = func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse }
	default:
		max := int(redirects)
		c.CheckRedirect = func(_ *http.Request, via []*http.Request) error {
			if len(via) > max {
				return tooManyRedirects{count: len(via)}
			}
			return nil
		}
	}
	return rt.NewHTTPClient(&client{c: c, b: b})
}

var defaultClient = sync.OnceValue(func() rt.HTTPClient {
	n := rt.SmallInt
	return NewClient(n(int64(30*time.Second)), n(10), n(0), "", "", n(int64(10*time.Second)), true, true, n(100), n(2), n(0), n(int64(90*time.Second)), n(0), n(int64(time.Second)), n(0), n(0), n(0), true,
		nil, false, nil, nil, nil, nil, false, nil, false)
})

// unixDial is a transport's dial function that connects to the Unix
// socket at path whatever address a request names.
func unixDial(path string) func(context.Context, string, string) (net.Conn, error) {
	return func(ctx context.Context, _, _ string) (net.Conn, error) {
		if !hasSockets {
			return nil, errors.New(noSocketsMessage)
		}
		d := &net.Dialer{Timeout: 30 * time.Second}
		return d.DialContext(ctx, "unix", path)
	}
}

// userAgent is the User-Agent a request the program sends carries when
// its headers name none: `nomi/<version>` from a binary built as a release
// (buildversion.Release), plain `nomi` from any other. Go's client would
// send its own name.
func userAgent() string { return userAgentOf(buildversion.Release()) }

// userAgentOf is the User-Agent of a build whose release tag is tag, or
// plain `nomi` for no tag. A product token's version has no `v`
// (`nomi/0.0.2` for the tag v0.0.2), as other clients write theirs.
func userAgentOf(tag string) string {
	if tag == "" {
		return "nomi"
	}
	return "nomi/" + strings.TrimPrefix(tag, "v")
}

// withUserAgent gives h, the headers of a request the program sends,
// userAgent when they name no User-Agent, and returns it. A User-Agent of
// "" stays: Go's writers, HTTP/1 and HTTP/2, then send none.
func withUserAgent(h http.Header) http.Header {
	if _, ok := h["User-Agent"]; !ok {
		h["User-Agent"] = []string{userAgent()}
	}
	return h
}

// DefaultClient is `std::http::host.default_client`: one client for the process,
// with std/http's default options, as Go's DefaultClient is one.
func DefaultClient() rt.HTTPClient { return defaultClient() }

type tooManyRedirects struct{ count int }

func (e tooManyRedirects) Error() string { return fmt.Sprintf("stopped after %d redirects", e.count) }

// CloseIdle is `std::http::host.close_idle`.
func CloseIdle(c rt.HTTPClient) rt.Unit {
	clientOf(c).c.CloseIdleConnections()
	return rt.Unit{}
}

// exchange is what std/http/host's `Exchange` wraps: a response Go answered,
// its body read whole (fetch) or open (stream).
type exchange struct {
	resp *http.Response
	body []byte
	read bool
}

func exchangeOf(e rt.HTTPExchange) *exchange {
	ex, ok := e.Value().(*exchange)
	if !ok {
		rt.Trap("http: an Exchange holds no response")
	}
	return ex
}

// The body kinds std/http's Body crosses as.
const (
	bodyEmpty = iota
	bodyBytes
	bodyStream
)

// Send is `std::http::host.send`: one request on c under the frame's context,
// traced by tracer when it is given. An Err is the http.Error's variant name
// and its fields (errorParts). With stream false the body is read whole,
// refused past maxBody bytes when maxBody is not negative; with stream true
// it stays open for the reader. input is the body only for bodyStream.
func Send(
	fr *rt.Frame,
	c rt.HTTPClient,
	method, target string,
	headers *rt.List[string],
	bodyKindArg rt.Int,
	data rt.Bytes,
	input rt.Option[rt.Reader],
	contentLengthArg rt.Int,
	host string,
	closes bool,
	trailers *rt.List[string],
	stream bool,
	maxBodyArg rt.Int,
	tracer rt.Option[rt.HTTPHandle],
) rt.Result[rt.HTTPExchange, *rt.List[string]] {
	bodyKind := bodyKindArg.Saturated()
	contentLength := contentLengthArg.Saturated()
	maxBody := maxBodyArg.Saturated()
	fail := func(parts ...string) rt.Result[rt.HTTPExchange, *rt.List[string]] {
		return rt.Err[rt.HTTPExchange](listOf(parts))
	}
	ctx := context.Background()
	if fr != nil && fr.Context() != nil {
		ctx = fr.Context()
	}
	if tracer.Tag == rt.TagSome {
		ctx = httptrace.WithClientTrace(ctx, tracerOf(tracer.Some).trace())
	}
	var body io.Reader
	switch {
	case bodyKind == bodyBytes:
		body = bytes.NewReader([]byte(data))
	case bodyKind == bodyStream && input.Tag == rt.TagSome:
		body = readerInput{fr: fr, r: input.Some}
	}
	req, err := http.NewRequestWithContext(ctx, method, target, body)
	if err != nil {
		var ue *url.Error
		if errors.As(err, &ue) {
			return fail("InvalidUrl", target, ue.Err.Error())
		}
		return fail("InvalidRequest", err.Error())
	}
	if bodyKind == bodyBytes {
		req.GetBody = func() (io.ReadCloser, error) { return io.NopCloser(bytes.NewReader([]byte(data))), nil }
	}
	req.Header = header(headers)
	if !fetchNamesTheAgent {
		withUserAgent(req.Header)
	}
	if contentLength >= 0 {
		req.ContentLength = contentLength
	} else if bodyKind == bodyStream {
		req.ContentLength = -1
	}
	if host != "" {
		req.Host = host
	}
	req.Close = closes
	if trailers != nil {
		req.Trailer = header(trailers)
	}
	cl := clientOf(c)
	hc := cl.c
	var late *headerTimeout
	if stream && hc.Timeout > 0 {
		hc, req, late = untilHeaders(hc, req)
	}
	var resp *http.Response
	done := make(chan struct{})
	go func() {
		defer close(done)
		resp, err = hc.Do(req)
	}()
	if cl.b != nil {
		cl.b.wait(fr, done)
	} else {
		<-done
	}
	if late != nil && late.passed(resp) && ctx.Err() == nil {
		return fail("Timeout", "request")
	}
	if err != nil {
		return fail(errorParts(ctx, req, err)...)
	}
	ex := &exchange{resp: resp}
	if !stream {
		defer resp.Body.Close()
		b, tooLarge, err := readAtMost(resp.Body, maxBody)
		if err != nil {
			return fail(errorParts(ctx, req, err)...)
		}
		if tooLarge {
			return fail("BodyTooLarge", fmt.Sprint(maxBody))
		}
		ex.body, ex.read = b, true
	}
	return rt.Ok[rt.HTTPExchange, *rt.List[string]](rt.NewHTTPExchange(ex))
}

// headerTimeout is a client's timeout over a streamed request, which ends
// as the response's headers arrive. Go's own Client.Timeout would go on to
// cut off the body.
type headerTimeout struct {
	timer  *time.Timer
	cancel context.CancelFunc
}

// untilHeaders is c without its timeout, and req under a context that ends
// when that timeout passes first.
func untilHeaders(c *http.Client, req *http.Request) (*http.Client, *http.Request, *headerTimeout) {
	ctx, cancel := context.WithCancel(req.Context())
	untimed := *c
	untimed.Timeout = 0
	return &untimed, req.WithContext(ctx), &headerTimeout{timer: time.AfterFunc(c.Timeout, cancel), cancel: cancel}
}

// passed stops the timeout and answers whether it passed before resp came,
// closing a response that came as it did. Otherwise the request's context
// ends as resp's body is closed, or here when there is none.
func (t *headerTimeout) passed(resp *http.Response) bool {
	late := !t.timer.Stop()
	switch {
	case resp == nil:
		t.cancel()
	case late:
		resp.Body.Close()
	default:
		resp.Body = cancelOnClose{resp.Body, t.cancel}
	}
	return late
}

// cancelOnClose is a body whose close also ends its request's context.
type cancelOnClose struct {
	io.ReadCloser
	cancel context.CancelFunc
}

func (b cancelOnClose) Close() error {
	defer b.cancel()
	return b.ReadCloser.Close()
}

// readAtMost reads body to its end, or, when max is not negative, to max
// bytes and one more, which is too large. It never asks body for more, so
// a response Go's transport decodes, a gzip body of a few kilobytes that
// expands to gigabytes, is decoded no further than that. A max past what
// int64 counts, saturated, is no limit.
func readAtMost(body io.Reader, max int64) ([]byte, bool, error) {
	if max < 0 || max == math.MaxInt64 {
		b, err := io.ReadAll(body)
		return b, false, err
	}
	b, err := io.ReadAll(io.LimitReader(body, max+1))
	return b, err == nil && int64(len(b)) > max, err
}

// errorParts names the http.Error variant a failed request is, and its
// fields as text, in declaration order.
func errorParts(ctx context.Context, req *http.Request, err error) []string {
	var redirects tooManyRedirects
	var dnsErr *net.DNSError
	var opErr *net.OpError
	var certErr *tls.CertificateVerificationError
	var recordErr tls.RecordHeaderError
	var netErr net.Error
	switch {
	case errors.As(err, &redirects):
		return []string{"TooManyRedirects", fmt.Sprint(redirects.count)}
	case errors.Is(err, context.Canceled) || ctx.Err() == context.Canceled:
		return []string{"Canceled"}
	case errors.Is(err, context.DeadlineExceeded) || errors.Is(err, os.ErrDeadlineExceeded):
		return []string{"Timeout", "request"}
	case errors.As(err, &netErr) && netErr.Timeout():
		return []string{"Timeout", "request"}
	case errors.As(err, &dnsErr):
		return []string{"Dns", dnsErr.Name, dnsErr.Err}
	case errors.As(err, &certErr), errors.As(err, &recordErr):
		return []string{"Tls", unwrapURL(err).Error()}
	case errors.As(err, &opErr) && opErr.Op == "dial":
		return []string{"Connect", req.URL.Host, unwrapURL(err).Error()}
	case errors.Is(err, http.ErrSchemeMismatch):
		return []string{"Protocol", unwrapURL(err).Error()}
	}
	var ue *url.Error
	if errors.As(err, &ue) && strings.Contains(ue.Err.Error(), "unsupported protocol scheme") {
		return []string{"InvalidUrl", req.URL.String(), ue.Err.Error()}
	}
	return []string{"Protocol", unwrapURL(err).Error()}
}

func unwrapURL(err error) error {
	var ue *url.Error
	if errors.As(err, &ue) {
		return ue.Err
	}
	return err
}

func listOf(xs []string) *rt.List[string] {
	var out *rt.List[string]
	for i := len(xs) - 1; i >= 0; i-- {
		out = rt.Cons(xs[i], out)
	}
	return out
}

func headerList(h http.Header) *rt.List[string] { return listOf(flatHeader(h)) }

// Status is `std::http::host.status`.
func Status(e rt.HTTPExchange) int64 { return int64(exchangeOf(e).resp.StatusCode) }

// Protocol is `std::http::host.protocol`: [major, minor].
func Protocol(e rt.HTTPExchange) *rt.List[int64] {
	r := exchangeOf(e).resp
	return rt.Cons(int64(r.ProtoMajor), rt.Cons(int64(r.ProtoMinor), (*rt.List[int64])(nil)))
}

// Headers is `std::http::host.headers`: name and value, alternating, by name.
func Headers(e rt.HTTPExchange) *rt.List[string] { return headerList(exchangeOf(e).resp.Header) }

// Trailers is `std::http::host.trailers`, once the body is read.
func Trailers(e rt.HTTPExchange) *rt.List[string] { return headerList(exchangeOf(e).resp.Trailer) }

// BodyBytes is `std::http::host.body_bytes`: the body fetch read.
func BodyBytes(e rt.HTTPExchange) rt.Bytes { return rt.Bytes(exchangeOf(e).body) }

// BodyReader is `std::http::host.body_reader`: the open body as a Reader.
func BodyReader(e rt.HTTPExchange) rt.Reader {
	ex := exchangeOf(e)
	if ex.read {
		return rt.NewReader(rt.ReadSource{Name: "<response>", R: bytes.NewReader(ex.body)})
	}
	return rt.NewReader(rt.ReadSource{Name: "<response>", R: ex.resp.Body, Close: ex.resp.Body.Close, Fail: streamFailure("<response>")})
}

// CloseBody is `std::http::host.close_body`.
func CloseBody(e rt.HTTPExchange) rt.Unit {
	_ = exchangeOf(e).resp.Body.Close()
	return rt.Unit{}
}

// ContentLength is `std::http::host.content_length`: -1 when unknown.
func ContentLength(e rt.HTTPExchange) int64 { return exchangeOf(e).resp.ContentLength }

// TransferEncoding is `std::http::host.transfer_encoding`.
func TransferEncoding(e rt.HTTPExchange) *rt.List[string] {
	return listOf(exchangeOf(e).resp.TransferEncoding)
}

// Closes is `std::http::host.closes`: the server asked to close the connection.
func Closes(e rt.HTTPExchange) bool { return exchangeOf(e).resp.Close }

// Uncompressed is `std::http::host.uncompressed`.
func Uncompressed(e rt.HTTPExchange) bool { return exchangeOf(e).resp.Uncompressed }

// FinalURL is `std::http::host.final_url`: the URL the last request of any
// redirects went to.
func FinalURL(e rt.HTTPExchange) string {
	if r := exchangeOf(e).resp.Request; r != nil && r.URL != nil {
		return r.URL.String()
	}
	return ""
}

// CanonicalKey is `std::http::host.canonical_key`: Go's CanonicalHeaderKey.
func CanonicalKey(name string) string { return http.CanonicalHeaderKey(name) }

// StatusText is `std::http::host.status_text`: Go's StatusText, "" for a code it
// does not name.
func StatusText(code rt.Int) string { return http.StatusText(int(code.Saturated())) }

// readerInput is a Reader as an io.Reader, for a request body.
type readerInput struct {
	fr *rt.Frame
	r  rt.Reader
}

func (in readerInput) Read(p []byte) (n int, err error) {
	defer func() {
		if recover() != nil {
			n, err = 0, fmt.Errorf("http: the request body's read was canceled: %w", context.Canceled)
		}
	}()
	chunk := rt.ReaderRead(in.fr, in.r, rt.SmallInt(int64(len(p))))
	if chunk.Tag != rt.TagOk {
		return 0, rt.IOFailure{E: chunk.Err}
	}
	if chunk.Ok.Tag != rt.TagSome {
		return 0, io.EOF
	}
	return copy(p, []byte(chunk.Ok.Some)), nil
}

// ExchangeTLS is `std::http::host.exchange_tls`: the TLS state of the
// connection the response came over, as stateParts lists it; None over
// plain HTTP.
func ExchangeTLS(e rt.HTTPExchange) rt.Option[*rt.List[*rt.List[string]]] {
	if st := exchangeOf(e).resp.TLS; st != nil {
		return rt.Some(stateParts(*st))
	}
	return rt.None[*rt.List[*rt.List[string]]]()
}

// tracer is what a std/http Tracer's handle wraps: the events Go's
// httptrace reported for the requests sent with it, in order. Go reports
// them on its own goroutines, so each is kept under mu and read later.
type tracer struct {
	mu     sync.Mutex
	events []*rt.List[*rt.List[string]]
}

func tracerOf(h rt.HTTPHandle) *tracer {
	t, ok := h.Value().(*tracer)
	if !ok {
		rt.Trap("http: a Tracer holds no tracer")
	}
	return t
}

// NewTracer is `std::http::host.new_tracer`.
func NewTracer() rt.HTTPHandle { return rt.NewHTTPHandle(&tracer{}) }

// TracerEvents is `std::http::host.tracer_events`: each event's name and fields,
// then for a finished TLS handshake its state as stateParts lists it.
func TracerEvents(h rt.HTTPHandle) *rt.List[*rt.List[*rt.List[string]]] {
	t := tracerOf(h)
	t.mu.Lock()
	defer t.mu.Unlock()
	var out *rt.List[*rt.List[*rt.List[string]]]
	for i := len(t.events) - 1; i >= 0; i-- {
		out = rt.Cons(t.events[i], out)
	}
	return out
}

func (t *tracer) record(fields []string, rest *rt.List[*rt.List[string]]) {
	t.mu.Lock()
	t.events = append(t.events, rt.Cons(listOf(fields), rest))
	t.mu.Unlock()
}

func errText(err error) string {
	if err == nil {
		return ""
	}
	return err.Error()
}

// trace is the httptrace.ClientTrace that records into t.
func (t *tracer) trace() *httptrace.ClientTrace {
	rec := func(fields ...string) { t.record(fields, nil) }
	return &httptrace.ClientTrace{
		GetConn: func(hostPort string) { rec("GetConnection", hostPort) },
		GotConn: func(info httptrace.GotConnInfo) {
			rec("GotConnection", strconv.FormatBool(info.Reused), strconv.FormatBool(info.WasIdle), strconv.FormatInt(int64(info.IdleTime), 10))
		},
		PutIdleConn:          func(err error) { rec("PutIdleConnection", errText(err)) },
		GotFirstResponseByte: func() { rec("FirstResponseByte") },
		Got100Continue:       func() { rec("Continue") },
		Got1xxResponse: func(code int, header textproto.MIMEHeader) error {
			rec(append([]string{"Informational", strconv.Itoa(code)}, flatHeader(http.Header(header))...)...)
			return nil
		},
		DNSStart: func(info httptrace.DNSStartInfo) { rec("DnsStart", info.Host) },
		DNSDone: func(info httptrace.DNSDoneInfo) {
			fields := []string{"DnsDone", strconv.FormatBool(info.Coalesced), errText(info.Err)}
			for _, a := range info.Addrs {
				fields = append(fields, a.String())
			}
			rec(fields...)
		},
		ConnectStart:      func(network, addr string) { rec("ConnectStart", network, addr) },
		ConnectDone:       func(network, addr string, err error) { rec("ConnectDone", network, addr, errText(err)) },
		TLSHandshakeStart: func() { rec("TlsStart") },
		TLSHandshakeDone: func(st tls.ConnectionState, err error) {
			t.record([]string{"TlsDone", errText(err)}, stateParts(st))
		},
		WroteHeaderField: func(key string, value []string) { rec(append([]string{"WroteHeader", key}, value...)...) },
		WroteHeaders:     func() { rec("WroteHeaders") },
		Wait100Continue:  func() { rec("WaitContinue") },
		WroteRequest:     func(info httptrace.WroteRequestInfo) { rec("WroteRequest", errText(info.Err)) },
	}
}

// flatHeader is h as names and values alternating, sorted by name, each
// name's values in order. Go's Header is a map and keeps no order, so
// every header list that crosses to Nomi comes through here and is the
// same for the same header; Header.Write sends names in this order too.
func flatHeader(h http.Header) []string {
	var flat []string
	for _, k := range sortedKeys(h) {
		for _, v := range h[k] {
			flat = append(flat, k, v)
		}
	}
	return flat
}
