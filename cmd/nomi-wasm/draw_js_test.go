//go:build js && wasm

package main

import (
	"bytes"
	"fmt"
	"syscall/js"
	"testing"
	"time"

	"github.com/nomi-language/nomi/internal/stdcanvas"
)

// presentedCall is one presented call a drawing run made of its page.
type presentedCall struct {
	tick   int
	output string
}

// noContext is a 2D drawing context that draws nothing: every method is a
// function that does nothing, and its canvas is 400 by 300.
func noContext() js.Value {
	canvas := js.ValueOf(map[string]any{"width": 400, "height": 300})
	nothing := js.FuncOf(func(js.Value, []js.Value) any { return nil })
	handler := js.Global().Get("Object").New()
	handler.Set("get", js.FuncOf(func(_ js.Value, args []js.Value) any {
		if args[1].Type() == js.TypeString && args[1].String() == "canvas" {
			return canvas
		}
		return nothing
	}))
	handler.Set("set", js.FuncOf(func(js.Value, []js.Value) any { return true }))
	return js.Global().Get("Proxy").New(js.Global().Get("Object").New(), handler)
}

// wantAt is what the test's program writes at tick n: "start" before its
// first frame, which is tick 0's, the tick's number at an even tick, and
// nothing at an odd one.
func wantAt(n int) string {
	switch {
	case n == 0:
		return "start\n"
	case n%2 == 0:
		return fmt.Sprintf("tick %d\n", n)
	}
	return ""
}

// The page gets each frame a drawing run draws with the output the program
// wrote at that frame's tick: what it wrote before its first frame with
// tick 0, "" for a tick where it wrote nothing, and after a seek back,
// which runs main again and passes the ticks before the one sought
// without drawing them, the output of the tick sought alone. The program
// runs on a real screen and clock, as draw starts it, and again from its
// start while the screen's Ended asks, as runSource runs it.
func TestDrawing_EachFrameGoesWithItsTicksOutput(t *testing.T) {
	calls := make(chan presentedCall, 1024)
	page := js.Global().Get("Object").New()
	page.Set("presented", js.FuncOf(func(_ js.Value, args []js.Value) any {
		calls <- presentedCall{args[0].Int(), args[1].String()}
		return nil
	}))
	d := &drawing{page: page, screen: stdcanvas.NewBrowser(noContext())}
	d.screen.Record()
	d.screen.OnShow(d.shown)
	d.ps = &pageScreen{Watch: stdcanvas.NewWatch(d.screen, 30), page: page, out: new(bytes.Buffer)}
	done := make(chan struct{})
	go func() {
		defer close(done)
		for {
			n := 0
			d.ps.out.WriteString(wantAt(n))
			frame := func() stdcanvas.Frame {
				return stdcanvas.Frame{Stage: stdcanvas.Stage{Width: 400, Height: 300}, Steps: []stdcanvas.Step{{Op: stdcanvas.OpMove, X: float64(n)}}}
			}
			d.ps.Present(frame())
			for {
				if _, open := d.ps.NextInput(); !open {
					break
				}
				n++
				d.ps.out.WriteString(wantAt(n))
				d.ps.Present(frame())
			}
			if !d.screen.Ended() {
				return
			}
			d.ps.out.Reset()
		}
	}()
	defer func() {
		d.screen.Stop()
		<-done
	}()

	// next answers the next call, after checking that its output is the
	// one its tick wrote.
	next := func() presentedCall {
		t.Helper()
		select {
		case c := <-calls:
			if c.output != wantAt(c.tick) {
				t.Fatalf("the frame of tick %d went with %q, want %q", c.tick, c.output, wantAt(c.tick))
			}
			return c
		case <-time.After(5 * time.Second):
			t.Fatal("no frame was drawn")
			return presentedCall{}
		}
	}
	// until answers the call for the frame of tick, past any drawn before.
	until := func(tick int) presentedCall {
		t.Helper()
		for {
			if c := next(); c.tick == tick {
				return c
			}
		}
	}
	// Playing: ticks 0 to 6, each with its own output.
	for tick := 0; tick <= 6; tick++ {
		if c := next(); c.tick != tick {
			t.Fatalf("playing, the frame after tick %d was tick %d's", tick-1, c.tick)
		}
	}
	// A seek back to tick 4 runs main again; its frame carries tick 4's
	// output, none of the ticks the replay passed.
	d.screen.Seek(4)
	until(4)
	// A seek to an odd tick: its frame carries nothing.
	d.screen.Seek(3)
	until(3)
	// A seek back to tick 0: the output before the first frame again.
	d.screen.Seek(0)
	until(0)
	// Going on from there, each tick has its own output again.
	d.screen.Resume()
	for tick := 1; tick <= 4; tick++ {
		if c := next(); c.tick != tick {
			t.Fatalf("after the seek, the frame after tick %d was tick %d's", tick-1, c.tick)
		}
	}
}
