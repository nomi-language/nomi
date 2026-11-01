package stdhttp

import (
	"context"
	"crypto/tls"
	"errors"
	"net"
	"net/http"
	"strconv"
	"sync"
	"time"

	"github.com/nomi-language/nomi/rt"
)

// std/net's Go side: TCP connections and listeners, and TLS over them. A
// connection is read and written through one Reader and one Writer, made
// when it opens. Its reads and writes stop when the task that opened or
// accepted it is cancelled (the frame's context sets a past deadline), so a
// cancelled task never stays blocked on the network. An Err is a net.Error
// or tls.Error variant's name and its fields.

func asError[T any](err error, target *T) bool { return errors.As(err, target) }

// conn is what std/http_host's `Conn` wraps.
type conn struct {
	c    net.Conn
	r    rt.Reader
	w    rt.Writer
	stop func() bool
}

func connOf(c rt.NetConn) *conn {
	x, ok := c.Value().(*conn)
	if !ok {
		rt.Trap("net: a Conn holds no connection")
	}
	return x
}

func frameContext(fr *rt.Frame) context.Context {
	if fr != nil && fr.Context() != nil {
		return fr.Context()
	}
	return context.Background()
}

// newConn wraps c, its reads and writes stopped when ctx ends.
func newConn(ctx context.Context, c net.Conn) rt.NetConn {
	x := &conn{c: c}
	x.r = rt.NewReader(rt.ReadSource{Name: "<connection>", R: c})
	x.w = rt.NewWriter(rt.WriteSink{Name: "<connection>", W: c, Unbuffered: true})
	x.stop = context.AfterFunc(ctx, func() { _ = c.SetDeadline(time.Unix(1, 0)) })
	return rt.NewNetConn(x)
}

func netErr(kind, address string, err error) *rt.List[string] {
	if isTLSError(err) {
		return listOf(tlsErrorParts(err))
	}
	if ne, ok := err.(net.Error); ok && ne.Timeout() {
		return listOf([]string{"Timeout", address})
	}
	if errors.Is(err, net.ErrClosed) {
		return listOf([]string{"Closed"})
	}
	return listOf([]string{kind, address, err.Error()})
}

func isTLSError(err error) bool {
	var alert tls.AlertError
	var verify *tls.CertificateVerificationError
	var record tls.RecordHeaderError
	return errors.As(err, &alert) || errors.As(err, &verify) || errors.As(err, &record)
}

// Dial is `http_host.dial`: a TCP connection to address, under the calling
// task's context. A duration is in nanoseconds and 0 is Go's default.
func Dial(fr *rt.Frame, address string, timeout, keepAlive int64, local string) rt.Result[rt.NetConn, *rt.List[string]] {
	d, fail := dialer(timeout, keepAlive, local)
	if fail != nil {
		return rt.Err[rt.NetConn](listOf(fail))
	}
	ctx := frameContext(fr)
	c, err := d.DialContext(ctx, "tcp", address)
	if err != nil {
		return rt.Err[rt.NetConn](netErr("Dial", address, err))
	}
	return rt.Ok[rt.NetConn, *rt.List[string]](newConn(ctx, c))
}

func dialer(timeout, keepAlive int64, local string) (*net.Dialer, []string) {
	d := &net.Dialer{Timeout: dur(timeout), KeepAlive: dur(keepAlive)}
	if local != "" {
		a, err := net.ResolveTCPAddr("tcp", local)
		if err != nil {
			return nil, []string{"Dial", local, err.Error()}
		}
		d.LocalAddr = a
	}
	return d, nil
}

// TLSDial is `http_host.tls_dial`: Dial, then a TLS client handshake with
// cfg, its server name the address's host when cfg names none.
func TLSDial(fr *rt.Frame, address string, timeout, keepAlive int64, local string, cfg rt.TLSConfig) rt.Result[rt.NetConn, *rt.List[string]] {
	d, fail := dialer(timeout, keepAlive, local)
	if fail != nil {
		return rt.Err[rt.NetConn](listOf(fail))
	}
	ctx := frameContext(fr)
	td := &tls.Dialer{NetDialer: d, Config: configOf(cfg)}
	c, err := td.DialContext(ctx, "tcp", address)
	if err != nil {
		return rt.Err[rt.NetConn](netErr("Dial", address, err))
	}
	return rt.Ok[rt.NetConn, *rt.List[string]](newConn(ctx, c))
}

