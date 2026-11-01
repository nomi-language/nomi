package stdhttp

import (
	"context"
	"errors"
	"io"
	"net"
	"net/http"
	"strconv"
	"sync"

	"github.com/nomi-language/nomi/rt"
)

// The server side of std/http. Go's http.Server accepts connections and
// calls a handler on a goroutine of its own per request; that goroutine
// hands the request to the program (Next) and waits until the program has
// answered it (Finish). The program runs each handler as a task of its own
// (std/http's `serve`), so no Nomi code runs on Go's goroutines, and the
// task's frame ends when the client goes away (rt.EnterRequest).

// listener is what std/http_host's `Listener` wraps.
type listener struct {
	srv      *http.Server
	ln       net.Listener
	incoming chan *incoming
	closed   chan struct{}
	once     sync.Once
}

func listenerOf(l rt.HTTPListener) *listener {
	ln, ok := l.Value().(*listener)
	if !ok {
		rt.Trap("http: a Listener holds no server")
	}
	return ln
}

// incoming is what std/http_host's `Incoming` wraps: one request and the
// writer its response goes to. Every write holds mu, and once the Go handler
// has returned (gone) a write fails rather than touching a finished
// ResponseWriter.
type incoming struct {
	w    http.ResponseWriter
	r    *http.Request
	done chan struct{}

	mu       sync.Mutex
	wrote    bool
	finished bool
	gone     bool
}

func incomingOf(in rt.HTTPIncoming) *incoming {
	i, ok := in.Value().(*incoming)
	if !ok {
		rt.Trap("http: an Incoming holds no request")
	}
	return i
}

func (l *listener) ServeHTTP(w http.ResponseWriter, r *http.Request) {
	in := &incoming{w: w, r: r, done: make(chan struct{})}
	select {
	case l.incoming <- in:
	case <-l.closed:
		http.Error(w, "the server is shutting down", http.StatusServiceUnavailable)
		return
	case <-r.Context().Done():
		return
	}
	select {
	case <-in.done:
	case <-l.closed:
		// Shutdown's budget ran out with this request unanswered: return,
		// and refuse the program's later writes.
	}
	in.mu.Lock()
	in.gone = true
	in.mu.Unlock()
}

// Listen is `http_host.listen`: bind address and start serving on it. A
// duration is in nanoseconds and 0 is Go's default (none); maxHeaderBytes 0
// is Go's default. An Err is an http.Error variant's name and fields.
func Listen(address string, readTimeout, readHeaderTimeout, writeTimeout, idleTimeout, maxHeaderBytes int64,
	keepAlives bool) rt.Result[rt.HTTPListener, *rt.List[string]] {
	ln, err := net.Listen("tcp", address)
	if err != nil {
		return rt.Err[rt.HTTPListener](listOf([]string{"Listen", address, err.Error()}))
	}
	l := &listener{ln: ln, incoming: make(chan *incoming), closed: make(chan struct{})}
	l.srv = &http.Server{
		Handler:           l,
		ReadTimeout:       dur(readTimeout),
		ReadHeaderTimeout: dur(readHeaderTimeout),
		WriteTimeout:      dur(writeTimeout),
		IdleTimeout:       dur(idleTimeout),
		MaxHeaderBytes:    int(maxHeaderBytes),
	}
	l.srv.SetKeepAlivesEnabled(keepAlives)
	go func() { _ = l.srv.Serve(ln) }()
	return rt.Ok[rt.HTTPListener, *rt.List[string]](rt.NewHTTPListener(l))
}

// Address is `http_host.address`: the address the server is bound to, its
// port chosen when the address asked for port 0.
func Address(l rt.HTTPListener) string { return listenerOf(l).ln.Addr().String() }

// Next is `http_host.next`: the next request, or None once the server has
// shut down or the calling task is stopped.
func Next(fr *rt.Frame, l rt.HTTPListener) rt.Maybe[rt.HTTPIncoming] {
	ln := listenerOf(l)
	ctx := context.Background()
	if fr != nil && fr.Context() != nil {
		ctx = fr.Context()
	}
	select {
	case in := <-ln.incoming:
		return rt.Some(rt.NewHTTPIncoming(in, in.r.Context()))
	case <-ln.closed:
	case <-ctx.Done():
	}
	return rt.None[rt.HTTPIncoming]()
}

// Shutdown is `http_host.shutdown`: Go's Server.Shutdown. The server stops
// accepting and waits up to timeout (nanoseconds) for the requests it is
// answering; then it closes every connection, and requests still
// unanswered are abandoned. A second call does nothing.
func Shutdown(l rt.HTTPListener, timeout int64) rt.Unit {
	ln := listenerOf(l)
	ln.once.Do(func() {
		ctx, cancel := context.WithTimeout(context.Background(), dur(timeout))
		defer cancel()
		if err := ln.srv.Shutdown(ctx); err != nil {
			_ = ln.srv.Close()
		}
		close(ln.closed)
	})
	return rt.Unit{}
}

// The parts of a received request.

func InMethod(in rt.HTTPIncoming) string { return incomingOf(in).r.Method }
func InURL(in rt.HTTPIncoming) string    { return incomingOf(in).r.URL.String() }
func InHost(in rt.HTTPIncoming) string   { return incomingOf(in).r.Host }
func InRemote(in rt.HTTPIncoming) string { return incomingOf(in).r.RemoteAddr }
func InTarget(in rt.HTTPIncoming) string { return incomingOf(in).r.RequestURI }
func InProtocol(in rt.HTTPIncoming) *rt.List[int64] {
	r := incomingOf(in).r
	return rt.Cons(int64(r.ProtoMajor), rt.Cons(int64(r.ProtoMinor), (*rt.List[int64])(nil)))
}
func InHeaders(in rt.HTTPIncoming) *rt.List[string]  { return headerList(incomingOf(in).r.Header) }
func InTrailers(in rt.HTTPIncoming) *rt.List[string] { return headerList(incomingOf(in).r.Trailer) }
func InContentLength(in rt.HTTPIncoming) int64       { return incomingOf(in).r.ContentLength }
func InTransferEncoding(in rt.HTTPIncoming) *rt.List[string] {
	return listOf(incomingOf(in).r.TransferEncoding)
}
func InClose(in rt.HTTPIncoming) bool { return incomingOf(in).r.Close }

