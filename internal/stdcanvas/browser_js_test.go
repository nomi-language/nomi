//go:build js && wasm

package stdcanvas

// The browser display against a fake 2D context that records every call
// and property set, since Node, which runs these tests
// (scripts/test-js.sh), has no canvas.

import (
	"strconv"
	"strings"
	"syscall/js"
	"testing"
	"time"
)

// fakeContext is a 2D context on a canvas w by h pixels that records each
// method call as `name(args)` and each property set as `name = value`.
type fakeContext struct {
	value js.Value
	calls []string
}

func newFakeContext(w, h int) *fakeContext {
	f := &fakeContext{}
	canvas := js.ValueOf(map[string]any{"width": w, "height": h})
	handler := js.Global().Get("Object").New()
	handler.Set("get", js.FuncOf(func(_ js.Value, args []js.Value) any {
		if args[1].Type() != js.TypeString {
			return js.Undefined()
		}
		name := args[1].String()
		if name == "canvas" {
			return canvas
		}
		return js.FuncOf(func(_ js.Value, args []js.Value) any {
			parts := make([]string, len(args))
			for i, a := range args {
				parts[i] = shown(a)
			}
			f.calls = append(f.calls, name+"("+strings.Join(parts, ", ")+")")
			return nil
		})
	}))
	handler.Set("set", js.FuncOf(func(_ js.Value, args []js.Value) any {
		f.calls = append(f.calls, args[1].String()+" = "+shown(args[2]))
		return true
	}))
	f.value = js.Global().Get("Proxy").New(js.Global().Get("Object").New(), handler)
	return f
}

// shown is a recorded argument: a number in its shortest form to three
// places, a string quoted.
func shown(v js.Value) string {
	if v.Type() == js.TypeString {
		return strconv.Quote(v.String())
	}
	n := strconv.FormatFloat(v.Float(), 'f', 3, 64)
	n = strings.TrimRight(strings.TrimRight(n, "0"), ".")
	if n == "-0" {
		return "0"
	}
	return n
}

// frameStart is what every frame begins with on a 400 by 300 canvas.
var frameStart = []string{
	"save()",
	"setTransform(1, 0, 0, 1, 0, 0)",
	"clearRect(0, 0, 400, 300)",
	"setTransform(1, 0, 0, -1, 200, 150)",
	"beginPath()",
	"rect(-200, -150, 400, 300)",
	"clip()",
	`fillStyle = "rgb(255, 255, 255)"`,
	"fillRect(-200, -150, 400, 300)",
}

func checkCalls(t *testing.T, got, want []string) {
	t.Helper()
	if strings.Join(got, "\n") != strings.Join(want, "\n") {
		t.Errorf("the calls were\n  %s\nwant\n  %s", strings.Join(got, "\n  "), strings.Join(want, "\n  "))
	}
}

// One frame with a step of every kind makes the calls each step's kind
// stands for, in order.
func TestBrowser_EveryStepDraws(t *testing.T) {
	ctx := newFakeContext(400, 300)
	red := Paint{Red: 255}
	blue := Paint{Blue: 255}
	edge := &Stroke{Color: blue, Thickness: 3}
	newBrowser(ctx.value, nil).Present(Frame{
		{Op: OpSave},
		{Op: OpMove, X: 10, Y: -20},
		{Op: OpTurn, Degrees: 90},
		{Op: OpSize, Percent: 50},
		{Op: OpOpacity, Percent: 25},
		{Op: OpCircle, Radius: 30, Fill: red},
		{Op: OpRectangle, Width: 40, Height: 10, Fill: red, Outline: edge},
		{Op: OpLine, X: 5, Y: 6, Color: blue, Thickness: 2},
		{Op: OpText, Words: "🚀", Fill: red, Outline: edge},
		{Op: OpRestore},
	})
	checkCalls(t, ctx.calls, append(append([]string{}, frameStart...),
		"save()",
		"translate(10, -20)",
		"rotate(1.571)",
		"scale(0.5, 0.5)",
		"globalAlpha = 0.25",
		"beginPath()",
		"arc(0, 0, 30, 0, 6.283)",
		`fillStyle = "rgb(255, 0, 0)"`,
		"fill()",
		"beginPath()",
		"rect(-20, -5, 40, 10)",
		`fillStyle = "rgb(255, 0, 0)"`,
		"fill()",
		`strokeStyle = "rgb(0, 0, 255)"`,
		"lineWidth = 3",
		"stroke()",
		"beginPath()",
		"moveTo(0, 0)",
		"lineTo(5, 6)",
		`strokeStyle = "rgb(0, 0, 255)"`,
		"lineWidth = 2",
		"stroke()",
		"save()",
		"scale(1, -1)",
		`font = "24px system-ui, \"Apple Color Emoji\", \"Segoe UI Emoji\", \"Noto Color Emoji\", sans-serif"`,
		`textAlign = "center"`,
		`textBaseline = "middle"`,
		`fillStyle = "rgb(255, 0, 0)"`,
		`fillText("🚀", 0, 0)`,
		`strokeStyle = "rgb(0, 0, 255)"`,
		"lineWidth = 3",
		`strokeText("🚀", 0, 0)`,
		"restore()",
		"restore()",
		"restore()",
	))
}

