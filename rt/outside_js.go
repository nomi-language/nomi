//go:build js

package rt

import "sync"

// OutsideBubble runs f on a goroutine that is in no virtual-clock bubble
// and returns once f has, panicking with f's panic if it panicked. Go code
// that calls into JavaScript through a function JavaScript calls back
// before it returns (Go's js/wasm file system, through
// cmd/nomi-wasm/go-memfs.js; the zone loader, which reads through it) runs here: a
// callback made inside a bubble enters the bubble when JavaScript calls
// it, which on the goroutine already in it panics (package doc,
// "A virtual-clock bubble on js/wasm"). f must not call back into Nomi or
// call OutsideBubble.
//
// The caller waits on a channel made at init, outside every bubble, so the
// wait is not durably blocking: a bubble whose task waits here does not
// count itself idle or move its clock.
func OutsideBubble(f func()) {
	outside.mu.Lock()
	defer outside.mu.Unlock()
	outside.run <- f
	if r := <-outside.done; r != nil {
		panic(r)
	}
}

// outside is OutsideBubble's goroutine and its two channels, one call at a
// time: the run worker is one thread, so a second caller only waits.
var outside = struct {
	mu   sync.Mutex
	run  chan func()
	done chan any
}{run: make(chan func()), done: make(chan any)}

func init() {
	go func() {
		for f := range outside.run {
			outside.done <- runRecovering(f)
		}
	}()
}

// runRecovering runs f and answers what it panicked with, or nil.
func runRecovering(f func()) (r any) {
	defer func() { r = recover() }()
	f()
	return nil
}
