//go:build js && wasm

package main

import (
	"runtime/debug"
	"syscall/js"
)

func main() {
	// A collection here marks a few megabytes in about 6 ms, and the
	// book's last game allocates about 12 MB a second as it draws. Each
	// collection can push a frame a tick late, so it collects at four
	// times its live heap, under once a second, for a heap of about
	// 25 MB.
	debug.SetGCPercent(400)
	js.Global().Set("nomiDrawRunner", js.ValueOf(map[string]any{
		"draw":  js.FuncOf(draw),
		"still": js.FuncOf(still),
	}))
	// Keep the Go runtime alive so the functions stay callable.
	select {}
}
