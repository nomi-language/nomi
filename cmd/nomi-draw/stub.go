//go:build !js || !wasm

package main

import "fmt"

// The runner is only meaningful as a WebAssembly build (GOOS=js
// GOARCH=wasm). This stub keeps `go build ./...` on the host from failing
// with "build constraints exclude all Go files".
func main() {
	fmt.Println("nomi-draw must be built with GOOS=js GOARCH=wasm; see cmd/nomi-draw/doc.go")
}
