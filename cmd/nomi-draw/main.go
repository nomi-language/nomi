//go:build js && wasm

package main

import (
	"runtime/debug"
	"syscall/js"
)

func main() {
	// A collection here marks a few megabytes in about 6 ms, and a game
	// allocates about 35 MB a second as it draws. At the default of 100
	// that is eight collections a second, and one in ten frames comes a
	// tick late; at 400 it is two, for a heap of about 25 MB.
	debug.SetGCPercent(400)
	js.Global().Set("nomiDrawRunner", js.ValueOf(map[string]any{
		"draw":  js.FuncOf(draw),
		"still": js.FuncOf(still),
	}))
	// Keep the Go runtime alive so the functions stay callable.
	select {}
}