// InBody is `http_host.in_body`: the request's body as a Reader.
func InBody(in rt.HTTPIncoming) rt.Reader {
	r := incomingOf(in).r
	return rt.NewReader(rt.ReadSource{Name: "<request>", R: r.Body, Close: r.Body.Close})
}

// writeHead sets the response's headers and announced trailers and writes
// its status. It holds in.mu.
func (in *incoming) writeHead(status int64, headers, trailerNames *rt.List[string]) bool {
	if in.gone || in.wrote {
		return false
	}
	h := in.w.Header()
	for l := headers; l != nil && l.Tail != nil; l = l.Tail.Tail {
		h.Add(l.Head, l.Tail.Head)
	}
	for l := trailerNames; l != nil; l = l.Tail {
		h.Add("Trailer", l.Head)
	}
	in.wrote = true
	in.w.WriteHeader(int(status))
	return true
}

func (in *incoming) setTrailers(trailers *rt.List[string]) {
	h := in.w.Header()
	for l := trailers; l != nil && l.Tail != nil; l = l.Tail.Tail {
		h.Set(l.Head, l.Tail.Head)
	}
}

func trailerNames(trailers *rt.List[string]) *rt.List[string] {
	var names []string
	for l := trailers; l != nil && l.Tail != nil; l = l.Tail.Tail {
		names = append(names, l.Head)
	}
	return listOf(names)
}

// Respond is `http_host.respond`: write the whole response. kind is 0 for no
// body, 1 for data, 2 for input; a negative contentLength is unknown. An Err
// is an http.Error variant's name and fields.
func Respond(fr *rt.Frame, i rt.HTTPIncoming, status int64, headers, trailers *rt.List[string], kind int64,
	data rt.Bytes, input rt.Reader, contentLength int64) rt.Result[rt.Unit, *rt.List[string]] {
	in := incomingOf(i)
	in.mu.Lock()
	defer in.mu.Unlock()
	if in.gone {
		return rt.Err[rt.Unit](listOf([]string{"Canceled"}))
	}
	if in.wrote {
		return rt.Err[rt.Unit](listOf([]string{"Protocol", "the response was already written"}))
	}
	if contentLength >= 0 {
		in.w.Header().Set("Content-Length", strconv.FormatInt(contentLength, 10))
	} else if kind == bodyBytes {
		in.w.Header().Set("Content-Length", strconv.FormatInt(int64(len(data)), 10))
	}
	in.writeHead(status, headers, trailerNames(trailers))
	var err error
	switch kind {
	case bodyBytes:
		_, err = in.w.Write([]byte(data))
	case bodyStream:
		_, err = io.Copy(in.w, readerInput{fr: fr, r: input})
	}
	in.setTrailers(trailers)
	if err != nil {
		return rt.Err[rt.Unit](listOf([]string{"Protocol", err.Error()}))
	}
	return rt.Ok[rt.Unit, *rt.List[string]](rt.Unit{})
}

// Produce is `http_host.produce`: write the status and headers, announcing
// the trailers named, and answer a Writer over the body. Each time the
// writer passes bytes on (when its buffer fills, or at Writer.flush), they
// are sent to the client at once.
func Produce(i rt.HTTPIncoming, status int64, headers, trailerNames *rt.List[string]) rt.Writer {
	in := incomingOf(i)
	in.mu.Lock()
	in.writeHead(status, headers, trailerNames)
	in.mu.Unlock()
	return rt.NewWriter(rt.WriteSink{Name: "<response>", W: responseWriter{in: in}})
}

type responseWriter struct{ in *incoming }

func (w responseWriter) Write(p []byte) (int, error) {
	in := w.in
	in.mu.Lock()
	defer in.mu.Unlock()
	if in.gone || in.finished {
		return 0, errors.New("the response is finished")
	}
	n, err := in.w.Write(p)
	if err == nil {
		err = http.NewResponseController(in.w).Flush()
	}
	return n, err
}

// Finish is `http_host.finish`: the program has answered. It sets trailers,
// and a request answered with nothing written gets a 500. A second call does
// nothing.
func Finish(i rt.HTTPIncoming, trailers *rt.List[string]) rt.Unit {
	in := incomingOf(i)
	in.mu.Lock()
	defer in.mu.Unlock()
	if in.finished {
		return rt.Unit{}
	}
	in.finished = true
	if !in.gone {
		if !in.wrote {
			in.wrote = true
			http.Error(in.w, http.StatusText(http.StatusInternalServerError), http.StatusInternalServerError)
		}
		in.setTrailers(trailers)
	}
	close(in.done)
	return rt.Unit{}
}

// Answered is `http_host.answered_already`: whether Finish has run, so a
// handler task a supervisor restarts does not answer twice.
func Answered(i rt.HTTPIncoming) bool {
	in := incomingOf(i)
	in.mu.Lock()
	defer in.mu.Unlock()
	return in.finished
}

// DetectContentType is `http_host.detect_content_type`: Go's
// DetectContentType over at most the first 512 bytes.
func DetectContentType(data rt.Bytes) string { return http.DetectContentType([]byte(data)) }
