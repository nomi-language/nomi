//go:build !js

package stdhttp

import "net/http"

// browserTransport changes nothing outside js/wasm.
func browserTransport(*http.Transport) {}

// noSockets is nil outside js/wasm, where listening and dialing are real.
func noSockets() error { return nil }