// TLSClient is `http_host.tls_client`: a TLS client over an open connection
// (STARTTLS), its handshake finished before it answers.
func TLSClient(fr *rt.Frame, c rt.NetConn, cfg rt.TLSConfig) rt.Result[rt.NetConn, *rt.List[string]] {
	return handshake(fr, tls.Client(connOf(c).c, configOf(cfg)))
}

// TLSServer is `http_host.tls_server`: the server side of TLSClient.
func TLSServer(fr *rt.Frame, c rt.NetConn, cfg rt.TLSConfig) rt.Result[rt.NetConn, *rt.List[string]] {
	return handshake(fr, tls.Server(connOf(c).c, configOf(cfg)))
}

func handshake(fr *rt.Frame, t *tls.Conn) rt.Result[rt.NetConn, *rt.List[string]] {
	ctx := frameContext(fr)
	if err := t.HandshakeContext(ctx); err != nil {
		return rt.Err[rt.NetConn](listOf(tlsErrorParts(err)))
	}
	return rt.Ok[rt.NetConn, *rt.List[string]](newConn(ctx, t))
}

// ConnReader is `http_host.conn_reader`: the connection's Reader.
func ConnReader(c rt.NetConn) rt.Reader { return connOf(c).r }

// ConnWriter is `http_host.conn_writer`: the connection's Writer, which
// sends each write as it is made.
func ConnWriter(c rt.NetConn) rt.Writer { return connOf(c).w }

// ConnClose is `http_host.conn_close`.
func ConnClose(c rt.NetConn) rt.Unit {
	x := connOf(c)
	x.stop()
	_ = x.c.Close()
	return rt.Unit{}
}

// ConnCloseWrite is `http_host.conn_close_write`: shuts the sending half,
// so the peer reads the end of its input, when the connection has halves.
func ConnCloseWrite(c rt.NetConn) rt.Unit {
	switch x := connOf(c).c.(type) {
	case *net.TCPConn:
		_ = x.CloseWrite()
	case *tls.Conn:
		_ = x.CloseWrite()
	}
	return rt.Unit{}
}

// ConnLocal is `http_host.conn_local`: the local address.
func ConnLocal(c rt.NetConn) string { return connOf(c).c.LocalAddr().String() }

// ConnRemote is `http_host.conn_remote`: the peer's address.
func ConnRemote(c rt.NetConn) string { return connOf(c).c.RemoteAddr().String() }

// ConnDeadline is `http_host.conn_deadline`: which is 0 for both reads and
// writes, 1 for reads, 2 for writes; at is Unix nanoseconds, or 0 for none.
func ConnDeadline(c rt.NetConn, which, at int64) rt.Unit {
	t := time.Time{}
	if at != 0 {
		t = time.Unix(0, at)
	}
	x := connOf(c).c
	switch which {
	case 1:
		_ = x.SetReadDeadline(t)
	case 2:
		_ = x.SetWriteDeadline(t)
	default:
		_ = x.SetDeadline(t)
	}
	return rt.Unit{}
}

// TLSState is `http_host.tls_state`: a TLS connection's version (10 to 13),
// whether its handshake is complete, whether it resumed, its cipher suite's
// ID, its curve's name, the negotiated protocol and the server name; None
// for a connection that is not TLS.
func TLSState(c rt.NetConn) rt.Maybe[*rt.List[string]] {
	t, ok := connOf(c).c.(*tls.Conn)
	if !ok {
		return rt.None[*rt.List[string]]()
	}
	s := t.ConnectionState()
	return rt.Some(listOf([]string{strconv.FormatInt(versionNumber(s.Version), 10), strconv.FormatBool(s.HandshakeComplete),
		strconv.FormatBool(s.DidResume), strconv.Itoa(int(s.CipherSuite)), curveName(s.CurveID), s.NegotiatedProtocol, s.ServerName}))
}

// TLSPeerCertificates is `http_host.tls_peer_certificates`.
func TLSPeerCertificates(c rt.NetConn) *rt.List[*rt.List[string]] {
	if t, ok := connOf(c).c.(*tls.Conn); ok {
		return certInfos(t.ConnectionState().PeerCertificates)
	}
	return nil
}

