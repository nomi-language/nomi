//go:build js

package stdhttp

import (
	"errors"
	"net/http"
)

// browserTransport keeps Go's js/wasm transport on the Fetch API, which a
// custom dial function turns off (net/http's roundtrip_js.go).
func browserTransport(tr *http.Transport) { tr.DialContext = nil }

// noSockets is the error every listen and dial answers on js/wasm. Go's
// net package there is an in-process stand-in: a listener binds, nothing
// outside the program can reach it, and the program waits on it until the
// Go runtime reports a deadlock. The client still works, through fetch.
func noSockets() error {
	return errors.New("a WebAssembly program in a browser has no sockets: it cannot listen for or open connections (std/http's client works, through fetch)")
}
