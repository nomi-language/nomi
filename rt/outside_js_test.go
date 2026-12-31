//go:build js

package rt

import (
	"os"
	"path/filepath"
	"syscall/js"
	"testing"
	"testing/synctest"
	"time"
)

// A JavaScript function that calls back before it returns, as
// cmd/nomi-wasm/go-memfs.js answers Go's file calls, works from a virtual-clock bubble
// through OutsideBubble. Called from the bubble's goroutine directly, the
// callback panics "goroutine is already bubbled".
func TestOutsideBubble_ACallbackJavaScriptAnswersAtOnce(t *testing.T) {
	callNow := js.Global().Get("Function").New("f", "return f(20) + 1")
	synctest.Test(t, func(t *testing.T) {
		var got int
		OutsideBubble(func() {
			f := js.FuncOf(func(_ js.Value, args []js.Value) any { return args[0].Int() * 2 })
			defer f.Release()
			got = callNow.Invoke(f).Int()
		})
		if got != 41 {
			t.Errorf("the call answered %d, want 41", got)
		}
	})
}

// A wait in OutsideBubble is not one the bubble counts as idle: with a
// virtual timer pending, a file read that waits on JavaScript's event loop
// (Node's own fs, under scripts/test-js.sh) and a real sleep both end
// before the bubble's clock moves, and the timer has not fired.
func TestOutsideBubble_AWaitThereDoesNotMoveTheClock(t *testing.T) {
	path := filepath.Join(t.TempDir(), "data")
	if err := os.WriteFile(path, []byte("read outside"), 0o644); err != nil {
		t.Fatal(err)
	}
	synctest.Test(t, func(t *testing.T) {
		start := time.Now()
		fired := make(chan struct{})
		go func() {
			time.Sleep(time.Hour)
			close(fired)
		}()
		var data []byte
		var err error
		OutsideBubble(func() { data, err = os.ReadFile(path) })
		OutsideBubble(func() { time.Sleep(20 * time.Millisecond) })
		if err != nil || string(data) != "read outside" {
			t.Errorf("the read answered %q, %v", data, err)
		}
		if moved := time.Since(start); moved != 0 {
			t.Errorf("the bubble's clock moved %v during the waits, want 0", moved)
		}
		select {
		case <-fired:
			t.Error("the pending timer fired during the waits")
		default:
		}
		<-fired
	})
}

// A panic in the function is the caller's.
func TestOutsideBubble_APanicIsTheCallers(t *testing.T) {
	defer func() {
		if r := recover(); r != "from outside" {
			t.Errorf("recovered %v, want the function's panic", r)
		}
	}()
	OutsideBubble(func() { panic("from outside") })
	t.Error("OutsideBubble returned after its function panicked")
}
