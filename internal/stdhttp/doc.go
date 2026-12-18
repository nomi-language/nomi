// Package stdhttp is std/http/host and std/signatures/host: the HTTP
// client and server over Go's net/http, TLS, stream sockets and datagram
// sockets for std/tls, std/net and std/udp, the WebSocket crossings, and
// signing keys. HTTP, TLS and every socket share this one adapter
// package. internal/hostgen/stdtable's
// alsoImplements names it as both modules', and the adapter generator
// moves it to the runner with the network (`nomi-vm`, not `nomi-vm-nonet`).
//
// std/url, std/http, std/tls, std/net and std/udp are lowered with each program
// (`programStdModules`), so their structs can stand in public signatures.
// std/url crosses through std/url/host (rt/url.go, pure), the others through
// std/http/host here.
//
// A count, size, code or duration in nanoseconds crosses as an rt.Int of
// any size, and the Go side saturates one past int64 to its bound (a
// timeout past int64 nanoseconds waits as long as the longest one Go
// holds), since every such value means what the bound means. A value
// that must fit, such as an instant's nanoseconds for `format_time`, is
// declared `Int64` in std/http/host (internal/hostgen package doc).
//
// inventory.txt lists every exported identifier of Go's HTTP packages, what
// Nomi does with it and the phase that lands it. TestGoInventoryIsComplete
// holds it to the Go the tests run under, and every covered row of a landed
// phase ([LandedPhase]) to a std declaration.
//
// # Client
//
// A `Url` crosses as its 14 parts; a request as method, URL text, headers as
// alternating names and values, and the body as bytes or a `Reader`.
// `std::http::host.send` returns an `Exchange` handle (rt.HTTPExchange) whose
// accessors read the response, or an `http.Error` variant's name and
// fields. A `Client` is a handle (rt.HTTPClient) over Go's http.Client,
// which owns the pool; `http.default_client()` is one Go client per
// process. `send` carries the `network` class, which wasip1 lacks. On
// js/wasm the transport sets no dial function so Go keeps its `fetch` path
// (transport_js.go). A transport's `unix_socket` replaces the dial function
// with one that connects to that path whatever host a request names
// (unixDial), and drops the proxy.
//
// `std::http::testing.run` is three VM crossings (internal/vm/network.go):
// `run_on` installs the `answer` function on the frame (rt.EnterNetwork),
// `answer_on` calls it and records the request, and `recorded_on` returns
// the requests. The builder lowers them like the file `run_on` (`answerOn`,
// `recordedOn` in internal/irbuild/ircapture.go).
//
// Every request the program sends names nomi, never Go: a request, a
// proxy's `CONNECT`, a WebSocket handshake and a request written as a
// client sends it get `nomi/<version>` from a release and `nomi` from any
// other build (userAgent, buildversion.Release) when their headers name no
// `User-Agent`, and one of `""` sends none, as Go's writers read it. Go
// copies the headers to each redirect. On js/wasm the browser's fetch
// names its own agent, so `send` adds none there (fetchNamesTheAgent).
//
// With `Redirects.Decide` the Go client follows nothing and
// `send_following` follows on the calling task, since Go would run the
// callback on its own goroutine.
//
// # Server
//
// Go's http.Server (server.go) calls its handler on a goroutine per
// request; the handler hands the request to the program over a channel
// (`std::http::host.next`) and waits for `std::http::host.finish`, so no Nomi code runs
// on Go's goroutines. `http.serve` loops on `next` and spawns each request
// on its supervisor. The request task answers through
// `std::http::host.request_on` (`networkRequestHost` in internal/vm, lowered
// by `requestOn`), on a frame that stops when the client goes away
// (rt.EnterRequest). With the server's `request_timeout` the handler's call
// runs under `timer.with_timeout`, through the `timeout` middleware, so a handler
// past it is stopped and answered 503, and the response is then written
// with no bound but the write timeouts: a streamed body or a WebSocket
// outlives it. Every write to
// the `ResponseWriter` holds the request's lock, and after Go's handler
// returns a write fails. A handler that wrote nothing gets a 500 from the
// deferred `finish`; a request task a supervisor restarts finds the
// response sent and returns. `Body.Produce` writes through an rt `Writer`
// that flushes to the client on each write.
//
// `request_of` builds the `Request` from the incoming accessors, and puts
// the `Incoming` in the request's `received` field, wrapped in std/http's
// opaque `Received`, where `Request.extend_read_deadline` finds it: a
// `Request` stays a plain struct a test builds, and one a test built holds
// none. Go's
// `r.URL` holds only the target, so `served_url` adds the scheme (`https`
// when `in_tls` reports a handshake) and the `Host` header's host (the
// local address when it is empty), making a served `url` absolute like
// `std::http::testing.request`'s, which sets `host` to its URL's host. An
// absolute-form target and `OPTIONS *` are left as Go read them.
//
// `std::http::host.listen` carries the `listen` class (not on js/wasm or
// wasip1). It binds the server's address, or serves on the std::net
// `Listener` a `Server.listener` gives (a Unix one, or one the process
// inherited): a netListener is a net.Listener whose Accept takes the
// connections its own goroutine accepted, so Go's server and
// `Listener.accept` share one listener, and a TLS one's configuration
// serves HTTPS. A listener registers a drain hook (rt.OnDrain), so draining runs
// `Server.Shutdown` before any grace period: accepting stops, taken requests
// finish, `serve` returns and the drain ends. Go's Shutdown waits for no
// request whose connection is hijacked, so the listener holds each request
// the program took until its `finish` and waits for those too, within the
// same budget: a WebSocket whose handler is still returning after its
// client closed is not canceled by the shutdown. `http.serve_here` serves
// requests as tasks of the enclosing `concurrent` block;
// `std::http::testing.with_server` uses it with a certificate from
// `std::http::host.test_certificate`.
//
// # Routing
//
// `Router` builds Go's ServeMux (`std::http::host.new_mux`) with handlers that
// only record the matched pattern and wildcard values; `std::http::host.route`
// runs the mux on a recorder and returns the match or what the mux wrote
// (redirect, 405, 404). Pattern syntax, precedence, conflicts and path
// cleaning are Go's. `Route<P>` is a checked literal whose `check` adds two
// rules before Go's (`std::http::host.check_pattern`): the method is a named
// `Method` variant, and a brace stands only in a whole-segment wildcard;
// `check_type` holds the wildcards to `P`'s fields. `Route.parse` and
// `Route.with_method` (which skips the method rule) apply them at run time,
// fields through `ParseFields.field_names`. A route literal with no
// expected type is typed from its wildcards
// (internal/analysis/checked_literal_args.go), and `P`'s fields are held to
// `Parse` and `Display` there. `Route.to` and `to_with` make an `Entry` (a
// pattern and `(Request) -> Option<Response>`, `None` a 404); `to_with`
// reads path values through `parse.read_fields`. `ParseFields` at an
// anonymous struct has no impl: the checker admits it when each field
// implements `Parse` and `Display`
// (internal/analysis/structural_parse_fields.go), and irbuild lowers its
// three functions at the bound record kind (internal/irbuild/irparsefields.go),
// and at `Unit` too, since no receiver selects std's impl.
//
// # Go helpers on recorders and strings
//
// `Response.redirect` and `Response.content` run Go's `Redirect` and
// `ServeContent` on a recorder; `http.serve_file` reads through std/fs and
// hands the bytes to `ServeContent`. A response with no `Content-Type` gets
// one before ServeContent runs (contentTypeOf): Go's own table for the
// name's extension, else the data's sniffed type, never the machine's mime
// tables, which ServeContent would read. Go's Header is a map, so every header
// list that crosses to Nomi (a response, a request, a recorder's, a
// multipart part's) is sorted by name, each name's values in order
// (`flatHeader`), and the same header always crosses as the same list,
// in the order Header.Write sends. Cookies cross as field lists; a
// `CookieJar` is Go's cookiejar (rt.HTTPJar). `Headers.write_to`
// (`Header.WriteSubset`), `Protocol.parse` (`ParseHTTPVersion`),
// `Request.basic_auth` and `Request.add_cookie` cross as plain strings. A
// multipart form crosses as a flat `List<Bytes>` (`std::http::host.parse_multipart`,
// `encode_multipart`) over bytes already read; `Body.Multipart`'s boundary
// is a digest of its parts, so the separately computed `Content-Type` and
// bytes agree.
//
// A date is GMT whatever zone it names (RFC 9110 section 5.6.7, RFC
// 6265 section 5.1.1). Go's time.Parse reads an abbreviation such as EST
// against the process's zone, so no date here goes through it with
// time.Local: `parse_time` and a cookie's Expires are read in UTC by
// `gmtDate`, and `answer_content` rewrites the `If-*` dates of its
// request as IMF-fixdates before `ServeContent` reads them.
//
// # Body limits
//
// Form readers read through `read_capped` (Nomi, std/http.nomi). A
// streamed body is read by ReadAtMost (`read_at_most`), at most one byte
// past the limit, into a Bytes value with no Writer, leaving the rest
// unread; a held stream is read with no effect of its own, so a form
// reader has none. A body of bytes is measured. The limit is the request's `body_limit`
// (`Request.limit_body`, which also applies MaxBytesReader semantics;
// `Server.max_body` sets it on every request in `answer`), else 10 MB for
// URL-encoded and 32 MB for multipart. A read cut off exactly at
// `body_limit` is `Error.BodyTooLarge`. `Request.text` and `json_as` read
// through it with the URL-encoded default.
//
// # Middleware
//
// Each middleware (`timeout`, `cross_origin_protection`, `cors`,
// `log_requests`, `security_headers`, `request_id` and the rest) is a Nomi
// function taking the handler first and returning one. `compress` gzips
// through std::compress (internal/stdcompress), outside this package: a
// whole body through `compress.encode`; a `Body.Stream` through
// `compress.encoding_reader`, which flushes the compressor after each
// source read so a slow stream is not held; a `Body.Produce` writes into
// `compress.writer`, whose flush flushes the compressor and the writer under
// it at each `Writer.flush`. `std::http::testing.decompressed` reads back
// through `compress.reader`. A client's response is decoded by Go's
// Transport when `Transport.compression` asked for gzip, and
// `Response.uncompressed?` says so. `method_override` reads a URL-encoded `POST` body
// through `read_capped` and passes on a request whose body is those bytes.
// `cross_origin_protection` builds one `Router` per bypass pattern
// (overlaps are fine there; one router refuses them) and asks
// `CrossOrigin.check`, which runs Go's `CrossOriginProtection.Check`
// (`std::http::host.cross_origin_check`) over the Nomi request's method, `Host`
// and headers, not the request Go received, since an earlier middleware may
// have changed the headers.
//
// # TLS and sockets
//
// std/tls, std/net and std/udp cross through std/http/host too (tls.go,
// netconn.go, datagram.go, sockopt.go). A `ClientConfig` or `ServerConfig`
// is a Nomi value; each use builds Go's *tls.Config
// (`std::http::host.tls_config`, then `tls_with_certificate` per
// certificate) as a `TlsConfig` handle. A `Certificate` is a handle over
// tls.Certificate, its key never read back.
//
// Every socket is one `Conn` (rt.NetConn) over a net.Conn: a TCP or Unix
// stream connection, a *tls.Conn over either, or a UDP or Unix datagram
// socket, so deadlines, close, addresses and options are one set of
// crossings for all of them. A stream connection is read and written
// through one rt `Reader` and one unbuffered `Writer`; a context.AfterFunc
// on the opening task's context sets a past deadline when it ends, so a
// canceled task's I/O stops. `dial_with` and `net_listen_with` take the
// network ("tcp" or "unix"), and the datagram crossings take "udp" or
// "unixgram": the same Go dialer, listen config and address resolution
// serve every family (dialer, resolveAddr). A listener (rt.NetListener)
// accepts on a goroutine into a channel, so `Listener.accept` can stop for
// cancellation or an accept deadline, and registers a drain hook that
// closes it; a Unix listener's close removes its socket file, as Go's
// does. A bound datagram socket is like a listener: tied to no task, and
// closed by the drain (its Unix file removed when it closes). A dialed one
// is like a dialed connection. A receive whose task is stopped answers
// Closed, as an accept does: a past read deadline wakes it, and the socket
// then takes back the read deadline the program set (conn.readDeadline),
// so another task's receive, woken by the same deadline, waits again.
// A receive reads into max+1 bytes, so a datagram longer than max is
// `Truncated` rather than cut short.
//
// The sockets a service manager starts the process with (systemd's socket
// activation: LISTEN_PID, LISTEN_FDS, LISTEN_FDNAMES, read from the
// process's environment) are wrapped on the first `inherited_listeners` or
// `inherited_sockets` call, once for the process (inheritedSockets): each
// descriptor from 3 on becomes a listener (net.FileListener) or a bound
// datagram socket (net.FilePacketConn, boundSocket) over a copy, and the
// original is closed. Every call answers those same values, so no
// descriptor is wrapped twice. A Unix one's file stays when it closes,
// since the service manager made it. The environment read is the
// process's, not the program's `Startup.env`, since the descriptors are
// the process's state. Windows has no such protocol and answers none.
//
// Socket options (sockopt.go) are a table of the system's numbers per
// option and family, set and read through the socket's syscall.RawConn
// with golang.org/x/sys (sockopt_unix.go, sockopt_windows.go; none on
// js/wasm, wasip1 or Solaris). The same table gives a listener, a dialer
// and a bound datagram socket SO_REUSEADDR and SO_REUSEPORT before they
// bind (bindControl). A buffer size is read back through the same rows
// that set it. The multicast options that name an interface (a group's
// membership, the interface sends go out of) name it by its first IPv4
// address on an IPv4 socket and by its index on an IPv6 one
// (onMulticast). What a system or a kind of socket lacks (Windows'
// SO_REUSEPORT and Unix datagram sockets, a TTL on a Unix socket) is
// `net.Error.Unsupported`.
//
// `net.Error` sorts Go errors by the errno they carry as rt.Errno reads
// it, which names a Windows code by the Unix errno for the same failure,
// so a refused or reset connection is the same variant on every system.
// A read or write of a stream this package makes (a connection, a request
// or response body, a chunked body, a part) fails with the `io.Error`
// streamFailure gives: it names the errors of net/http, net and crypto/tls
// (a body the server closed, a hijacked response and a closed connection
// are `Closed`, an alert the TLS peer sent is `Reset`, a TLS record that
// does not decode is `Corrupt`) and hands every other to rt.IOErrorOf,
// the table every stream's failure is sorted by. A stream that decodes
// another Nomi stream (a chunked body, a part) answers `Corrupt` for what
// its decoder refuses (decodedFailure).
//
// `dial_with`, `tls_dial`, `udp_dial` and `lookup` carry the `connect`
// class and `net_listen_with`, `tls_listen`, `udp_bind`,
// `inherited_listeners` and `inherited_sockets` the `listen` class, for a Unix socket as for an IP one (not on js/wasm, which offers
// only `fetch`, or wasip1), where each returns the no-sockets error
// (`noSocketsMessage`). There no socket exists, so the crossings that act
// only on one return it too (`udp_receive`, `udp_send`, `socket_group`),
// `udp_address` answers no address, and every socket option is
// Unsupported; each tests the constant `hasSockets` first, which keeps
// their code out of those builds.
//
// # Hooks
//
// Go calls a program's hooks on its own goroutines, where no Nomi code may
// run. A broker (broker.go) carries each call to the Nomi task waiting in
// the crossing that set it off: a server's by `std::http::host.next`; a client's
// by `send`, which runs `Do` on a goroutine and serves the broker until it
// returns; a TLS configuration's by whichever of those adopts it, or by the
// handshake (`tls_dial`, `tls_client`, `tls_server`, and a TLS listener's
// accept, which handshakes there rather than on first read). A hook that
// returns a result (`certificate_for`, `verify`, `on_proxy_connect`) blocks
// Go's goroutine until the task runs it; one that only reports (connection
// states, the error log, `on_shutdown`, HTTP/2's error counter, the key
// log) is queued, and `next` runs what is left before reporting shutdown.
// A hook that traps traps the waiting task. A TLS state crosses as part
// lists (`stateParts`), the same for a connection, request, response and
// trace event.
//
// # Raw messages and the proxy
//
// `Response.upgrade` takes the connection with
// ResponseController.Hijack, writes the status line and headers itself, and
// hands the handler a `Connection` that reads Go's buffered bytes first.
// `Request.read` and `Response.read` run ReadRequest and ReadResponse under
// a bufio.Reader over a one-byte-per-read reader, so no byte of the next
// message is taken. `http.reverse_proxy` is Nomi: it sends once with the
// client's handle, following no redirect, and returns a `Body.Produce`
// copying the upstream body, flushing per `flush_interval`.
// `std::http::host.Handle` (rt.HTTPHandle) holds Go values with no handle type of
// their own: a ClientHello, a tracer, a read message, a multipart reader
// and its parts. Like every type in std/http/host it is internal to std:
// the public types that hold one (`Tracer`, `Part`, `tls.ClientHello`) are
// opaque, and give what a program reads through functions.
//
// # WebSocket
//
// std/websocket is Nomi over eleven crossings in std/http/host
// (websocket.go); the protocol is internal/websocket, standard library
// only, since Go has none. Framing, masking, the UTF-8 check, ping replies
// and the limit are per-frame byte work that is slow in the VM, and
// serialized writes need a Go mutex, so the protocol is Go rather than Nomi
// over `Connection`. `websocket.accept` checks the handshake in Nomi and
// returns `Response.upgrade`, so middleware sees an ordinary `101` and the
// connection runs in `respond` on the request's task after middleware
// returns (`compress` passes `1xx` untouched). permessage-deflate is
// negotiated in Go either way: `ws_deflate_response` answers a client's
// offers for `accept`, `ws_connect` offers it and checks the answer, and
// `ws_open` is told what was agreed (internal/websocket's deflate.go).
// `ws_open` wraps the hijacked
// net.Conn and clears Go's deadlines on it. `connect` dials with std/net or
// std/tls, and `ws_connect` runs the client handshake in Go, reading the
// response through its own bufio.Reader, which the connection keeps, so no
// frame behind the `101` is lost and the `Connection`'s `Reader` is never
// read.
//
// A `Conn` (a `Handle`) has one reader at a time and one write lock that
// every frame takes, pongs and interval pings included, so frames from
// several tasks interleave whole. A blocking call stops when the calling
// task's context ends (past deadline via context.AfterFunc). `receive`
// returns `Bytes` with a first byte of 1 for text or 2 for binary. A close
// frame is echoed and the connection closed; `close` sends one and reads
// until the peer's or five seconds, or waits for the task already reading.
// A protocol error sends RFC 6455's code (1002, 1007, 1009) and closes.
// Each connection's drain hook closes with 1001.
// `std::http::testing.open_websocket` runs `on_connection` on a task over
// `ws_pipe`, a buffered in-memory pair, since net.Pipe's unbuffered ends
// deadlock when both sides send a close frame. internal/websocket's tests
// feed hand-built frames (Autobahn sections 1 to 7 and 9, as a table);
// TestWebSocket_EndToEnd runs wss through the middleware stack on
// 127.0.0.1.
//
// # Signatures
//
// std/signatures crosses through the internal std/signatures/host
// (signatures.go). A private key crosses as PKCS #8 DER and a public key as
// PKIX DER, held in the opaque `PrivateKey` and `PublicKey` with their kind
// and parsed again by each crossing (for RSA, most of a sign's or verify's
// cost). The encodings are crypto/x509's, which links net, so the functions
// live here, the package the adapter generator moves to the network runner;
// a program that never touches a key keeps a runner without crypto/x509
// (cmd/nomi-vm's deps test). `EcdsaSha256` signatures are r and s as 32
// bytes each, converted from Go's ASN.1; `EcdsaSha256Der` is Go's form.
// std/jwt signs through these (package std's doc, "Passwords and JWTs").
package stdhttp
