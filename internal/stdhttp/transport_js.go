//go:build js

package stdhttp

import "net/http"

// browserTransport keeps Go's js/wasm transport on the Fetch API, which a
// custom dial function turns off (net/http's roundtrip_js.go).
func browserTransport(tr *http.Transport) { tr.DialContext = nil }