// Nested Saves restore in turn, a Restore with no Save in the frame does
// nothing, and a Save left open is closed with the frame, so no frame
// leaves a change for the next.
func TestBrowser_SavesNestAndBalance(t *testing.T) {
	ctx := newFakeContext(400, 300)
	b := newBrowser(ctx.value, nil)
	b.Present(Frame{
		{Op: OpSave},
		{Op: OpMove, X: 1, Y: 2},
		{Op: OpSave},
		{Op: OpTurn, Degrees: 180},
		{Op: OpRestore},
		{Op: OpRestore},
		{Op: OpRestore},
		{Op: OpSave},
		{Op: OpSave},
		{Op: OpSize, Percent: 200},
	})
	checkCalls(t, ctx.calls, append(append([]string{}, frameStart...),
		"save()",
		"translate(1, 2)",
		"save()",
		"rotate(3.142)",
		"restore()",
		"restore()",
		"save()",
		"save()",
		"scale(2, 2)",
		"restore()",
		"restore()",
		"restore()",
	))
	saves, restores := 0, 0
	for _, c := range ctx.calls {
		saves += strings.Count(c, "save()")
		restores += strings.Count(c, "restore()")
	}
	if saves != restores {
		t.Errorf("%d saves and %d restores", saves, restores)
	}
}

// A circle of no radius and an edge of no thickness draw nothing, and an
// opacity past its range is held to it.
func TestBrowser_NothingToDrawMakesNoCall(t *testing.T) {
	ctx := newFakeContext(400, 300)
	newBrowser(ctx.value, nil).Present(Frame{
		{Op: OpCircle, Radius: -4},
		{Op: OpLine, X: 1, Y: 1, Thickness: 0},
		{Op: OpOpacity, Percent: 150},
		{Op: OpCircle, Radius: 2, Outline: &Stroke{Thickness: 0}},
	})
	checkCalls(t, ctx.calls, append(append([]string{}, frameStart...),
		"globalAlpha = 1",
		"beginPath()",
		"arc(0, 0, 2, 0, 6.283)",
		`fillStyle = "rgb(0, 0, 0)"`,
		"fill()",
		"restore()",
	))
}

// The stage is as large as the canvas holds with its shape kept, and
// centred on it.
func TestBrowser_TheStageFitsTheCanvas(t *testing.T) {
	for _, c := range []struct {
		w, h int
		want string
	}{
		{400, 300, "setTransform(1, 0, 0, -1, 200, 150)"},
		{800, 300, "setTransform(1, 0, 0, -1, 400, 150)"},
		{400, 600, "setTransform(1, 0, 0, -1, 200, 300)"},
		{800, 600, "setTransform(2, 0, 0, -2, 400, 300)"},
		{200, 300, "setTransform(0.5, 0, 0, -0.5, 100, 150)"},
	} {
		ctx := newFakeContext(c.w, c.h)
		newBrowser(ctx.value, nil).Present(nil)
		if len(ctx.calls) < 4 || ctx.calls[3] != c.want {
			t.Errorf("%d by %d: the calls were %q, want the stage's transform %s", c.w, c.h, ctx.calls, c.want)
		}
		if want := "clearRect(0, 0, " + strconv.Itoa(c.w) + ", " + strconv.Itoa(c.h) + ")"; ctx.calls[2] != want {
			t.Errorf("%d by %d: %s, want %s", c.w, c.h, ctx.calls[2], want)
		}
	}
}

// browserWithTicks is a display on an 800 by 600 canvas and the channel
// its ticks come from, which holds one as a ticker's does.
func browserWithTicks() (*Browser, chan time.Time) {
	ticks := make(chan time.Time, 1)
	return newBrowser(newFakeContext(800, 600).value, ticks), ticks
}

// fresh is a tick due after the NextInput it is sent to was called, and
// stale one due before.
func fresh() time.Time { return time.Now().Add(time.Hour) }
func stale() time.Time { return time.Now().Add(-time.Hour) }

// next sends a tick and answers the input NextInput gives for it.
func next(t *testing.T, b *Browser, ticks chan time.Time) Input {
	t.Helper()
	ticks <- fresh()
	in, ok := b.NextInput()
	if !ok {
		t.Fatal("NextInput reported closed")
	}
	return in
}