// TLSVerifiedChains is `http_host.tls_verified_chains`.
func TLSVerifiedChains(c rt.NetConn) *rt.List[*rt.List[*rt.List[string]]] {
	t, ok := connOf(c).c.(*tls.Conn)
	if !ok {
		return nil
	}
	chains := t.ConnectionState().VerifiedChains
	var out *rt.List[*rt.List[*rt.List[string]]]
	for i := len(chains) - 1; i >= 0; i-- {
		out = rt.Cons(certInfos(chains[i]), out)
	}
	return out
}

// TLSVerifyHostname is `http_host.tls_verify_hostname`: Go's
// Conn.VerifyHostname, "" when host matches the peer's certificate.
func TLSVerifyHostname(c rt.NetConn, host string) string {
	t, ok := connOf(c).c.(*tls.Conn)
	if !ok {
		return "the connection is not TLS"
	}
	if err := t.VerifyHostname(host); err != nil {
		return err.Error()
	}
	return ""
}

// netListener is what std/http_host's `TcpListener` wraps. A goroutine
// accepts connections into conns, so an accept can stop when the task
// waiting in it is cancelled; the program's drain closes the socket.
type netListener struct {
	ln     net.Listener
	conns  chan net.Conn
	closed chan struct{}
	once   sync.Once
	unhook func()
}

func netListenerOf(l rt.NetListener) *netListener {
	x, ok := l.Value().(*netListener)
	if !ok {
		rt.Trap("net: a TcpListener holds no listener")
	}
	return x
}

// NetListen is `http_host.net_listen`: a TCP listener on address.
func NetListen(address string) rt.Result[rt.NetListener, *rt.List[string]] {
	return startListener(address, nil)
}

// TLSListen is `http_host.tls_listen`: NetListen, its connections TLS
// servers with cfg.
func TLSListen(address string, cfg rt.TLSConfig) rt.Result[rt.NetListener, *rt.List[string]] {
	return startListener(address, configOf(cfg))
}

func startListener(address string, cfg *tls.Config) rt.Result[rt.NetListener, *rt.List[string]] {
	ln, err := net.Listen("tcp", address)
	if err != nil {
		return rt.Err[rt.NetListener](listOf([]string{"Listen", address, err.Error()}))
	}
	if cfg != nil {
		ln = tls.NewListener(ln, cfg)
	}
	x := &netListener{ln: ln, conns: make(chan net.Conn), closed: make(chan struct{})}
	go func() {
		for {
			c, err := ln.Accept()
			if err != nil {
				x.close()
				return
			}
			select {
			case x.conns <- c:
			case <-x.closed:
				_ = c.Close()
				return
			}
		}
	}()
	x.unhook = rt.OnDrain(x.close)
	return rt.Ok[rt.NetListener, *rt.List[string]](rt.NewNetListener(x))
}

func (x *netListener) close() {
	x.once.Do(func() {
		close(x.closed)
		_ = x.ln.Close()
	})
}

// NetListenerAddress is `http_host.net_listener_address`.
func NetListenerAddress(l rt.NetListener) string { return netListenerOf(l).ln.Addr().String() }

// NetAccept is `http_host.net_accept`: the next connection, Err Closed once
// the listener is closed, or once the calling task is stopped.
func NetAccept(fr *rt.Frame, l rt.NetListener) rt.Result[rt.NetConn, *rt.List[string]] {
	x := netListenerOf(l)
	ctx := frameContext(fr)
	select {
	case c := <-x.conns:
		return rt.Ok[rt.NetConn, *rt.List[string]](newConn(context.Background(), c))
	case <-x.closed:
	case <-ctx.Done():
	}
	return rt.Err[rt.NetConn](listOf([]string{"Closed"}))
}

// NetListenerClose is `http_host.net_listener_close`.
func NetListenerClose(l rt.NetListener) rt.Unit {
	x := netListenerOf(l)
	x.unhook()
	x.close()
	return rt.Unit{}
}

// WithTLS is `http_host.with_tls`: a client sharing c's options whose
// transport uses cfg for its TLS connections.
func WithTLS(c rt.HTTPClient, cfg rt.TLSConfig) rt.HTTPClient {
	cl := *clientOf(c).c
	tr, ok := cl.Transport.(*http.Transport)
	if !ok {
		rt.Trap("http: the client has no transport to configure")
	}
	tr = tr.Clone()
	tr.TLSClientConfig = configOf(cfg)
	cl.Transport = tr
	return rt.NewHTTPClient(&client{c: &cl})
}