// The input at a tick holds the keys down then, by arrow or WASD, the
// mouse in stage units, and a click since the tick before.
func TestBrowser_TheInputIsTheStateAtTheTick(t *testing.T) {
	b, ticks := browserWithTicks()
	if in := next(t, b, ticks); in != (Input{Random: in.Random}) {
		t.Errorf("before any event: %+v", in)
	}

	b.Key("ArrowRight", true)
	b.Key("Space", true)
	b.Key("KeyQ", true)
	if in := next(t, b, ticks); !in.Right || !in.Space || in.Left || in.Up || in.Down {
		t.Errorf("right and space down: %+v", in)
	}
	b.Key("ArrowRight", false)
	b.Key("Space", false)
	if in := next(t, b, ticks); in.Right || in.Space {
		t.Errorf("right and space up: %+v", in)
	}

	for code, field := range map[string]func(Input) bool{
		"KeyA": func(in Input) bool { return in.Left },
		"KeyD": func(in Input) bool { return in.Right },
		"KeyW": func(in Input) bool { return in.Up },
		"KeyS": func(in Input) bool { return in.Down },
	} {
		b.Key(code, true)
		if in := next(t, b, ticks); !field(in) {
			t.Errorf("%s down: %+v", code, in)
		}
		b.Key(code, false)
		if in := next(t, b, ticks); field(in) {
			t.Errorf("%s up: %+v", code, in)
		}
	}
	// Two keys that hold one field: it is held until both are up.
	b.Key("ArrowUp", true)
	b.Key("KeyW", true)
	b.Key("ArrowUp", false)
	if in := next(t, b, ticks); !in.Up {
		t.Errorf("W still down: %+v", in)
	}
	b.Key("KeyW", false)

	// The canvas is 800 by 600, two pixels to a unit, the centre at 400,
	// 300 and y up.
	b.Pointer(600, 100)
	b.Press()
	in := next(t, b, ticks)
	if in.MouseX != 100 || in.MouseY != 100 || !in.Clicked {
		t.Errorf("a click at pixel 600, 100: %+v, want mouse 100, 100 clicked", in)
	}
	b.Pointer(0, 600)
	if in := next(t, b, ticks); in.MouseX != -200 || in.MouseY != -150 || in.Clicked {
		t.Errorf("the next tick, the mouse at the bottom left: %+v, want -200, -150 and the click gone", in)
	}
}

// random is from 0 to 99 at every tick, and not the same at every one.
func TestBrowser_RandomIsFreshEachTick(t *testing.T) {
	b, ticks := browserWithTicks()
	seen := map[int64]bool{}
	for range 200 {
		in := next(t, b, ticks)
		if in.Random < 0 || in.Random > 99 {
			t.Fatalf("random %d", in.Random)
		}
		seen[in.Random] = true
	}
	if len(seen) < 10 {
		t.Errorf("200 ticks gave %d different numbers", len(seen))
	}
}

// A tick that came while the program was busy is dropped: NextInput waits
// for the one after it.
func TestBrowser_AMissedTickIsNotQueued(t *testing.T) {
	b, ticks := browserWithTicks()
	ticks <- stale()
	done := make(chan bool)
	go func() {
		_, ok := b.NextInput()
		done <- ok
	}()
	// The send waits until NextInput has taken the stale tick.
	ticks <- fresh()
	if !<-done {
		t.Fatal("NextInput reported closed")
	}
	if len(ticks) != 0 {
		t.Error("NextInput answered the stale tick and left the fresh one")
	}
}

// After Stop, NextInput answers closed, and a call waiting for a tick
// returns.
func TestBrowser_StopCloses(t *testing.T) {
	b, ticks := browserWithTicks()
	done := make(chan bool)
	go func() {
		_, ok := b.NextInput()
		done <- ok
	}()
	time.Sleep(time.Millisecond)
	b.Stop()
	if <-done {
		t.Error("a NextInput waiting when the display stopped answered an input")
	}
	ticks <- fresh()
	if _, ok := b.NextInput(); ok {
		t.Error("NextInput after Stop answered an input")
	}
	b.Stop()
}

// The functions a page calls reach the display.
func TestBrowser_EventsReachTheInput(t *testing.T) {
	b, ticks := browserWithTicks()
	page := js.ValueOf(b.Events())
	page.Call("key", "ArrowLeft", true)
	page.Call("pointer", 400, 300)
	page.Call("press")
	page.Call("key", 3)
	if in := next(t, b, ticks); !in.Left || !in.Clicked || in.MouseX != 0 || in.MouseY != 0 {
		t.Errorf("after key, pointer and press: %+v", in)
	}
	page.Call("stop")
	if _, ok := b.NextInput(); ok {
		t.Error("after stop the display answered an input")
	}
}
